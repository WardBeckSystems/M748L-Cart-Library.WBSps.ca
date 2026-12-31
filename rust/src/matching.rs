// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MATCH of the carts: the gain of each play, and what the faces say about it
//! (WardBeckSystems/WBSps.ca-Site-building-tools#155).
//!
//! - The gain is applied while a cart plays (player.rs, `mix_cart`). No file is written.
//! - It is set at the push of the key and stays for that play, so that a sound never steps in level.
//! - COMPARE of a PL400 is for candidates of one sound: its four carts play one at a time, all at the loudness that each
//!   of them can reach under the true peak ceiling. Without it, a file that its true peak holds back plays under the
//!   others.
//!
//! Why a separate file: the rule is apart from the audio loop and from the requests. Used by: api.rs, player.rs, lib.rs.

use crate::{Cart, State, CARTS, SAMPLE_RATE};
use serde_json::{json, Value};
use std::sync::{Mutex, PoisonError};
use wbs_fault_detectors::matched::{common_loudness, measure_stereo, Levels, Match, TARGET_LOUDNESS};

/// Why a cart has no levels while its file is decoded or measured.
const NOT_YET: &str = "not measured yet";

/// What MATCH does to one play.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Matching {
    /// MATCH is off: the file plays as it is.
    #[default]
    Off,
    /// MATCH is on, but the file has no levels: it plays as it is. The text is the reason.
    NotMeasured(&'static str),
    Matched(Match),
}

impl Matching {
    /// Gives the gain of the play, decibels.
    pub(crate) fn gain_decibels(&self) -> f64 {
        if let Matching::Matched(matched) = self { matched.gain_decibels } else { 0.0 }
    }

    /// Gives what the faces show: matched or not, the gain, the loudness it plays at, and why.
    pub(crate) fn describe(&self) -> Value {
        let (state, matched, reason) = match self {
            Matching::Off => ("off", None, "MATCH is off"),
            Matching::NotMeasured(reason) => ("not measured", None, *reason),
            Matching::Matched(matched) => ("matched", Some(matched), if matched.held_by_peak { "held by the true peak" } else { "" }),
        };
        json!({"state": state, "gain_db": self.gain_decibels(), "plays_at_lufs": matched.map(|matched| matched.loudness), "held_by_peak": matched.is_some_and(|matched| matched.held_by_peak), "reason": reason})
    }
}

/// Measures the audio of a cart as it plays. One file at a time: a full rack must not take all the processor cores.
pub(crate) fn measure(samples: &crate::Pcm) -> Result<Levels, &'static str> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    measure_stereo(samples.frames(), SAMPLE_RATE, |place| samples.at(place))
}

impl State {
    /// Gives the levels of cart `cart` of PL400 `player`, or why it has none.
    fn levels(&self, player: usize, cart: usize) -> Result<Levels, &'static str> {
        self.carts[player][cart].audio.as_ref().and_then(|audio| audio.levels.get().copied()).unwrap_or(Err(NOT_YET))
    }

    /// Gives the loudness that the carts of PL400 `player` are brought to, LUFS (Loudness Units relative to Full Scale).
    pub(crate) fn wanted_loudness(&self, player: usize) -> f64 {
        if self.compare[player] {
            common_loudness((0..CARTS).filter_map(|cart| self.levels(player, cart).ok()), TARGET_LOUDNESS)
        } else {
            TARGET_LOUDNESS
        }
    }

    /// Gives what MATCH does to cart `cart` of PL400 `player`: to this play while it plays, else to the next one.
    pub(crate) fn matching(&self, player: usize, cart: usize) -> Matching {
        let playing = &self.carts[player][cart];
        match self.levels(player, cart) {
            _ if playing.playing => playing.matching,
            _ if !self.match_loudness => Matching::Off,
            Err(reason) => Matching::NotMeasured(reason),
            Ok(levels) => Matching::Matched(levels.matched_to(self.wanted_loudness(player))),
        }
    }

    /// The key of a cart: the first push plays from the start, the next push stops. In COMPARE, the cart that plays stops
    /// when another starts.
    pub(crate) fn push_play(&mut self, player: usize, cart: usize) -> Result<(), String> {
        if self.carts[player][cart].track.is_empty() {
            return Err("an empty cart: pick a track on its screen".into());
        }
        // A cart that waits for its sample: the key takes the start back.
        if self.carts[player][cart].starts_at.take().is_some() {
            return Ok(());
        }
        let starts = !self.carts[player][cart].playing;
        let matching = self.matching(player, cart);
        if starts && self.compare[player] {
            self.carts[player].iter_mut().for_each(Cart::halt);
        }
        let pushed = &mut self.carts[player][cart];
        pushed.playing = starts;
        pushed.position = 0;
        if starts {
            pushed.matching = matching;
        }
        Ok(())
    }

    /// Makes the cart start from its first frame on the media clock sample `sample`, at the gain that MATCH gives it
    /// now. Until then it is silent. In COMPARE, the cart that plays stops now.
    pub(crate) fn start_at(&mut self, player: usize, cart: usize, sample: u64) -> Result<(), String> {
        if self.carts[player][cart].track.is_empty() {
            return Err("an empty cart: pick a track on its screen".into());
        }
        self.carts[player][cart].halt();
        let matching = self.matching(player, cart);
        if self.compare[player] {
            self.carts[player].iter_mut().for_each(Cart::halt);
        }
        let armed = &mut self.carts[player][cart];
        (armed.matching, armed.position, armed.starts_at) = (matching, 0, Some(sample));
        Ok(())
    }

    /// The COMPARE key of PL400 `player`. Its carts stop when it goes on, because they may play at other loudnesses.
    pub(crate) fn push_compare(&mut self, player: usize) {
        self.compare[player] = !self.compare[player];
        if self.compare[player] {
            self.carts[player].iter_mut().for_each(Cart::halt);
        }
    }
}

#[cfg(test)]
mod tests;
