// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The API (Application Programming Interface) of the CARTS rack: GET and POST /api/carts, and the devices list (GET /api/plugins).
//!
//! The `log` key of a POST goes to log_player.rs.
//!
//! Why a separate file: the API reads and changes the state, but does not play audio or touch the disk itself.
//! Used by: lib.rs (re-exports `status`, `post`, `devices`), plugin.rs.

use crate::player::{drop_changed, lay, stamps, STARTED};
use crate::store::{follow, picked, rename_tracks, save, scan, seek, tracks};
use crate::{flow_id, state, State, CARTS, PLAYERS, SAMPLES_PER_SECOND, STATE};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::atomic::Ordering;
use wbs_asset_address::Address;

/// Gives the state for GET /api/carts.
///
/// Why: the LIBRARY and PL400 faces of the XTM (Ward-Beck XTM console) draw from this answer, and each POST answers with it.
pub fn status() -> Value {
    let samples = wbs_samples::tracks();
    let mut state = state();
    if !state.stocked && !samples.is_empty() {
        stock(&mut state, &samples);
        lay(&mut state);
    }
    let playlist = state.playlist();
    let references = &state.references;
    // A track whose file is not found is shown with the path that it had, and its `error` says so.
    let name_of = |track: &str| {
        let path = references.shown(track);
        let known = state.library.iter().find(|item| item.path == path).map(|item| item.name.clone()).or_else(|| samples.iter().find(|track| track.path == path).map(|track| track.name.clone()));
        known.unwrap_or_else(|| Path::new(path).file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default())
    };
    // the files of the user, then the sample tracks that no file of the user takes the place of
    let library: Vec<Value> = state.library.iter().map(|item| json!({"path": item.path, "name": item.name, "secs": item.seconds}))
        .chain(samples.iter().filter(|track| !state.library.iter().any(|item| item.path == track.path)).map(|track| json!({"path": track.path, "name": track.name, "secs": 0.0})))
        .collect();
    let seconds_of = |path: &str| state.library.iter().find(|item| item.path == path).map(|item| item.seconds).unwrap_or(0.0);
    let modules: Vec<Value> = (0..PLAYERS)
        .map(|player| {
            let carts: Vec<Value> = (0..CARTS)
                .map(|cart| {
                    let cart_state = &state.carts[player][cart];
                    let seconds = cart_state.audio.as_ref().map(|audio| audio.samples.frames() as f64 / SAMPLES_PER_SECOND as f64).unwrap_or_else(|| seconds_of(&cart_state.track));
                    let levels = cart_state.audio.as_ref().and_then(|audio| audio.levels.get()?.as_ref().ok());
                    json!({
                        "track": references.shown(&cart_state.track), "name": if cart_state.track.is_empty() { String::new() } else { name_of(&cart_state.track) },
                        "secs": seconds, "pos_s": cart_state.position as f64 / SAMPLES_PER_SECOND as f64, "playing": cart_state.playing, "loop": playlist.loops[player][cart],
                        "ready": cart_state.audio.is_some(), "error": cart_state.error, "starts_at": cart_state.starts_at,
                        "lufs": levels.map(|levels| levels.loudness), "true_peak_dbtp": levels.map(|levels| levels.true_peak), "matching": state.matching(player, cart).describe(),
                    })
                })
                .collect();
            json!({"flow": flow_id(player), "offset": playlist.offsets[player], "compare": state.compare[player], "carts": carts})
        })
        .collect();
    json!({
        "running": STARTED.load(Ordering::Acquire),
        "dir": state.directory.to_string_lossy(),
        "library": library,
        "samples": wbs_samples::status(),
        "playlists": state.playlists.keys().collect::<Vec<_>>(),
        "current": state.current,
        "dirty": state.dirty,
        "tracks": playlist.tracks.iter().map(|track| references.shown(track)).collect::<Vec<_>>(),
        "modules": modules,
        "match": state.match_loudness,
        "error": state.error,
        "log": crate::log_player::status(),
    })
}

/// Gives the devices of the rack (GET /api/plugins): the library, then PL400 1 … 8.
///
/// Why: the Tap lists each device of each plugin. The call is fast: it reads the state as it is, under its lock.
/// Before the first read of the library, it does not scan; it lists each device as idle.
pub fn devices() -> Vec<wbs_plugin::Device> {
    let running = STARTED.load(Ordering::Acquire);
    match STATE.get() {
        Some(mutex) => devices_of(&mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner()), running),
        None => devices_of(&State::empty(), false),
    }
}

