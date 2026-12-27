# M5b goal: when the compositor closes the layer surface (its output goes), the desktop does not exit: it makes a new layer surface on the compositor's choice of output and builds the icons on it, or with no output left waits for the next `wl_output`, proven by a headless Sway smoke block that unplugs outputs

Second slice of milestone M5 (Outputs) in [desktop-plan.md](desktop-plan.md). Predecessor: [M5a](desktop-m5a-goal.md) (done 2026-12-28, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 75 and `fileops` 94 tests, 70 `… ok` smoke lines with `fc-match`, `rss_kb` 14536 – 14720 in the debug build). It builds on `crates/desktop/src/main.rs` (the layer surface made in `main` with `layer_shell.create_layer_surface(…)`, `State.layer`, `State.viewport`, `State.configured`, `LayerShellHandler::closed` that sets `exit`, `LayerShellHandler::configure` and its first-configure branch that calls `State::sync`, `OutputHandler::new_output`), `crates/desktop/src/icon.rs` (`DesktopIcon::destroy`), `crates/desktop/src/menu.rs` (`State::menu_close`), `crates/desktop/src/rename.rs` (`Edit::destroy`), `crates/desktop/src/dnd.rs` (`Dnd.press`, `Dnd.band`, `Dnd.last_press`), `crates/desktop/src/select.rs` (`State::band_end`) and the `bin/smoke` Outputs block (third desktop on `$tmp/out`, ends with `smoke: outputs grow ok`).

## Slicing

