// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The cue markers of an item of a log, and the sample on which each item starts
//! (WardBeckSystems/WBSps.ca-Site-building-tools#165).
//!
//! The arithmetic of a segue: the next item starts at the start of this one plus (`segue_start` - `audio_start`), in output
//! samples. Without `segue_start`, or when the next item follows by `play`, it starts on the sample after the last one of
//! this item. Nothing here is rounded twice: a marker is brought from the rate of its file to the rate of the output once,
//! and the part of a sample is dropped, as `wbs-cue-markers` does.
//!
//! Why a separate file: it is arithmetic alone, with no audio and no clock. Used by: log_player.rs.

use crate::SAMPLES_PER_SECOND;
use serde_json::Value;

/// How an item follows the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Transition {
    /// At the segue marker of the one before, and the two sound together. Without that marker: as `Play`.
    Segue,
    /// When the one before has finished.
    Play,
    /// It waits for a person.
    Stop,
}

impl Transition {
    /// Reads `segue`, `play` or `stop`. Nothing given: `segue`, so that the marker decides.
    pub(crate) fn read(value: &Value) -> Result<Transition, String> {
        match value.as_str() {
            None if value.is_null() => Ok(Transition::Segue),
            Some("segue") => Ok(Transition::Segue),
            Some("play") => Ok(Transition::Play),
            Some("stop") => Ok(Transition::Stop),
            _ => Err(format!("transition {value} is not segue, play or stop")),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Transition::Segue => "segue",
            Transition::Play => "play",
            Transition::Stop => "stop",
        }
    }
}

/// The places of one item, in frames of its decoded audio at the rate of the output. The first frame is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cues {
    /// The first frame to play (`audio_start`).
    pub first: u64,
    /// One past the last frame to play (`audio_end` and one more).
    pub end: u64,
    /// Where the next item starts (`segue_start`).
    pub segue: Option<u64>,
    /// From here this item is silent when the next one came by a segue (`segue_end`).
    pub segue_end: Option<u64>,
    /// Full level is reached here (`fade_up_end`). Before it the level rises in a straight line from nothing.
    pub full_level_from: Option<u64>,
    /// The fade out begins here (`fade_down_start`). The level falls in a straight line to nothing at the end.
    pub fade_from: Option<u64>,
}

/// Reads one marker: a sample number, or an object with `sample` as a record of wbs-cue-markers has it. Gives the frame at
/// the rate of the output.
fn place(markers: &Value, name: &str, sample_rate: u64) -> Result<Option<u64>, String> {
    let marker = &markers[name];
    if marker.is_null() {
        return Ok(None);
    }
    let sample = if marker.is_object() { marker["sample"].as_u64() } else { marker.as_u64() };
    let sample = sample.ok_or_else(|| format!("{name} is a sample number"))?;
    let frame = u128::from(sample) * u128::from(SAMPLES_PER_SECOND) / u128::from(sample_rate);
    u64::try_from(frame).map(Some).map_err(|_| format!("{name} is too far"))
}

impl Cues {
    /// Gives the places of an item with no markers: all of its `frames` frames.
    pub(crate) fn whole(frames: u64) -> Cues {
        Cues { first: 0, end: frames, segue: None, segue_end: None, full_level_from: None, fade_from: None }
    }

    /// Reads the markers of an item whose decoded audio has `frames` frames. `sample_rate`: the rate that the markers
    /// count at, which is that of the file. A marker outside the sound, or before one that it must follow, is refused.
    pub(crate) fn read(markers: &Value, sample_rate: u64, frames: u64) -> Result<Cues, String> {
        if markers.is_null() {
            return Ok(Cues::whole(frames));
        }
        if !markers.is_object() || sample_rate == 0 {
            return Err("markers is an object, with sample_rate beside it".into());
        }
        let read = |name: &str| place(markers, name, sample_rate);
        let cues = Cues {
            first: read("audio_start")?.unwrap_or(0),
            end: read("audio_end")?.map_or(frames, |last| last.saturating_add(1)),
            segue: read("segue_start")?,
            segue_end: read("segue_end")?,
            full_level_from: read("fade_up_end")?,
            fade_from: read("fade_down_start")?,
        };
        cues.check(frames)?;
        Ok(cues)
    }

    fn check(&self, frames: u64) -> Result<(), String> {
        if self.end > frames {
            return Err(format!("audio_end is after the sound, which has {frames} samples at {SAMPLES_PER_SECOND} a second"));
        }
        if self.first >= self.end {
            return Err("audio_start is not before audio_end".into());
        }
        let inside = |name: &str, frame: Option<u64>, least: u64| match frame {
            Some(frame) if frame < least || frame > self.end => Err(format!("{name} is not in its place between the start and the end")),
            _ => Ok(()),
        };
        inside("segue_start", self.segue, self.first)?;
        inside("segue_end", self.segue_end, self.segue.unwrap_or(self.first))?;
        inside("fade_up_end", self.full_level_from, self.first)?;
        inside("fade_down_start", self.fade_from, self.first)
    }

    /// Gives how many output samples after the start of this item the next one starts, when it follows by `transition`.
    pub(crate) fn until_next(&self, transition: Transition) -> u64 {
        match (transition, self.segue) {
            (Transition::Segue, Some(segue)) => segue - self.first,
            _ => self.end - self.first,
        }
    }