/// Makes the devices list from state `state`. Why: `devices` and the test use it.
fn devices_of(state: &State, running: bool) -> Vec<wbs_plugin::Device> {
    use wbs_plugin::Device;
    let mut devices = vec![Device {
        id: "library".into(),
        label: "M748L CART LIBRARY".into(),
        kind: "library".into(),
        on: running,
        endpoints: vec!["/api/carts".into()],
        extra: json!({"dir": state.directory.to_string_lossy(), "tracks": state.library.len(), "playlist": state.current, "playlists": state.playlists.len()}),
        ..Default::default()
    }];
    for player in 0..PLAYERS {
        let carts = &state.carts[player];
        let loaded = carts.iter().filter(|cart| !cart.track.is_empty()).count();
        let playing: Vec<usize> = (0..CARTS).filter(|&cart| carts[cart].playing).map(|cart| cart + 1).collect();
        devices.push(Device {
            id: format!("pl400-{}", player + 1),
            label: format!("PL400 {}", player + 1),
            kind: "player".into(),
            on: running && !playing.is_empty(),
            writes: vec![flow_id(player)],
            endpoints: vec![format!("/api/carts#pl400-{}", player + 1)],
            extra: json!({"loaded": loaded, "playing": playing, "tracks": carts.iter().map(|cart| state.references.shown(&cart.track)).collect::<Vec<_>>()}),
            ..Default::default()
        });
    }
    devices
}

/// Puts the sample tracks in the current playlist, one time: each empty place takes the next track that the playlist
/// does not hold, the rest go at the end, and every cart gets one (the list starts again when it is shorter). A place
/// that holds a track of the user stays. The change is not saved: SAVE keeps it.
fn stock(state: &mut State, samples: &[wbs_samples::Track]) {
    state.stocked = true;
    let Some(playlist) = state.playlists.get_mut(&state.current) else { return };
    let mut waiting: std::collections::VecDeque<String> = samples.iter().map(|sample| sample.path.clone()).filter(|path| !playlist.tracks.contains(path)).collect();
    let mut again = samples.iter().map(|sample| sample.path.clone()).cycle();
    let places = playlist.tracks.len().max(PLAYERS * CARTS);
    for place in 0..places {
        if place >= playlist.tracks.len() {
            playlist.tracks.push(String::new());
        }
        if playlist.tracks[place].is_empty() {
            playlist.tracks[place] = waiting.pop_front().or_else(|| again.next()).unwrap_or_default();
        }
    }
    playlist.tracks.extend(waiting);
}

/// Notes the address of the file that a person picks. The other places of the playlists keep the file that they mean.
fn pick(state: &mut State, track: &str, address: Option<Address>) {
    if track.is_empty() {
        return;
    }
    let followed = state.references.pick(track, address);
    rename_tracks(state, &followed);
}

/// Tells if `track` is a file of the library or a sample track.
fn in_library(state: &State, track: &str) -> bool {
    state.library.iter().any(|item| item.path == track) || wbs_samples::tracks().iter().any(|sample| sample.path == track)
}

/// Reads the number of a PL400 and checks its range. Why: the screw and COMPARE name a module this way.
fn player_of(value: &Value) -> Result<usize, String> {
    let player = value.as_u64().ok_or("a module")? as usize;
    if player < PLAYERS { Ok(player) } else { Err(format!("no PL400 {player}")) }
}

/// Reads a `[module, cart]` pair and checks its range. Why: play, loop and assign name a cart this way.
fn player_and_cart(value: &Value) -> Result<(usize, usize), String> {
    let pair = value.as_array().filter(|array| array.len() == 2).ok_or("[module, cart]")?;
    let player = pair[0].as_u64().ok_or("module")? as usize;
    let cart = pair[1].as_u64().ok_or("cart")? as usize;
    if player >= PLAYERS || cart >= CARTS {
        return Err(format!("no cart [{player}, {cart}]: modules 0-{}, carts 0-{}", PLAYERS - 1, CARTS - 1));
    }
    Ok((player, cart))
}

/// Gives a playlist name: trimmed, upper case, at most 16 characters. Why: the red screen shows 16 characters.
fn clean_name(value: &Value) -> Result<String, String> {
    let name = value.as_str().ok_or("a name")?.trim().to_uppercase();
    if name.is_empty() {
        return Err("a name".into());
    }
    Ok(name.chars().take(16).collect())
}