Cut in the [M5a brief](desktop-m5a-goal.md#slicing), approved by delegation (user AFK).

- M5a (done): output size: a layer configure with a new size re-lays out the grid.
- **M5b**: output loss: when the compositor closes the layer surface, make a new one on the compositor's choice of output and build the icons on it; with no output left, wait for the next `wl_output`; no exit.
- M5c: output choice: `--output <name>` puts the desktop on the `wl_output` with that name; it moves back when that output comes back.
- M5d: compositor matrix and M5 gate: nested niri detection fix, clean exit on connection loss, RSS, the user's Nautilus hand check on Sway and nested niri, the plan's "Done when" items.

## Scope

### Facts settled in a trial run while this brief was written

Private headless Sway 1.12 with `tests/smoke/sway.conf`, the M5a debug build with `WAYLAND_DEBUG=1`, every `swaymsg` with `-s` to the private socket:

- `swaymsg -s "$SWAYSOCK" create_output` gives `success: true` and a second output `HEADLESS-2`, not focused, with logical size 1920 × 1080.
- `swaymsg -s "$SWAYSOCK" output HEADLESS-1 unplug` gives `success: true`. The desktop gets, in one batch, `zwlr_layer_surface_v1.closed` first and then `wl_registry.global_remove` of `HEADLESS-1`; `HEADLESS-2` then has logical position (0, 0). The desktop exits now (`closed` sets `exit`; it destroys the layer surface and the `wl_surface`, the process ends).
- Because `closed` comes before `global_remove`, `OutputState` still lists the lost output when `closed` runs. The new layer surface is made with output `None`, so the compositor chooses from its outputs when it handles the request (after its removal).

To trace in the run: what Sway 1.12 does with a layer surface made with output `None` when no output is left. Expected: it sends `closed` before any configure. The rule below works in both cases (closed at once, or kept without a configure); record the lines seen in the Outcome.

### Make the layer surface again (`crates/desktop/src/main.rs`)

- Move the layer surface set-up out of `main` into `fn layer_surface(layer_shell: &LayerShell, compositor: &CompositorState, keyboard: bool, qh: &QueueHandle<State>) -> LayerSurface`: a new `wl_surface`, `create_layer_surface(…, Layer::Bottom, Some("dotdesktop"), None)`, `Anchor::all()`, exclusive zone 0, keyboard interactivity (`OnDemand` when `keyboard`, else `None`), and the first commit without a buffer. `main` calls it; the viewport is then made on `layer.wl_surface()` (the same order of requests before the first commit as now: `get_viewport` may come after `create_layer_surface`, both before the first commit, so make the viewport before that commit or move the commit out of the helper; the run picks one and keeps the M4d / M5a smoke lines unchanged).
- `State` gets `layer_shell: LayerShell`, `keyboard: bool` and `lost: bool` ("The layer surface was closed; set until the first configure of a new one.").
- New `State::new_layer(&mut self, qh)`: destroys the old viewport (`WpViewport::destroy`) before the old surface, replaces `self.layer` with `layer_surface(…)` (dropping the old `LayerSurface` destroys its role object, then its `wl_surface`), makes a new viewport on the new surface when `self.viewporter` is `Some`, and prints `layer new`. The background buffer stays (`SinglePixel` and `TinyShm` reuse it; `FullShm` makes it again in `configure`, as now).
- `LayerShellHandler::closed`:
  1. Print `layer closed`.
  2. Tear down everything on the old surface, with no commit on it: `self.menu_close("layer")` (prints `menu close reason=layer` when a menu is open); an open edit: take it, print `rename cancel uri=<uri>` and `edit.destroy()` (as in `sync`); the pointer state in `dnd.rs` (new `State` method there: `press = None`, `last_press = None`, a band through `band_end`); `self.entries` = the icons' entries in icon order; each icon `destroy()` (silent: no `remove` line). `saved`, `dropped`, `rasters`, `cursor`, the clipboard and a running outgoing drag stay.
  3. When `self.configured` (the closed surface had a configure): `self.new_layer(qh)`. Else print `layer wait` (a surface closed before its first configure: no output is left, so a new one would be closed again).
  4. `self.configured = false; self.lost = true`. No `exit`.
- `OutputHandler::new_output`: when `self.lost && !self.configured`, `self.new_layer(qh)`.
- `LayerShellHandler::configure`: the first-configure branch also sets `self.lost = false`. It already sets `width` and `height`, runs `sync` on `entries` (icons in their saved cells; a saved row outside a smaller grid takes the first free cell through `positions::place`) and prints `configured <w>x<h>` again for the new surface.
- `update` before a configure only replaces `entries` (as now), so watch events while the desktop waits are not lost.
- No new unit test: the change is Wayland event handling; the rebuild is `sync` with `saved` (covered by the `positions` tests and the M1a – M5a smoke blocks); the smoke steps below test the Wayland side.

### Smoke test (`bin/smoke`)

Three steps in the Outputs block, after `smoke: outputs grow ok` and before the SIGTERM of the third desktop. o5 is still selected from the M5a steps; the positions file is `$shrunk`. `$out_labels` is 8 when `labels` is 5, else 0.

1. Loss: `keys out2 1 rclick:700:300`; `after "$mark" '^menu configure '` (a desktop menu is open; click before `create_output`, because the test client's `motion_absolute` extent is the first output). `swaymsg -s "$SWAYSOCK" create_output >/dev/null`; wait until `swaymsg -s "$SWAYSOCK" -t get_outputs` names `HEADLESS-2`. `mark=…`; `swaymsg -s "$SWAYSOCK" output HEADLESS-1 unplug >/dev/null`; `after "$mark" '^configured 1920x1080$'`; `in_order "$mark"` `layer closed`, `menu close reason=layer`, `layer new`, `icons=8 rasters=1 labels=$out_labels`, `configured 1920x1080`; exactly 8 `^icon ` lines after the mark, among them `icon x=224 y=24 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=$out_uri/o5.txt`; `quiet_after "$mark" '^(positions saved=|remove |layer wait)'`; `kill -0 "$desk_pid"`; the positions file is `$shrunk`; `pixels 256 56 26a269 160 276 26a269 64 386 000000 212 20 000000` (o5 and o4 in their cells on `HEADLESS-2`, the selection gone). Echo the lines after the mark as `smoke: run: …`. `smoke: outputs loss ok`.
2. No output: `mark=…`; `swaymsg -s "$SWAYSOCK" output HEADLESS-2 unplug >/dev/null`; `after "$mark" '^layer wait$'`; `in_order "$mark"` `layer closed`, `layer new`, `layer closed`, `layer wait`; `quiet_after "$mark" '^(icon |configured |positions saved=)'`; `kill -0 "$desk_pid"`. Echo the lines. `smoke: outputs none ok`.
3. Back: `mark=…`; `swaymsg -s "$SWAYSOCK" create_output >/dev/null`; `after "$mark" '^configured 1920x1080$'`; `in_order "$mark"` `layer new`, `icons=8 rasters=1 labels=$out_labels`, `configured 1920x1080`; exactly 8 `^icon ` lines; `quiet_after "$mark" '^(positions saved=|remove |layer closed)'`; the positions file is `$shrunk`; `pixels 256 56 26a269 160 276 26a269 64 386 000000`. Echo the lines. `smoke: outputs back ok`.

Then the existing SIGTERM and exit 0 check of the third desktop. When step 2 shows that Sway keeps the surface without a configure (no second `layer closed`), step 2 checks `layer closed`, `layer new` and no later configure, and step 3 checks `layer new` from `new_output`; record this under differences.

Numbers: cell (c, r) → icon (32 + 96c, 24 + 110r); o5 cell (2, 0) → icon (224, 24), centre (256, 56); o4 cell (1, 2) → centre (160, 276); (64, 386) is the empty cell (0, 3); (212, 20) is o5's highlight corner (M5a). `grid_rows(1080)` = 9, so every saved cell of `$shrunk` fits and no icon moves. `26a269` is the fixture `text-x-generic.svg` centre.

## Decisions

- A new layer surface with output `None` on a loss (approved by delegation (user AFK): the M5a slicing says "the compositor's choice"; `--output` comes in M5c).
- The icons are destroyed and built again on the new surface (approved by delegation (user AFK): a subsurface cannot change its parent in `wl_subcompositor`, so every icon, label and highlight must be made again; `sync` with `saved` already does it).
- The selection is not kept over a loss; an open menu, an edit and a pointer press or band end (approved by delegation (user AFK): an output loss is rare; keeping the selection needs selected URIs kept until the next configure. A follow-up.) The cursor URI, the clipboard and a running outgoing drag stay: they do not belong to the old surface.
- Wait for `new_output` only when a surface is closed before its first configure (approved by delegation (user AFK): `OutputState` still lists the lost output when `closed` comes, so "no output left" cannot be read from it; a surface closed before any configure means the compositor had no output for it, and the `lost && !configured` rule in `new_output` also covers a compositor that keeps such a surface without a configure).
- No commit on the closed surface during the teardown (approved by delegation (user AFK): the compositor has destroyed its role object; `rename_cancel` is not used because it commits the layer surface).
- The smoke steps go at the end of the M5a Outputs block with the same third desktop (approved by delegation (user AFK): every earlier block and its oracle stay unchanged; `create_output` and `unplug` change the outputs of the private Sway only, and no later block needs `HEADLESS-1`).
- Safety scope: as in `docs/memory/safety.md`. The third desktop start keeps `-u XDG_STATE_HOME`, `-u XDG_DATA_HOME` and `HOME="$tmp/home"`; the fixture folder and the positions file are in `$tmp`. Every new `swaymsg` has `-s "$SWAYSOCK"` of the private headless Sway (a wrong socket path fails the command and reaches no other Sway). No IPC to the user's Sway session, no file writes outside the repository, `$tmp` and test temporary folders, no system package installs, no commits (reserved for the user).

## Reference

- [wlr-layer-shell-unstable-v1](https://wayland.app/protocols/wlr-layer-shell-unstable-v1): `zwlr_layer_surface_v1.closed` ("the surface is no longer shown … the client should destroy the resource after receiving this event, and create a new surface if they so choose") and `zwlr_layer_shell_v1.get_layer_surface` (output `null`: the compositor chooses).
- [Wayland core `wl_subcompositor.get_subsurface`](https://wayland.app/protocols/wayland#wl_subcompositor:request:get_subsurface): the parent is fixed at creation.
- Sway 1.12 `sway(5)` (`man 5 sway`): `create_output`; `sway-output(5)` (`man 5 sway-output`): `output <name> unplug`.
- The M5a behaviour of `bin/smoke` (70 `… ok` lines with `fc-match`) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 75, `fileops` 94.
2. No new crate — Check: `git diff Cargo.lock`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the M5a baseline with all their existing checks, `smoke: outputs grow ok` unchanged.
4. Loss — Check: the same `bin/smoke` run. Pass: `smoke: outputs loss ok` with the lines, positions file and pixels of Scope step 1.
5. No output and back — Check: the same `bin/smoke` run. Pass: `smoke: outputs none ok` and `smoke: outputs back ok` with Scope steps 2 and 3; the third desktop exits 0 after SIGTERM; `smoke: ok`; three more `… ok` lines than the M5a baseline.
6. Code — Check: `rg -n 'exit = true' crates/desktop/src/main.rs`; `rg -n 'fn new_layer|fn layer_surface' crates/desktop/src/main.rs`; `rg -c 'create_layer_surface' crates/desktop/src/main.rs`. Pass: the first finds only the signal handler line; the second finds two lines; the count is 1.
7. Stable, skip paths and session — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; `pgrep -af 'sway|dotdesktop|dnd_client|clip_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a run; `rg -n 'pkill|killall' bin tests crates`; `rg -n 'swaymsg' bin tests crates`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `rg -c -- '-u XDG_DATA_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop`, `ls -A ~/Desktop` and `find ~/.local/share/Trash -maxdepth 2 2>/dev/null | sha256sum` before and after the runs. Pass: all 3 exit 0, each with the three new `smoke: outputs … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`; pgrep shows only the user's session processes; `pkill|killall` finds nothing; every `swaymsg` line has `swaymsg -s "$SWAYSOCK"`; the counts are 4 each; all three before/after results are the same.
8. Records — this brief's Outcome (the `layer …` lines of steps 1 – 3, what Sway does with a surface and no output, `rss_kb` of the first desktop, differences from Scope, follow-ups: at least the selection is lost on an output loss); RUST.md "Milestones" item 5 (a closed layer surface is made again on the compositor's choice of output; with no output the desktop waits); in [desktop-plan.md](desktop-plan.md): the M5b row `done` with a link to this brief, the `Next:` line set to `M5c — …` (its row), and follow-up lines under M5 for this slice's limits. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-28: when the compositor closes the layer surface, the desktop makes a new one with output `None` (`State::new_layer`, `fn layer_surface` in `crates/desktop/src/main.rs`) and builds the icons on it at its first configure; a surface closed before its first configure prints `layer wait`, and the next `new_output` makes a new one. No exit. The headless Sway Outputs block proves loss, no output and back.

Evidence per checklist item:

1. `cargo test --workspace`: exit 0; `dotdesktop` 75 passed, `fileops` 94 passed.
2. `git diff --stat Cargo.lock crates/*/Cargo.toml`: empty. No new crate.
3. `bin/smoke`: exit 0; every M5a `… ok` line, `smoke: outputs grow ok` unchanged.
4. `smoke: outputs loss ok`. Lines after the mark: `layer closed`, `menu close reason=layer`, `layer new`, 8 `icon` lines (o5 `icon x=224 y=24 … uri=file://$tmp/out/o5.txt`) with 8 `label` lines, `icons=8 rasters=1 labels=8`, `configured 1920x1080`; no `positions saved=`, `remove` or `layer wait` line; the desktop still runs; positions file = `$shrunk`; pixels (256, 56), (160, 276) `26a269`, (64, 386), (212, 20) `000000`.
5. `smoke: outputs none ok`: `layer closed`, `layer new`, `layer closed`, `layer wait`; no `icon`, `configured` or `positions saved=` line; the desktop still runs. `smoke: outputs back ok`: `layer new`, 8 `icon` lines (o5 at (224, 24)), `icons=8 rasters=1 labels=8`, `configured 1920x1080`; no `positions saved=`, `remove` or `layer closed` line; positions file = `$shrunk`; pixels (256, 56), (160, 276) `26a269`, (64, 386) `000000`. The third desktop exits 0 after SIGTERM; `smoke: ok`; 73 `… ok` lines (M5a: 70).
6. `rg -n 'exit = true' crates/desktop/src/main.rs`: only `_ => state.exit = true,` (the signal handler). `rg -n 'fn new_layer|fn layer_surface'`: 2 lines. `rg -c 'create_layer_surface'`: 1.
7. 3 more `bin/smoke` runs: each exit 0, 73 `… ok` lines, the three `smoke: outputs … ok` lines. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`. `pgrep -af …` after the runs: only the user's session processes (`sway`, `swaybg`, `swayidle`, uwsm, tmux) and the check shell. `rg -n 'pkill|killall' bin tests crates`: nothing. `rg -n 'swaymsg' bin tests crates`: 7 lines, each with `swaymsg -s "$SWAYSOCK"`. `-u XDG_STATE_HOME` and `-u XDG_DATA_HOME` counts in `bin/smoke`: 4 each. `ls ~/.local/state/dotdesktop` (missing), `ls -A ~/Desktop` and the trash `sha256sum`: the same before and after the runs.
8. Records: this Outcome; RUST.md "Milestones" item 5; `desktop-plan.md` M5b row `done`, `Next:` M5c, M5b follow-ups under M5. Final `bin/check`: exit 0.

What Sway 1.12 does with a layer surface made with output `None` when no output is left: it sends `closed` before any configure (`layer closed` after `layer new`, then `layer wait`). On `HEADLESS-1 unplug` the open xdg_popup gets no `popup_done` before `closed`: the menu closes with `reason=layer`.

`rss_kb` of the first desktop (debug build): 14624 – 14756 over 5 runs (M5a: 14536 – 14720).

Differences from Scope:

- `closed` replaces `entries` with the icons' entries only when `self.configured`. The first trial run replaced them always: the second `closed` (before a configure, no icons) emptied `entries`, and step 3 showed `icons=0`. Before a configure, `entries` is the list.
- The commit is out of `layer_surface`: `main` and `new_layer` make the viewport on the new surface, then commit. In `main` the viewport now comes after `create_layer_surface` (before the first commit, as allowed); the earlier smoke lines are unchanged.
- The pointer state method in `dnd.rs` is `State::pointer_reset`.
- The edit's buffer is destroyed after the icons (as `Edit::destroy` asks); its `rename cancel` line comes before the icon teardown.
- `bin/smoke`: the `HEADLESS-2` wait reads `swaymsg -s "$SWAYSOCK" -t get_outputs` into a `[[ … == *HEADLESS-2* ]]` test (no `grep -q` in a pipe under `pipefail`); a helper `out_icons` checks the 8 `icon` lines and o5's line in steps 1 and 3; every wait fails with a message.

Follow-ups:

- The selection is lost on an output loss.
- An open menu, an edit (its text) and a pointer press or band end on an output loss.
- A compositor that keeps a surface without a configure when no output is left: covered by `new_output` (`lost && !configured`), not tested (Sway closes it at once).
- A `new_output` while a new surface waits for its first configure makes one more surface; harmless, not tested.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
