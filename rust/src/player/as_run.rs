// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! What the carts really play, told to the as-run log (WardBeckSystems/WBSps.ca-Site-building-tools#169).
//!
//! It looks at each cart before and after the write loop mixes it, and changes nothing. Why there and not at the keys: only
//! the write loop knows which samples were played. The calls take no memory, open no file and never wait (wbs_as_run).
//!
//! Used by: player.rs (`mix_players`).

use crate::{flow_id, Cart, CARTS, PLAYERS, SAMPLE_RATE};
use std::sync::Arc;
use wbs_as_run::{Airing, Event, Failure};

/// The name of this player in the as-run log.
pub(super) const PLAYER: &str = "carts";

/// One cart: its airing, and where the next pass must find it when nobody touched it.
struct Watched {
    airing: Airing,
    /// The address of the audio on air. It is only compared, never read.
    audio: usize,
    position: usize,
}

/// All the carts of the rack.
pub(super) struct Watch(Vec<[Watched; CARTS]>);

fn address(cart: &Cart) -> usize {
    cart.audio.as_ref().map_or(0, |audio| Arc::as_ptr(audio) as usize)
}

impl Watch {
    pub(super) fn new() -> Watch {
        let watched = |player| Watched { airing: Airing::new(PLAYER, &flow_id(player), SAMPLE_RATE), audio: 0, position: 0 };
        Watch((0..PLAYERS).map(|player| std::array::from_fn(|_| watched(player))).collect())
    }

    /// Lets `mix` play the cart into a block of `frames` frames whose first is at `time` (nanoseconds since 1970), and tells
    /// what it did.
    pub(super) fn mix(&mut self, player: usize, place: usize, cart: &mut Cart, frames: usize, time: u64, mix: impl FnOnce(&mut Cart)) {
        let watched = &mut self.0[player][place];
        watched.before(cart, time);
        let from = cart.position;
        mix(cart);
        watched.after(cart, from, frames, time);
    }
}

impl Watched {
    /// Tells what was done to the cart since the last pass: a key, another file, a start.
    fn before(&mut self, cart: &Cart, time: u64) {
        let is_same = self.audio == address(cart);
        if self.airing.is_running() && !(cart.playing && is_same && cart.position == self.position) {
            // It stands still with its own file: it was stopped. Else something took its place, or it began again.
            self.airing.finish(if cart.playing || !is_same { Event::Cut } else { Event::Stopped });
        }
        if !cart.playing {
            return self.airing.rest();
        }
        match &cart.audio {
            Some(audio) if audio.samples.frames() == 0 => self.airing.fail(&cart.track, Failure::NoAudio, time),
            Some(audio) if !self.airing.is_running() => {
                self.airing.start(&cart.track, audio.stamp, Some(audio.samples.frames() as u64), time);
                self.audio = address(cart);
            }
            Some(_) => {}
            None if !cart.error.is_empty() => self.airing.fail(&cart.track, Failure::NotReadable, time),
            // It waits for its decoder.
            None => {}
        }
    }

    /// Tells how much of the block the cart filled, from the position `from` of its file.
    fn after(&mut self, cart: &Cart, from: usize, frames: usize, time: u64) {
        if !self.airing.is_running() {
            return;
        }
        let length = cart.audio.as_ref().map_or(0, |audio| audio.samples.frames());
        let played = if cart.playing { frames } else { length.saturating_sub(from) };
        if played > 0 {
            self.airing.play(played as u64, time);
        }
        if !cart.playing {
            self.airing.finish(Event::Ended);
        }
        self.position = cart.position;
    }
}

#[cfg(test)]
pub(crate) mod tests;
