// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The CARTS rack of the Tap: the cart library, its playlists and four PL400 cart players (the XTM's (Ward-Beck XTM console's) PLAYOUT ▸ CARTS).
//!
//! The user asked for it (user, 2026-12-06: "a module called PL400 … 4 buttons with a red selector box for playing
//! files. playing the button starts it … then stops it. there is a loop button beside it. and it blinks when 10%
//! left", "clicking the screw at the top changes the audio tracks it is playing back", "a rack under tones that plays
//! these carts", "a library module manager … handles the save and the playlists").
//!
//! - The LIBRARY is a folder of audio files (`~/Music/Carts`, or WBS_CARTS_DIR). The Tap reads it at the start and on
//!   RESCAN.
//! - A PLAYLIST is an ordered list of library tracks. The rack puts it on its carts in order: PL400 #1 plays tracks
//!   1-4, #2 plays tracks 5-8 … Each PL400 has an offset into the playlist. Its top screw moves it on by four tracks.
//!   After the last track, it goes back to the start.
//! - A pick of a track on the red screen of a cart writes the track into the playlist at the place of that cart.
//! - SAVE keeps the playlists, their offsets, the LOOP keys and MATCH in carts.json. Until then, the state is "dirty".
//! - Each PL400 is one stereo 48 kilohertz MXL (Media eXchange Layer) flow `wbs-carts-pl400-<n>` (its four carts added together), with its own
//!   AES67 transmitter (aes67 on_demand).
//! - A push of a cart key plays the cart from the start. A second push stops it. At its end, the cart stops, or starts
//!   again while its LOOP is latched.
//! - When a cart takes a file, a thread decodes the whole file into memory (decode.rs), outside the write loop. The cart
//!   can then play, and the thread measures its loudness and true peak (wbs_fault_detectors::matched).
//! - While MATCH is on, a push of a cart key plays the file at -23 LUFS (Loudness Units relative to Full Scale). A gain
//!   upward stops at a true peak of -1 decibel. A file that is not measured plays as it is, and says
//!   so. A sound that plays keeps its level. The gain is never written to a file (matching.rs).
//! - COMPARE of a PL400 is for candidates of one sound: one cart plays at a time, all at one loudness.
//!
//! ```text
//! GET  /api/carts  {`dir`, library: [{path, name, `secs`}], playlists: [name], current, dirty, tracks: [path],
//!                   modules: [{flow, offset, compare, carts: [{track, name, `secs`, `pos_s`, playing, loop, ready,
//!                   `lufs`, `true_peak_dbtp`, matching: {state: "off" | "not measured" | "matched", `gain_db`,
//!                   `plays_at_lufs`, `held_by_peak`, reason}, error}]}], match, error}
//! POST /api/carts  {"play": [m, c]} (start / stop)   {"play": [m, c], "at": s} (start on the media clock sample s)
//!                  {"loop": [m, c]}   {"screw": m}   {"assign": [m, c], "track": p}   {"log": {…}} (log_player.rs)
//!                  {"select": name}  {"save": true}  {"save_as": name}  {"delete": name}  {"rescan": true}
//!                  {"add": path}  {"remove": i}  {"move": [i, -1 | 1]}
//!                  {"match": true | false | "toggle"}   {"compare": m} (on / off)
//! ```
//!
//! - A key starts its cart with the next block that is written, 5 milliseconds long. With `at`, the cart starts on that
//!   sample of the media clock: the same sample count as the PTP (Precision Time Protocol) time of the flows, at 48 kilohertz.
//! - A short log plays by itself into one PL400, each item on the sample that the cue markers of the one before give
//!   (log_player.rs, segue.rs).
//!
//! Files: this file holds the shared state. store.rs reads the library and keeps the playlists. player.rs loads the
//! carts and writes the flows. log_player.rs plays a log; segue.rs has its arithmetic. matching.rs sets the gain of each play. api.rs answers /api/carts and lists the devices. plugin.rs plugs it all into the Tap.

