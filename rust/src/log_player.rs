// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The log player of the CARTS rack: a short log plays by itself into one PL400, and each item starts on the sample that
//! the cue markers of the one before give (WardBeckSystems/WBSps.ca-Site-building-tools#165).
//!
//! - An item names its recording by its address `urn:uuid:…`, or a file of the library by `track`. Its markers are sample
//!   numbers at the rate of its file (segue.rs). The rack does not find markers: the caller sends them.
//! - A thread finds and decodes each file whole into memory, as for a cart. Nothing plays before every item is ready.
//! - PLAY gives each item its first output sample on the media clock, once. The write loop then adds each item where
//!   its samples fall in the block, so a start is on a sample and not on a block. An item whose sample has passed is on
//!   the clock all the same: its first samples are not heard, and the items after it are not late.
//! - The items sound in the flow of the PL400 beside its four carts. MATCH does not change them: an item plays as its
//!   file is.
//! - Each item is one airing of the as-run log.
//!
//! ```text
//! POST /api/carts {"log": {"player": 0, "items": [{"asset": "urn:uuid:…" | "track": "path", "title"?, "transition"?:
//!                  "segue" | "play" | "stop", "sample_rate"?, "markers"?: {"audio_start": 480, "segue_start": 9600480, …}}],
//!                  "play"?: true}}      loads a log in place of the one before; with play, it starts when it is ready
//!                 {"log": {"play": true}}   starts the next part; "at": the media clock sample of its first sample
//!                 {"log": {"stop": true}}   stops it; the next PLAY starts the same part again
//!                 {"log": {"clear": true}}  takes the log away
//! GET  /api/carts  … "log": {player, flow, state: "empty" | "loading" | "ready" | "playing" | "waiting" | "done" | "error",
//!                  next, error, items: [{asset, track, title, transition, ready, error, start_sample, end_sample, frames,
//!                  state: "waiting" | "playing" | "played"}]}
//! ```
//!
//! Why a separate file: the log is apart from the carts and their playlists. Used by: api.rs, player.rs.

use crate::segue::{slots, Cues, Transition};
use crate::{decode, flow_id, Decoded, Pcm, PLAYERS, SAMPLES_PER_SECOND, SAMPLE_RATE};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use wbs_as_run::{Airing, Event};
use wbs_asset_address::{Address, Answer};

/// The most items in one log. Why: each file is whole in memory.
pub(crate) const MOST_ITEMS: usize = 16;
/// How long after PLAY the first item starts, when no sample is given: a quarter of a second. Why: the write loop must
/// not have written that sample yet.
const LEAD: u64 = SAMPLES_PER_SECOND / 4;

/// One item of the log.
struct Entry {
    /// `urn:uuid:…`, or empty when the item names a file of the library.
    asset: String,
    /// The file: its path in the library, or its whole path when it was found outside. Empty until it is found.
    track: String,
    title: String,
    transition: Transition,
    markers: Value,
    sample_rate: u64,
    audio: Option<Arc<Decoded>>,
    cues: Option<Cues>,
    error: String,
}

/// One item that is given its place on the media clock.
struct Voice {
    entry: usize,
    audio: Arc<Decoded>,
    /// The name of the file for the as-run log.
    item: String,
    cues: Cues,
    /// The media clock sample of its first frame.
    start: u64,
    /// One past the last frame of the file that sounds.
    end: u64,
    airing: Airing,
    is_over: bool,
}

/// The log of the rack. There is one.
#[derive(Default)]
pub(crate) struct LogPlayer {
    player: usize,
    entries: Vec<Entry>,
    voices: Vec<Voice>,
    /// The number of this log. A thread that decodes for an older one gives its audio to nobody.
    number: u64,
    is_loading: bool,
    plays_when_ready: bool,
    /// The item at which the next PLAY begins.
    next: usize,
    /// The item at which the part that plays began.
    part: usize,
    error: String,
}

