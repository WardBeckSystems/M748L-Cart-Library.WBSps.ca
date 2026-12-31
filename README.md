# M748L Cart Library

<!-- made:blocks -->
## Block diagrams

Solid lines: audio or data. Dotted lines: side chain or control. What each block does: [BLOCKS.md](BLOCKS.md).

### M748L Cart Library (files and playlists)

```mermaid
flowchart LR
    M748L__files[("CART FILES")]
    M748L__playlist[["PLAYLIST"]]
    M748L__decode["DECODE"]
    M748L__resample["RESAMPLE"]
    M748L__loudness>"LOUDNESS MEASURE"]
    M748L__files --> M748L__decode
    M748L__decode --> M748L__resample
    M748L__resample --> PL400__play
    M748L__resample --> M748L__loudness
    M748L__loudness -.-> PL400__match
    M748L__playlist -.-> M748L__decode
    PL400__play["PL400 · PLAY KEYS"]:::outside
    PL400__match["PL400 · MATCH GAIN"]:::outside
    classDef outside stroke-dasharray: 4 4
```

### PL400 Cart players (four modules of four carts)

```mermaid
flowchart LR
    PL400__play(["PLAY KEYS"])
    PL400__loop{{"LOOP"}}
    PL400__match[/"MATCH GAIN"\]
    PL400__sum(("MODULE SUM"))
    PL400__output(["PL400 OUT"])
    PL400__play --> PL400__match
    PL400__match --> PL400__sum
    PL400__sum --> PL400__output
    PL400__loop -.-> PL400__play
```

### LAFF BOX Laff Box (32 keys)

```mermaid
flowchart LR
    LAFF_BOX__keys[["32 KEYS"]]
    LAFF_BOX__files[("SOUND FILES")]
    LAFF_BOX__speed[["SPEED / CLUTCH"]]
    LAFF_BOX__reader["VARISPEED READ"]
    LAFF_BOX__envelope[/"KEY ENVELOPE"\]
    LAFF_BOX__sum(("SUM"))
    LAFF_BOX__output(["LAFF OUT"])
    LAFF_BOX__files --> LAFF_BOX__reader
    LAFF_BOX__reader --> LAFF_BOX__envelope
    LAFF_BOX__envelope --> LAFF_BOX__sum
    LAFF_BOX__sum --> LAFF_BOX__output
    LAFF_BOX__keys -.-> LAFF_BOX__envelope
    LAFF_BOX__speed -.-> LAFF_BOX__reader
```

### AUDIENCE Audience rack (five loop, two laugh, two hoot players)

```mermaid
flowchart LR
    AUDIENCE__files[("AUDIENCE FILES")]
    AUDIENCE__keys[["PLAY KEYS"]]
    AUDIENCE__size[["AUDIENCE SIZE"]]
    AUDIENCE__voices["VOICES"]
    AUDIENCE__scale[/"VOICE GAIN"\]
    AUDIENCE__sum(("PLAYER SUM"))
    AUDIENCE__output(["AUDIENCE OUT 1-9"])
    AUDIENCE__files --> AUDIENCE__voices
    AUDIENCE__voices --> AUDIENCE__scale
    AUDIENCE__scale --> AUDIENCE__sum
    AUDIENCE__sum --> AUDIENCE__output
    AUDIENCE__keys -.-> AUDIENCE__voices
    AUDIENCE__size -.-> AUDIENCE__voices
    AUDIENCE__size -.-> AUDIENCE__scale
```

<!-- /made:blocks -->