    /// Gives one past the last frame that sounds when the next item follows by `transition`. None: no item follows.
    pub(crate) fn end_before(&self, transition: Option<Transition>) -> u64 {
        match (transition, self.segue, self.segue_end) {
            (Some(Transition::Segue), Some(_), Some(segue_end)) => segue_end.clamp(self.first + 1, self.end),
            _ => self.end,
        }
    }

    /// Gives the level of the frame `frame` of an item that sounds up to `end`: 1 between the two fades.
    pub(crate) fn gain_at(&self, frame: u64, end: u64) -> f64 {
        let rising = match self.full_level_from {
            Some(full) if frame < full => (frame - self.first) as f64 / (full - self.first) as f64,
            _ => 1.0,
        };
        let falling = match self.fade_from {
            Some(fade) if frame >= fade && end > fade => (end - frame) as f64 / (end - fade) as f64,
            _ => 1.0,
        };
        rising.min(falling)
    }
}

/// When one item of a part of a log sounds: its first output sample, counted from that of the first item, and one past its
/// last frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub start: u64,
    pub end: u64,
}

/// Gives the slots of the items that play one after the other from the first of `items`. The transition of the first one
/// does not count: a person started it. The list ends in front of the next item that waits for a person.
pub(crate) fn slots(items: &[(Cues, Transition)]) -> Vec<Slot> {
    let mut slots: Vec<Slot> = Vec::with_capacity(items.len());
    let mut start = 0;
    for (place, (cues, _)) in items.iter().enumerate() {
        let next = items.get(place + 1).map(|(_, transition)| *transition).filter(|transition| *transition != Transition::Stop);
        slots.push(Slot { start, end: cues.end_before(next) });
        let Some(next) = next else { break };
        start += cues.until_next(next);
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The example of the study: started at sample 1,000,000, `audio_start` 480, `segue_start` 9,600,480: the next begins at
    /// 10,600,000 exactly.
    #[test]
    fn the_next_item_starts_on_the_sample_of_the_segue_marker() {
        let first = Cues::read(&json!({"audio_start": 480, "segue_start": 9_600_480}), 48_000, 9_900_000).unwrap();
        let second = Cues::whole(1_000);
        let found = slots(&[(first, Transition::Segue), (second, Transition::Segue), (second, Transition::Play), (second, Transition::Stop), (second, Transition::Segue)]);
        assert_eq!(1_000_000 + found[1].start, 10_600_000);
        assert_eq!(found.iter().map(|slot| slot.start).collect::<Vec<_>>(), [0, 9_600_000, 9_601_000], "without a segue marker and by play: after the last sample");
        assert_eq!(found.len(), 3, "the item that waits for a person, and those after it, are not in this part");
    }

    #[test]
    fn a_marker_comes_from_the_rate_of_its_file_once_and_the_part_of_a_sample_is_dropped() {
        // 44,100 samples of the file are 48,000 of the output; sample 1 of the file is the output frame 1.08…, so 1.
        let cues = Cues::read(&json!({"audio_start": {"sample": 1}, "segue_start": 44_100, "audio_end": 88_199}), 44_100, 96_000).unwrap();
        assert_eq!((cues.first, cues.segue, cues.end), (1, Some(48_000), 95_998 + 1));
        assert_eq!(cues.until_next(Transition::Segue), 47_999);
        assert_eq!(cues.until_next(Transition::Play), 95_998);
    }

    #[test]
    fn markers_that_are_not_in_the_sound_or_not_in_order_are_refused() {
        let read = |markers: Value| Cues::read(&markers, 48_000, 1_000).map_err(|reason| reason.to_string());
        assert_eq!(read(Value::Null).unwrap(), Cues::whole(1_000));
        assert!(read(json!({"audio_end": 999})).is_ok());
        assert!(read(json!({"audio_end": 1_000})).unwrap_err().contains("after the sound"));
        assert!(read(json!({"audio_start": 500, "audio_end": 499})).unwrap_err().contains("not before"));
        assert!(read(json!({"audio_start": 500, "segue_start": 499})).unwrap_err().contains("segue_start"));
        assert!(read(json!({"segue_start": 500, "segue_end": 400})).unwrap_err().contains("segue_end"));
        assert!(read(json!({"segue_start": "soon"})).unwrap_err().contains("sample number"));
        assert!(Cues::read(&json!({"segue_start": 1}), 0, 1_000).is_err(), "markers without their sample rate");
        assert!(Transition::read(&json!("fade")).is_err() && Transition::read(&Value::Null) == Ok(Transition::Segue));
    }

    #[test]
    fn the_fades_are_straight_lines_and_a_segue_end_makes_the_item_silent() {
        let cues = Cues::read(&json!({"audio_start": 100, "fade_up_end": 104, "segue_start": 180, "segue_end": 190, "fade_down_start": 186, "audio_end": 199}), 48_000, 1_000).unwrap();
        assert_eq!((cues.end_before(Some(Transition::Segue)), cues.end_before(Some(Transition::Play)), cues.end_before(None)), (190, 200, 200));
        assert_eq!([100, 101, 103, 104, 150].map(|frame| cues.gain_at(frame, 190)), [0.0, 0.25, 0.75, 1.0, 1.0]);
        assert_eq!([185, 186, 187, 189].map(|frame| cues.gain_at(frame, 190)), [1.0, 1.0, 0.75, 0.25]);
        assert_eq!(Cues::whole(10).gain_at(9, 10), 1.0);
    }
}
