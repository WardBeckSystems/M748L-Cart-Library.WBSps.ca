// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The AUDIENCE rack: an audience loader, five loop players, two laugh players and two hoots-and-hollers players.
//!
//! The user asked for it (user, 2026-12-23: "in the playback, I would like a bucket called audience. the first module
//! should load the audience and the audience size", "there should be a .sweet.wbs.json file to manage what points to
//! what").
//!
//! - The sounds are the user's own: a folder for each audience under `~/Music/Audience` (or `WBS_AUDIENCE_DIR`).
//! - Each audience folder has `.sweet.wbs.json` (sweetening): which file each key plays, and the audience size. A path
//!   is relative to the audience folder, or absolute. When the file is not there, it is made from the folders `loops`,
//!   `laughs` and `hoots`. `assets` in it has the address of each file, by which a file that moved is found again
//!   (WardBeckSystems/WBSps.ca-Site-building-tools#149).
//! - The size thickens the crowd: each sound plays as 1, 2, 4 or 8 voices, spread in time.
//! - Each player is one stereo 48 kilohertz MXL (Media eXchange Layer) flow `wbs-crowd-<n>`.
//!
//! ```text
//! GET  /api/crowd  {directory, audiences, audience, size, library: [{path, name, seconds}], modules: [{flow, kind, slots}], error}
//! POST /api/crowd  {"audience": name}  {"size": name}  {"play": [module, slot]}  {"assign": [module, slot], "track": path}
//!                  {"rescan": true}
//! ```
//!
//! Why a separate file: the AUDIENCE rack is its own job. It uses the decoder and the library scan of the CARTS rack.

use crate::{decode, store, LibraryItem, SAMPLE_RATE, SAMPLES_PER_SECOND};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use wbs_asset_address::{rename, replace_file, Followed, References, Seeker, ASSETS};
use wbs_mxl::{current_tai_nanoseconds, engine, MxlFlow};

/// The name of the file in each audience folder that says what each key plays.
const SWEET_FILE: &str = ".sweet.wbs.json";
/// The players, in rack order: the name of the kind and the number of keys.
const PLAYERS: [(&str, usize); 9] = [("loop", 1), ("loop", 1), ("loop", 1), ("loop", 1), ("loop", 1), ("laugh", 4), ("laugh", 4), ("hoot", 4), ("hoot", 4)];
/// The kinds of player: the kind, its list in the sweet file (and its folder).
const LISTS: [(&str, &str); 3] = [("loop", "loops"), ("laugh", "laughs"), ("hoot", "hoots")];
/// The audience sizes: the name and the number of voices of each sound.
const SIZES: [(&str, usize); 4] = [("small", 1), ("medium", 2), ("large", 4), ("arena", 8)];
/// The time between two voices of a laugh or a hoot, in frames: 70 milliseconds.
const STAGGER_FRAMES: usize = SAMPLE_RATE as usize * 70 / 1000;

/// One key: its track as the sweet file writes it, its decoded audio, the frames played and its last error.
#[derive(Default)]
struct Slot {
    track: String,
    audio: Option<Arc<Vec<f32>>>,
    position: usize,
    playing: bool,
    error: String,
}

/// The whole state of the rack.
struct State {
    root: PathBuf,
    audiences: Vec<String>,
    audience: String,
    size: usize,
    library: Vec<LibraryItem>,
    slots: Vec<Vec<Slot>>,
    error: String,
    /// The address of each file of the keys. A track whose file is not found is its address, not a path.
    references: References,
}

/// Gives the audience root folder: WBS_AUDIENCE_DIR, else ~/Music/Audience.
fn root_directory() -> PathBuf {
    if let Some(directory) = std::env::var_os("WBS_AUDIENCE_DIR") {
        return PathBuf::from(directory);
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Music").join("Audience")
}

/// Gives the names of the audience folders. With none, it makes "Studio" with its three empty folders.
fn audience_names(root: &Path) -> Vec<String> {
    let read = || -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        names
    };
    if read().is_empty() {
        for (_, list) in LISTS {
            let _ = std::fs::create_dir_all(root.join("Studio").join(list));
        }
    }
    read()
}

