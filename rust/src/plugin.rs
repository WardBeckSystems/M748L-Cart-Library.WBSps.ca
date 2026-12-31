// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Plugs the CARTS rack into the Tap: /api/carts, the devices, the signal path of each PL400 flow, and the
//! parameters for the registry.
//!
//! Why a separate file: the plugin contract of the Tap (`wbs_plugin`) is one job. Used by: lib.rs (`plug`).

use wbs_plugin::reply::loads_object;
use wbs_plugin::{json_reply, Plugin, RouteResult};

/// The CARTS plugin. Why: the Tap host routes /api/carts to it.
struct CartsPlugin;

/// The routes and devices of the rack. Why: the Tap host calls these for each request.
impl Plugin for CartsPlugin {
    wbs_plugin::endpoints!();
    /// The plugin name: "carts".
    fn name(&self) -> &'static str {
        "carts"
    }

    /// The library and the four PL400s. Why: GET /api/plugins lists them.
    fn devices(&self) -> Vec<wbs_plugin::Device> {
        crate::devices()
    }

    /// Answers GET /api/carts.
    fn get(&self, path: &str, _query: &str) -> Option<RouteResult> {
        match path {
            "/api/carts" => Some(Ok(json_reply(&crate::status()))),
            "/api/crowd" => Some(Ok(json_reply(&crate::crowd::status()))),
            "/api/laff" => Some(Ok(json_reply(&crate::laff::status()))),
            _ => None,
        }
    }

    /// Answers POST /api/carts.
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        match path {
            "/api/carts" => Some(loads_object(body).and_then(|body| crate::post(&body)).map(|reply| json_reply(&reply))),
            "/api/crowd" => Some(loads_object(body).and_then(|body| crate::crowd::post(&body)).map(|reply| json_reply(&reply))),
            "/api/laff" => Some(loads_object(body).and_then(|body| crate::laff::post(&body)).map(|reply| json_reply(&reply))),
            _ => None,
        }
    }
}

/// The application, as it declares itself (`wbs_plugin::shape`). Why: the PL400 cart players make these flows.
static APP: wbs_plugin::shape::App = wbs_plugin::shape::App { name: "CARTS", model: "PL400", domain: wbs_plugin::shape::Domain::Playout, flows: &["wbs-carts-pl400-"] };

/// The AUDIENCE rack, as it declares itself.
static CROWD_APP: wbs_plugin::shape::App = wbs_plugin::shape::App { name: "AUDIENCE", model: "AU100", domain: wbs_plugin::shape::Domain::Playout, flows: &["wbs-crowd-"] };

/// The LAFF BOX, as it declares itself.
static LAFF_APP: wbs_plugin::shape::App = wbs_plugin::shape::App { name: "LAFF BOX", model: "LB100", domain: wbs_plugin::shape::Domain::Playout, flows: &["wbs-laff"] };

/// Plugs the cart players into the host, and starts them 3 seconds later.
///
/// Why: the Tap calls each plugin at the start. The players must wait until the MXL (Media eXchange Layer) engine is
/// up.
pub fn plug() {
    wbs_plugin::register(&CartsPlugin);
    wbs_plugin::path::provide(hop);
    wbs_plugin::shape::declare(&APP);
    wbs_plugin::path::provide(crate::crowd::hop);
    wbs_plugin::shape::declare(&CROWD_APP);
    crate::crowd::start();
    wbs_plugin::path::provide(crate::laff::hop);
    wbs_plugin::shape::declare(&LAFF_APP);
    crate::laff::start();
    wbs_plugin::params::declare(parameters());
    wbs_plugin::spawn_named("carts-start", || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        crate::start();
    });
}

/// Gives the signal path of a PL400 flow (`wbs_plugin::path`): its carts added into it. Its origin is the cart library
/// ("cart: PL400 <n>"), so the signal map (XTM (Ward-Beck XTM console) issue 25) has an edge back to an origin.
///
/// Why: the path view of the XTM explains where each flow comes from.
fn hop(flow: &str) -> Option<wbs_plugin::path::Hop> {
    let player_number: usize = flow.strip_prefix("wbs-carts-pl400-")?.parse().ok()?;
    (1..=crate::PLAYERS).contains(&player_number).then(|| hop_of(&crate::state(), player_number - 1))
}

/// Gives the hop of PL400 `player` (0-based) from state `state`: the carts it holds now are in its step, so the path
/// (and the SDP (Session Description Protocol) that prints it) changes when a cart is loaded or emptied.
///
/// Why: `hop` and the test (host/tests/sdp_paths.rs, the SDP contract) use it.
fn hop_of(state: &crate::State, player: usize) -> wbs_plugin::path::Hop {
    let player_number = player + 1;
    let carts: Vec<String> = (0..crate::CARTS)
        .filter(|&cart| !state.carts[player][cart].track.is_empty())
        .map(|cart| format!("CART {} {}", cart + 1, state.references.shown(&state.carts[player][cart].track)))
        .collect();
    let held = if carts.is_empty() { "no cart loaded".to_string() } else { carts.join(", ") };
    wbs_plugin::path::Hop::new()
        .origin(format!("cart: PL400 {player_number}"))
        .step(format!("PL400 #{player_number} cart player: its four carts summed ({held}), files off the cart library, stereo 48 kHz"))
}