/// Locks the log player.
fn shared() -> MutexGuard<'static, LogPlayer> {
    static LOG: OnceLock<Mutex<LogPlayer>> = OnceLock::new();
    LOG.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Adds the frames of one item that fall into the block that starts at the media clock sample `cursor`. Gives the first
/// sample and one past the last that it added; None: none of it is in this block.
fn add_voice(audio: &Pcm, cues: &Cues, start: u64, end: u64, cursor: u64, output: &mut [Vec<f64>; 2]) -> Option<(u64, u64)> {
    let from = start.max(cursor);
    let until = (start + (end - cues.first)).min(cursor + output[0].len() as u64);
    if from >= until {
        return None;
    }
    let [left, right] = output;
    for sample in from..until {
        let frame = cues.first + (sample - start);
        let (gain, place) = (cues.gain_at(frame, end), (sample - cursor) as usize);
        left[place] += audio.at(frame as usize * 2) * gain;
        right[place] += audio.at(frame as usize * 2 + 1) * gain;
    }
    Some((from, until))
}

impl Voice {
    /// Plays its part of the block and tells the as-run log. It takes no memory and opens no file.
    fn mix(&mut self, cursor: u64, output: &mut [Vec<f64>; 2]) {
        let last = self.start + (self.end - self.cues.first);
        if let Some((from, until)) = add_voice(&self.audio.samples, &self.cues, self.start, self.end, cursor, output) {
            let time = wbs_as_run::time_of_sample(from, SAMPLE_RATE);
            if !self.airing.is_running() {
                self.airing.start(&self.item, self.audio.stamp, Some(self.end - self.cues.first), time);
            }
            self.airing.play(until - from, time);
        }
        if cursor + output[0].len() as u64 >= last {
            self.airing.finish(Event::Ended);
            self.is_over = true;
        }
    }
}

/// Adds the items of the log into the blocks of the PL400s. `cursor`: the media clock sample of the first frame.
///
/// Why: the write loop calls it in each pass, after the carts.
pub(crate) fn mix(cursor: u64, outputs: &mut [[Vec<f64>; 2]]) {
    shared().mix(cursor, outputs);
}

/// Reads one item of a request.
fn entry_of(item: &Value) -> Result<Entry, String> {
    let text = |key: &str| item[key].as_str().unwrap_or_default().to_string();
    let (asset, track) = (text("asset"), text("track"));
    if asset.is_empty() == track.is_empty() {
        return Err("an item has an asset (urn:uuid:…) or a track of the library".into());
    }
    if !asset.is_empty() && Address::parse(&asset).is_none() {
        return Err(format!("{asset} is no address of an asset: urn:uuid:…"));
    }
    let markers = item["markers"].clone();
    let sample_rate = item["sample_rate"].as_u64().unwrap_or(0);
    if !markers.is_null() && sample_rate == 0 {
        return Err("markers need the sample_rate that they count at".into());
    }
    Ok(Entry { asset, track, title: text("title"), transition: Transition::read(&item["transition"])?, markers, sample_rate, audio: None, cues: None, error: String::new() })
}

/// Finds the file of an item: in the library first, then by the asset catalogue of the Tap. Gives its name for the as-run
/// log and its whole path.
fn find(directory: &Path, asset: &str, track: &str) -> Result<(String, PathBuf), String> {
    if asset.is_empty() {
        return Ok((track.to_string(), directory.join(track)));
    }
    let address = Address::parse(asset).ok_or("no address")?;
    let name_in_library = |path: &Path| path.strip_prefix(directory).map(|inside| inside.to_string_lossy().into_owned()).unwrap_or_else(|_| path.to_string_lossy().into_owned());
    if let Some(path) = wbs_asset_address::find(&address, &[directory.to_path_buf()]).files.into_iter().next() {
        return Ok((name_in_library(&path), path));
    }
    match wbs_asset_address::ask(&address) {
        Answer::Found(path) => Ok((name_in_library(&path), path)),
        Answer::NotFound(reason) => Err(format!("its file is not found: {reason}")),
        Answer::Unknown(reason) => Err(format!("its file is not in the library, and {reason}")),
    }
}