mod api;
mod crowd;
mod decode;
mod laff;
mod log_player;
mod matching;
mod player;
mod plugin;
mod segue;
mod store;
pub use api::{devices, post, status};
pub use player::start;
pub use plugin::plug;
pub use store::library_directory;

use std::collections::BTreeMap;
use wbs_fault_detectors::matched::Levels;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// The sample rate of the PL400 flows, hertz. Why: the decoder resamples each file to this rate.
pub const SAMPLE_RATE: u32 = 48_000;
/// `SAMPLE_RATE` as u64. Why: the sample clock of the write loop counts in u64.
const SAMPLES_PER_SECOND: u64 = SAMPLE_RATE as u64;
/// The number of PL400s in the rack: four, beside the two PL800s of CARTS bucket 1 (user, 2026-12-17: "the last 4
/// modules to become PL800").
pub const PLAYERS: usize = 4;
/// The number of carts on each PL400.
pub const CARTS: usize = 4;

/// Gives the MXL flow id of PL400 `player` (0-based): `wbs-carts-pl400-<player + 1>`.
///
/// Why: the write loop, the API (Application Programming Interface), the devices list and the signal path must use the same id.
pub fn flow_id(player: usize) -> String {
    format!("wbs-carts-pl400-{}", player + 1)
}

/// One playlist: its tracks (library paths), the offset of each PL400, and the LOOP key of each cart.
///
/// Why: SAVE keeps the offsets and the LOOP keys with the playlist, so that each playlist comes back as it was.
#[derive(Clone, Default)]
struct Playlist {
    tracks: Vec<String>,
    offsets: [usize; PLAYERS],
    loops: [[bool; CARTS]; PLAYERS],
}

impl Playlist {
    /// Makes a playlist with the start offsets: PL400 #1 at track 1, #2 at track 5 …
    ///
    /// Why: a new or loaded playlist puts its tracks on the carts in order.
    fn laid(tracks: Vec<String>) -> Playlist {
        Playlist { tracks, offsets: std::array::from_fn(|player| player * CARTS), loops: Default::default() }
    }
    /// Gives the track of cart `cart` of PL400 `player`, or "" when the playlist has no track there.
    ///
    /// Why: `lay` and the API find the track of each cart with it.
    fn track(&self, player: usize, cart: usize) -> &str {
        self.tracks.get(self.offsets[player] + cart).map(String::as_str).unwrap_or("")
    }
}

/// The size and the time of the last change of a file. Why: RESCAN finds the files that changed since they were loaded.
type Stamp = (u64, Option<std::time::SystemTime>);

/// One decoded file: its audio and what was measured of it.
struct Decoded {
    /// The decoded audio, interleaved stereo at SAMPLE_RATE.
    samples: Pcm,
    /// The file as it was when it was read. None: a sample track, which is no file.
    stamp: Option<Stamp>,
    /// The loudness and the true peak of `samples`, or why there are none. Empty until the thread that decoded the file
    /// has measured it. They are of the audio in memory, so they stay right when the file on the disk changes.
    levels: OnceLock<Result<Levels, &'static str>>,
}

/// One cart: its track, its decoded audio (when ready), its play position, its state and its last error.
///
/// Why: the write loop plays each cart from this state.
#[derive(Default)]
struct Cart {
    track: String,
    /// The decoded file. None until the decoder is done.
    audio: Option<Arc<Decoded>>,
    /// What MATCH does to this play, set at the push of the key, so that a sound never steps in level.
    matching: matching::Matching,
    /// The play position, in frames.
    position: usize,
    playing: bool,
    /// The media clock sample on which the cart starts by itself. None: it waits for its key.
    starts_at: Option<u64>,
    error: String,
}

impl Cart {
    /// Stops the cart, and takes back a start that waits for its sample.
    fn halt(&mut self) {
        self.playing = false;
        self.starts_at = None;
    }

