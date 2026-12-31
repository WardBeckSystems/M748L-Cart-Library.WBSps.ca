// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The LAFF BOX: 32 keys (eight modules of four), a SPEED and a CLUTCH, into one stereo flow.
//!
//! The user asked for it (user, 2026-12-23: "a second bucket called Laff Box … 8 modules with 4 keys.... then a speed
//! and a clutch").
//!
//! - A key sounds while it is held. At its release it fades out.
//! - SPEED (50 to 200 per cent) turns the whole machine faster or slower, so the pitch follows.
//! - CLUTCH engaged, the machine turns. Let out, it runs down to a stop and holds its place.
//! - The sounds are the user's own, in `~/Music/Laff Box` (or `WBS_LAFF_DIR`). `.sweet.wbs.json` there says which
//!   file each key plays. A path is relative to that folder, or absolute. When the file is not there, it is made from
//!   the sound files of the folder, in order.
//! - The output is the MXL (Media eXchange Layer) flow `wbs-laff`, stereo, 48 kilohertz.
//!
//! ```text
//! GET  /api/laff  {directory, speed_percent, clutch, library: [{path, name}], keys: [{track, name, playing, ready, error}], flow, error}
//! POST /api/laff  {"press": key}  {"release": key}  {"speed": percent}  {"clutch": true}  {"assign": key, "track": path}
//!                 {"rescan": true}
//! ```
//!
//! Why a separate file: the LAFF BOX is its own machine. It uses the decoder and the library scan of the CARTS rack.

use crate::{decode, store, LibraryItem, SAMPLE_RATE, SAMPLES_PER_SECOND};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use wbs_asset_address::{rename, replace_file, Followed, References, Seeker, ASSETS};
use wbs_mxl::{current_tai_nanoseconds, engine, MxlFlow};

/// The name of the file that says what each key plays.
const SWEET_FILE: &str = ".sweet.wbs.json";
/// The id of the output flow.
const FLOW: &str = "wbs-laff";
/// Eight modules of four keys.
const KEYS: usize = 8 * 4;
/// The slowest and the fastest speed, per cent.
const SPEEDS: (f64, f64) = (50.0, 200.0);
/// The change of a key's level in one frame: a key opens in 5 milliseconds and closes in 250 milliseconds.
const OPEN_STEP: f64 = 1.0 / (SAMPLE_RATE as f64 * 0.005);
const CLOSE_STEP: f64 = 1.0 / (SAMPLE_RATE as f64 * 0.25);
/// The change of the turning speed in one frame: from rest to normal speed in half a second.
const RUN_STEP: f64 = 1.0 / (SAMPLE_RATE as f64 * 0.5);

/// One key: its track, its decoded audio, its place in frames, its level, and whether it is held.
#[derive(Default)]
struct Key {
    track: String,
    audio: Option<Arc<Vec<f32>>>,
    position: f64,
    level: f64,
    held: bool,
    error: String,
}

/// The whole machine.
struct State {
    directory: PathBuf,
    library: Vec<LibraryItem>,
    keys: Vec<Key>,
    speed_percent: f64,
    clutch: bool,
    /// The turning speed now: it follows SPEED and CLUTCH.
    rate: f64,
    error: String,
    /// The address of each file of the keys, saved as `assets`. A track whose file is not found is its address, not a path.
    references: References,
}

