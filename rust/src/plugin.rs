// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Plugs the CARTS rack into the Tap: /api/carts, the devices, the signal path of each PL400 flow, and the
//! parameters for the registry.
//!
//! Why a separate file: the plugin contract of the Tap (`wbs_plugin`) is one job. Used by: lib.rs (`plug`).

use wbs_plugin::reply::loads_obj;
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
            _ => None,
        }
    }

    /// Answers POST /api/carts.
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        match path {
            "/api/carts" => Some(loads_obj(body).and_then(|d| crate::post(&d)).map(|v| json_reply(&v))),
            _ => None,
        }
    }
}

/// The application, as it declares itself (wbs_plugin::shape). Why: the PL400 cart players make these flows.
static APP: wbs_plugin::shape::App = wbs_plugin::shape::App { name: "CARTS", model: "PL400", domain: wbs_plugin::shape::Domain::Playout, flows: &["wbs-carts-pl400-"] };

/// Plugs the cart players into the host, and starts them 3 s later.
///
/// Why: the Tap calls each plugin at the start. The players must wait until the MXL engine is up.
pub fn plug() {
    wbs_plugin::register(&CartsPlugin);
    wbs_plugin::path::provide(hop);
    wbs_plugin::shape::declare(&APP);
    wbs_plugin::params::declare(params());
    wbs_plugin::spawn_named("carts-start", || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        crate::start();
    });
}

/// Gives the signal path of a PL400 flow (wbs_plugin::path): its carts added into it. Its origin is the cart library
/// ("cart: PL400 <n>"), so the signal map (XTM #25) has an edge back to an origin.
///
/// Why: the path view of the XTM explains where each flow comes from.
fn hop(flow: &str) -> Option<wbs_plugin::path::Hop> {
    let n: usize = flow.strip_prefix("wbs-carts-pl400-")?.parse().ok()?;
    (1..=crate::MODS).contains(&n).then(|| hop_of(&crate::state(), n - 1))
}

/// Gives the hop of PL400 `m` (0-based) from state `s`: the carts it holds now are in its step, so the path (and the
/// SDP that prints it) changes when a cart is loaded or emptied.
///
/// Why: `hop` and the test (host/tests/sdp_paths.rs, the SDP contract) use it.
fn hop_of(s: &crate::State, m: usize) -> wbs_plugin::path::Hop {
    let n = m + 1;
    let carts: Vec<String> = (0..crate::CARTS)
        .filter(|&c| !s.carts[m][c].track.is_empty())
        .map(|c| format!("CART {} {}", c + 1, s.carts[m][c].track))
        .collect();
    let held = if carts.is_empty() { "no cart loaded".to_string() } else { carts.join(", ") };
    wbs_plugin::path::Hop::new()
        .origin(format!("cart: PL400 {n}"))
        .step(format!("PL400 #{n} cart player: its four carts summed ({held}), files off the cart library, stereo 48 kHz"))
}

/// Gives the parameters of the CARTS rack for the registry (wbs_plugin::params): for each PL400, its screw and its four
/// carts (carts/<n>/<c>/…: PLAYING and LOOP, and the keys that change them).
///
/// Why: IS-07, IS-12, the API card and LOGIC read and set the rack through these parameters.
pub fn params() -> Vec<wbs_plugin::params::Param> {
    use wbs_plugin::params::Param;
    const M: &str = "carts";
    const A: &str = "/api/carts";
    let mut v = Vec::new();
    for m in 0..crate::MODS {
        let (p, l) = (format!("carts/{}", m + 1), format!("PL400 {}", m + 1));
        v.push(Param::action(M, format!("{p}/screw"), format!("{l} · NEXT 4")).write(A, format!(r#"{{"screw": {m}}}"#)));
        for c in 0..crate::CARTS {
            let (cp, cl, r) = (format!("{p}/{}", c + 1), format!("{l} CART {}", c + 1), format!("/modules/{m}/carts/{c}"));
            v.push(Param::boolean(M, format!("{cp}/playing"), format!("{cl} · PLAYING")).read(A, format!("{r}/playing")));
            v.push(Param::action(M, format!("{cp}/play"), format!("{cl} · PLAY / STOP")).write(A, format!(r#"{{"play": [{m}, {c}]}}"#)).on_air());
            v.push(Param::boolean(M, format!("{cp}/loop"), format!("{cl} · LOOP")).read(A, format!("{r}/loop")));
            v.push(Param::action(M, format!("{cp}/loop/toggle"), format!("{cl} · LOOP KEY")).write(A, format!(r#"{{"loop": [{m}, {c}]}}"#)));
            v.push(Param::text(M, format!("{cp}/track"), format!("{cl} · TRACK")).read(A, format!("{r}/name")));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    /// The path of a PL400 flow follows the carts on it: a cart loaded shows in it, a cart emptied leaves it.
    #[test]
    fn the_path_follows_what_is_added_and_taken() {
        let words = |s: &crate::State| super::hop_of(s, 1).steps.join(" | ");
        let mut s = crate::State::empty();
        let empty = words(&s);
        assert!(empty.contains("no cart loaded"), "{empty}");
        // CART 2 of PL400 #2 (the playlist place 5 + 1) takes a file
        s.pl_mut().tracks = vec![String::new(); 5];
        s.pl_mut().tracks.push("Jingles/top.wav".into());
        crate::player::lay(&mut s);
        let loaded = words(&s);
        assert_ne!(loaded, empty);
        assert!(loaded.contains("CART 2 Jingles/top.wav"), "{loaded}");
        // … and gives it up
        s.pl_mut().tracks.truncate(5);
        crate::player::lay(&mut s);
        assert_eq!(words(&s), empty);
        assert!(super::hop("wbs-carts-pl400-2").is_some() && super::hop("wbs-carts-pl400-9").is_none());
    }

    #[test]
    fn every_parameter_reads_a_value_and_its_body_parses() {
        let st = crate::status();
        for p in super::params() {
            if let Some((_, ptr)) = &p.get {
                assert!(st.pointer(ptr).is_some(), "{} reads nothing at {ptr}", p.path);
            }
            if p.set.is_some() {
                p.body(&serde_json::Value::Null).unwrap_or_else(|e| panic!("{e}"));
            }
        }
    }

    #[test]
    fn the_app_declares_itself() {
        wbs_plugin::shape::declare(&super::APP);
        let a = wbs_plugin::shape::app_of("wbs-carts-pl400-8").unwrap();
        assert_eq!((a.name, a.domain.name()), ("CARTS", "PLAYOUT"), "wbs-carts-pl400-8");
    }
}