/// Finds and decodes the file of one item, and reads its markers against the decoded sound.
fn prepare(directory: &Path, asset: &str, track: &str, markers: &Value, sample_rate: u64) -> Result<(String, Arc<Decoded>, Cues), String> {
    let (name, path) = find(directory, asset, track)?;
    let stamp = crate::store::stamp(&path);
    let samples = crate::player::guarded(|| decode::decode(&path, SAMPLE_RATE))?;
    let audio = Decoded { samples: Pcm::Float(samples), stamp, levels: OnceLock::new() };
    let cues = Cues::read(markers, sample_rate, audio.samples.frames() as u64)?;
    Ok((name, Arc::new(audio), cues))
}

/// Prepares each item of the log with the number `number`, outside the lock, and starts it when that was asked.
fn load(number: u64, directory: PathBuf) {
    let count = shared().entries.len();
    for place in 0..count {
        let wanted = {
            let log = shared();
            if log.number != number {
                return;
            }
            let entry = &log.entries[place];
            (entry.asset.clone(), entry.track.clone(), entry.markers.clone(), entry.sample_rate)
        };
        let prepared = prepare(&directory, &wanted.0, &wanted.1, &wanted.2, wanted.3);
        let mut log = shared();
        if log.number != number {
            return;
        }
        let entry = &mut log.entries[place];
        match prepared {
            Ok((name, audio, cues)) => (entry.track, entry.audio, entry.cues) = (name, Some(audio), Some(cues)),
            Err(reason) => {
                wbs_log::warn("carts", &format!("the log, item {}: {reason}", place + 1));
                entry.error = reason;
            }
        }
    }
    let mut log = shared();
    if log.number != number {
        return;
    }
    log.is_loading = false;
    if std::mem::take(&mut log.plays_when_ready) {
        if let Err(reason) = log.play(None, crate::player::now_sample()) {
            log.error = reason;
        }
    }
}

impl LogPlayer {
    /// Adds the items that sound in the block at the media clock sample `cursor` into the block of the PL400 of the log.
    fn mix(&mut self, cursor: u64, outputs: &mut [[Vec<f64>; 2]]) {
        let Some(output) = outputs.get_mut(self.player) else { return };
        for voice in self.voices.iter_mut().filter(|voice| !voice.is_over) {
            voice.mix(cursor, output);
        }
    }

    /// Stops what plays. The as-run log hears that it was stopped.
    fn stop(&mut self) {
        for voice in self.voices.iter_mut().filter(|voice| !voice.is_over) {
            voice.airing.finish(Event::Stopped);
        }
        if self.voices.iter().any(|voice| !voice.is_over) {
            self.next = self.part;
        }
        self.voices.clear();
    }

    /// Puts `entries` in place of the log. Gives its number.
    fn replace(&mut self, player: usize, entries: Vec<Entry>, plays_when_ready: bool) -> u64 {
        self.stop();
        *self = LogPlayer { player, is_loading: !entries.is_empty(), entries, number: self.number + 1, plays_when_ready, ..Default::default() };
        self.number
    }

    /// Starts the part of the log from the item `next`: each item gets its sample. `at`: the media clock sample of the
    /// first one; None: `LEAD` after `now`.
    fn play(&mut self, at: Option<u64>, now: u64) -> Result<(), String> {
        if self.is_loading {
            self.plays_when_ready = true;
            return Ok(());
        }
        if self.voices.iter().any(|voice| !voice.is_over) {
            return Err("the log plays already".into());
        }
        let part = self.entries.get(self.next..).filter(|part| !part.is_empty()).ok_or("the log has no item left to play")?;
        let mut ready = Vec::with_capacity(part.len());
        for (place, entry) in part.iter().enumerate() {
            match (&entry.audio, entry.cues) {
                (Some(audio), Some(cues)) => ready.push((audio.clone(), cues, entry.transition)),
                // An item in front of the next stop must be ready; one after it can wait.
                _ if place > 0 && entry.transition == Transition::Stop => break,
                _ => return Err(format!("item {} is not ready: {}", self.next + place + 1, if entry.error.is_empty() { "its file is not decoded" } else { &entry.error })),
            }
        }
        let places: Vec<(Cues, Transition)> = ready.iter().map(|(_, cues, transition)| (*cues, *transition)).collect();
        let first = at.unwrap_or(now + LEAD);
        let flow = flow_id(self.player);
        self.voices = slots(&places)
            .into_iter()
            .zip(ready)
            .enumerate()
            .map(|(place, (slot, (audio, cues, _)))| Voice { entry: self.next + place, audio, item: self.entries[self.next + place].track.clone(), cues, start: first + slot.start, end: slot.end, airing: Airing::new(crate::player::AS_RUN_PLAYER, &flow, SAMPLE_RATE), is_over: false })
            .collect();
        self.part = self.next;
        self.next += self.voices.len();
        self.error.clear();
        Ok(())
    }

