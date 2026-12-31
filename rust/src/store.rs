// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The disk side of the CARTS rack: the library folder, its scan, and the playlists in carts.json.
//!
//! Why a separate file: the files on the disk are one job. The API (Application Programming Interface) and the player use the
//! state only in memory.
//! Used by: lib.rs (`state`, `library_dir`), api.rs (`save`, `scan`).

use crate::{decode, LibraryItem, Playlist, Stamp, State};
use serde_json::{json, Map, Value};
use wbs_asset_address::{rename, replace_file, Address, Followed, References, Seeker, ASSETS};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Gives the library folder: WBS_CARTS_DIR, else ~/Music/Carts.
///
/// Why: the user puts the cart files in one folder. WBS_CARTS_DIR lets a test or a second install use another one.
pub fn library_directory() -> PathBuf {
    if let Some(directory) = std::env::var_os("WBS_CARTS_DIR") {
        return PathBuf::from(directory);
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Music").join("Carts")
}

/// Gives the path of carts.json, next to the log of the Tap. Why: the playlists stay with the other Tap state.
fn save_path() -> PathBuf {
    wbs_log::log_path().with_file_name("carts.json")
}

/// Gives the size and the time of the last change of the file at `path`. None: there is no such file.
pub(crate) fn stamp(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file).map(|metadata| (metadata.len(), metadata.modified().ok()))
}

/// Lists each audio file in `directory` and its subfolders, sorted by path (case ignored). Makes `directory` if it is not there.
///
/// Why: the LIBRARY shows these files. It opens each file to read its length, so call it without the state lock.
pub(crate) fn scan(directory: &Path) -> Vec<LibraryItem> {
    /// Adds the audio files under `folder` to `out`, with paths relative to `root`.
    fn walk(root: &Path, folder: &Path, out: &mut Vec<LibraryItem>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| decode::EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())) {
                let relative = path.strip_prefix(root).unwrap_or(&path).components().map(|component| component.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                let name = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
                out.push(LibraryItem { seconds: decode::seconds(&path), path: relative, name });
            }
        }
    }
    let _ = std::fs::create_dir_all(directory);
    let mut out = Vec::new();
    walk(directory, directory, &mut out);
    out.sort_by(|first, second| first.path.to_lowercase().cmp(&second.path.to_lowercase()));
    out
}

/// Makes a playlist of `tracks` with the offsets and the LOOP keys of `saved_playlist`.
fn playlist_of(saved_playlist: &Value, tracks: Vec<String>) -> Playlist {
    let mut playlist = Playlist::laid(tracks);
    for (kept, offset) in playlist.offsets.iter_mut().zip(saved_playlist["offsets"].as_array().into_iter().flatten()) {
        *kept = offset.as_u64().unwrap_or(0) as usize;
    }
    for (kept, row) in playlist.loops.iter_mut().zip(saved_playlist["loops"].as_array().into_iter().flatten()) {
        for (loop_key, is_on) in kept.iter_mut().zip(row.as_array().into_iter().flatten()) {
            *loop_key = is_on.as_bool().unwrap_or(false);
        }
    }
    playlist
}

/// Reads the library and carts.json into a new state. With no saved playlist, it makes "CARTS 1" from the whole
/// library.
///
/// Why: the first call of `state()` needs the state as the user left it.
pub(crate) fn load() -> State {
    load_from(library_directory(), &save_path())
}

/// Reads the library in `directory` and the playlists in the file `path`.
///
/// A list that an older Tap saved has only paths. Then the address of each file is put beside them at once, and nothing
/// else in the file changes: so the files are found again when they move before the next SAVE.
pub(crate) fn load_from(directory: PathBuf, path: &Path) -> State {
    let library = scan(&directory);
    let mut saved = std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).unwrap_or(Value::Null);
    let mut playlists = BTreeMap::new();
    let mut references = References::default();
    let mut has_new_addresses = false;
    for (name, saved_playlist) in saved.get_mut("playlists").and_then(Value::as_object_mut).into_iter().flatten() {
        let paths: Vec<String> = saved_playlist["tracks"].as_array().into_iter().flatten().map(|track| track.as_str().unwrap_or("").to_string()).collect();
        let tracks = references.load(&directory, &paths, &saved_playlist[ASSETS], library.iter().map(|item| item.path.as_str()));
        if let Some(fields) = saved_playlist.as_object_mut().filter(|fields| !fields.contains_key(ASSETS)) {
            let assets = references.saved(&tracks).1;
            if !assets.is_null() {
                fields.insert(ASSETS.into(), assets);
                has_new_addresses = true;
            }
        }
        playlists.insert(name.clone(), playlist_of(saved_playlist, tracks));
    }
    if has_new_addresses {
        if let Err(error) = replace_file(path, &saved.to_string()) {
            wbs_log::warn("carts", &error);
        }
    }
    if playlists.is_empty() {
        // The first playlist: the whole library, in order.
        let paths: Vec<String> = library.iter().map(|item| item.path.clone()).collect();
        playlists.insert("CARTS 1".into(), Playlist::laid(references.open(&directory, &paths, &Value::Null)));
    }
    let current = saved.get("current").and_then(Value::as_str).filter(|current| playlists.contains_key(*current)).map(String::from).unwrap_or_else(|| playlists.keys().next().cloned().unwrap_or_default());
    let match_loudness = saved.get("match").and_then(Value::as_bool).unwrap_or(false);
    let stocked = saved.get("stocked").and_then(Value::as_bool).unwrap_or(false);
    State { directory, library, playlists, current, dirty: false, carts: Default::default(), match_loudness, compare: Default::default(), error: String::new(), stocked, references }
}