fn directory() -> PathBuf {
    if let Some(directory) = std::env::var_os("WBS_LAFF_DIR") {
        return PathBuf::from(directory);
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Music").join("Laff Box")
}

impl State {
    fn empty(directory: PathBuf) -> State {
        State { directory, library: Vec::new(), keys: (0..KEYS).map(|_| Key::default()).collect(), speed_percent: 100.0, clutch: true, rate: 1.0, error: String::new(), references: References::default() }
    }

    /// Reads the folder and its sweet file (and makes the file when it is not there).
    fn load(&mut self) {
        self.library = store::scan(&self.directory);
        self.error.clear();
        let path = self.directory.join(SWEET_FILE);
        let mut sweet = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Value>(&text).unwrap_or_else(|error| {
                // a file with a mistake is kept as it is, for the user to repair
                self.error = format!("{}: {error}", path.display());
                Value::Null
            }),
            Err(_) => {
                let tracks: Vec<&str> = (0..KEYS).map(|key| self.library.get(key).map_or("", |item| item.path.as_str())).collect();
                let made = json!({"speed_percent": 100.0, "keys": tracks});
                self.write_file(&path, &made);
                made
            }
        };
        self.speed_percent = sweet["speed_percent"].as_f64().unwrap_or(100.0).clamp(SPEEDS.0, SPEEDS.1);
        self.references = References::default();
        let (tracks, addresses) = store::open_list(&mut self.references, &self.directory, &self.library, &sweet["keys"], &sweet[ASSETS]);
        // A list from before the addresses gets them at once. Nothing else in it changes.
        if sweet[ASSETS].is_null() && !addresses.is_null() {
            sweet[ASSETS] = addresses;
            self.write_file(&path, &sweet);
        }
        for (number, key) in self.keys.iter_mut().enumerate() {
            *key = Key { track: tracks.get(number).cloned().unwrap_or_default(), ..Default::default() };
        }
        self.tell_lost();
    }

    /// Says at each key whose file is not found where it was, and what the catalogue said.
    fn tell_lost(&mut self) {
        for key in self.keys.iter_mut().filter(|key| key.audio.is_none()) {
            if let Some(problem) = self.references.problem(&key.track) {
                key.error = problem;
            }
        }
    }

    /// Gives the keys the new text of each track in `followed`. A key that is held goes on.
    fn rename_tracks(&mut self, followed: &Followed) {
        for key in self.keys.iter_mut().filter(|key| followed.contains_key(&key.track)) {
            rename(followed, &mut key.track);
            key.error.clear();
        }
        self.tell_lost();
    }

    fn write_file(&mut self, path: &Path, sweet: &Value) {
        if let Err(error) = replace_file(path, &serde_json::to_string_pretty(sweet).unwrap_or_default()) {
            self.error = error;
        }
    }

    fn save(&mut self) {
        let path = self.directory.join(SWEET_FILE);
        let (paths, addresses) = self.references.saved(&self.keys.iter().map(|key| key.track.clone()).collect::<Vec<_>>());
        self.write_file(&path, &json!({"speed_percent": self.speed_percent, "keys": paths, ASSETS: addresses}));
    }

    /// Adds `frames` of the machine into one stereo block.
    fn mix(&mut self, left: &mut [f64], right: &mut [f64]) {
        for frame in 0..left.len() {
            let target = if self.clutch { self.speed_percent / 100.0 } else { 0.0 };
            self.rate += (target - self.rate).clamp(-RUN_STEP, RUN_STEP);
            if self.rate <= 0.0 {
                continue;
            }
            for key in self.keys.iter_mut().filter(|key| key.held || key.level > 0.0) {
                let Some(audio) = key.audio.as_ref() else { continue };
                let length = audio.len() / 2;
                let before = key.position as usize;
                if before >= length {
                    key.level = 0.0;
                    key.held = false;
                    continue;
                }
                key.level = if key.held { (key.level + OPEN_STEP).min(1.0) } else { (key.level - CLOSE_STEP).max(0.0) };
                let after = (before + 1).min(length - 1);
                let fraction = key.position - before as f64;
                let side = |channel: usize| audio[before * 2 + channel] as f64 * (1.0 - fraction) + audio[after * 2 + channel] as f64 * fraction;
                left[frame] += side(0) * key.level;
                right[frame] += side(1) * key.level;
                key.position += self.rate;
            }
        }
    }
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::empty(directory()))).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Decodes, outside the state lock, each track that a key names and does not hold yet.
fn decode_missing(state: &State) {
    let folder = state.directory.clone();
    let mut wanted: Vec<String> = state.keys.iter().filter(|key| !key.track.is_empty() && key.audio.is_none() && key.error.is_empty()).map(|key| key.track.clone()).collect();
    wanted.sort();
    wanted.dedup();
    // `join` keeps an absolute path as it is
    let wanted: Vec<(String, decode::Claim)> = wanted.into_iter().filter_map(|track| decode::claim(folder.join(&track)).map(|claim| (track, claim))).collect();
    if wanted.is_empty() {
        return;
    }
    std::thread::Builder::new()
        .name("laff-decode".into())
        .spawn(move || {
            for (track, claim) in wanted {
                let decoded = decode::decode(claim.path(), SAMPLE_RATE).map(Arc::new);
                for key in self::state().keys.iter_mut().filter(|key| key.track == track) {
                    match &decoded {
                        Ok(audio) => key.audio = Some(audio.clone()),
                        Err(error) => key.error = error.clone(),
                    }
                }
            }
        })
        .ok();
}

