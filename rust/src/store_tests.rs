// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The tests of the playlists that follow their files (WardBeckSystems/WBSps.ca-Site-building-tools#149).

use super::*;
use crate::player::lay;

const TAKE: &str = "019b7212-0000-7000-8000-000000000001";
const OTHER: &str = "019b7212-0000-7000-8000-000000000002";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("wbs-carts-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("carts")).unwrap();
        Folder(folder)
    }

    fn list(&self) -> PathBuf {
        self.0.join("carts.json")
    }

    /// Writes a WAVE file with half a second of silence.
    fn wave(&self, name: &str, uuid: Option<&str>) {
        let path = self.0.join("carts").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, wave(uuid)).unwrap();
    }

    fn load(&self) -> State {
        load_from(self.0.join("carts"), &self.list())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Makes a WAVE file with half a second of silence.
pub(crate) fn wave(uuid: Option<&str>) -> Vec<u8> {
    let ixml = uuid.map_or(String::new(), |uuid| format!("<BWFXML><FILE_UID>{uuid}</FILE_UID></BWFXML>"));
    let ixml = format!("{ixml}{}", " ".repeat(ixml.len() % 2));
    let audio = vec![0u8; 48_000];
    let format = [&1u16.to_le_bytes()[..], &1u16.to_le_bytes(), &48_000u32.to_le_bytes(), &96_000u32.to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes()].concat();
    let chunks: Vec<u8> = [(b"fmt ", &format[..]), (b"iXML", ixml.as_bytes()), (b"data", &audio)].iter().flat_map(|(name, content)| [&name[..], &(content.len() as u32).to_le_bytes(), content].concat()).collect();
    [&b"RIFF"[..], &(chunks.len() as u32 + 4).to_le_bytes(), b"WAVE", &chunks].concat()
}

/// Reads the list as a Tap from before the addresses does: only the paths.
fn read_by_an_older_tap(text: &str) -> Vec<String> {
    let saved: Value = serde_json::from_str(text).unwrap();
    saved["playlists"]["SHOW"]["tracks"].as_array().unwrap().iter().map(|track| track.as_str().unwrap_or("").to_string()).collect()
}

/// A list as a Tap from before the addresses saved it.
fn old_list(tracks: &[&str]) -> String {
    let off = [false; 4];
    json!({"current": "SHOW", "playlists": {"SHOW": {"tracks": tracks, "offsets": [0, 4, 8, 12], "loops": [[true, false, false, false], off, off, off]}}, "match": true, "stocked": true}).to_string()
}

#[test]
fn an_old_list_loads_gets_its_addresses_and_still_loads_in_an_older_tap() {
    let folder = Folder::new("old");
    folder.wave("Night/take.wav", Some(TAKE));
    folder.wave("plain.wav", None);
    let tracks = ["Night/take.wav", "", "plain.wav", "gone.wav"];
    std::fs::write(folder.list(), old_list(&tracks)).unwrap();
    let state = folder.load();
    assert_eq!(state.playlist().tracks, tracks);
    assert!(state.playlist().loops[0][0] && state.match_loudness && state.stocked);
    let text = std::fs::read_to_string(folder.list()).unwrap();
    let mut expected: Value = serde_json::from_str(&old_list(&tracks)).unwrap();
    expected["playlists"]["SHOW"]["assets"] = json!([{"track": "Night/take.wav", "address": format!("urn:uuid:{TAKE}")}, null, null, null]);
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected, "only the addresses are new");
    // The next SAVE gives the same list.
    assert_eq!(serde_json::from_str::<Value>(&text_of(&state)).unwrap(), expected);
    assert_eq!(read_by_an_older_tap(&text_of(&state)), tracks);
    // A list with no address, or one that cannot be read, stays as it is.
    for text in [old_list(&["plain.wav"]), "{ not finished".to_string()] {
        std::fs::write(folder.list(), &text).unwrap();
        folder.load();
        assert_eq!(std::fs::read_to_string(folder.list()).unwrap(), text);
    }
}

#[test]
fn a_moved_file_is_found_again_and_the_same_list_opens_on_another_computer() {
    let folder = Folder::new("moved");
    folder.wave("take.wav", Some(TAKE));
    std::fs::write(folder.list(), old_list(&["take.wav"])).unwrap();
    let text = text_of(&folder.load());
    std::fs::rename(folder.0.join("carts/take.wav"), folder.0.join("carts/renamed.wav")).unwrap();
    assert_eq!(folder.load().playlist().tracks, ["renamed.wav"]);
    // The other computer has its library somewhere else, in other folders.
    let other = Folder::new("moved-other");
    other.wave("Jingles/2026/take.wav", Some(TAKE));
    std::fs::write(other.list(), text).unwrap();
    let state = other.load();
    assert_eq!(state.playlist().tracks, ["Jingles/2026/take.wav"]);
    assert_eq!(read_by_an_older_tap(&text_of(&state)), ["Jingles/2026/take.wav"]);
}

#[test]
fn another_file_at_the_old_place_is_told_and_not_played() {
    for other in [Some(OTHER), None] {
        let folder = Folder::new("other");
        folder.wave("take.wav", Some(TAKE));
        std::fs::write(folder.list(), old_list(&["take.wav"])).unwrap();
        folder.load();
        folder.wave("take.wav", other);
        let mut state = folder.load();
        lay(&mut state);
        let cart = &state.carts[0][0];
        assert!(cart.audio.is_none() && cart.error.contains("another one: pick it again"), "{}", cart.error);
        assert_eq!(state.references.shown(&cart.track), "take.wav");
        // The reference waits for its file: a SAVE keeps the path and the address.
        let saved: Value = serde_json::from_str(&text_of(&state)).unwrap();
        assert_eq!(saved["playlists"]["SHOW"]["assets"][0], json!({"track": "take.wav", "address": format!("urn:uuid:{TAKE}")}));
        folder.wave("back/take.wav", Some(TAKE));
        assert_eq!(folder.load().playlist().tracks, ["back/take.wav"]);
    }
}

/// RESCAN while a cart plays: the cart goes on with its file under the new name.
#[test]
fn a_cart_that_plays_goes_on_when_its_file_moves() {
    let folder = Folder::new("plays");
    folder.wave("take.wav", Some(TAKE));
    std::fs::write(folder.list(), old_list(&["take.wav"])).unwrap();
    let mut state = folder.load();
    let audio = std::sync::Arc::new(crate::player::decoded("take.wav", &folder.0.join("carts/take.wav")).unwrap());
    state.carts[0][0] = crate::Cart { track: "take.wav".into(), audio: Some(audio), playing: true, position: 7, ..Default::default() };
    std::fs::rename(folder.0.join("carts/take.wav"), folder.0.join("carts/new.wav")).unwrap();
    let look = |state: &mut State, library: &[&str]| {
        let mut references = state.references.clone();
        let followed = references.follow(&state.directory, library.iter().copied(), tracks(state).iter().map(String::as_str));
        follow(state, references, &followed);
        lay(state);
    };
    look(&mut state, &["new.wav"]);
    let cart = &state.carts[0][0];
    assert_eq!((cart.track.as_str(), cart.playing, cart.position, cart.audio.is_some()), ("new.wav", true, 7, true));
    // The file is gone: what is in the memory plays on.
    std::fs::remove_file(folder.0.join("carts/new.wav")).unwrap();
    look(&mut state, &[]);
    let cart = &state.carts[0][0];
    assert_eq!((state.references.shown(&cart.track), cart.playing, cart.position, cart.error.as_str()), ("new.wav", true, 7, ""));
}
