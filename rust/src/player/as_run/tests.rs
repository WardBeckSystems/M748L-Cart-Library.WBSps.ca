// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The carts with the hook of the as-run log and without it: the same sound to the last bit, no memory, no file; and what the
//! log is told in each case.

use crate::matching::Matching;
use crate::player::{as_run::Watch, mix_cart, mix_players};
use crate::{Cart, Decoded, Pcm, Playlist, State, CARTS, PLAYERS};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use wbs_as_run::{Event, Failure, Note};
use wbs_pass_proof::{watch, Found};

/// Gives the notes since the last call whose file is in the folder `folder`. The queue of the program is one: the notes
/// of the other tests are kept for them.
pub(crate) fn told(folder: &str) -> Vec<Note> {
    static RECEIVER: OnceLock<Mutex<(std::sync::mpsc::Receiver<Note>, Vec<Note>)>> = OnceLock::new();
    let mut kept = RECEIVER.get_or_init(|| Mutex::new((wbs_as_run::attach().unwrap(), Vec::new()))).lock().unwrap_or_else(PoisonError::into_inner);
    let (receiver, notes) = &mut *kept;
    notes.extend(receiver.try_iter());
    let (own, others) = notes.drain(..).partition(|note| note.item.as_str().starts_with(folder));
    *notes = others;
    own
}

pub(crate) fn noise(frames: usize, seed: u32) -> Arc<Decoded> {
    let mut state = seed;
    let samples = (0..frames * 2)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as f32 / u32::MAX as f32 - 0.5
        })
        .collect();
    Arc::new(Decoded { samples: Pcm::Float(samples), stamp: Some((frames as u64, None)), levels: OnceLock::new() })
}

fn cart(track: &str, frames: usize, playing: bool) -> Cart {
    Cart { track: track.into(), audio: Some(noise(frames, frames as u32 + 7)), matching: Matching::default(), position: 0, playing, starts_at: None, error: String::new() }
}

/// A rack with three carts that play: one to its end, one that loops, one that is long.
fn rack(folder: &str) -> State {
    let mut state = State {
        directory: Default::default(),
        library: Vec::new(),
        playlists: BTreeMap::from([("one".into(), Playlist::default())]),
        current: "one".into(),
        dirty: false,
        carts: Default::default(),
        match_loudness: false,
        compare: [false; PLAYERS],
        error: String::new(),
        stocked: true,
        references: Default::default(),
    };
    state.carts[0][0] = cart(&format!("{folder}/end.wav"), 1_000, true);
    state.carts[0][1] = cart(&format!("{folder}/loop.wav"), 700, true);
    state.carts[3][CARTS - 1] = cart(&format!("{folder}/long.wav"), 90_000, true);
    state.playlists.get_mut("one").unwrap().loops[0][1] = true;
    state
}

fn silence(frames: usize) -> Vec<[Vec<f64>; 2]> {
    (0..PLAYERS).map(|_| [vec![0.0; frames], vec![0.0; frames]]).collect()
}

/// What the keys do between two blocks.
fn keys(state: &mut State, block: usize) {
    match block {
        5 => state.carts[0][1].playing = false,
        7 => state.carts[3][CARTS - 1].position = 0,
        9 => (state.carts[0][0].position, state.carts[0][0].playing) = (0, true),
        _ => {}
    }
}

#[test]
fn the_sound_is_the_same_with_the_hook_and_the_pass_takes_no_memory() {
    told("sound");
    let (mut hooked, mut plain) = (rack("sound"), rack("sound"));
    let mut hook = Watch::new();
    let mut cursor = 48_000_000u64;
    for (block, frames) in [1, 480, 4_800, 333, 1_000, 512, 64, 4_800, 2, 700, 300, 4_799].into_iter().enumerate() {
        keys(&mut hooked, block);
        keys(&mut plain, block);
        let (mut with, mut without) = (silence(frames), silence(frames));
        let found = watch(|| mix_players(&mut hooked, &mut hook, cursor, frames, &mut with));
        assert_eq!(found, Found::NOTHING, "block {block}");
        for (player, output) in without.iter_mut().enumerate() {
            for place in 0..CARTS {
                let looping = plain.playlist().loops[player][place];
                mix_cart(&mut plain.carts[player][place], looping, output);
            }
        }
        let bits = |outputs: &[[Vec<f64>; 2]]| -> Vec<u64> { outputs.iter().flatten().flatten().map(|sample| sample.to_bits()).collect() };
        assert!(bits(&with) == bits(&without), "block {block}");
        assert!(block > 2 || bits(&with).iter().any(|sample| *sample != 0), "it sounds");
        for (one, other) in hooked.carts.iter().flatten().zip(plain.carts.iter().flatten()) {
            assert_eq!((one.playing, one.position), (other.playing, other.position));
        }
        cursor += frames as u64;
    }
    let events: Vec<(Event, u64)> = told("sound").iter().filter(|note| note.event != Event::Started).map(|note| (note.event, note.played_samples)).collect();
    // The first file ends after its 1000 samples, twice. The loop had 1 + 480 + 4800 + 333 + 1000 when it was stopped.
    assert_eq!(events, [(Event::Ended, 1_000), (Event::Stopped, 6_614), (Event::Cut, 7_190), (Event::Ended, 1_000)]);
}