/// Does one POST /api/carts: each key of the body that it knows, in a fixed order. Gives the new state, or the
/// first error.
///
/// Why: each key and pick on the LIBRARY and PL400 faces comes here. A playlist pick, SAVE AS and DELETE save at once;
/// other edits wait for SAVE.
pub fn post(body: &Map<String, Value>) -> Result<Value, String> {
    // the page shows the CARTS rack, or RESCAN: fetch the sample tracks, and try again the carts that did not get theirs
    if body.get("samples").or_else(|| body.get("rescan")).and_then(Value::as_bool) == Some(true) {
        wbs_samples::request();
        let mut state = state();
        if state.carts.iter().flatten().any(|cart| !cart.error.is_empty() && wbs_samples::is_sample(&cart.track)) {
            lay(&mut state);
        }
    }
    if let Some(request) = body.get("log") {
        let directory = state().directory.clone();
        crate::log_player::post(request, &directory)?;
    }
    // Before the lock: it reads the head of the file that is picked.
    let mut addresses = {
        let directory = state().directory.clone();
        ["track", "add"].map(|key| picked(&directory, body, key))
    };
    {
        let mut state = state();
        // first, so that one body can set MATCH and start a cart
        if let Some(value) = body.get("match") {
            state.match_loudness = match value.as_str() {
                Some("toggle") => !state.match_loudness,
                _ => value.as_bool().ok_or("match: true, false or \"toggle\"")?,
            };
            state.dirty = true;
        }
        if let Some(value) = body.get("compare") {
            state.push_compare(player_of(value)?);
        }
        if let Some(value) = body.get("play") {
            let (player, cart) = player_and_cart(value)?;
            match body.get("at") {
                Some(sample) => state.start_at(player, cart, sample.as_u64().ok_or("at: a sample of the media clock")?)?,
                None => state.push_play(player, cart)?,
            }
        }
        if let Some(value) = body.get("loop") {
            let (player, cart) = player_and_cart(value)?;
            let loop_key = &mut state.editable_playlist().loops[player][cart];
            *loop_key = !*loop_key;
        }
        if let Some(value) = body.get("screw") {
            let player = player_of(value)?;
            let track_count = state.playlist().tracks.len();
            let playlist = state.editable_playlist();
            playlist.offsets[player] += CARTS;
            if playlist.offsets[player] >= track_count {
                playlist.offsets[player] = 0;
            }
            lay(&mut state);
        }
        if let Some(value) = body.get("assign") {
            let (player, cart) = player_and_cart(value)?;
            let track = body.get("track").and_then(Value::as_str).ok_or("track: a library path (\"\" empties the cart)")?.to_string();
            if !track.is_empty() && !in_library(&state, &track) {
                return Err(format!("{track} is not in the library"));
            }
            pick(&mut state, &track, addresses[0].take());
            let playlist = state.editable_playlist();
            let place = playlist.offsets[player] + cart;
            if playlist.tracks.len() <= place {
                playlist.tracks.resize(place + 1, String::new());
            }
            playlist.tracks[place] = track;
            while playlist.tracks.last().is_some_and(String::is_empty) {
                playlist.tracks.pop();
            }
            lay(&mut state);
        }
        if let Some(value) = body.get("add") {
            let track = value.as_str().ok_or("add: a library path")?.to_string();
            if !in_library(&state, &track) {
                return Err(format!("{track} is not in the library"));
            }
            pick(&mut state, &track, addresses[1].take());
            state.editable_playlist().tracks.push(track);
            lay(&mut state);
        }
        if let Some(value) = body.get("remove") {
            let place = value.as_u64().ok_or("remove: a place in the playlist")? as usize;
            if place >= state.playlist().tracks.len() {
                return Err(format!("the playlist has no track {}", place + 1));
            }
            state.editable_playlist().tracks.remove(place);
            lay(&mut state);
        }
        if let Some(value) = body.get("move") {
            let pair = value.as_array().filter(|array| array.len() == 2).ok_or("move: [place, -1 | 1]")?;
            let place = pair[0].as_u64().ok_or("move: place")? as usize;
            let other_place = place as i64 + pair[1].as_i64().ok_or("move: -1 | 1")?.signum();
            let track_count = state.playlist().tracks.len();
            if place < track_count && other_place >= 0 && (other_place as usize) < track_count {
                state.editable_playlist().tracks.swap(place, other_place as usize);
                lay(&mut state);
            }
        }
        if let Some(value) = body.get("select") {
            let name = value.as_str().ok_or("select: a playlist")?;
            if !state.playlists.contains_key(name) {
                return Err(format!("no playlist {name}"));
            }
            state.current = name.to_string();
            state.carts.iter_mut().flatten().for_each(crate::Cart::halt);
            lay(&mut state);
            save(&mut state)?; // This keeps the pick. The edits of the playlists still wait for SAVE.
        }
        if let Some(value) = body.get("save_as") {
            let name = clean_name(value)?;
            let playlist = state.playlist().clone();
            state.playlists.insert(name.clone(), playlist);
            state.current = name;
            save(&mut state)?;
        }
        if let Some(value) = body.get("delete") {
            let name = value.as_str().ok_or("delete: a playlist")?.to_string();
            if state.playlists.len() < 2 {
                return Err("the last playlist stays".into());
            }
            if state.playlists.remove(&name).is_none() {
                return Err(format!("no playlist {name}"));
            }
            if state.current == name {
                state.current = state.playlists.keys().next().cloned().unwrap_or_default();
                state.carts.iter_mut().flatten().for_each(crate::Cart::halt);
                lay(&mut state);
            }
            save(&mut state)?;
        }
        if body.get("save").and_then(Value::as_bool) == Some(true) {
            save(&mut state)?;
        }
        if body.get("rescan").and_then(Value::as_bool) == Some(true) {
            let (directory, mut references, tracks) = (state.directory.clone(), state.references.clone(), tracks(&state));
            drop(state);
            // outside the lock, because these read the disk
            let library = scan(&directory);
            let followed = references.follow(&directory, library.iter().map(|item| item.path.as_str()), tracks.iter().map(String::as_str));
            let files = stamps(&directory, tracks.iter().map(|track| followed.get(track).unwrap_or(track).clone()).collect());
            let mut state = crate::state();
            follow(&mut state, references, &followed);
            drop_changed(&mut state, &files);
            state.library = library;
            lay(&mut state);
            seek();
        }
    }
    Ok(status())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_is_set_and_toggled() {
        let ask = |value: Value| post(json!({"match": value}).as_object().unwrap());
        assert_eq!(ask(json!(true)).unwrap()["match"], true);
        assert_eq!(ask(json!("toggle")).unwrap()["match"], false);
        assert!(ask(json!("yes")).is_err());
    }

    #[test]
    fn compare_is_a_key_of_each_player() {
        let ask = |value: Value| post(json!({"compare": value}).as_object().unwrap());
        assert_eq!(ask(json!(3)).unwrap()["modules"][3]["compare"], true);
        assert_eq!(ask(json!(3)).unwrap()["modules"][3]["compare"], false);
        assert!(ask(json!(PLAYERS)).is_err());
    }

    #[test]
    fn stock_fills_the_empty_places_and_keeps_the_tracks_of_the_user() {
        let list: String = (1..=18).map(|number| format!(r#"{{"title":"{number}","file":"tracks/{number}.mp3"}}"#)).collect::<Vec<_>>().join(",");
        let samples = wbs_samples::read_list(&format!(r#"{{"tracks":[{list}]}}"#)).unwrap();
        let mut state = State::empty();
        state.editable_playlist().tracks = vec!["mine.wav".into(), String::new()];
        stock(&mut state, &samples);
        let tracks = &state.playlist().tracks;
        assert_eq!((tracks[0].as_str(), tracks[1].as_str(), tracks[2].as_str()), ("mine.wav", "SHLOCK/1.mp3", "SHLOCK/2.mp3"));
        assert_eq!(tracks.len(), 19);
        assert!(samples.iter().all(|sample| tracks.contains(&sample.path)) && tracks.iter().all(|track| !track.is_empty()));
    }

    #[test]
    fn devices_library_and_four_players() {
        let devices = devices_of(&State::empty(), false);
        let ids: Vec<&str> = devices.iter().map(|device| device.id.as_str()).collect();
        assert_eq!(ids, ["library", "pl400-1", "pl400-2", "pl400-3", "pl400-4"]);
        assert_eq!(devices[0].kind, "library");
        assert_eq!((devices[4].kind.as_str(), devices[4].writes.clone()), ("player", vec!["wbs-carts-pl400-4".to_string()]));
        assert_eq!(devices[1].extra["loaded"], 0);
    }
}
