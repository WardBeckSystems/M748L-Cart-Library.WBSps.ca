# MIDI 2.0 profile: Cart-Library.WBSps.ca

Draft, under the development manufacturer identifier 7D. Written by `tools/midi2_profiles.py`; do not edit by hand.

## Profile messages (universal System Exclusive sub-ID 2)

| Sub-ID | Message |
|---|---|
| `20` | Profile Inquiry |
| `21` | Reply to Profile Inquiry |
| `22` | Set Profile On |
| `23` | Set Profile Off |
| `24` | Profile Enabled Report |
| `25` | Profile Disabled Report |

## carts (bucket PLAYOUT, 15)

Profile `7D 00 00 0F 01`. Resources: ResourceList, DeviceInfo, State, X-Blocks.

Blocks and connections: [BLOCKS.md](../BLOCKS.md).

| Parameter | Kind |
|---|---|
| `carts/N/N/loop` | bool |
| `carts/N/N/loop/toggle` | action |
| `carts/N/N/play` | action |
| `carts/N/N/playing` | bool |
| `carts/N/N/track` | text |
| `carts/N/screw` | action |
| `carts/match` | bool |
| `carts/match/toggle` | action |
