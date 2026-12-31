// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MATCH from the file to the output: files on the disk, decoded and measured as the rack does it, mixed as the write
//! loop does it, and the output measured again.

use super::*;
use crate::player::{decoded, drop_changed, mix_cart, stamps};
use crate::Decoded;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use wbs_fault_detectors::matched::TRUE_PEAK_CEILING;

thread_local! {
    /// The allocations of this thread. Why: the audio thread must not wait for the memory manager.
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

/// The memory manager of the system, with a count.
struct Counting;

// SAFETY: each call goes to the memory manager of the system as it came.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// A folder that goes away with the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!("wbs-carts-matching-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Eight seconds of a tone whose level moves by `swing` decibels around `level`, with a click of `click` each second.
fn take(level: f64, swing: f64, click: f64) -> Vec<f64> {
    let turn = std::f64::consts::TAU;
    (0..SAMPLE_RATE * 8)
        .map(|frame| {
            let time = f64::from(frame) / f64::from(SAMPLE_RATE);
            let amplitude = 10f64.powf((level + swing * (turn * time / 4.0).sin()) / 20.0);
            if frame % SAMPLE_RATE == 99 { click } else { amplitude * (turn * 440.0 * time).sin() }
        })
        .collect()
}

/// Writes `samples` as a WAVE file of 32-bit float samples, the same on each of `channel_count` channels.
fn write(path: &Path, samples: &[f64], channel_count: u16) {
    let audio: Vec<u8> = samples.iter().flat_map(|sample| std::iter::repeat_n((*sample as f32).to_le_bytes(), usize::from(channel_count))).flatten().collect();
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + audio.len() as u32).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\x00\x00\x00\x03\x00");
    bytes.extend(channel_count.to_le_bytes());
    bytes.extend(SAMPLE_RATE.to_le_bytes());
    bytes.extend((SAMPLE_RATE * 4 * u32::from(channel_count)).to_le_bytes());
    bytes.extend((4 * channel_count).to_le_bytes());
    bytes.extend(b"\x20\x00data");
    bytes.extend((audio.len() as u32).to_le_bytes());
    bytes.extend(audio);
    std::fs::write(path, bytes).unwrap();
}

/// Loads the file `name` as the rack does, before it is measured.
fn loaded(folder: &Folder, name: &str) -> Arc<Decoded> {
    Arc::new(decoded(name, &folder.0.join(name)).unwrap())
}

/// A rack with MATCH on and these files on the carts of the first PL400, each measured.
fn rack(folder: &Folder, names: &[&str]) -> State {
    let mut state = State::empty();
    state.match_loudness = true;
    for (cart, name) in names.iter().enumerate() {
        let audio = loaded(folder, name);
        audio.levels.get_or_init(|| measure(&audio.samples));
        state.carts[0][cart].track = name.to_string();
        state.carts[0][cart].audio = Some(audio);
    }
    state
}

/// Plays a cart of the first PL400 to its end in blocks of the write loop, and gives the levels of the output.
fn play(state: &mut State, cart: usize) -> Levels {
    state.push_play(0, cart).unwrap();
    let mut output = [Vec::new(), Vec::new()];
    while state.carts[0].iter().any(|cart| cart.playing) {
        let mut block = [vec![0.0; 240], vec![0.0; 240]];
        state.carts[0].iter_mut().for_each(|cart| mix_cart(cart, false, &mut block));
        for (side, block) in output.iter_mut().zip(block) {
            side.extend(block);
        }
    }
    measure_stereo(output[0].len(), SAMPLE_RATE, |place| output[place % 2][place / 2]).unwrap()
}

fn gain(state: &State, cart: usize) -> f64 {
    let Matching::Matched(matched) = state.matching(0, cart) else { panic!("{:?}", state.matching(0, cart)) };
    matched.gain_decibels
}

#[test]
fn a_loud_and_a_quiet_file_play_equally_loud_and_stay_as_they_were() {
    let folder = Folder::new();
    write(&folder.0.join("limited.wav"), &take(-6.0, 0.0, 0.5), 2);
    write(&folder.0.join("dynamic.wav"), &take(-30.0, 6.0, 0.2), 1);
    let files = || ["limited.wav", "dynamic.wav"].map(|name| std::fs::read(folder.0.join(name)).unwrap());
    let before = files();
    let mut state = rack(&folder, &["limited.wav", "dynamic.wav"]);
    assert!(gain(&state, 0) < -10.0 && gain(&state, 1) > 3.0, "{} {}", gain(&state, 0), gain(&state, 1));
    for cart in 0..2 {
        let output = play(&mut state, cart);
        assert!((output.loudness - TARGET_LOUDNESS).abs() < 0.1, "cart {cart}: {output:?}");
    }
    state.match_loudness = false;
    assert_eq!(state.matching(0, 0), Matching::Off);
    assert!(play(&mut state, 0).loudness > play(&mut state, 1).loudness + 15.0, "without MATCH each file plays as it is");
    assert_eq!(files(), before);
}

