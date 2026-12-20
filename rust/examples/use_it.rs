// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Lists the cart files, puts the first one on cart 1 of PL400 #1 and prints that cart. It opens no flow and saves nothing.
//! Run it: `WBS_CARTS_DIR=/path/to/audio cargo run -p wbs-carts --example use_it`
use serde_json::json;

fn main() -> Result<(), String> {
    println!("library: {}", wbs_carts::library_directory().display());
    let state = wbs_carts::status();
    let Some(path) = state.pointer("/library/0/path") else { return Err("no audio file in the library".into()) };
    let change = json!({"assign": [0, 0], "track": path}); // the same body as POST /api/carts
    let state = wbs_carts::post(change.as_object().unwrap())?;
    println!("{} plays {}", wbs_carts::flow_id(0), state["modules"][0]["carts"][0]["name"].as_str().unwrap_or("nothing"));
    Ok(())
}
