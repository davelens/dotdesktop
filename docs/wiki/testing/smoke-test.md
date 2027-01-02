[Back to Testing](./index.md)

# Smoke test

End-to-end checks of the real binary in a private headless Sway, with test clients for drag and drop, the clipboard and the keyboard.

`bin/smoke`

## Workflow

- Starts its own Sway (`WLR_BACKENDS=headless`, `tests/smoke/sway.conf`), reads the socket from the log, exports `WAYLAND_DISPLAY` and `SWAYSOCK`; skips with `smoke: skip (sway not found)` without Sway (`SWAY_BIN`).
- Every desktop start unsets `XDG_STATE_HOME` / `XDG_DATA_HOME` and sets `HOME="$tmp/home"`; fixtures are in `tests/smoke/share`. Drop sources on a second filesystem live in a `/dev/shm/dotdesktop-smoke.*` folder (`$xfs`).
- Test clients: `crates/desktop/examples/dnd_client.rs` (send, receive, band), `clip_client.rs`, `fm1_service.rs` (private D-Bus).
- Each block ends with `smoke: <name> ok`; the run ends with `smoke: ok`. RSS: `smoke: rss_kb=` and `smoke: niri rss_kb=`.
- The default-folder probes hide each system icon separately. The private file manager checks both shortcut URIs. The Trash drop checks the hover highlight, group undo and redo, and a drop from another app. The system icons block checks the centered Empty Trash dialog, selects No, verifies the file remains, then tests both Yes and Enter in the temporary home. The smoke test checks the full and empty trash pixels, external changes and a full trash at restart. Both shortcuts move separately and together. Undo, redo and restart check their positions.
- The rename check selects words with Ctrl+Shift+arrows, moves and deletes by word with Ctrl or Left Alt, and clears the name with Ctrl+A and Delete.
- The restart run uses `WAYLAND_DEBUG=client` to check that the desktop requests the default cursor when the pointer returns after a drag.
- Late blocks, in order: outputs (shrink, grow, loss, none, back), output choice (`--output HEADLESS-4`), nested niri (`NIRI_BIN`, skips without niri), then a fifth desktop for scale (`output * scale 1.5`) and connection loss (kills the Sway; last block).

## Helpers

| Helper | Use |
|---|---|
| `wait_for <file> <regex>` | Wait up to 10 s for a line |
| `after <n> <regex>` | Wait for a line in the run log after line `n` |
| `logged <n> <line>…` | Exact lines present after line `n` |
| `in_order <n> <line>…` | Exact lines in order (defined late in the script; earlier blocks use `logged`) |
| `quiet_after <n> <regex>` | No such line within 0.3 s |
| `expect_dnd <n> <line>…` | All `^dnd ` lines after `n`, exactly |
| `expect_after`, `expect_positions`, `pixels <x> <y> <rgb>…` | Icon lines, the positions file, screen pixels (grim; skipped without it) |

## Adding a step

Set `mark=$(wc -l <"$tmp/run.log")`, act (test client or `swaymsg -s "$SWAYSOCK" …`, never without `-s`), wait with `after`, check with the helpers, `echo "smoke: <name> ok"`. New processes go into the `cleanup` PID list; kill only stored PIDs.
