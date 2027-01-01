// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A log of three items is rendered through the write pass in blocks of many lengths: each item starts on the sample that
//! the markers give, the sound is the expected sum to the last bit, the pass takes no memory, and each item is one airing.

use super::*;
use crate::player::as_run::tests::{noise, told};
use wbs_pass_proof::{watch, Found};

/// The media clock sample on which the log of the tests starts. It is not at the start of a block.
const FIRST: u64 = 48_000_000 + 1_237;

/// An item that is decoded: `frames` frames of noise, with its markers at `sample_rate`.
fn entry(track: &str, frames: usize, transition: Transition, sample_rate: u64, markers: Value) -> Entry {
    let audio = noise(frames, frames as u32 + 11);
    let cues = Cues::read(&markers, sample_rate, frames as u64).unwrap();
    Entry { asset: String::new(), track: track.into(), title: String::new(), transition, markers, sample_rate, audio: Some(audio), cues: Some(cues), error: String::new() }
}

/// Three items in PL400 #2. The first counts its markers at 44,100 samples a second and fades out under the second; the
/// second has a start marker and a segue marker; the third follows the second.
fn log(folder: &str) -> LogPlayer {
    let entries = vec![
        entry(&format!("{folder}/one.wav"), 20_000, Transition::Stop, 44_100, json!({"segue_start": {"sample": 8_820}, "segue_end": 13_230, "fade_down_start": 8_820})),
        entry(&format!("{folder}/two.wav"), 30_000, Transition::Segue, 48_000, json!({"audio_start": 480, "fade_up_end": 960, "segue_start": 24_480, "audio_end": 28_999})),
        entry(&format!("{folder}/three.wav"), 5_000, Transition::Segue, 0, Value::Null),
    ];
    LogPlayer { player: 1, entries, ..Default::default() }
}

/// The media clock sample on which each item of `log` must start and stop, by the arithmetic of the study, and the frame
/// of its file that sounds first.
const EXPECTED: [(u64, u64, u64); 3] = [
    // 8,820 samples at 44,100 are 9,600 at 48,000; 13,230 are 14,400: the first item is silent from there.
    (FIRST, FIRST + 14_400, 0),
    // It starts on the segue marker of the first one, and plays its frames 480 to 28,999.
    (FIRST + 9_600, FIRST + 9_600 + 28_520, 480),
    // 24,480 - 480 samples after the start of the second one.
    (FIRST + 9_600 + 24_000, FIRST + 9_600 + 24_000 + 5_000, 0),
];

/// Gives what the left side of PL400 #2 must be at the media clock sample `sample`: the sum of the items that sound there.
fn expected_at(log: &LogPlayer, sample: u64) -> f64 {
    let mut sum = 0.0;
    for (entry, (start, stop, first)) in log.entries.iter().zip(EXPECTED) {
        if (start..stop).contains(&sample) {
            let frame = first + (sample - start);
            let end = first + (stop - start);
            sum += entry.audio.as_ref().unwrap().samples.at(frame as usize * 2) * entry.cues.unwrap().gain_at(frame, end);
        }
    }
    sum
}

fn silence(frames: usize) -> Vec<[Vec<f64>; 2]> {
    (0..PLAYERS).map(|_| [vec![0.0; frames], vec![0.0; frames]]).collect()
}

