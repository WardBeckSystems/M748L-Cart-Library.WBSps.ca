# Test: M748L Cart LIBRARY

The cart library manager: the playlists that the PL400s play.

## Automated test

From a clone of this repository alone: `node test/run.mjs` (it fetches the shell that
[module-interface.json](module-interface.json) names and writes `test/results/`; the guide is "Test a module" in the XTM's
[docs/SDK.md](https://github.com/WardBeckSystems/XTM.WBSps.ca/blob/main/docs/SDK.md#test-a-module)).

Run this command in the XTM ([XTM.WBSps.ca](https://github.com/WardBeckSystems/XTM.WBSps.ca), where this repo is a
submodule):

```sh
node tools/module-test.mjs Cart-Library.WBSps.ca
```

The command uses [test/module-test.json](test/module-test.json). It checks these items:

| Check | What it checks |
|---|---|
| Links | Each link in the Markdown and HTML of this repo goes to a file that git tracks, and each `#anchor` goes to a heading. |
| `cargo test -p wbs-carts` (in the checkout of the Audio Tap) | A playlist puts four tracks on each PL400. The flow ids. The devices list (the library and four players). The signal path of a PL400 flow. The AUDIENCE sweet file and laugh end. The LAFF BOX keys and clutch. Each registry parameter reads a value, and each set body parses. The resampler gives the right length. A sine reads its level and is brought to -23 LUFS; a boost stops at -1 dBTP; MATCH and COMPARE are set and toggled. Two files of different loudness come out equally loud, and the files stay as they were. A file that is not measured, or that changed, never gets an old gain. A matched play takes no memory on the audio thread. |
| The XTM, headless, on PLAYOUT → CARTS | The model number M748L shows. One `.cl-mod`, two `.cl-list`, one `.cl-pl`. No part is outside its module. No script error. |
| `GET /api/carts` (only when the Tap answers on :8467) | Status 200, JSON with the keys `library`, `playlists`, `tracks` and `dirty` |

Exit 0: each check passed or was skipped. On a failure, the reason is below the summary table. The screenshot is in
the scratch folder.

## Test by hand

Start the Audio Tap (`http://localhost:8467`) and open the XTM.

1. Put some audio files in `~/Music/Carts` (or `WBS_CARTS_DIR`). Open PLAYOUT → CARTS.
2. LIBRARY: push RESCAN. Make sure that the files show. Pick one and push ADD. Make sure that it goes to the end of
   the playlist (TRACKS).
3. TRACKS: pick a track. Make sure that UP / DOWN move it and that REMOVE takes it out. Make sure that PL400 #1 plays
   tracks 1-4 and #2 plays tracks 5-8.
4. Make sure that SAVE is on while there are changes. Push it. Make sure that it goes off. Push SAVE AS and name a
   copy. Push DELETE two times. Make sure that the playlist goes away.
5. Push BACK / NEXT. Make sure that the playlists change and that the PL400s follow.

6. Push MATCH. Play a loud file and a quiet file. Make sure that they sound equally loud (the M437 or a BS.1770 meter
   on `wbs-carts-pl400-1` reads about -23 LUFS). Push MATCH again: each file plays at its own level.

Last test by hand: not recorded.

## Links

[.github/workflows/links.yml](.github/workflows/links.yml) checks each Markdown link on each push, each pull request
and each week (two at a time; a 429 counts as a pass). To check outside links too, add `--external` to the command
above.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git. On Linux, first install `libasound2-dev libudev-dev pkg-config`.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```