/// The text of carts.json. Each playlist has its paths, as an older Tap reads them, and the address of each file beside them.
pub(crate) fn text_of(state: &State) -> String {
    let playlists: Map<String, Value> = state
        .playlists
        .iter()
        .map(|(name, playlist)| {
            let (paths, assets) = state.references.saved(&playlist.tracks);
            (name.clone(), json!({"tracks": paths, "offsets": playlist.offsets, "loops": playlist.loops, ASSETS: assets}))
        })
        .collect();
    json!({"current": state.current, "playlists": playlists, "match": state.match_loudness, "stocked": state.stocked}).to_string()
}

/// Writes the current playlist name, all the playlists and MATCH to carts.json, and clears `dirty`.
///
/// Why: SAVE, SAVE AS, DELETE and a playlist pick must stay after a restart of the Tap.
pub(crate) fn save(state: &mut State) -> Result<(), String> {
    let path = save_path();
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    replace_file(&path, &text_of(state))?;
    state.dirty = false;
    wbs_log::information("carts", &format!("playlists saved ({})", path.display()));
    Ok(())
}

impl State {
    /// Makes a state with no library and one empty playlist. It reads nothing from the disk.
    ///
    /// Why: `devices()` must answer fast before the first scan of the library.
    pub(crate) fn empty() -> State {
        let mut playlists = BTreeMap::new();
        playlists.insert("CARTS 1".to_string(), Playlist::laid(Vec::new()));
        State { directory: PathBuf::new(), library: Vec::new(), playlists, current: "CARTS 1".into(), dirty: false, carts: Default::default(), match_loudness: false, compare: Default::default(), error: String::new(), stocked: false, references: References::default() }
    }
}

/// Gives every track of the playlists, each one once.
pub(crate) fn tracks(state: &State) -> Vec<String> {
    let tracks: BTreeSet<&String> = state.playlists.values().flat_map(|playlist| &playlist.tracks).filter(|track| !track.is_empty()).collect();
    tracks.into_iter().cloned().collect()
}

/// Takes back a copy of the references that looked for the files: the files in `followed` moved, or are not found. A cart
/// that plays goes on.
pub(crate) fn follow(state: &mut State, references: References, followed: &Followed) {
    state.references.absorb(references, followed);
    rename_tracks(state, followed);
}

/// Gives the playlists, the carts and the cache the new text of each track in `followed`.
pub(crate) fn rename_tracks(state: &mut State, followed: &Followed) {
    let tracks = state.playlists.values_mut().flat_map(|playlist| &mut playlist.tracks).chain(state.carts.iter_mut().flatten().map(|cart| &mut cart.track));
    tracks.for_each(|track| rename(followed, track));
    crate::player::rename_cache(followed);
}

/// Asks the asset catalogue, on a thread of its own, for the files that are not in the library any more.
pub(crate) fn seek() {
    static SEEKER: Seeker = Seeker::new();
    let list = || {
        let state = crate::state();
        Some((state.directory.clone(), state.references.clone(), tracks(&state)))
    };
    SEEKER.seek("carts-seek", list, |_, references, followed| {
        let mut state = crate::state();
        follow(&mut state, references, &followed);
        crate::player::lay(&mut state);
    });
}

/// Opens one list of a sweet file: `saved` has its paths, and `assets` is what stood beside them. Gives the tracks, and the
/// addresses as the file should have them now.
pub(crate) fn open_list(references: &mut References, folder: &Path, library: &[LibraryItem], saved: &Value, assets: &Value) -> (Vec<String>, Value) {
    let paths: Vec<String> = saved.as_array().into_iter().flatten().map(|track| track.as_str().unwrap_or("").to_string()).collect();
    let tracks = references.load(folder, &paths, assets, library.iter().map(|item| item.path.as_str()));
    let assets = references.saved(&tracks).1;
    (tracks, assets)
}

/// Gives the name of the file at `path` without its ending.
pub(crate) fn name_of(path: &str) -> String {
    Path::new(path).file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Gives the address of the file that a request names in `key`. It reads the disk: call it without the state lock.
pub(crate) fn picked(directory: &Path, body: &Map<String, Value>, key: &str) -> Option<Address> {
    let track = body.get(key).and_then(Value::as_str).filter(|track| !track.is_empty())?;
    wbs_asset_address::identity_of(&directory.join(track)).filter(|identity| !identity.is_quarantined).map(|identity| identity.address)
}

#[cfg(test)]
#[path = "store_tests.rs"]
pub(crate) mod tests;