/// Asks the asset catalogue, on a thread of its own, for the files that are not in the folder any more.
fn seek() {
    static SEEKER: Seeker = Seeker::new();
    let list = || {
        let state = state();
        Some((state.directory.clone(), state.references.clone(), state.keys.iter().map(|key| key.track.clone()).collect()))
    };
    SEEKER.seek("laff-seek", list, |_, references, followed| {
        let mut state = state();
        state.references.absorb(references, &followed);
        state.rename_tracks(&followed);
        if !followed.is_empty() {
            state.save();
        }
        decode_missing(&state);
    });
}

/// Gives the state of GET /api/laff.
pub fn status() -> Value {
    let state = state();
    let keys: Vec<Value> = state
        .keys
        .iter()
        .map(|key| {
            let track = state.references.shown(&key.track);
            json!({"track": track, "name": store::name_of(track), "playing": key.held, "ready": key.audio.is_some(), "error": key.error})
        })
        .collect();
    let library: Vec<Value> = state.library.iter().map(|item| json!({"path": item.path, "name": item.name})).collect();
    json!({"directory": state.directory.display().to_string(), "speed_percent": state.speed_percent, "clutch": state.clutch,
           "library": library, "keys": keys, "flow": FLOW, "error": state.error})
}

/// Answers POST /api/laff with the new state.
pub fn post(body: &Map<String, Value>) -> Result<Value, String> {
    // Before the lock: it reads the head of the file that is picked.
    let directory = state().directory.clone();
    let address = store::picked(&directory, body, "track");
    {
        let mut state = state();
        let number = |name: &str| body.get(name).and_then(Value::as_u64).map(|key| key as usize).filter(|key| *key < KEYS).ok_or_else(|| format!("no key in {name}"));
        if body.contains_key("press") {
            let key = &mut state.keys[number("press")?];
            key.held = key.audio.is_some();
            key.position = 0.0;
        } else if body.contains_key("release") {
            state.keys[number("release")?].held = false;
        } else if let Some(percent) = body.get("speed").and_then(Value::as_f64) {
            state.speed_percent = percent.clamp(SPEEDS.0, SPEEDS.1);
            state.save();
        } else if let Some(engaged) = body.get("clutch").and_then(Value::as_bool) {
            state.clutch = engaged;
        } else if body.contains_key("assign") {
            let key = number("assign")?;
            let track = body.get("track").and_then(Value::as_str).unwrap_or("").to_string();
            if !track.is_empty() {
                if !state.library.iter().any(|item| item.path == track) {
                    return Err(format!("{track} is not in the library"));
                }
                let followed = state.references.pick(&track, address);
                state.rename_tracks(&followed);
            }
            state.keys[key] = Key { track, ..Default::default() };
            state.save();
        } else if body.contains_key("rescan") {
            state.load();
            seek();
        }
        decode_missing(&state);
    }
    Ok(status())
}

/// Gives the signal path of the flow (`wbs_plugin::path`).
pub fn hop(flow: &str) -> Option<wbs_plugin::path::Hop> {
    (flow == FLOW).then(|| wbs_plugin::path::Hop::new().origin("laff box".to_string()).step("LAFF BOX: its 32 keys summed, files of the user, stereo 48 kHz".to_string()))
}

