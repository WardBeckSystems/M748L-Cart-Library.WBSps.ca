// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The player side of the CARTS rack: loads the tracks into the carts and writes the four PL400 flows.
//!
//! Why a separate file: the audio (decode threads and the write loop) is one job, apart from the API (Application Programming Interface) and the disk.
//! Used by: lib.rs (`start`), api.rs (`lay`, `STARTED`).

pub(crate) mod as_run;

use crate::store::stamp;
use crate::{decode, flow_id, matching, state, Cart, Decoded, Pcm, Stamp, State, CARTS, PLAYERS, SAMPLE_RATE, SAMPLES_PER_SECOND};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use wbs_asset_address::Followed;
use wbs_mxl::{current_tai_nanoseconds, engine, MxlFlow};

/// The largest block that the write loop writes at one time: 100 milliseconds of samples.
const LARGEST_BLOCK: u64 = SAMPLES_PER_SECOND / 10;
/// The length of the ring of each flow, in seconds.
const RING_SECONDS: usize = 2;

/// Gives the decoded files, by library path. It keeps only the files that a cart holds.
///
/// Why: two carts with the same track share one decoded copy, and a track that comes back does not decode again.
fn cache() -> MutexGuard<'static, HashMap<String, Arc<Decoded>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Decoded>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keeps the decoded files by their new tracks.
pub(crate) fn rename_cache(followed: &Followed) {
    let mut cache = cache();
    let moved: Vec<(&String, Arc<Decoded>)> = followed.iter().filter_map(|(old, new)| Some((new, cache.remove(old)?))).collect();
    cache.extend(moved.into_iter().map(|(new, audio)| (new.clone(), audio)));
}

/// Runs `decode`, and gives an error when it panics. Why: a damaged file can make a decoder panic. The track then stayed
/// marked as "decoding", and nothing loaded it again.
pub(crate) fn guarded<Decoded>(decode: impl FnOnce() -> Result<Decoded, String>) -> Result<Decoded, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(decode)).unwrap_or_else(|_| Err("the decoder failed: the file is damaged".into()))
}

/// Gives the library paths that a thread decodes now. Why: a path is decoded only once at a time.
fn decoding() -> MutexGuard<'static, HashSet<String>> {
    static DECODING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    DECODING.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Gives each cart the track that its place in the playlist holds. A cart with a changed track stops and loads it.
/// A new thread decodes each file that is not in the cache, outside the state lock.
///
/// Why: each change of the playlist (screw, assign, add, remove, move, select, rescan) must reach the carts.
pub(crate) fn lay(state: &mut State) {
    let (mut want, mut found): (Vec<String>, Vec<String>) = Default::default();
    for player in 0..PLAYERS {
        for cart in 0..CARTS {
            let track = state.playlist().track(player, cart).to_string();
            let problem = state.references.problem(&track);
            let cart = &mut state.carts[player][cart];
            if cart.track != track {
                *cart = Cart { track: track.clone(), ..Default::default() };
            }
            if !track.is_empty() {
                if cart.audio.is_none() {
                    cart.error.clear();
                    cart.audio = cache().get(&track).cloned();
                }
                match problem {
                    Some(problem) if cart.audio.is_none() => cart.error = problem,
                    // Its file is not found. The audio that a cart still has stays in the cache.
                    Some(_) => found.push(track),
                    None => want.push(track),
                }
            }
        }
    }
    cache().retain(|path, _| want.contains(path) || found.contains(path));
    for track in want {
        if cache().contains_key(&track) || !decoding().insert(track.clone()) {
            continue;
        }
        let full = state.directory.join(&track);
        std::thread::Builder::new().name("carts-decode".into()).spawn(move || load(&track, &full)).ok();
    }
}

/// Decodes the file of `track` at `full`. A file of the user comes first; a sample track comes from memory and is kept as
/// 16-bit integers.
pub(crate) fn decoded(track: &str, full: &Path) -> Result<Decoded, String> {
    let file = stamp(full);
    let samples = if file.is_none() && wbs_samples::is_sample(track) {
        Pcm::short(&wbs_samples::fetch(track).and_then(|bytes| decode::decode_bytes(bytes, full, SAMPLE_RATE))?)
    } else {
        Pcm::Float(decode::decode(full, SAMPLE_RATE)?)
    };
    Ok(Decoded { samples, stamp: file, levels: OnceLock::new() })
}