    /// Gives how many frames of the block at the media clock sample `cursor` pass before the cart sounds, and starts a
    /// cart whose sample is in the block. A cart whose sample is later lets all `frames` pass. A sample that has passed
    /// starts at once: a start is never earlier than its sample.
    fn lead_in(&mut self, cursor: u64, frames: usize) -> usize {
        match self.starts_at {
            Some(sample) if sample >= cursor + frames as u64 => frames,
            Some(sample) => {
                (self.starts_at, self.playing, self.position) = (None, true, 0);
                sample.saturating_sub(cursor) as usize
            }
            None => 0,
        }
    }
}

/// Decoded audio. A file of the user keeps 32-bit floating point. A sample track (MP3 (MPEG-1 Audio Layer III), a
/// 16-bit source) keeps 16-bit integers: half the memory, with the carts full of sample tracks by default.
enum Pcm {
    Float(Vec<f32>),
    Short(Vec<i16>),
}

impl Pcm {
    /// Keeps `samples` as 16-bit integers.
    fn short(samples: &[f32]) -> Pcm {
        Pcm::Short(samples.iter().map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect())
    }
    /// Gives the number of stereo frames.
    fn frames(&self) -> usize {
        match self {
            Pcm::Float(samples) => samples.len() / 2,
            Pcm::Short(samples) => samples.len() / 2,
        }
    }
    /// Gives the sample at `index` of the interleaved audio.
    fn at(&self, index: usize) -> f64 {
        match self {
            Pcm::Float(samples) => samples[index] as f64,
            Pcm::Short(samples) => samples[index] as f64 / 32767.0,
        }
    }
}

/// One file of the library: its path (relative to the library folder), its name and its length in seconds.
struct LibraryItem {
    path: String,
    name: String,
    seconds: f64,
}

/// The whole state of the rack: the library, the playlists, the current playlist and the carts.
///
/// Why: the API, the player and the store share this one state under one lock.
struct State {
    directory: PathBuf,
    library: Vec<LibraryItem>,
    playlists: BTreeMap<String, Playlist>,
    current: String,
    /// True when the playlists have changes that SAVE did not keep.
    dirty: bool,
    carts: [[Cart; CARTS]; PLAYERS],
    /// MATCH: each cart starts at the target loudness (wbs_fault_detectors::matched). SAVE keeps it.
    match_loudness: bool,
    /// COMPARE of each PL400: its carts play one at a time and at one loudness. It is off at each start of the Tap.
    compare: [bool; PLAYERS],
    error: String,
    /// True when the sample tracks were put in the empty places one time (`stock`). SAVE keeps it.
    stocked: bool,
    /// The address of each file of the playlists. A track whose file is not found is its address, not a path.
    references: wbs_asset_address::References,
}

impl State {
    /// Gives the current playlist. Why: most calls work on it. `load` and `delete` make sure that it exists.
    fn playlist(&self) -> &Playlist {
        &self.playlists[&self.current]
    }
    /// Gives the current playlist for a change, and marks the state dirty. Why: each edit must wait for SAVE.
    fn editable_playlist(&mut self) -> &mut Playlist {
        self.dirty = true;
        self.playlists.get_mut(&self.current).expect("current playlist")
    }
}

/// The state of the rack. The first call reads the library and carts.json (store::load).
static STATE: OnceLock<Mutex<State>> = OnceLock::new();

/// Locks the state, and reads it from the disk on the first call.
///
/// Why: the API and the write loop must see the same state. A poisoned lock still gives the state, so that one panic
/// does not stop the rack.
fn state() -> MutexGuard<'static, State> {
    STATE.get_or_init(|| Mutex::new(store::load())).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_laid_four_a_module() {
        let playlist = Playlist::laid((1..=10).map(|track| format!("t{track}.wav")).collect());
        assert_eq!(playlist.track(0, 0), "t1.wav");
        assert_eq!(playlist.track(1, 3), "t8.wav");
        assert_eq!(playlist.track(2, 1), "t10.wav");
        assert_eq!(playlist.track(2, 2), "");
        assert_eq!(flow_id(7), "wbs-carts-pl400-8");
    }
}