#[test]
fn each_way_that_a_cart_ends_is_told() {
    told("ways");
    let mut state = rack("ways");
    state.carts[1][0] = Cart { error: "NOT A SOUND".into(), audio: None, ..cart("ways/bad.wav", 1, true) };
    state.carts[1][1] = cart("ways/empty.wav", 0, true);
    state.carts[1][2] = Cart { audio: None, ..cart("ways/waits.wav", 1, true) };
    let mut hook = Watch::new();
    let second = 1_798_700_000u64;
    let mut cursor = (second + 37) * 48_000;
    let mut pass = |state: &mut State| {
        mix_players(state, &mut hook, cursor, 480, &mut silence(480));
        cursor += 480;
        told("ways").into_iter().map(|note| (note.event, note.item.as_str().trim_start_matches("ways/").to_string(), note.played_samples, note)).collect::<Vec<_>>()
    };
    let names = |notes: &[(Event, String, u64, Note)]| notes.iter().map(|(event, item, played, _)| (*event, item.clone(), *played)).collect::<Vec<_>>();
    let started = |item: &str| (Event::Started, item.to_string(), 0);

    let first = pass(&mut state);
    assert_eq!(names(&first), [started("end.wav"), started("loop.wav"), (Event::Failed(Failure::NotReadable), "bad.wav".into(), 0), (Event::Failed(Failure::NoAudio), "empty.wav".into(), 0), started("long.wav")]);
    let note = &first[0].3;
    assert_eq!((note.output.as_str(), note.started, note.length_samples, note.stamp), (crate::flow_id(0).as_str(), second * 1_000_000_000, Some(1_000), Some((1_000, None))));
    assert_eq!(pass(&mut state).len(), 0, "a failure is told once");

    state.carts[3][CARTS - 1] = cart("ways/other.wav", 90_000, true);
    state.carts[0][1].playing = false;
    let third = pass(&mut state);
    assert_eq!(names(&third), [(Event::Ended, "end.wav".into(), 1_000), (Event::Stopped, "loop.wav".into(), 960), (Event::Cut, "long.wav".into(), 960), started("other.wav")]);
    assert!(third[1].3.is_through, "700 samples, played once and a part");
    assert_eq!(third[1].3.until - third[1].3.started, 20_000_000);

    state.carts[1][2].audio = Some(noise(4_000, 3));
    assert_eq!(names(&pass(&mut state)), [started("waits.wav")], "from when it sounds, not from the key");
}

#[test]
fn a_cart_whose_file_moves_while_it_plays_is_one_airing() {
    told("moves");
    let mut state = rack("moves");
    let mut hook = Watch::new();
    let mut cursor = 48_000_000u64;
    let mut pass = |state: &mut State| {
        mix_players(state, &mut hook, cursor, 480, &mut silence(480));
        cursor += 480;
        told("moves").into_iter().filter(|note| note.item.as_str().ends_with("long.wav")).map(|note| (note.event, note.item.as_str().to_string(), note.played_samples)).collect::<Vec<_>>()
    };
    let started = |item: &str| (Event::Started, item.to_string(), 0);
    assert_eq!(pass(&mut state), [started("moves/long.wav")]);
    crate::store::rename_tracks(&mut state, &BTreeMap::from([("moves/long.wav".to_string(), "moves/new/long.wav".to_string())]));
    assert_eq!(state.carts[3][CARTS - 1].track, "moves/new/long.wav");
    assert_eq!(pass(&mut state), [], "it plays on");
    state.carts[3][CARTS - 1].position = 0;
    assert_eq!(pass(&mut state), [(Event::Cut, "moves/long.wav".into(), 960), started("moves/new/long.wav")]);
}
