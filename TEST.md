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
| `cargo test -p wbs-carts` (in the checkout of the Audio Tap) | A playlist puts four tracks on each PL400. The flow ids. The devices list (the library and four players). The signal path of a PL400 flow. The AUDIENCE sweet file and laugh end. The LAFF BOX keys and clutch. Each registry parameter reads a value, and each set body parses. The resampler gives the right length. A sine reads its level and is brought to -23 LUFS; a boost stops at -1 dBTP; MATCH and COMPARE are set and toggled. Two files of different loudness come out equally loud, and the files stay as they were. A file that is not measured, or that changed, never gets an old gain. A matched play takes no memory on the audio thread. A cart with `at` starts on its sample inside a block, and the as-run log has that sample. The arithmetic of a segue, markers at another sample rate, markers that are refused, the two fades. **A log of three items rendered in blocks of many lengths: each item starts on the sample of the segue marker of the one before, the sound is the expected sum to the last bit, the pass takes no memory, and each item is one airing.** A log that waits at a `stop`, and a log that is stopped. |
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

7. The log player (it has no face: use `curl`). Put three files `one.wav`, `two.wav` and `three.wav` in the library, each
   longer than 10 seconds at 48 kHz, and push RESCAN. Send
   `curl -s localhost:8467/api/carts -d '{"log": {"player": 0, "play": true, "items": [{"track": "one.wav", "sample_rate": 48000, "markers": {"segue_start": 240000}}, {"track": "two.wav", "sample_rate": 48000, "markers": {"segue_start": 240000}}, {"track": "three.wav"}]}}'`.
   Make sure that `log.state` of `curl -s localhost:8467/api/carts` goes from `loading` to `playing`, that the second file
   starts 5 seconds after the first while the first still sounds, and the third 5 seconds after the second.
8. In that answer, make sure that `start_sample` of the second item is that of the first plus 240000, and that of the third
   240000 more. Record `wbs-carts-pl400-1` (SPROCKETS) and look at the recording: the first sample of the second file is
   240000 samples after the first sample of the first file.
9. `curl -s 'localhost:8467/api/as-run?day=<today>'`: make sure that each of the three files is there once, `completed`.

Last test by hand: not recorded. Steps 7 to 9 were not tried on a running Tap.

## Links

[.github/workflows/links.yml](.github/workflows/links.yml) checks each Markdown link on each push, each pull request
and each week (two at a time; a 429 counts as a pass). To check outside links too, add `--external` to the command
above.

## Test this repository alone

A clone of this repository is enough: the shared crates come from git. On Linux, first install `libasound2-dev libudev-dev pkg-config`.

```sh
cargo test --locked --manifest-path rust/Cargo.toml
```
