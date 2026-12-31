# Block diagrams: Cart-Library.WBSps.ca

Written from `blocks.json` by `tools/block_diagrams.py`; do not edit by hand. Solid lines: audio or data. Dotted lines: side chain or control.

## M748L Cart Library (files and playlists)

Read from: [rust/src/store.rs](rust/src/store.rs), [rust/src/decode.rs](rust/src/decode.rs), [rust/src/lib.rs](rust/src/lib.rs), [rust/src/api.rs](rust/src/api.rs)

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

| Block | Role | What it does | Parameters |
|---|---|---|---|
| CART FILES | store | Sound files under Music/Carts | – |
| PLAYLIST | control | Track of each cart; the screw steps a module four places on | `carts/N/N/track` `carts/N/screw` |
| DECODE | processor | To stereo (mono doubled, further channels dropped), kept in memory | – |
| RESAMPLE | processor | To 48 kHz by linear interpolation | – |
| LOUDNESS MEASURE | detector | Weighted integrated loudness; true peak; match gain to -23 LUFS (Loudness Units relative to Full Scale), a gain upward stops at -1 dBTP (decibels true peak) | – |

## PL400 Cart players (four modules of four carts)

Read from: [rust/src/player.rs](rust/src/player.rs), [rust/src/api.rs](rust/src/api.rs)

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

| Block | Role | What it does | Parameters |
|---|---|---|---|
| PLAY KEYS | generator | Push plays from the start, next push stops; no fade | `carts/N/N/play` `carts/N/N/playing` |
| LOOP | switch | Starts the file again at its end, else stops | `carts/N/N/loop` `carts/N/N/loop/toggle` |
| MATCH GAIN | gain | With MATCH on at the push, the file's match gain; unity with MATCH off or a file that is not measured. COMPARE: one gain rule for the four carts, so that all reach one loudness | – |
| MODULE SUM | mixer | The four carts of a module added | – |
| PL400 OUT | output | One stereo flow per module | – |

## LAFF BOX Laff Box (32 keys)

Read from: [rust/src/laff.rs](rust/src/laff.rs)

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

| Block | Role | What it does | Parameters |
|---|---|---|---|
| 32 KEYS | control | A key sounds while held | – |
| SOUND FILES | store | Stereo 48 kHz from Music/Laff Box | – |
| SPEED / CLUTCH | control | Speed 50 to 200 per cent, pitch follows; the clutch runs down or up at 2 per second | – |
| VARISPEED READ | processor | Each held key reads its file with linear interpolation | – |
| KEY ENVELOPE | gain | Opens in 5 ms, fades in 250 ms after release | – |
| SUM | mixer | All keys added | – |
| LAFF OUT | output | Stereo flow wbs-laff | – |

## AUDIENCE Audience rack (five loop, two laugh, two hoot players)

Read from: [rust/src/crowd.rs](rust/src/crowd.rs)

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

| Block | Role | What it does | Parameters |
|---|---|---|---|
| AUDIENCE FILES | store | A folder per audience, stereo 48 kHz | – |
| PLAY KEYS | control | Push plays, next push stops | – |
| AUDIENCE SIZE | control | 1, 2, 4 or 8 voices per sound | – |
| VOICES | delay | Loops: voices spread evenly over the file; laughs and hoots: 70 ms apart | – |
| VOICE GAIN | gain | 1 / square root of the number of voices | – |
| PLAYER SUM | mixer | The playing sounds of a player added | – |
| AUDIENCE OUT 1-9 | output | One stereo flow per player | – |