    fn state(&self) -> &'static str {
        let is_playing = self.voices.iter().any(|voice| !voice.is_over);
        match () {
            _ if self.entries.is_empty() => "empty",
            _ if self.is_loading => "loading",
            _ if is_playing => "playing",
            _ if !self.error.is_empty() || self.entries.iter().any(|entry| !entry.error.is_empty()) => "error",
            _ if self.next >= self.entries.len() => "done",
            _ if self.next > 0 => "waiting",
            _ => "ready",
        }
    }

    /// Gives the log for GET /api/carts.
    fn status(&self) -> Value {
        let items: Vec<Value> = self
            .entries
            .iter()
            .enumerate()
            .map(|(place, entry)| {
                let voice = self.voices.iter().find(|voice| voice.entry == place);
                let state = match voice {
                    Some(voice) if voice.is_over => "played",
                    Some(voice) if voice.airing.is_running() => "playing",
                    _ if place < self.part => "played",
                    _ => "waiting",
                };
                json!({
                    "asset": entry.asset, "track": entry.track, "title": entry.title, "transition": entry.transition.name(), "ready": entry.audio.is_some(), "error": entry.error,
                    "frames": entry.audio.as_ref().map(|audio| audio.samples.frames()),
                    "start_sample": voice.map(|voice| voice.start), "end_sample": voice.map(|voice| voice.start + (voice.end - voice.cues.first)), "state": state,
                })
            })
            .collect();
        json!({"player": self.player, "flow": flow_id(self.player), "state": self.state(), "next": self.next, "error": self.error, "items": items})
    }
}

/// Gives the log for GET /api/carts.
pub(crate) fn status() -> Value {
    shared().status()
}

/// Does the `log` key of POST /api/carts.
pub(crate) fn post(request: &Value, directory: &Path) -> Result<(), String> {
    let request: &Map<String, Value> = request.as_object().ok_or("log: an object")?;
    let wants = |key: &str| request.get(key).and_then(Value::as_bool) == Some(true);
    if let Some(items) = request.get("items") {
        let items = items.as_array().filter(|items| !items.is_empty() && items.len() <= MOST_ITEMS).ok_or(format!("log: 1 to {MOST_ITEMS} items"))?;
        let player = request.get("player").and_then(Value::as_u64).map(|player| player as usize).filter(|player| *player < PLAYERS).ok_or(format!("log: player is 0 to {}", PLAYERS - 1))?;
        let entries = items.iter().map(entry_of).collect::<Result<Vec<Entry>, String>>()?;
        let number = shared().replace(player, entries, wants("play"));
        let directory = directory.to_path_buf();
        std::thread::Builder::new().name("carts-log".into()).spawn(move || load(number, directory)).map_err(|error| error.to_string())?;
        return Ok(());
    }
    let mut log = shared();
    if wants("clear") {
        let player = log.player;
        log.replace(player, Vec::new(), false);
    } else if wants("stop") {
        log.stop();
    } else if wants("play") {
        log.play(request.get("at").and_then(Value::as_u64), crate::player::now_sample())?;
    } else {
        return Err("log: items, play, stop or clear".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