/// Gives the parameters of the CARTS rack for the registry (`wbs_plugin::params`): for each PL400, its screw, its COMPARE
/// and its four carts (carts/<n>/<c>/…: PLAYING, LOOP and MATCHING, and the keys that change them).
///
/// Why: IS-07, IS-12, the API (Application Programming Interface) card and LOGIC read and set the rack through these
/// parameters.
pub fn parameters() -> Vec<wbs_plugin::params::Parameter> {
    use wbs_plugin::params::Parameter;
    const PLUGIN: &str = "carts";
    const ENDPOINT: &str = "/api/carts";
    let mut parameters = Vec::new();
    parameters.push(Parameter::boolean(PLUGIN, "carts/match".to_string(), "CARTS · MATCH".to_string()).read(ENDPOINT, "/match".to_string()));
    parameters.push(Parameter::action(PLUGIN, "carts/match/toggle".to_string(), "CARTS · MATCH KEY".to_string()).write(ENDPOINT, r#"{"match": "toggle"}"#.to_string()));
    for player in 0..crate::PLAYERS {
        let (path, label) = (format!("carts/{}", player + 1), format!("PL400 {}", player + 1));
        parameters.push(Parameter::action(PLUGIN, format!("{path}/screw"), format!("{label} · NEXT 4")).write(ENDPOINT, format!(r#"{{"screw": {player}}}"#)));
        parameters.push(Parameter::boolean(PLUGIN, format!("{path}/compare"), format!("{label} · COMPARE")).read(ENDPOINT, format!("/modules/{player}/compare")));
        parameters.push(Parameter::action(PLUGIN, format!("{path}/compare/toggle"), format!("{label} · COMPARE KEY")).write(ENDPOINT, format!(r#"{{"compare": {player}}}"#)));
        for cart in 0..crate::CARTS {
            let (cart_path, cart_label, pointer) = (format!("{path}/{}", cart + 1), format!("{label} CART {}", cart + 1), format!("/modules/{player}/carts/{cart}"));
            parameters.push(Parameter::boolean(PLUGIN, format!("{cart_path}/playing"), format!("{cart_label} · PLAYING")).read(ENDPOINT, format!("{pointer}/playing")));
            parameters.push(Parameter::action(PLUGIN, format!("{cart_path}/play"), format!("{cart_label} · PLAY / STOP")).write(ENDPOINT, format!(r#"{{"play": [{player}, {cart}]}}"#)).on_air());
            parameters.push(Parameter::boolean(PLUGIN, format!("{cart_path}/loop"), format!("{cart_label} · LOOP")).read(ENDPOINT, format!("{pointer}/loop")));
            parameters.push(Parameter::action(PLUGIN, format!("{cart_path}/loop/toggle"), format!("{cart_label} · LOOP KEY")).write(ENDPOINT, format!(r#"{{"loop": [{player}, {cart}]}}"#)));
            parameters.push(Parameter::text(PLUGIN, format!("{cart_path}/matching"), format!("{cart_label} · MATCHING")).read(ENDPOINT, format!("{pointer}/matching/state")));
            parameters.push(Parameter::text(PLUGIN, format!("{cart_path}/track"), format!("{cart_label} · TRACK")).read(ENDPOINT, format!("{pointer}/name")));
        }
    }
    parameters
}

#[cfg(test)]
mod tests {
    /// The path of a PL400 flow follows the carts on it: a cart loaded shows in it, a cart emptied leaves it.
    #[test]
    fn the_path_follows_what_is_added_and_taken() {
        let words = |state: &crate::State| super::hop_of(state, 1).steps.join(" | ");
        let mut state = crate::State::empty();
        let empty = words(&state);
        assert!(empty.contains("no cart loaded"), "{empty}");
        // CART 2 of PL400 #2 (the playlist place 5 + 1) takes a file
        state.editable_playlist().tracks = vec![String::new(); 5];
        state.editable_playlist().tracks.push("Jingles/top.wav".into());
        crate::player::lay(&mut state);
        let loaded = words(&state);
        assert_ne!(loaded, empty);
        assert!(loaded.contains("CART 2 Jingles/top.wav"), "{loaded}");
        // … and gives it up
        state.editable_playlist().tracks.truncate(5);
        crate::player::lay(&mut state);
        assert_eq!(words(&state), empty);
        assert!(super::hop("wbs-carts-pl400-2").is_some() && super::hop("wbs-carts-pl400-9").is_none());
    }

    #[test]
    fn every_parameter_reads_a_value_and_its_body_parses() {
        let status = crate::status();
        for parameter in super::parameters() {
            if let Some((_, pointer)) = &parameter.get {
                assert!(status.pointer(pointer).is_some(), "{} reads nothing at {pointer}", parameter.path);
            }
            if parameter.set.is_some() {
                parameter.body(&serde_json::Value::Null).unwrap_or_else(|error| panic!("{error}"));
            }
        }
    }

    #[test]
    fn the_app_declares_itself() {
        wbs_plugin::shape::declare(&super::APP);
        let application = wbs_plugin::shape::app_of("wbs-carts-pl400-8").unwrap();
        assert_eq!((application.name, application.domain.name()), ("CARTS", "PLAYOUT"), "wbs-carts-pl400-8");
    }
}