<!-- made:top -->
| Module | What it does | Live module | Archive document | Core code |
|---|---|---|---|---|
| **M748L Cart Library** | THE CART FILES AND THE PLAYLISTS | [#carts](https://xtm.wbsps.ca/#carts) | new; from [M748](https://github.com/WardBeckSystems/MODULES.COMMUNICATION.M748-Memory-Card) | [wbs-carts](https://github.com/WardBeckSystems/M748L-Cart-Library.WBSps.ca/tree/main/rust/src) |
<!-- /made:top -->

The **M748L** keeps the cart files and the playlists of the Ward-Beck XTM. This repo also holds the engine of the CARTS
bucket in the Audio Tap.

- The XTM shows the M748L first in the CARTS bucket, two modules wide (**PLAYOUT → CARTS**). Each list and name is on
  red dot matrix.
- It keeps the playlists that the [PL400](https://github.com/WardBeckSystems/PL400-Cart-Player.WBSps.ca) cart players play.
- The Audio Tap holds the library and the playlists, and plays the carts (crate `wbs-carts`, `/api/carts`).
- The user asked for it (user, 2026-12-06: "I would like a library module manager", "this handles the save and the
  playlists all in the dot matrix style").

## Manual

<!-- made:manual -->
The same manual is in the console: put the pointer on the module and press **?**.

### M748L Cart Library

#### What it is for

The M748L makes the playlists for the PL400 cart players. Use it before the show to put your spots and jingles in order.

#### How it works

The library is the folder Music/Carts on the computer of the Audio Tap. A playlist is a list of files from that folder. The first PL400 takes tracks 1 to 4, the second one tracks 5 to 8, and so on. Each window and each PL400 on this Tap sees the same playlist.

#### On the face

| No. | Control | What it does |
|---|---|---|
| 1 | **PLAYLIST screen** | Shows the playlist in use. A click opens the list of all playlists. The name is green while a cart plays. |
| 2 | **BACK and NEXT** | Take the playlist before or the next one. |
| 3 | **SAVE** | Keeps your changes. The key is lit while there are changes that are not kept. |
| 4 | **SAVE AS** | Keeps a copy under a new name of 16 letters at most. |
| 5 | **DELETE** | Deletes the playlist. Push it two times within 3 s. |
| 6 | **MATCH** | Starts each cart at −23 LUFS (Loudness Units relative to Full Scale). A gain upward stops when the peak reaches −1 dBTP. The files do not change. |
| 7 | **LIBRARY** | Lists the files of the folder, seven on a page. A click picks a file. |
| 8 | **◀ and ▶ of the library** | Go to the page before and to the next page. |
| 9 | **ADD** | Puts the picked file at the end of the playlist. |
| 10 | **RESCAN** | Reads the folder again. |
| 11 | **TRACKS** | Lists the tracks of the playlist, seven on a page. A click picks a track. |
| 12 | **◀ and ▶ of the tracks** | Go to the page before and to the next page. |
| 13 | **UP and DOWN** | Move the picked track one place. |
| 14 | **REMOVE** | Takes the picked track out of the playlist. The file stays in the folder. |

#### How to make a playlist for a show

1. Copy the sound files into the folder Music/Carts.
2. Push RESCAN.
3. Push SAVE AS and type the name of the show.
4. Pick a file in LIBRARY and push ADD.
5. Do this again for each file.
6. Push SAVE.

**Result:** The PL400 players have the tracks, four on each module.

#### How to change the order

1. Pick the track in TRACKS.
2. Push UP or DOWN until it has the right place.
3. Push SAVE.

**Result:** The keys of the PL400 have the new order.

#### How to give all carts the same loudness

1. Push MATCH until it is lit.
2. Start two different carts on a PL400.
3. Compare them at the loudness meter.

**Result:** The carts start at about the same loudness.

#### If something is wrong

| What you see or hear | Why | What to do |
|---|---|---|
| A new file is not in LIBRARY. | The Tap did not read the folder again, or the format is not known. | Push RESCAN. Use WAVE, AIFF, FLAC, MP3, AAC or Ogg files. |
| A quiet cart stays below −23 LUFS with MATCH in. | Its peaks reach −1 dBTP first, so the gain stops there. | Reduce the peaks of the file in an editor, then push RESCAN. |
| A push on DELETE does nothing. | The second push came after 3 s. | Push DELETE two times quickly. |
| The screen shows NO TAP. | The Audio Tap does not run on this computer. | Start the Ward-Beck Audio Tap. |
<!-- /made:manual -->

## Front

<!-- made:front -->
<img src="docs/front.png" alt="The front of the M748L Cart Library" height="560">
<!-- /made:front -->

## In its bucket

<!-- made:bucket -->
<img src="docs/bucket.png" alt="The whole bucket: CARTS in the XTM" width="100%">
<!-- /made:bucket -->

## Its board

<!-- made:board -->
Hold the model number M748L for 0.6 s: the board opens.

<img src="docs/pcb.png" alt="The board: IN, GUIDE, CIRCUIT, SETTINGS, OUT" width="100%">
<!-- /made:board -->

## How to use

<!-- made:use -->
Open the XTM at [#carts](https://xtm.wbsps.ca/#carts). The [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) must run on the same computer.

The steps of each job are in the [Manual](#manual).
<!-- /made:use -->

Put your audio files in `~/Music/Carts` on the computer of the Audio Tap. Open **PLAYOUT → CARTS** in the XTM.

- The playlist fills the carts in order. Track 1 goes to the first cart of PL400 #1.
- **SAVE** is on while the playlist has changes that are not kept. Push it before you stop the Tap.
- **DELETE** needs two pushes. The last playlist cannot be deleted.

The sample tracks (`SHLOCK/`) come from the internet into the memory of the Tap when the CARTS rack first shows.
**RESCAN** tries again after a failure. `WBS_SAMPLES_URL` gives the Tap another address for the library.

## Controls

| Group | What it does |
|---|---|
| MATCH | A latch key in the PLAYLIST group: **loudness-matched playout**. While it is on, a push of a cart key plays the file at -23 LUFS (Loudness Units relative to Full Scale; ITU-R BS.1770, the EBU R 128 target). The file is measured once, after it is decoded. A gain upward stops where the true peak reaches -1 dBTP (decibels true peak); there is no limiter, so such a file plays under -23 LUFS and its cart shows PEAK. A file that is not measured (not yet, shorter than 0.4 s, or silent) plays at its own level and its cart shows NOT MEASURED. A sound that already plays keeps its level. SAVE keeps the key. **No file is changed**: the gain is applied while the cart plays. |
| COMPARE | A key of each PL400, for candidates of one sound. One of its carts plays at a time, and with MATCH on all of them play at the loudness that each can reach under the true peak. It is off at each start of the Tap. |
| PLAYLIST | The playlist on a red screen. A click shows the list of playlists. BACK / NEXT step through them. **SAVE** keeps each playlist (on while some changes are not kept). **SAVE AS** names a copy on the dot keyboard. **DELETE**, pushed two times in 3 s, removes the playlist. |
| LIBRARY | The files in the library folder, one red line each. The picked file is green. ◀ ▶ change the page. **ADD** puts the picked file at the end of the playlist. **RESCAN** reads the folder again. |
| TRACKS | The playlist in order, with its place before each name: PL400 #1 plays 1-4, #2 plays 5-8 … ◀ ▶ change the page. **UP** / **DOWN** move the picked track. **REMOVE** takes it out. |

## Ins and outs

<!-- made:io -->
In: data only, no audio; out: data only, no audio.

Control by a protocol: each line of [Parameters](#parameters) has the same path in NMOS IS-12, NMOS IS-07 (a tally), Ember+ and SMPTE ST 2138. By RPC, `carts/1/screw` is `FireCarts1Screw`; by OSC, the address `/carts/1/screw`.
<!-- /made:io -->

## API

<!-- made:api -->
The Tap answers on `http://localhost:8467`. The answers below are from a Tap with no settings, cut where "…" stands. Send a body with `curl -s localhost:8467/<route> -d '<body>'`.

**`GET /api/carts`**

```json
{
  "running": true,
  "dir": "~/Music/Carts",
  "library": [],
  "playlists": ["CARTS 1"],
  "current": "CARTS 1",
  "dirty": false,
  "tracks": [],
  "modules": [{ "flow": "wbs-carts-pl400-1", "offset": 0, "carts": ["… 4 items"] }, "… 7 more"],
  "error": ""
}
```

**`POST /api/carts`**. The answer is the new state, as `GET` gives it.

```jsonc
{"screw":0}
```
<!-- /made:api -->

```
GET  /api/carts  {running, dir, library: [{path, name, secs}], playlists: [name], current, dirty, tracks: [path],
                  modules: [{flow, offset, compare, carts: [{track, name, secs, pos_s, playing, loop, ready, lufs, true_peak_dbtp,
                  matching: {state, gain_db, plays_at_lufs, held_by_peak, reason}, error}]}], match, error}
POST /api/carts  {"play": [m, c]} (start / stop)   {"play": [m, c], "at": s} (start on the sample s of the media clock)
                 {"loop": [m, c]}   {"screw": m}   {"assign": [m, c], "track": p}
                 {"log": {"player": m, "items": [{"asset": "urn:uuid:…" | "track": p, "title", "transition", "sample_rate",
                 "markers": {"audio_start": n, "segue_start": n, …}}], "play": true}}   {"log": {"play": true, "at": s}}
                 {"log": {"stop": true}}   {"log": {"clear": true}}
                 {"select": name}  {"save": true}  {"save_as": name}  {"delete": name}  {"rescan": true}
                 {"add": path}  {"remove": i}  {"move": [i, -1 | 1]}
                 {"match": true | false | "toggle"}  {"compare": m}
```

`m` is the PL400 (0 … 3), `c` is the cart (0 … 3). Each POST answers with the new state. `GET` also gives `starts_at` for each
cart (the sample that it waits for, or null) and `log`: `{player, flow, state, next, error, items: [{asset, track, title,
transition, ready, error, frames, start_sample, end_sample, state}]}`.

There are four PL400 players. The captured examples and tables above that show eight players are older.

The registry parameters (IS-07, IS-12, the API card, LOGIC): `carts/<n>/screw`, and for each cart
`carts/<n>/<c>/playing`, `play`, `loop`, `loop/toggle`, `matching` and `track`; `carts/<n>/compare` with `carts/<n>/compare/toggle`; and `carts/match` with `carts/match/toggle`.

## Parameters

<!-- made:params -->
| Path | Label | Kind | Range | Unit | Step |  |
|---|---|---|---|---|---|---|
| `carts/<n>/screw`, n = 1 … 8 | PL400 1 · NEXT 4 | action | – | – | – | fire |
| `carts/<n>/<m>/playing`, n = 1 … 8; m = 1 … 4 | PL400 1 CART 1 · PLAYING | bool | true, false | – | – | get |
| `carts/<n>/<m>/play`, n = 1 … 8; m = 1 … 4 | PL400 1 CART 1 · PLAY / STOP | action | – | – | – | fire |
| `carts/<n>/<m>/loop`, n = 1 … 8; m = 1 … 4 | PL400 1 CART 1 · LOOP | bool | true, false | – | – | get |
| `carts/<n>/<m>/loop/toggle`, n = 1 … 8; m = 1 … 4 | PL400 1 CART 1 · LOOP KEY | action | – | – | – | fire |
| `carts/<n>/<m>/track`, n = 1 … 8; m = 1 … 4 | PL400 1 CART 1 · TRACK | text | – | – | – | get |

All of them, with their values now: `GET /api/params`.
<!-- /made:params -->

## Hooks and handles

<!-- made:hooks -->
### DSP and engine

Crate [`wbs-carts`](https://github.com/WardBeckSystems/M748L-Cart-Library.WBSps.ca/tree/main/rust/src)

| Public item | What it does |
|---|---|
| `fn status() -> Value` | Gives the state for GET /api/carts. |
| `fn devices() -> Vec<wbs_plugin::Device>` | Gives the devices of the bucket (GET /api/plugins): the library, then PL400 1 … 8. |
| `fn post(body: &Map<String, Value>) -> Result<Value, String>` | Does one POST /api/carts: each key of the body that it knows, in a fixed order. |
| `fn start()` | Loads the carts and starts the write loop of the four PL400 flows. |
| `fn plug()` | Plugs the cart players into the host, and starts them 3 seconds later. |
| `fn library_directory() -> PathBuf` | Gives the library folder: WBS_CARTS_DIR, else ~/Music/Carts. |
| `const SAMPLE_RATE: u32 = 48_000` | The sample rate of the PL400 flows, hertz. |
| `const PLAYERS: usize = 4` | The number of PL400s in the bucket: four, beside the two PL800s of CARTS bucket 1. |
| `const CARTS: usize = 4` | The number of carts on each PL400. |
| `fn flow_id(player: usize) -> String` | Gives the MXL flow id of PL400 `player` (0-based): `wbs-carts-pl400-<player + 1>`. |

Crate [`wbs-carts`](https://github.com/WardBeckSystems/M748L-Cart-Library.WBSps.ca/tree/main/rust/src)

| Public item | What it does |
|---|---|
| `fn status() -> Value` | Gives the state for GET /api/carts. |
| `fn devices() -> Vec<wbs_plugin::Device>` | Gives the devices of the bucket (GET /api/plugins): the library, then PL400 1 … 8. |
| `fn post(d: &Map<String, Value>) -> Result<Value, String>` | Does one POST /api/carts: each key of the body that it knows, in a fixed order. |
| `fn start()` | Loads the carts and starts the write loop of the eight PL400 flows. |
| `fn plug()` | Plugs the cart players into the host, and starts them 3 s later. |
| `fn library_dir() -> PathBuf` | Gives the library folder: WBS_CARTS_DIR, else ~/Music/Carts. |
| `const SAMPLE_RATE: u32 = 48_000` | The sample rate of the PL400 flows, Hz. |
| `const MODS: usize = 8` | The number of PL400s in the bucket. |
| `const CARTS: usize = 4` | The number of carts on each PL400. |
| `fn flow_id(m: usize) -> String` | Gives the MXL flow id of PL400 `m` (0-based): `wbs-carts-pl400-<m + 1>`. |

### Face

| Export | File | What it is |
|---|---|---|
| `libraryHtml()` | [web/LIBRARY.ts](web/LIBRARY.ts) | Draws the whole LIBRARY module. |
| `paintLibrary(root)` | [web/LIBRARY.ts](web/LIBRARY.ts) | Updates the playlist name on its screen: green while a cart plays, red when no cart plays. |
| `libraryClick(clickEvent, redraw)` | [web/LIBRARY.ts](web/LIBRARY.ts) | Handles a click in the LIBRARY. |

`data-*` handles (the code looks for them): `data-cl-add`, `data-cl-delete`, `data-cl-lib`, `data-cl-move`, `data-cl-page`, `data-cl-pl-scr`, `data-cl-remove`, `data-cl-rescan`, `data-cl-save`, `data-cl-save-as`, `data-cl-step`, `data-cl-track`, `data-dm`.

`data-*` marks (the face writes them; the XTM's shell or CSS reads them): `data-cl-none`, `data-title`.
<!-- /made:hooks -->

## Build with it

<!-- made:build -->
The crate `wbs-carts` is a member of the workspace of the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap), where this repo is `modules/Cart-Library.WBSps.ca`. It builds there, not alone. Another crate of the workspace uses it with:

```toml
[dependencies]
wbs-carts = { path = "../../Cart-Library.WBSps.ca/rust" }
```

The example [rust/examples/use_it.rs](rust/examples/use_it.rs):

```rust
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
```

Build and test:

```sh
git clone --recurse-submodules https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap && cd Ward-Beck-Audio-Tap
cargo test -p wbs-carts
cargo run -p wbs-carts --example use_it

# the face, in the XTM
git clone --recurse-submodules https://github.com/WardBeckSystems/XTM.WBSps.ca && cd XTM.WBSps.ca
npm install && npx vite
```
<!-- /made:build -->

[rust/examples/use_it.rs](rust/examples/use_it.rs) reads a folder and puts its first file on a cart. Run it in the
checkout of the Audio Tap:

```sh
WBS_CARTS_DIR=/path/to/audio cargo run -p wbs-carts --example use_it
```

## Reuse it

<!-- made:reuse -->
- **As a Tap plugin**: `wbs-carts` plugs into the Audio Tap. Put it in the dependencies of `host/`; the host finds its `plug()`. Leave it out, and the Tap runs without it.
- **As a face**: the XTM mounts this repo as `Cart-Library.WBSps.ca/`. The face imports the parts that it shares (the module shell, the dot screens) from the `src/` of the XTM, so it runs inside the XTM or a page with that folder. The XTM uses it so (`src/views/carts-view.ts`):

  ```ts
  import { libraryHtml, paintLibrary, libraryClick } from '../../Cart-Library.WBSps.ca/web/LIBRARY';
  ```
- **Licence**: Apache 2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE)). Keep the notices. Ward-Beck Systems is a trademark; the licence does not cover the name.
<!-- /made:reuse -->

- **From another program:** call `/api/carts` of the Audio Tap. The calls are in [API](#api).
- **In another Tap build:** `wbs_carts::plug()` adds the routes, the devices and the players to the host.
- **In Rust, without a host:** `status()` gives the state, and `post()` takes the same body as `POST /api/carts`. Only
  `start()` opens the flows.
- **The face:** `libraryHtml`, `paintLibrary` and `libraryClick` in [web/LIBRARY.ts](web/LIBRARY.ts) need the shell of the XTM
  (dot matrix, menus, the client of `/api/carts`).

## Test

<!-- made:test -->
The tests and the procedure by hand: [TEST.md](TEST.md). From the XTM's folder:

```sh
node tools/module-test.mjs Cart-Library.WBSps.ca
```
<!-- /made:test -->

## The engine in the Tap

- The library folder is `~/Music/Carts` (or `WBS_CARTS_DIR`). The Tap reads it at the start and on RESCAN.
- It plays WAV (also RF64 and BW64, the forms above 4 GB), AIFF, FLAC, MP3, AAC / M4A, ALAC and Ogg Vorbis (symphonia). It decodes each file into memory at
  48 kHz stereo when a cart takes it.
- The playlists are in `carts.json`, next to the log of the Tap. A playlist pick, SAVE, SAVE AS and DELETE write it.
- **A playlist follows its files.** `carts.json` keeps the path of each file (`tracks`) and beside it its address (`assets`:
  `{track, address: "urn:uuid:…"}`), made from the UUID (Universally Unique Identifier) in the file. So a file that was moved
  or renamed is found again at RESCAN and at the start, and the same list opens on another computer. The library is looked at
  first, then the asset catalogue of the Tap is asked. A cart that plays goes on.
  - Another file at the old place is not taken for it: the cart stays empty, and `error` says so. Pick the file again to use it.
  - A file that is not there now keeps its place in the list, and comes back when its drive does.
  - A file without a UUID keeps only its path.
  - An older list gets its addresses at the first start; its paths do not change. An older Tap reads the paths of a newer
    list. When it saves that list the addresses are gone, and the next start of a newer Tap makes them again.
- Each PL400 is one stereo 48 kHz MXL flow, `wbs-carts-pl400-<n>`: its four carts added together.

### A start on a sample, and a log that plays by itself

A key starts its cart with the next block that the Tap writes: 5 milliseconds, or 20 at rest. Two more ways start on **one
sample of the media clock** (the sample count of the flows at 48 kHz, the same that PTP (Precision Time Protocol) time
gives), inside a block:

- `{"play": [m, c], "at": s}`: the cart is silent until the sample `s`, then plays from its first frame. The key takes the
  start back. A sample that has passed starts at once.
- **The log player** (`{"log": …}`, [WBSps.ca-Site-building-tools#165](https://github.com/WardBeckSystems/WBSps.ca-Site-building-tools/issues/165)):
  1 to 16 items play one after the other into the flow of one PL400, beside its carts. Each item starts on the sample
  that the cue markers of the item before give:

  **next start = start of this item + (`segue_start` - `audio_start`)**, in samples of the output.

| Marker of an item | What the log player does with it |
|---|---|
| `audio_start`, `audio_end` | The first and the last sample that it plays. None: the whole file |
| `segue_start` | The next item starts here, when it follows by `segue` (or names no transition). None: after the last sample |
| `segue_end` | From here the item is silent, when the next one came by a segue |
| `fade_up_end` | The level rises in a straight line from the first sample to here |
| `fade_down_start` | The level falls in a straight line from here to its last sample |
| The other markers of `wbs-cue-markers` | Nothing |

- A marker is a sample number at the rate of its file, given as `sample_rate`. It is brought to 48 kHz once, and the part
  of a sample is dropped. It can be a number, or an object with `sample`.
- `transition` says how an item follows the one before: `segue`, `play` (after its last sample) or `stop` (the log waits
  there for the next `{"log": {"play": true}}`).
- An item names its recording by its address `urn:uuid:…` (the library is looked at first, then the asset catalogue of
  the Tap is asked) or a file of the library by `track`.
- Each file is decoded whole into memory first. Nothing plays before every item up to the next `stop` is ready. A marker
  outside its sound, or before one that it must follow, is refused with its reason in `error` of the item.
- The rack does not look for markers. The as-run plugin of the Tap sends a part of a day log with the markers that the
  asset catalogue keeps: `POST /api/as-run {"action": "cart_log", …}`.
- MATCH does not change an item of the log: it plays as its file is. LOOP and COMPARE are for the carts.
- Each item is one airing of the as-run log, with the time of its first sample.
- There is no face for the log yet: it is used by its route.

## The AUDIENCE and LAFF BOX engines

This crate also plays two more racks. Their faces are in the XTM (`src/views/audience-view.ts`,
`src/views/laff-box-view.ts`). The sounds are your own files. A `.sweet.wbs.json` file says which file each key plays. It
follows its files in the same way as a playlist: `assets` in it has their addresses.

**AUDIENCE**: nine players, each a stereo 48 kHz flow `wbs-crowd-<n>`. Five play loops, two play laughs and two play
hoots. The folder is `~/Music/Audience` (or `WBS_AUDIENCE_DIR`), with one folder for each audience.

```
GET  /api/crowd  {directory, audiences, audience, size, library: [{path, name, seconds}],
                  modules: [{flow, kind, slots: [{track, name, seconds, position_seconds, playing, ready, error}]}], error}
POST /api/crowd  one of: {"audience": name}  {"size": "small" | "medium" | "large" | "arena"}
                 {"play": [module, slot]}  {"assign": [module, slot], "track": path}  {"rescan": true}
```

**LAFF BOX**: 32 keys, one stereo 48 kHz flow `wbs-laff`. The folder is `~/Music/Laff Box` (or `WBS_LAFF_DIR`).

```
GET  /api/laff   {directory, speed_percent, clutch, library: [{path, name}],
                  keys: [{track, name, playing, ready, error}], flow, error}
POST /api/laff   one of: {"press": key}  {"release": key}  {"speed": 50 … 200}  {"clutch": true | false}
                 {"assign": key, "track": path}  {"rescan": true}
```

`module`, `slot` and `key` start at 0.

## Files

| File | Job |
|---|---|
| `web/LIBRARY.ts` | The XTM face and its keys (`libraryHtml`, `paintLibrary`, `libraryClick`) |
| `web/library.css` | The look of the face |
| `rust/src/lib.rs` | The crate root: the shared state (playlists, carts, library), the constants and `flow_id` |
| `rust/src/store.rs` | The disk: the library folder and its scan, carts.json (load and save), and the files that moved |
| `rust/src/player.rs` | The audio: loads the tracks into the carts (decode threads, cache) and writes the four PL400 flows |
| `rust/src/api.rs` | GET and POST /api/carts, and the devices list |
| `rust/src/log_player.rs` | The log player: a short log into one PL400, each item on the sample of its marker |
| `rust/src/segue.rs` | The cue markers of an item, and the sample on which each item starts |
| `rust/src/crowd.rs` | The AUDIENCE rack (`/api/crowd`) |
| `rust/src/laff.rs` | The LAFF BOX (`/api/laff`) |
| `wbs_fault_detectors::matched` (M458S-Signal-Presence) | The loudness and the true peak of each file, and the MATCH gain (shared with the A/V player) |
| `rust/src/decode.rs` | Decodes a file to 48 kHz stereo, and reads its length |
| `rust/src/plugin.rs` | Plugs the rack into the Tap: routes, devices, signal path, parameters |
| `rust/examples/use_it.rs` | A small program that uses the crate |
| `module.json` | The card of the module: its number, its engine and its guide |
| `rust/build.rs` | Writes the endpoint catalogue of the plugin |
| `test/module-test.json` | The view, the selectors, the crate and the API keys that `tools/module-test.mjs` checks |

The face uses the client of `/api/carts` (PL400.WBSps.ca `web/carts.ts`) through the shell
(`src/modules/carts-client.ts`), not from the PL400 repo.

The repo has two clones: the XTM mounts it as `Cart-Library.WBSps.ca/` (for `web/`), and the
[Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) mounts it as
`modules/Cart-Library.WBSps.ca/` and builds `rust/` in its workspace (the `plugin/` contract of the Tap).

## Install and deploy

1. Install the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap). On Linux, run `bash install.sh` from its download (see its README for the other systems).
2. The players are built into the Tap. Put your cart files in `~/Music/Carts` on that computer.
3. The face is part of the XTM (Ward-Beck XTM console) build. There is no separate install for it.
4. To deploy a change, push this repository. Then move the submodule pointer in the XTM and the dependency in the Audio Tap, and build them again.

## MIDI (Musical Instrument Digital Interface) 2.0 profile

See [midi/README.md](midi/README.md) and [midi/profile.json](midi/profile.json). It lists the `carts/…` parameters. The AUDIENCE and LAFF BOX engines publish no parameters.
The profile is a draft under the development manufacturer identifier 7D. It is not registered with the MIDI Association.
The XTM tool `tools/midi2_profiles.py` writes these files. Do not edit them by hand.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git. On Linux, first install `libasound2-dev libudev-dev pkg-config`.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```

## Licence

Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