/// Gives the sweet file of an audience folder that has none: each list filled from its folder, in order.
fn sweet_from_folders(library: &[LibraryItem]) -> Value {
    let mut sweet = Map::new();
    sweet.insert("size".into(), json!(SIZES[1].0));
    for (kind, list) in LISTS {
        let keys: usize = PLAYERS.iter().filter(|player| player.0 == kind).map(|player| player.1).sum();
        let prefix = format!("{list}/");
        let tracks: Vec<&str> = library.iter().filter(|item| item.path.to_lowercase().starts_with(&prefix)).map(|item| item.path.as_str()).take(keys).collect();
        sweet.insert(list.into(), json!((0..keys).map(|key| tracks.get(key).copied().unwrap_or("")).collect::<Vec<_>>()));
    }
    Value::Object(sweet)
}

/// Gives the slots that the sweet file names, player by player.
fn slots_of(sweet: &Value) -> Vec<Vec<Slot>> {
    let mut used = [0usize; LISTS.len()];
    PLAYERS
        .iter()
        .map(|(kind, keys)| {
            let list_number = LISTS.iter().position(|list| list.0 == *kind).unwrap_or(0);
            (0..*keys)
                .map(|_| {
                    let track = sweet[LISTS[list_number].1][used[list_number]].as_str().unwrap_or("").to_string();
                    used[list_number] += 1;
                    Slot { track, ..Default::default() }
                })
                .collect()
        })
        .collect()
}

impl State {
    fn empty(root: PathBuf) -> State {
        State { root, audiences: Vec::new(), audience: String::new(), size: 1, library: Vec::new(), slots: slots_of(&Value::Null), error: String::new(), references: References::default() }
    }

    fn folder(&self) -> PathBuf {
        self.root.join(&self.audience)
    }