/// Decodes `track` and gives it to its carts, which can then play it. Then measures it, once for each file and outside
/// the state lock. Why in this order: a long file takes seconds to measure, and until then it plays unmatched.
fn load(track: &str, full: &Path) {
    let result = guarded(|| decoded(track, full)).map(Arc::new);
    decoding().remove(track);
    {
        let mut state = crate::state();
        let carts = state.carts.iter_mut().flatten().filter(|cart| cart.track == track);
        match &result {
            Ok(audio) => {
                cache().insert(track.to_string(), audio.clone());
                carts.for_each(|cart| cart.audio = Some(audio.clone()));
            }
            Err(error) => {
                wbs_log::warn("carts", error);
                carts.for_each(|cart| cart.error = error.clone());
            }
        }
    }
    if let Ok(audio) = result {
        audio.levels.get_or_init(|| matching::measure(&audio.samples));
    }
}

/// Gives the files of the carts as they are on the disk now, by library path. It reads the disk: call it without the
/// state lock.
pub(crate) fn stamps(directory: &Path, tracks: HashSet<String>) -> HashMap<String, Stamp> {
    tracks.into_iter().filter_map(|track| stamp(&directory.join(&track)).map(|stamp| (track, stamp))).collect()
}

/// Lets go of the audio of each file that changed since it was loaded, so that `lay` loads and measures it again. A cart
/// that plays keeps its audio, and the gain of that audio.
pub(crate) fn drop_changed(state: &mut State, files: &HashMap<String, Stamp>) {
    let changed = |track: &str, audio: &Decoded| files.get(track).is_some_and(|file| Some(*file) != audio.stamp);
    cache().retain(|track, audio| !changed(track, audio));
    for cart in state.carts.iter_mut().flatten().filter(|cart| !cart.playing) {
        if cart.audio.as_ref().is_some_and(|audio| changed(&cart.track, audio)) {
            cart.audio = None;
        }
    }
}

/// The name of the carts in the as-run log, for the log player.
pub(crate) const AS_RUN_PLAYER: &str = as_run::PLAYER;

/// True after `start` ran. Why: the API reports `running`, and the devices are on only while the rack runs.
pub(crate) static STARTED: AtomicBool = AtomicBool::new(false);

/// Loads the carts and starts the write loop of the four PL400 flows. A second call does nothing.
///
/// Why: plugin.rs calls it 3 seconds after the Tap starts, when the MXL (Media eXchange Layer) engine is up.
pub fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    wbs_as_run::open(as_run::PLAYER, crate::library_directory());
    lay(&mut state());
    crate::store::seek();
    std::thread::Builder::new().name("carts".into()).spawn(write_loop).ok();
}

/// Gives the TAI (International Atomic Time) clock as a sample count at `SAMPLE_RATE`. Why: the flows are written at
/// TAI sample positions.
pub(crate) fn now_sample() -> u64 {
    (current_tai_nanoseconds() as u128 * SAMPLES_PER_SECOND as u128 / 1_000_000_000) as u64
}

/// Adds one playing cart into one stereo block, and moves its play position. At the end of the track, a looping cart
/// starts again; a cart that does not loop stops.
///
/// Why: the track length and the block length are different numbers, so each one has its own name. The tests call it;
/// the players call `mix_cart_from`.
#[cfg(test)]
pub(crate) fn mix_cart(cart: &mut Cart, looping: bool, output: &mut [Vec<f64>; 2]) {
    mix_cart_from(cart, looping, output, 0);
}

/// Does what `mix_cart` does, from the frame `lead` of the block. Why: a cart that starts on a sample of the media clock
/// leaves the frames before that sample as they are.
pub(crate) fn mix_cart_from(cart: &mut Cart, looping: bool, output: &mut [Vec<f64>; 2], lead: usize) {
    if !cart.playing {
        return;
    }
    let Some(audio) = cart.audio.clone() else { return };
    let gain = 10f64.powf(cart.matching.gain_decibels() / 20.0);
    let pcm = &audio.samples;
    let track_frames = pcm.frames();
    if track_frames == 0 {
        cart.playing = false;
        return;
    }
    let [left, right] = output;
    for (left_sample, right_sample) in left.iter_mut().zip(right.iter_mut()).skip(lead) {
        if cart.position >= track_frames {
            cart.position = 0;
            if !looping {
                cart.playing = false;
                break;
            }
        }
        *left_sample += pcm.at(cart.position * 2) * gain;
        *right_sample += pcm.at(cart.position * 2 + 1) * gain;
        cart.position += 1;
    }
}