/// Loads the machine and writes its flow for ever.
fn run() {
    {
        let mut state = state();
        state.load();
        decode_missing(&state);
        seek();
    }
    let mxl_engine = engine();
    let flow = Arc::new(MxlFlow::new(&mxl_engine.shared_memory_base_folder(), &mxl_engine.domain_id(), FLOW, "LAFF BOX", SAMPLE_RATE, 2, SAMPLES_PER_SECOND as usize * 2, 256, "generator"));
    flow.ensure_open();
    wbs_mxl::register_flow(flow.clone());
    let now_sample = || (current_tai_nanoseconds() as u128 * SAMPLES_PER_SECOND as u128 / 1_000_000_000) as u64;
    let largest_block = SAMPLES_PER_SECOND / 10;
    let mut cursor = now_sample().saturating_sub(SAMPLES_PER_SECOND / 100);
    loop {
        let now = now_sample();
        if now <= cursor || now - cursor > largest_block * 4 {
            if now.abs_diff(cursor) > largest_block * 4 {
                cursor = now.saturating_sub(SAMPLES_PER_SECOND / 100);
            }
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        let frames = (now - cursor).min(largest_block) as usize;
        let mut output = [vec![0.0; frames], vec![0.0; frames]];
        let playing;
        {
            let mut state = state();
            let [left, right] = &mut output;
            state.mix(left, right);
            playing = state.keys.iter().any(|key| key.held || key.level > 0.0);
        }
        wbs_mxl::write_planar_at(&flow, cursor, &output);
        cursor += frames as u64;
        std::thread::sleep(Duration::from_millis(if playing { 5 } else { 20 }));
    }
}

/// Starts the machine 3 seconds after the Tap, when the MXL engine is up.
pub fn start() {
    wbs_plugin::spawn_named("laff", || {
        std::thread::sleep(Duration::from_secs(3));
        run();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key takes a track of the library only, not any file of the disk.
    #[test]
    fn a_key_takes_a_track_of_the_library_only() {
        for track in ["/etc/hostname", "../../elsewhere.wav"] {
            let asked = json!({"assign": 0, "track": track});
            assert!(post(asked.as_object().unwrap()).unwrap_err().contains("not in the library"));
        }
        assert_eq!(state().keys[0].track, "");
    }

    #[test]
    fn a_key_sounds_and_the_clutch_holds_its_place() {
        let mut state = State::empty(PathBuf::new());
        state.keys[0] = Key { audio: Some(Arc::new(vec![1.0; 96_000])), held: true, ..Default::default() };
        let (mut left, mut right) = (vec![0.0; 1000], vec![0.0; 1000]);
        state.mix(&mut left, &mut right);
        assert_eq!(left[999], 1.0);
        assert_eq!(state.keys[0].position, 1000.0);
        (state.clutch, state.rate) = (false, 0.0);
        state.mix(&mut left, &mut right);
        assert_eq!(state.keys[0].position, 1000.0);
    }

    /// (WardBeckSystems/WBSps.ca-Site-building-tools#149)
    #[test]
    fn a_key_follows_its_file_and_an_old_sweet_file_loads() {
        const TAKE: &str = "019b7212-0000-7000-8000-000000000001";
        let folder = std::env::temp_dir().join(format!("wbs-laff-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(SWEET_FILE);
        std::fs::write(folder.join("giggle.wav"), store::tests::wave(Some(TAKE))).unwrap();
        std::fs::write(&path, json!({"speed_percent": 80.0, "keys": ["", "giggle.wav"]}).to_string()).unwrap();
        let read = || serde_json::from_str::<Value>(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut state = State::empty(folder.clone());
        state.load();
        assert_eq!((state.keys[1].track.as_str(), state.speed_percent), ("giggle.wav", 80.0));
        assert_eq!(read(), json!({"speed_percent": 80.0, "keys": ["", "giggle.wav"], "assets": [null, {"track": "giggle.wav", "address": format!("urn:uuid:{TAKE}")}]}));
        std::fs::rename(folder.join("giggle.wav"), folder.join("away")).unwrap();
        state.load();
        assert!(state.keys[1].error.contains("it was last at giggle.wav"), "{}", state.keys[1].error);
        state.save();
        assert_eq!(read()["keys"][1], "giggle.wav", "the place stays while the file is away");
        std::fs::rename(folder.join("away"), folder.join("new.wav")).unwrap();
        state.load();
        assert_eq!((state.keys[1].track.as_str(), state.keys[1].error.as_str()), ("new.wav", ""));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