    /// Loads audience `name`: reads its library and its sweet file (and makes the file when it is not there).
    fn load(&mut self, name: &str) {
        self.audience = name.to_string();
        let folder = self.folder();
        self.library = store::scan(&folder);
        self.error.clear();
        let path = folder.join(SWEET_FILE);
        let mut sweet = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(value) => value,
                Err(error) => {
                    // a file with a mistake is kept as it is, for the user to repair
                    self.error = format!("{}: {error}", path.display());
                    Value::Null
                }
            },
            Err(_) => {
                let made = sweet_from_folders(&self.library);
                self.write_file(&path, &made);
                made
            }
        };
        self.size = SIZES.iter().position(|size| Some(size.0) == sweet["size"].as_str()).unwrap_or(1);
        self.references = References::default();
        let mut assets = Map::new();
        let had_addresses = !sweet[ASSETS].is_null();
        let mut opened = sweet.clone();
        for (_, list) in LISTS.iter().filter(|_| sweet.is_object()) {
            let (tracks, addresses) = store::open_list(&mut self.references, &folder, &self.library, &sweet[list], &sweet[ASSETS][list]);
            opened[list] = json!(tracks);
            assets.insert((*list).into(), addresses);
        }
        // A list from before the addresses gets them at once. Nothing else in it changes.
        if !had_addresses && assets.values().any(|addresses| !addresses.is_null()) {
            sweet[ASSETS] = Value::Object(assets);
            self.write_file(&path, &sweet);
        }
        self.slots = slots_of(&opened);
        self.tell_lost();
        let _ = std::fs::write(self.root.join(".current"), name);
    }

    /// Says at each key whose file is not found where it was, and what the catalogue said.
    fn tell_lost(&mut self) {
        for slot in self.slots.iter_mut().flatten().filter(|slot| slot.audio.is_none()) {
            if let Some(problem) = self.references.problem(&slot.track) {
                slot.error = problem;
            }
        }
    }

    /// Gives the keys the new text of each track in `followed`. A key that plays goes on.
    fn rename_tracks(&mut self, followed: &Followed) {
        for slot in self.slots.iter_mut().flatten().filter(|slot| followed.contains_key(&slot.track)) {
            rename(followed, &mut slot.track);
            slot.error.clear();
        }
        self.tell_lost();
    }

    fn write_file(&mut self, path: &Path, sweet: &Value) {
        if let Err(error) = replace_file(path, &serde_json::to_string_pretty(sweet).unwrap_or_default()) {
            self.error = error;
        }
    }

    /// Writes the keys and the size into the sweet file of the audience.
    fn save(&mut self) {
        let (mut sweet, mut assets) = (Map::new(), Map::new());
        sweet.insert("size".into(), json!(SIZES[self.size].0));
        for (kind, list) in LISTS {
            let tracks: Vec<String> = PLAYERS.iter().zip(&self.slots).filter(|(player, _)| player.0 == kind).flat_map(|(_, slots)| slots.iter().map(|slot| slot.track.clone())).collect();
            let (paths, addresses) = self.references.saved(&tracks);
            sweet.insert(list.into(), json!(paths));
            assets.insert(list.into(), addresses);
        }
        sweet.insert(ASSETS.into(), Value::Object(assets));
        let path = self.folder().join(SWEET_FILE);
        self.write_file(&path, &Value::Object(sweet));
    }
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::empty(root_directory()))).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Decodes, outside the state lock, each track that a key names and does not hold yet.
fn decode_missing(state: &mut State) {
    let folder = state.folder();
    let mut wanted: Vec<String> = state.slots.iter().flatten().filter(|slot| !slot.track.is_empty() && slot.audio.is_none() && slot.error.is_empty()).map(|slot| slot.track.clone()).collect();
    wanted.sort();
    wanted.dedup();
    // `join` keeps an absolute path as it is
    let wanted: Vec<(String, decode::Claim)> = wanted.into_iter().filter_map(|track| decode::claim(folder.join(&track)).map(|claim| (track, claim))).collect();
    if wanted.is_empty() {
        return;
    }
    std::thread::Builder::new()
        .name("crowd-decode".into())
        .spawn(move || {
            for (track, claim) in wanted {
                let decoded = decode::decode(claim.path(), SAMPLE_RATE).map(Arc::new);
                let mut state = self::state();
                if state.folder() != folder {
                    return;
                }
                for slot in state.slots.iter_mut().flatten().filter(|slot| slot.track == track) {
                    match &decoded {
                        Ok(audio) => slot.audio = Some(audio.clone()),
                        Err(error) => slot.error = error.clone(),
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
        Some((state.folder(), state.references.clone(), state.slots.iter().flatten().map(|slot| slot.track.clone()).collect()))
    };
    SEEKER.seek("crowd-seek", list, |folder, references, followed| {
        let mut state = state();
        // Another audience was loaded since then.
        if state.folder() != folder {
            return;
        }
        state.references.absorb(references, &followed);
        state.rename_tracks(&followed);
        if !followed.is_empty() {
            state.save();
        }
        decode_missing(&mut state);
    });
}

/// Gives the state of GET /api/crowd.
pub fn status() -> Value {
    let state = state();
    let modules: Vec<Value> = PLAYERS
        .iter()
        .zip(&state.slots)
        .enumerate()
        .map(|(player, ((kind, _), slots))| {
            let slots: Vec<Value> = slots
                .iter()
                .map(|slot| {
                    let frames = slot.audio.as_ref().map_or(0, |audio| audio.len() / 2);
                    let track = state.references.shown(&slot.track);
                    let name = store::name_of(track);
                    let position = if frames == 0 { 0 } else if *kind == "loop" { slot.position % frames } else { slot.position.min(frames) };
                    json!({"track": track, "name": name, "seconds": frames as f64 / SAMPLE_RATE as f64, "position_seconds": position as f64 / SAMPLE_RATE as f64,
                           "playing": slot.playing, "ready": slot.audio.is_some(), "error": slot.error})
                })
                .collect();
            json!({"flow": flow_id(player), "kind": kind, "slots": slots})
        })
        .collect();
    let library: Vec<Value> = state.library.iter().map(|item| json!({"path": item.path, "name": item.name, "seconds": item.seconds})).collect();
    json!({"directory": state.root.display().to_string(), "audiences": state.audiences, "audience": state.audience, "size": SIZES[state.size].0,
           "library": library, "modules": modules, "error": state.error})
}

/// Answers POST /api/crowd with the new state.
pub fn post(body: &Map<String, Value>) -> Result<Value, String> {
    // Before the lock: it reads the head of the file that is picked.
    let folder = state().folder();
    let address = store::picked(&folder, body, "track");
    {
        let mut state = state();
        let place = |key: &str, state: &State| -> Result<(usize, usize), String> {
            let pair = &body[key];
            let (player, slot) = (pair[0].as_u64().ok_or("no player")? as usize, pair[1].as_u64().ok_or("no key")? as usize);
            state.slots.get(player).and_then(|slots| slots.get(slot)).map(|_| (player, slot)).ok_or_else(|| format!("no key {player} {slot}"))
        };
        if let Some(name) = body.get("audience").and_then(Value::as_str) {
            if !state.audiences.iter().any(|audience| audience == name) {
                return Err(format!("no audience {name}"));
            }
            state.load(name);
            seek();
        } else if let Some(name) = body.get("size").and_then(Value::as_str) {
            state.size = SIZES.iter().position(|size| size.0 == name).ok_or_else(|| format!("no size {name}"))?;
            state.save();
        } else if body.contains_key("play") {
            let (player, slot) = place("play", &state)?;
            let slot = &mut state.slots[player][slot];
            slot.playing = !slot.playing && slot.audio.is_some();
            slot.position = 0;
        } else if body.contains_key("assign") {
            let (player, slot) = place("assign", &state)?;
            let track = body.get("track").and_then(Value::as_str).unwrap_or("").to_string();
            if !track.is_empty() {
                if !state.library.iter().any(|item| item.path == track) {
                    return Err(format!("{track} is not in the library"));
                }
                let followed = state.references.pick(&track, address);
                state.rename_tracks(&followed);
            }
            state.slots[player][slot] = Slot { track, ..Default::default() };
            state.save();
        } else if body.contains_key("rescan") {
            state.audiences = audience_names(&state.root);
            let name = if state.audiences.contains(&state.audience) { state.audience.clone() } else { state.audiences.first().cloned().unwrap_or_default() };
            state.load(&name);
            seek();
        }
        decode_missing(&mut state);
    }
    Ok(status())
}

/// Gives the MXL flow id of player `player` (0-based): `wbs-crowd-<player + 1>`.
pub fn flow_id(player: usize) -> String {
    format!("wbs-crowd-{}", player + 1)
}

/// Gives the signal path of an audience flow (`wbs_plugin::path`).
pub fn hop(flow: &str) -> Option<wbs_plugin::path::Hop> {
    let number: usize = flow.strip_prefix("wbs-crowd-")?.parse().ok()?;
    let (kind, _) = PLAYERS.get(number.checked_sub(1)?)?;
    let audience = state().audience.clone();
    Some(wbs_plugin::path::Hop::new().origin(format!("audience: {audience}")).step(format!("AUDIENCE {kind} player #{number}: its keys summed, files of the user, stereo 48 kHz")))
}

/// Adds the voices of one key into the block. Gives false when a laugh or a hoot is at its end.
fn mix_slot(slot: &mut Slot, looping: bool, voices: usize, left: &mut [f64], right: &mut [f64]) -> bool {
    let Some(audio) = slot.audio.clone() else { return true };
    let length = audio.len() / 2;
    if length == 0 {
        return false;
    }
    let gain = 1.0 / (voices as f64).sqrt();
    for frame in 0..left.len() {
        for voice in 0..voices {
            let place = if looping {
                (slot.position + voice * length / voices) % length
            } else {
                match slot.position.checked_sub(voice * STAGGER_FRAMES) {
                    Some(place) if place < length => place,
                    _ => continue,
                }
            };
            left[frame] += audio[place * 2] as f64 * gain;
            right[frame] += audio[place * 2 + 1] as f64 * gain;
        }
        slot.position += 1;
    }
    looping || slot.position < length + (voices - 1) * STAGGER_FRAMES
}

/// Loads the last audience and writes the nine flows for ever.
fn run() {
    {
        let mut state = state();
        state.audiences = audience_names(&state.root);
        let last = std::fs::read_to_string(state.root.join(".current")).unwrap_or_default();
        let name = if state.audiences.iter().any(|audience| *audience == last.trim()) { last.trim().to_string() } else { state.audiences.first().cloned().unwrap_or_default() };
        state.load(&name);
        decode_missing(&mut state);
        seek();
    }
    let mxl_engine = engine();
    let flows: Vec<Arc<MxlFlow>> = (0..PLAYERS.len())
        .map(|player| {
            let flow = Arc::new(MxlFlow::new(&mxl_engine.shared_memory_base_folder(), &mxl_engine.domain_id(), &flow_id(player), &format!("AUDIENCE {}", player + 1), SAMPLE_RATE, 2, SAMPLES_PER_SECOND as usize * 2, 256, "generator"));
            flow.ensure_open();
            wbs_mxl::register_flow(flow.clone());
            flow
        })
        .collect();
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
        let mut outputs: Vec<[Vec<f64>; 2]> = (0..PLAYERS.len()).map(|_| [vec![0.0; frames], vec![0.0; frames]]).collect();
        let playing;
        {
            let mut state = state();
            let voices = SIZES[state.size].1;
            for ((slots, output), (kind, _)) in state.slots.iter_mut().zip(outputs.iter_mut()).zip(PLAYERS) {
                let [left, right] = output;
                for slot in slots.iter_mut().filter(|slot| slot.playing) {
                    slot.playing = mix_slot(slot, kind == "loop", voices, left, right);
                }
            }
            playing = state.slots.iter().flatten().any(|slot| slot.playing);
        }
        for (flow, output) in flows.iter().zip(outputs) {
            wbs_mxl::write_planar_at(flow, cursor, &output);
        }
        cursor += frames as u64;
        std::thread::sleep(Duration::from_millis(if playing { 5 } else { 20 }));
    }
}

/// Starts the rack 3 seconds after the Tap, when the MXL engine is up.
pub fn start() {
    wbs_plugin::spawn_named("crowd", || {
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
            let asked = json!({"assign": [0, 0], "track": track});
            assert!(post(asked.as_object().unwrap()).unwrap_err().contains("not in the library"));
        }
        assert_eq!(state().slots[0][0].track, "");
    }

    #[test]
    fn a_sweet_file_fills_the_keys_in_order() {
        let slots = slots_of(&json!({"loops": ["a.wav", "b.wav"], "laughs": ["", "", "", "", "c.wav"], "hoots": ["d.wav"]}));
        assert_eq!((slots[0][0].track.as_str(), slots[1][0].track.as_str()), ("a.wav", "b.wav"));
        assert_eq!(slots[6][0].track, "c.wav");
        assert_eq!(slots[7][0].track, "d.wav");
    }

    #[test]
    fn a_new_audience_folder_gets_its_sweet_file() {
        let root = std::env::temp_dir().join(format!("wbs-crowd-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(audience_names(&root), ["Studio"]);
        std::fs::write(root.join("Studio/laughs/giggle.wav"), b"").unwrap();
        let mut state = State::empty(root.clone());
        state.load("Studio");
        assert_eq!(state.slots[5][0].track, "laughs/giggle.wav");
        let sweet: Value = serde_json::from_str(&std::fs::read_to_string(root.join("Studio").join(SWEET_FILE)).unwrap()).unwrap();
        assert_eq!((sweet["size"].as_str(), sweet["laughs"][0].as_str()), (Some("medium"), Some("laughs/giggle.wav")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The same folder on another computer, or after somebody tidied it (WardBeckSystems/WBSps.ca-Site-building-tools#149).
    #[test]
    fn a_key_follows_its_file_and_an_old_sweet_file_loads() {
        const TAKE: &str = "019b7212-0000-7000-8000-000000000001";
        let root = std::env::temp_dir().join(format!("wbs-crowd-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        audience_names(&root);
        let (folder, path) = (root.join("Studio"), root.join("Studio").join(SWEET_FILE));
        std::fs::write(folder.join("laughs/giggle.wav"), store::tests::wave(Some(TAKE))).unwrap();
        std::fs::write(folder.join("hoots/plain.wav"), store::tests::wave(None)).unwrap();
        let old = json!({"size": "large", "loops": ["", ""], "laughs": ["laughs/giggle.wav"], "hoots": ["hoots/plain.wav"], "mine": 1});
        std::fs::write(&path, old.to_string()).unwrap();
        let read = || serde_json::from_str::<Value>(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut state = State::empty(root.clone());
        state.load("Studio");
        assert_eq!((state.slots[5][0].track.as_str(), state.slots[7][0].track.as_str()), ("laughs/giggle.wav", "hoots/plain.wav"));
        let mut expected = old.clone();
        expected["assets"] = json!({"loops": null, "laughs": [{"track": "laughs/giggle.wav", "address": format!("urn:uuid:{TAKE}")}], "hoots": null});
        assert_eq!(read(), expected, "only the addresses are new");
        std::fs::rename(folder.join("laughs/giggle.wav"), folder.join("laughs/new.wav")).unwrap();
        state.load("Studio");
        assert_eq!(state.slots[5][0].track, "laughs/new.wav");
        state.save();
        assert_eq!((&read()["laughs"][0], &read()["hoots"][0]), (&json!("laughs/new.wav"), &json!("hoots/plain.wav")), "as an older Tap reads it");
        // Another file at its place is not played, and the key keeps what it means.
        std::fs::write(folder.join("laughs/new.wav"), store::tests::wave(None)).unwrap();
        state.load("Studio");
        assert!(state.slots[5][0].error.contains("another one: pick it again"), "{}", state.slots[5][0].error);
        state.save();
        assert_eq!(read()["assets"]["laughs"][0], json!({"track": "laughs/new.wav", "address": format!("urn:uuid:{TAKE}")}));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_laugh_ends_after_its_last_voice() {
        let mut slot = Slot { audio: Some(Arc::new(vec![1.0; 20])), playing: true, ..Default::default() };
        let (mut left, mut right) = (vec![0.0; 10], vec![0.0; 10]);
        assert!(!mix_slot(&mut slot, false, 1, &mut left, &mut right));
        assert_eq!(left[9], 1.0);
    }
}
