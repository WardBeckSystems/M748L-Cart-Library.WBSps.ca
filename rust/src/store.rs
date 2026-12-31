// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The disk side of the CARTS rack: the library folder, its scan, and the playlists in carts.json.
//!
//! Why a separate file: the files on the disk are one job. The API (Application Programming Interface) and the player use the
//! state only in memory.
//! Used by: lib.rs (`state`, `library_dir`), api.rs (`save`, `scan`).

use crate::{decode, LibraryItem, Playlist, Stamp, State, CARTS, PLAYERS};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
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

/// Reads the library and carts.json into a new state. With no saved playlist, it makes "CARTS 1" from the whole
/// library.
///
/// Why: the first call of `state()` needs the state as the user left it.
pub(crate) fn load() -> State {
    let directory = library_directory();
    let library = scan(&directory);
    let saved = std::fs::read_to_string(save_path()).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).unwrap_or(Value::Null);
    let mut playlists = BTreeMap::new();
    if let Some(saved_playlists) = saved.get("playlists").and_then(Value::as_object) {
        for (name, saved_playlist) in saved_playlists {
            let tracks = saved_playlist.get("tracks").and_then(Value::as_array).map(|array| array.iter().map(|track| track.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
            let mut playlist = Playlist::laid(tracks);
            if let Some(offsets) = saved_playlist.get("offsets").and_then(Value::as_array) {
                for (player, offset) in offsets.iter().enumerate().take(PLAYERS) {
                    playlist.offsets[player] = offset.as_u64().unwrap_or(0) as usize;
                }
            }
            if let Some(loops) = saved_playlist.get("loops").and_then(Value::as_array) {
                for (player, row) in loops.iter().enumerate().take(PLAYERS) {
                    for (cart, loop_key) in row.as_array().into_iter().flatten().enumerate().take(CARTS) {
                        playlist.loops[player][cart] = loop_key.as_bool().unwrap_or(false);
                    }
                }
            }
            playlists.insert(name.clone(), playlist);
        }
    }
    if playlists.is_empty() {
        // The first playlist: the whole library, in order.
        playlists.insert("CARTS 1".into(), Playlist::laid(library.iter().map(|item| item.path.clone()).collect()));
    }
    let current = saved.get("current").and_then(Value::as_str).filter(|current| playlists.contains_key(*current)).map(String::from).unwrap_or_else(|| playlists.keys().next().cloned().unwrap_or_default());
    let match_loudness = saved.get("match").and_then(Value::as_bool).unwrap_or(false);
    let stocked = saved.get("stocked").and_then(Value::as_bool).unwrap_or(false);
    State { directory, library, playlists, current, dirty: false, carts: Default::default(), match_loudness, compare: Default::default(), error: String::new(), stocked }
}

/// Writes the current playlist name, all the playlists and MATCH to carts.json, and clears `dirty`.
///
/// Why: SAVE, SAVE AS, DELETE and a playlist pick must stay after a restart of the Tap.
pub(crate) fn save(state: &mut State) -> Result<(), String> {
    let playlists: Map<String, Value> = state
        .playlists
        .iter()
        .map(|(name, playlist)| (name.clone(), json!({"tracks": playlist.tracks, "offsets": playlist.offsets, "loops": playlist.loops})))
        .collect();
    let path = save_path();
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    std::fs::write(&path, json!({"current": state.current, "playlists": playlists, "match": state.match_loudness, "stocked": state.stocked}).to_string()).map_err(|error| format!("{}: {error}", path.display()))?;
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
        State { directory: PathBuf::new(), library: Vec::new(), playlists, current: "CARTS 1".into(), dirty: false, carts: Default::default(), match_loudness: false, compare: Default::default(), error: String::new(), stocked: false }
    }
}