/// The "done when" of WardBeckSystems/WBSps.ca-Site-building-tools#165.
#[test]
fn a_log_of_three_items_plays_with_each_segue_on_the_sample_of_its_marker() {
    told("segues");
    let mut log = log("segues");
    log.play(Some(FIRST), 0).unwrap();
    assert_eq!(log.voices.iter().map(|voice| (voice.start, voice.start + (voice.end - voice.cues.first), voice.cues.first)).collect::<Vec<_>>(), EXPECTED);
    assert_eq!((log.state(), log.next), ("playing", 3));
    assert!(log.play(None, 0).unwrap_err().contains("plays already"));

    // The blocks are those of the write loop and odd ones: no start of an item is at the start of a block.
    let mut cursor = FIRST - 1_237;
    let mut rendered: Vec<f64> = Vec::new();
    for frames in [239, 960, 37, 240, 4_800, 1, 4_799, 240, 240, 4_800, 333, 4_800, 4_800, 4_800, 4_800, 4_800, 2_000].into_iter().cycle().take(40) {
        let mut outputs = silence(frames);
        let found = watch(|| log.mix(cursor, &mut outputs));
        assert_eq!(found, Found::NOTHING, "the pass takes no memory and opens no file");
        assert!(outputs[0][0].iter().chain(&outputs[2][0]).all(|sample| *sample == 0.0), "only its own PL400 sounds");
        rendered.extend(&outputs[1][0]);
        cursor += frames as u64;
    }
    let first_rendered = FIRST - 1_237;
    assert!(cursor > EXPECTED[2].1, "the whole log is rendered");
    for (place, sample) in rendered.iter().enumerate() {
        let expected = expected_at(&log, first_rendered + place as u64);
        assert!(sample.to_bits() == expected.to_bits(), "the media clock sample {}: {sample} and not {expected}", first_rendered + place as u64);
    }
    // Each start is on its sample: the sample before it has only what sounded before.
    let at = |sample: u64| rendered[(sample - first_rendered) as usize];
    assert_eq!((at(FIRST - 1), at(FIRST) != 0.0), (0.0, true), "the first item starts on the sample that PLAY names");
    let alone = |entry: usize, sample: u64| {
        let (start, stop, first) = EXPECTED[entry];
        let frame = first + (sample - start);
        log.entries[entry].audio.as_ref().unwrap().samples.at(frame as usize * 2) * log.entries[entry].cues.unwrap().gain_at(frame, first + (stop - start))
    };
    let second = EXPECTED[1].0;
    assert_eq!(at(second - 1), alone(0, second - 1), "one sample before the segue marker only the first item sounds");
    assert_eq!(at(second), alone(0, second) + alone(1, second), "on the sample of the segue marker the second one is there");
    let third = EXPECTED[2].0;
    assert_eq!(at(third - 1), alone(1, third - 1));
    assert_eq!(at(third), alone(1, third) + alone(2, third));
    assert_eq!(at(EXPECTED[2].1), 0.0, "after the last sample of the last item there is silence");
    assert_eq!(log.state(), "done");

    // Each item is one airing: it started on its sample and was played to its end.
    let notes = told("segues");
    let started: Vec<(String, u64)> = notes.iter().filter(|note| note.event == Event::Started).map(|note| (note.item.as_str().to_string(), note.started)).collect();
    let time = |sample: u64| wbs_as_run::time_of_sample(sample, SAMPLE_RATE);
    assert_eq!(started, [("segues/one.wav".to_string(), time(EXPECTED[0].0)), ("segues/two.wav".into(), time(EXPECTED[1].0)), ("segues/three.wav".into(), time(EXPECTED[2].0))]);
    let ended: Vec<(Event, u64, bool, &str)> = notes.iter().filter(|note| note.event != Event::Started).map(|note| (note.event, note.played_samples, note.is_through, note.output.as_str())).collect();
    assert_eq!(ended, [(Event::Ended, 14_400, true, "wbs-carts-pl400-2"), (Event::Ended, 28_520, true, "wbs-carts-pl400-2"), (Event::Ended, 5_000, true, "wbs-carts-pl400-2")]);
}

#[test]
fn a_line_that_waits_ends_the_part_and_a_stop_starts_it_again() {
    told("parts");
    let mut log = log("parts");
    log.entries[2].transition = Transition::Stop;
    log.entries[2].audio = None;
    log.play(Some(FIRST), 0).unwrap();
    assert_eq!((log.voices.len(), log.next, log.state()), (2, 2, "playing"), "the item after the stop need not be ready");
    assert_eq!(log.voices[1].end, 29_000, "no item follows the second one by a segue: it plays to its audio_end");
    log.mix(FIRST, &mut silence(480));
    log.stop();
    assert_eq!((log.voices.len(), log.next, log.state()), (0, 0, "ready"));
    let notes = told("parts");
    assert_eq!(notes.iter().map(|note| (note.event, note.played_samples)).collect::<Vec<_>>(), [(Event::Started, 0), (Event::Stopped, 480)]);

    // Played to the end of the part, the log waits in front of the third item, which is not ready.
    log.play(Some(FIRST), 0).unwrap();
    log.mix(FIRST, &mut silence(60_000));
    assert_eq!((log.state(), log.next), ("waiting", 2));
    assert!(log.play(None, FIRST).unwrap_err().contains("item 3 is not ready"));
    log.entries[2].error = "its file is not found".into();
    assert!(log.play(None, FIRST).unwrap_err().contains("its file is not found"));
    assert_eq!(log.status()["items"][0]["state"], "played");
    told("parts");
}

#[test]
fn a_request_is_checked_before_anything_is_loaded() {
    let directory = std::env::temp_dir();
    let ask = |request: Value| post(&request, &directory);
    assert!(ask(json!({"items": [], "player": 0})).unwrap_err().contains("1 to 16 items"));
    assert!(ask(json!({"items": [{"track": "one.wav"}], "player": PLAYERS})).unwrap_err().contains("player"));
    assert!(ask(json!({"items": [{"track": "one.wav", "asset": "urn:uuid:019b7212-0000-7000-8000-00000000000a"}], "player": 0})).unwrap_err().contains("an asset"));
    assert!(ask(json!({"items": [{"asset": "one.wav"}], "player": 0})).unwrap_err().contains("no address"));
    assert!(ask(json!({"items": [{"track": "one.wav", "markers": {"segue_start": 5}}], "player": 0})).unwrap_err().contains("sample_rate"));
    assert!(ask(json!({"items": [{"track": "one.wav", "transition": "fade"}], "player": 0})).unwrap_err().contains("transition"));
    assert!(ask(json!({})).unwrap_err().contains("items, play, stop or clear"));
    assert!(ask(json!("play")).is_err());
}