/// Plays each PL400 into its stereo block for `frames` frames from the TAI sample `cursor`, and tells `watch` what was played.
fn mix_players(state: &mut State, watch: &mut as_run::Watch, cursor: u64, frames: usize, outputs: &mut [[Vec<f64>; 2]]) {
    let loops = state.playlist().loops;
    for (player, output) in outputs.iter_mut().enumerate() {
        for (place, cart) in state.carts[player].iter_mut().enumerate() {
            let lead = cart.lead_in(cursor, frames);
            let time = wbs_as_run::time_of_sample(cursor + lead as u64, SAMPLE_RATE);
            watch.mix(player, place, cart, frames - lead, time, |cart| mix_cart_from(cart, loops[player][place], output, lead));
        }
    }
}

/// Opens the four PL400 flows and writes them forever: each pass adds the playing carts of each PL400 into one
/// stereo block, then writes it at the TAI position.
///
/// Why: the PL400s are MXL transmitters. The router, the meters and AES67 take their audio from these flows.
fn write_loop() {
    let mxl_engine = engine();
    let flows: Vec<Arc<MxlFlow>> = (0..PLAYERS)
        .map(|player| {
            let flow = Arc::new(MxlFlow::new(&mxl_engine.shared_memory_base_folder(), &mxl_engine.domain_id(), &flow_id(player), &format!("PL400 {}", player + 1), SAMPLE_RATE, 2, SAMPLES_PER_SECOND as usize * RING_SECONDS, 256, "generator"));
            flow.ensure_open();
            wbs_mxl::register_flow(flow.clone());
            flow
        })
        .collect();
    wbs_log::information("carts", &format!("{PLAYERS} PL400 cart players ready (library {})", crate::library_directory().display()));
    let mut cursor = now_sample().saturating_sub(SAMPLES_PER_SECOND / 100);
    // The pace: 5 milliseconds while a player sounds (above -100 dBFS), 20 milliseconds once all were silent for 4 seconds
    // (Ward-Beck-Audio-Tap#38). Why: the PL400s wrote silence 200 times a second with nothing playing. A cart that
    // starts at rest sounds at most one rest (20 milliseconds) late.
    let mut sound = Instant::now();
    let mut watch = as_run::Watch::new();
    loop {
        let now = now_sample();
        if now <= cursor || now - cursor > LARGEST_BLOCK * 4 {
            if now.abs_diff(cursor) > LARGEST_BLOCK * 4 {
                cursor = now.saturating_sub(SAMPLES_PER_SECOND / 100);
            }
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        let frames = (now - cursor).min(LARGEST_BLOCK) as usize;
        let mut outputs: Vec<[Vec<f64>; 2]> = (0..PLAYERS).map(|_| [vec![0.0; frames], vec![0.0; frames]]).collect();
        mix_players(&mut state(), &mut watch, cursor, frames, &mut outputs);
        crate::log_player::mix(cursor, &mut outputs);
        let heard = outputs.iter().any(|output| output.iter().any(|channel| channel.iter().any(|sample| sample.abs() > 1e-5)));
        for (flow, out) in flows.iter().zip(outputs) {
            wbs_mxl::write_planar_at(flow, cursor, &out);
        }
        cursor += frames as u64;
        if heard {
            sound = Instant::now();
        }
        std::thread::sleep(if sound.elapsed() >= Duration::from_secs(4) { Duration::from_millis(20) } else { Duration::from_millis(5) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matching::Matching;
    use wbs_fault_detectors::matched::Match;

    /// A playing cart with a track of the given number of frames. The left sample is the frame number plus one.
    fn playing_cart(track_frames: usize) -> Cart {
        let pcm = (0..track_frames).flat_map(|frame| [frame as f32 + 1.0, -(frame as f32 + 1.0)]).collect();
        Cart { audio: Some(Arc::new(Decoded { samples: Pcm::Float(pcm), stamp: None, levels: OnceLock::new() })), playing: true, ..Default::default() }
    }

    fn silent_block(block_frames: usize) -> [Vec<f64>; 2] {
        [vec![0.0; block_frames], vec![0.0; block_frames]]
    }

    #[test]
    fn a_matched_play_takes_its_gain() {
        let mut cart = playing_cart(10);
        cart.matching = Matching::Matched(Match { gain_decibels: -20.0, loudness: -23.0, held_by_peak: false });
        let mut output = silent_block(2);
        mix_cart(&mut cart, false, &mut output);
        assert_eq!(output, [vec![0.1, 0.2], vec![-0.1, -0.2]]);
    }

    #[test]
    fn a_track_longer_than_the_block_fills_the_block_and_plays_on() {
        let mut cart = playing_cart(10);
        let mut output = silent_block(4);
        mix_cart(&mut cart, false, &mut output);
        assert_eq!(output, [vec![1.0, 2.0, 3.0, 4.0], vec![-1.0, -2.0, -3.0, -4.0]]);
        assert!(cart.playing);
        assert_eq!(cart.position, 4);
    }

    #[test]
    fn a_track_shorter_than_the_block_stops_or_loops() {
        let mut cart = playing_cart(2);
        let mut output = silent_block(5);
        mix_cart(&mut cart, false, &mut output);
        assert_eq!(output[0], [1.0, 2.0, 0.0, 0.0, 0.0]);
        assert!(!cart.playing);
        assert_eq!(cart.position, 0);

        let mut cart = playing_cart(2);
        let mut output = silent_block(5);
        mix_cart(&mut cart, true, &mut output);
        assert_eq!(output[0], [1.0, 2.0, 1.0, 2.0, 1.0]);
        assert!(cart.playing);
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;

    /// A cart of PL400 #1 with a track of ten frames: the left sample is the frame number plus one.
    fn rack() -> State {
        let mut state = State::empty();
        let samples = (0..10).flat_map(|frame| [frame as f32 + 1.0, -(frame as f32 + 1.0)]).collect();
        state.carts[0][0] = Cart { track: "exact/ten.wav".into(), audio: Some(Arc::new(Decoded { samples: Pcm::Float(samples), stamp: None, levels: OnceLock::new() })), ..Default::default() };
        state
    }

    fn pass(state: &mut State, watch: &mut as_run::Watch, cursor: u64, frames: usize) -> Vec<f64> {
        let mut outputs: Vec<[Vec<f64>; 2]> = (0..PLAYERS).map(|_| [vec![0.0; frames], vec![0.0; frames]]).collect();
        mix_players(state, watch, cursor, frames, &mut outputs);
        outputs[0][0].clone()
    }

    /// WardBeckSystems/WBSps.ca-Site-building-tools#165: a start is on a sample of the media clock, inside a block.
    #[test]
    fn a_cart_starts_on_its_sample_and_not_on_a_block() {
        as_run::tests::told("exact");
        let (mut state, mut watch) = (rack(), as_run::Watch::new());
        state.start_at(0, 0, 1_003).unwrap();
        assert_eq!(pass(&mut state, &mut watch, 990, 10), [0.0; 10], "its sample is not in this block");
        assert!(!state.carts[0][0].playing && state.carts[0][0].starts_at == Some(1_003));
        assert_eq!(pass(&mut state, &mut watch, 1_000, 5), [0.0, 0.0, 0.0, 1.0, 2.0], "three frames pass, then its first frame");
        assert_eq!(pass(&mut state, &mut watch, 1_005, 3), [3.0, 4.0, 5.0]);
        assert_eq!(pass(&mut state, &mut watch, 1_008, 8), [6.0, 7.0, 8.0, 9.0, 10.0, 0.0, 0.0, 0.0]);
        let notes = as_run::tests::told("exact");
        assert_eq!(notes.iter().map(|note| (note.event, note.played_samples)).collect::<Vec<_>>(), [(wbs_as_run::Event::Started, 0), (wbs_as_run::Event::Ended, 10)]);
        assert_eq!(notes[0].started, wbs_as_run::time_of_sample(1_003, SAMPLE_RATE), "the as-run log has the sample, not the block");

        // A sample that has passed starts at once, and the key takes back a start that waits.
        state.start_at(0, 0, 5).unwrap();
        assert_eq!(pass(&mut state, &mut watch, 2_000, 2), [1.0, 2.0]);
        state.start_at(0, 0, 9_000).unwrap();
        assert!(!state.carts[0][0].playing, "it is silent until its sample");
        state.push_play(0, 0).unwrap();
        assert_eq!((state.carts[0][0].starts_at, state.carts[0][0].playing), (None, false));
        assert_eq!(pass(&mut state, &mut watch, 9_000, 2), [0.0, 0.0]);
        as_run::tests::told("exact");
    }
}

#[cfg(test)]
mod decoder_tests {
    use super::*;

    #[test]
    fn a_decoder_that_panics_gives_an_error() {
        assert_eq!(guarded(|| Ok(1)), Ok(1));
        assert!(guarded::<u8>(|| panic!("damaged")).unwrap_err().contains("damaged"));
    }
}