/// The clicks of the second file leave little room. Alone it plays under the target, and says why. In COMPARE both files
/// play at the loudness that it can reach.
#[test]
fn compare_plays_every_candidate_at_the_loudness_that_each_can_reach() {
    let folder = Folder::new();
    write(&folder.0.join("limited.wav"), &take(-6.0, 0.0, 0.5), 2);
    write(&folder.0.join("clicks.wav"), &take(-36.0, 6.0, 0.6), 2);
    let mut state = rack(&folder, &["limited.wav", "clicks.wav"]);
    let held = play(&mut state, 1);
    assert!(held.loudness < TARGET_LOUDNESS - 3.0 && (held.true_peak - TRUE_PEAK_CEILING).abs() < 0.01, "{held:?}");
    let shown = state.matching(0, 1).describe();
    assert_eq!((&shown["state"], &shown["held_by_peak"]), (&json!("matched"), &json!(true)), "{shown}");
    assert!((shown["gain_db"].as_f64().unwrap() - gain(&state, 1)).abs() < 1e-9);

    state.push_compare(0);
    for cart in [0, 1, 0] {
        let output = play(&mut state, cart);
        assert!((output.loudness - held.loudness).abs() < 0.1 && output.true_peak < TRUE_PEAK_CEILING + 0.01, "cart {cart}: {output:?}");
    }
}

#[test]
fn compare_plays_one_cart_at_a_time() {
    let folder = Folder::new();
    write(&folder.0.join("take.wav"), &take(-20.0, 0.0, 0.0), 2);
    let mut state = rack(&folder, &["take.wav", "take.wav"]);
    let playing = |state: &State| [state.carts[0][0].playing, state.carts[0][1].playing];
    state.push_play(0, 0).unwrap();
    state.push_play(0, 1).unwrap();
    assert_eq!(playing(&state), [true, true]);
    state.push_compare(0);
    assert_eq!(playing(&state), [false, false], "they may play at other loudnesses");
    state.push_play(0, 0).unwrap();
    state.push_play(0, 1).unwrap();
    assert_eq!(playing(&state), [false, true]);
    state.push_play(0, 1).unwrap();
    assert_eq!(playing(&state), [false, false], "the second push stops it");
}

#[test]
fn a_file_that_is_not_measured_plays_as_it_is_and_says_so() {
    let folder = Folder::new();
    write(&folder.0.join("take.wav"), &take(-12.0, 0.0, 0.0), 2);
    write(&folder.0.join("short.wav"), &take(-12.0, 0.0, 0.0)[..9_600], 2);
    let mut state = rack(&folder, &["short.wav", "take.wav"]);
    assert_eq!(state.matching(0, 0).describe()["reason"], "shorter than 0.4 seconds");
    let audio = loaded(&folder, "take.wav");
    state.carts[0][1].audio = Some(audio.clone());
    let shown = state.matching(0, 1).describe();
    assert_eq!((&shown["state"], &shown["gain_db"], &shown["reason"]), (&json!("not measured"), &json!(0.0), &json!("not measured yet")));
    state.push_play(0, 1).unwrap();
    audio.levels.get_or_init(|| measure(&audio.samples));
    assert_eq!(state.matching(0, 1), Matching::NotMeasured(NOT_YET), "this play keeps its level");
    state.push_play(0, 1).unwrap();
    assert!((gain(&state, 1) + 11.0).abs() < 1.0, "the next play is matched: {}", gain(&state, 1));
}

/// The levels are of the audio in memory. When the file changes, RESCAN takes both away together.
#[test]
fn a_file_that_changed_is_never_played_with_its_old_gain() {
    let folder = Folder::new();
    let path = folder.0.join("take.wav");
    write(&path, &take(-6.0, 0.0, 0.0), 2);
    let mut state = rack(&folder, &["take.wav", "take.wav"]);
    let old_gain = gain(&state, 0);
    write(&path, &take(-30.0, 0.0, 0.0)[..SAMPLE_RATE as usize * 6], 2);
    let look = || stamps(&folder.0, ["take.wav".to_string()].into());
    assert!((play(&mut state, 0).loudness - TARGET_LOUDNESS).abs() < 0.1, "before RESCAN: the old audio with its own gain");
    state.push_play(0, 1).unwrap();
    drop_changed(&mut state, &look());
    assert!(state.carts[0][1].audio.is_some(), "a cart that plays keeps its audio");
    assert_eq!(state.matching(0, 0), Matching::NotMeasured(NOT_YET));
    let state = rack(&folder, &["take.wav"]);
    assert!(gain(&state, 0) > old_gain + 20.0);
    let mut state = state;
    drop_changed(&mut state, &look());
    assert!(state.carts[0][0].audio.is_some(), "a file that did not change stays loaded");
}

/// The part of the write loop that MATCH touches: it takes no memory, gives none back and reads no file.
#[test]
fn a_matched_play_takes_no_memory_on_the_audio_thread() {
    let folder = Folder::new();
    write(&folder.0.join("take.wav"), &take(-6.0, 0.0, 0.0), 2);
    let mut state = rack(&folder, &["take.wav"]);
    std::fs::remove_file(folder.0.join("take.wav")).unwrap();
    state.push_play(0, 0).unwrap();
    let mut block = [vec![0.0; 240], vec![0.0; 240]];
    let before = ALLOCATIONS.get();
    for _ in 0..100 {
        mix_cart(&mut state.carts[0][0], true, &mut block);
    }
    assert_eq!(ALLOCATIONS.get(), before);
    assert_eq!(state.carts[0][0].position, 24_000);
    assert!(block[0].iter().any(|sample| *sample != 0.0));
}
