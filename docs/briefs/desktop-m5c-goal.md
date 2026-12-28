# M5c goal: `--output <name>` puts the desktop on the `wl_output` with that name; when that output goes, the desktop goes to the compositor's choice, and when it comes back, the desktop moves back to it, proven by a headless Sway smoke block with a fourth desktop

Third slice of milestone M5 (Outputs) in [desktop-plan.md](desktop-plan.md). Predecessor: [M5b](desktop-m5b-goal.md) (done 2026-12-28, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 75 and `fileops` 94 tests, 73 `… ok` smoke lines, `rss_kb` 14624 – 14756 in the debug build). It builds on `crates/desktop/src/main.rs` (the argument parse of `--desktop` in `main`, `fn layer_surface`, `State::new_layer`, `State.lost`, `State.configured`, `LayerShellHandler::closed` and its teardown steps, `LayerShellHandler::configure` and its first-configure branch, `OutputHandler::new_output`, `OutputState::new` in the `State` literal), `crates/desktop/src/menu.rs` (`State::menu_close`), `crates/desktop/src/dnd.rs` (`State::pointer_reset`), SCTK 0.21.1 `OutputState::info` → `OutputInfo::name` (`wl_output` version 4 `name`, or `zxdg_output_v1` version 2) and the `bin/smoke` Outputs block (third desktop on `$tmp/out`, ends with `smoke: outputs back ok` and its SIGTERM).

## Slicing

Cut in the [M5a brief](desktop-m5a-goal.md#slicing), approved by delegation (user AFK).

- M5a (done): output size: a layer configure with a new size re-lays out the grid.
- M5b (done): output loss: a closed layer surface is made again on the compositor's choice of output; with no output left the desktop waits for the next `wl_output`.
- **M5c**: output choice: `--output <name>` puts the desktop on the `wl_output` with that name; without it the compositor chooses (as now); when the named output comes back after a loss, the desktop moves back to it.
- M5d: compositor matrix and M5 gate: nested niri detection fix, clean exit on connection loss, RSS, the user's Nautilus hand check on Sway and nested niri, the plan's "Done when" items, the plan line removed from `AGENTS.md`.

## Scope

### Facts settled in a trial run while this brief was written

Private headless Sway 1.12 with `tests/smoke/sway.conf`, the M5b debug build with `WAYLAND_DEBUG=1`, every `swaymsg` with `-s` to the private socket, the M5b output steps replayed first (`create_output`, `HEADLESS-1 unplug`, `HEADLESS-2 unplug`, `create_output`):

- After the M5b steps the only output is `HEADLESS-3`, 1920 × 1080 at (0, 0). One more `create_output` gives `HEADLESS-4`, 1920 × 1080 at (1920, 0). A desktop without `--output` goes to `HEADLESS-3` (its surface is closed by `output HEADLESS-3 disable`).
- `wl_output` is version 4 on Sway 1.12; each output sends `name` (`HEADLESS-3`, `HEADLESS-4`), then `done` twice (the second after the `zxdg_output_v1` events). SCTK calls `new_output` after the second `done`.
- Order at start now: `get_layer_surface` and its commit go out before `OutputState::new` binds the outputs, so `zwlr_layer_surface_v1.configure` comes before the `wl_output.name` events. When `OutputState::new` runs before `layer_surface(…)`, the bind and `get_xdg_output` requests go first, and every `new_output` comes before the first configure.
- `swaymsg -s "$SWAYSOCK" output HEADLESS-4 disable` (desktop on `HEADLESS-4`): `zwlr_layer_surface_v1.closed`, then `wl_registry.global_remove`; the M5b path prints `layer closed`, `layer new`, `configured 1920x1080` on `HEADLESS-3` at (0, 0).
- `swaymsg -s "$SWAYSOCK" output HEADLESS-4 enable`: a new `wl_registry.global` (`wl_output`, version 4), and its `name` event is `HEADLESS-4` again (`create_output` never gives an old name, so `disable` / `enable` is the "comes back" step). Layout after it: `HEADLESS-3` at (0, 0), `HEADLESS-4` at (1920, 0). The surface on `HEADLESS-3` gets one more configure of the same size.
- SCTK 0.21.1 ignores events of a dropped `LayerSurface` (`LayerSurface::from_wlr_surface` upgrades a `Weak`), so a configure for a surface that the desktop has destroyed does nothing.

### Output choice (`crates/desktop/src/main.rs`)

- Argument: `--output <name>`, parsed as `--desktop` is (`args.get(i + 1)`, error `--output needs an output name`). `State` gets `output_name: Option<String>` ("The `--output` name: the output that the layer surface goes to when it exists.") and `on_output: bool` ("The layer surface was made on the `--output` output.").
- Move `OutputState::new(&globals, &qh)` out of the `State` literal to a local before `layer_surface(…)` in `main` (see the order fact above).
- `layer_surface` and `State::new_layer` get `output: Option<&wl_output::WlOutput>` and pass it to `create_layer_surface`. `main` and `closed` pass `None`. `new_layer` sets `self.on_output = output.is_some()`. The `layer new` line stays as it is.
- Move teardown step 2 of `closed` (menu close with reason `layer`, the edit's `rename cancel` line, `pointer_reset`, `entries` from the icons when `configured`, icon `destroy`, edit `destroy`) into `fn layer_teardown(&mut self)` with no commit on the layer surface. `closed` calls it; its other steps stay.
- `OutputHandler::new_output`: when `self.output_state.info(&output)` has a `name` equal to `self.output_name`: print `layer move output=<name>`, `self.layer_teardown()`, `self.new_layer(Some(&output), qh)`, `self.configured = false`. Else the M5b rule (`self.lost && !self.configured` → `self.new_layer(None, qh)`). A new `wl_output` global is never the output that the current surface is on, so the name match alone starts a move.
- `LayerShellHandler::configure`, first-configure branch: before `sync`, when `self.output_name` is `Some(name)` and `!self.on_output`, `eprintln!("warning: output {name} not found; on the compositor's choice of output")`.
- At start with `--output` and the output present: `main` makes a surface with `None` (committed, as now); the `new_output` of the named output comes before its configure and moves to a new surface on that output; the configure of the first surface is ignored (SCTK fact above). So the icons are made once, on the named output.
- No new unit test: the change is Wayland event handling and one argument; the smoke steps below test the three paths (start, loss, back).

### Smoke test (`bin/smoke`)

A new block "Output choice" after the SIGTERM and exit check of the third desktop and before `smoke: ok`. The third desktop's log moves to `$tmp/run3.log` (`run1.log` and `run2.log` are in use). The positions file is `$shrunk`; `$out_labels` and `out_icons` come from the Outputs block.

1. Choice: `swaymsg -s "$SWAYSOCK" create_output >/dev/null`; wait until `swaymsg -s "$SWAYSOCK" -t get_outputs` names `HEADLESS-4` (the same loop and fail message form as the M5b `HEADLESS-2` wait). Start the fourth desktop: `env -u XDG_DATA_HOME -u XDG_CONFIG_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME HOME="$tmp/home" XDG_DATA_DIRS="$share" XDG_CONFIG_DIRS="$tmp/xdg" "$bin" --desktop "$tmp/out" --output HEADLESS-4 >"$tmp/run.log" 2>&1 &`, `desk_pid=$!`. `wait_for "$tmp/run.log" '^configured 1920x1080$'`. `mark=0`; `in_order 0` `layer move output=HEADLESS-4`, `layer new`, `icons=8 rasters=1 labels=$out_labels`, `configured 1920x1080`; exactly 1 `^icons=` line and 1 `^configured ` line; `out_icons "output choice"`; `quiet_after 0 '^(positions saved=|remove |layer closed|warning: output)'`; positions file = `$shrunk`; `pixels 2176 56 26a269 2080 276 26a269 256 56 000000 160 276 000000` (o5 and o4 on `HEADLESS-4`, nothing on `HEADLESS-3`). Echo the run log as `smoke: run: …`. `smoke: output choice ok`.
2. Loss: `mark=…`; `swaymsg -s "$SWAYSOCK" output HEADLESS-4 disable >/dev/null`; `after "$mark" '^configured 1920x1080$'`; `in_order "$mark"` `layer closed`, `layer new`, `warning: output HEADLESS-4 not found; on the compositor's choice of output`, `icons=8 rasters=1 labels=$out_labels`, `configured 1920x1080`; `out_icons "output choice loss"`; `quiet_after "$mark" '^(positions saved=|remove |layer move|layer wait)'`; `kill -0 "$desk_pid"`; positions file = `$shrunk`; `pixels 256 56 26a269 160 276 26a269`. Echo the lines. `smoke: output choice loss ok`.
3. Back: `mark=…`; `swaymsg -s "$SWAYSOCK" output HEADLESS-4 enable >/dev/null`; `after "$mark" '^configured 1920x1080$'`; `in_order "$mark"` `layer move output=HEADLESS-4`, `layer new`, `icons=8 rasters=1 labels=$out_labels`, `configured 1920x1080`; `out_icons "output choice back"`; `quiet_after "$mark" '^(positions saved=|remove |layer closed|warning: output)'`; positions file = `$shrunk`; `pixels 2176 56 26a269 2080 276 26a269 256 56 000000 160 276 000000`. Echo the lines. `smoke: output choice back ok`.

Then SIGTERM of the fourth desktop, `wait`, `desk_pid=`, exit 0 check (`output choice: exit $status after SIGTERM`), then the existing `smoke: ok`.

Numbers: cell (c, r) → icon (32 + 96c, 24 + 110r); o5 cell (2, 0) → centre (256, 56); o4 cell (1, 2) → centre (160, 276); on `HEADLESS-4` at x = 1920: (2176, 56) and (2080, 276). `grid_rows(1080)` = 9, so every saved cell of `$shrunk` fits and no icon moves. `26a269` is the fixture `text-x-generic.svg` centre; `000000` is the empty headless output (no wallpaper). The fourth desktop has no selection.

## Decisions

- Move back by the output name only (approved by delegation (user AFK): the M5a slicing names `wl_output` version 4 `name`; the protocol lets compositors re-use a name when the global is made again, Sway 1.12 does so on `disable` / `enable` (trial fact), and wlroots names DRM outputs by connector (`DP-1`); `description` and make / model are not unique).
- On a loss of the named output, the compositor chooses (the M5b path with `None`) (approved by delegation (user AFK): the M5a slicing; when `closed` comes, `OutputState` still lists the lost output, so no other output can be picked safely from it).
- At start, a first surface with `None` that the `new_output` of the named output replaces before its first configure (approved by delegation (user AFK): `State.layer` stays a `LayerSurface` and not an `Option`, which would touch 17 call sites; the trial order fact shows the replace comes before any icon is made; the cost is one surface with no buffer, destroyed at once).
- A warning when the desktop is configured on the compositor's choice while `--output` is set (approved by delegation (user AFK): a mistyped name must not fail silently; the user can see it in the log).
- The teardown is shared by `closed` and the move, with menu reason `layer` (approved by delegation (user AFK): the same surface objects end in both cases; one function keeps them in one place).
- A fourth desktop in a new smoke block, with `disable` / `enable` for the loss and the return (approved by delegation (user AFK): `--output` is a start argument; every earlier block and its oracle stay unchanged; `create_output` cannot give an old name back).
- Safety scope: as in `docs/memory/safety.md`. The fourth desktop start keeps `-u XDG_STATE_HOME`, `-u XDG_DATA_HOME` and `HOME="$tmp/home"`; the fixture folder and the positions file are in `$tmp`. Every new `swaymsg` has `-s "$SWAYSOCK"` of the private headless Sway (a wrong socket path fails the command and reaches no other Sway). Only the stored PID is killed. No IPC to the user's Sway session, no file writes outside the repository, `$tmp` and test temporary folders, no new crates, no system package installs, no commits (reserved for the user).

## Reference

- [wlr-layer-shell-unstable-v1](https://wayland.app/protocols/wlr-layer-shell-unstable-v1): `zwlr_layer_shell_v1.get_layer_surface` (`output`: the output to put the surface on; `null`: the compositor chooses) and `zwlr_layer_surface_v1.closed`.
- [Wayland core `wl_output.name`](https://wayland.app/protocols/wayland#wl_output:event:name) (since version 4): the name does not change over the lifetime of the `wl_output` global; compositors may re-use the same name when the global is destroyed and made again later; the name is not guaranteed to stay the same across sessions. The run reads the actual text and records any difference.
- SCTK 0.21.1 `src/output.rs` (`OutputState::new`, `OutputState::info`, `new_output` after `done`) and `src/shell/wlr_layer/dispatch.rs` (events of a dropped surface), in the cargo registry.
- Sway 1.12 `sway(5)` (`man 5 sway`): `create_output`; `sway-output(5)` (`man 5 sway-output`): `output <name> enable|disable`.
- The M5b behaviour of `bin/smoke` (73 `… ok` lines with `fc-match`) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 75, `fileops` 94.
2. No new crate — Check: `git diff Cargo.lock`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the M5b baseline with all their existing checks, `smoke: outputs loss ok`, `smoke: outputs none ok` and `smoke: outputs back ok` unchanged.
4. Choice at start — Check: the same `bin/smoke` run. Pass: `smoke: output choice ok` with the lines, counts, positions file and pixels of Scope step 1.
5. Loss and back — Check: the same `bin/smoke` run. Pass: `smoke: output choice loss ok` and `smoke: output choice back ok` with Scope steps 2 and 3; the fourth desktop exits 0 after SIGTERM; `smoke: ok`; three more `… ok` lines than the M5b baseline (76).
6. Code — Check: `rg -n -- '--output' crates/desktop/src/main.rs`; `rg -n 'fn layer_teardown' crates/desktop/src/main.rs`; `rg -c 'create_layer_surface' crates/desktop/src/main.rs`; `rg -n 'exit = true' crates/desktop/src/main.rs`. Pass: the first finds the parse and its error; the second finds one line; the count is 1; the last finds only the signal handler line.
7. Stable, skip paths and session — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; `pgrep -af 'sway|dotdesktop|dnd_client|clip_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a run; `rg -n 'pkill|killall' bin tests crates`; `rg -n 'swaymsg' bin tests crates`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `rg -c -- '-u XDG_DATA_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop`, `ls -A ~/Desktop` and `find ~/.local/share/Trash -maxdepth 2 2>/dev/null | sha256sum` before and after the runs. Pass: all 3 exit 0, each with the three new `smoke: output choice … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`; pgrep shows only the user's session processes; `pkill|killall` finds nothing; every `swaymsg` line has `swaymsg -s "$SWAYSOCK"`; the counts are 5 each; all three before/after results are the same.
8. Records — this brief's Outcome (the `layer …` lines of steps 1 – 3, whether the start surface with `None` got a configure before the move, `rss_kb` of the first desktop, differences from Scope, follow-ups: at least a `closed` for another reason while the named output stays does not move back, and a name change through `update_output` is ignored); RUST.md "Milestones" item 5 (`--output <name>` puts the desktop on that output; it moves back when that output comes back (M5c)); in [desktop-plan.md](desktop-plan.md): the M5c row `done` with a link to this brief, the `Next:` line set to `M5d — …` (its row), and follow-up lines under M5 for this slice's limits. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-28. Evidence per checklist item:

1. `cargo test --workspace` (in `bin/check`): exit 0; `dotdesktop` 75, `fileops` 94.
2. `git diff Cargo.lock` and `git diff crates/*/Cargo.toml`: both empty. No new crate.
3. `bin/check` (exit 0) smoke run: every M5b `… ok` line, with `smoke: outputs loss ok`, `smoke: outputs none ok`, `smoke: outputs back ok`. The third desktop's log is now `$tmp/run3.log`.
4. `smoke: output choice ok` with Scope step 1: `layer move output=HEADLESS-4`, `layer new`, `icons=8 rasters=1 labels=8`, `configured 1920x1080`; 1 `icons=` and 1 `configured` line; positions file = `$shrunk`; pixels (2176, 56) and (2080, 276) `26a269`, (256, 56) and (160, 276) `000000`.
5. `smoke: output choice loss ok` (`layer closed`, `layer new`, `warning: output HEADLESS-4 not found; on the compositor's choice of output`, `icons=8 …`, `configured 1920x1080`; pixels (256, 56) and (160, 276) `26a269`) and `smoke: output choice back ok` (`layer move output=HEADLESS-4`, `layer new`, `icons=8 …`, `configured 1920x1080`; pixels as step 1). The fourth desktop exits 0 after SIGTERM; `smoke: ok`; 76 `… ok` lines (73 + 3).
6. `rg -- '--output'`: the parse (line 75) and its error `--output needs an output name` (line 79); `fn layer_teardown`: one line (472); `create_layer_surface` count: 1; `exit = true`: only the signal handler (line 283).
7. 3 more `bin/smoke` runs: all exit 0, 76 `… ok` lines each, each with the three `smoke: output choice … ok` lines. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`. `pgrep` after the runs: only the user's session (`sway`, `swaybg`, `swayidle`, uwsm, tmux). `pkill|killall`: nothing. Every `swaymsg` line has `swaymsg -s "$SWAYSOCK"`. `-u XDG_STATE_HOME` and `-u XDG_DATA_HOME`: 5 each. `~/.local/state/dotdesktop` (absent), `ls -A ~/Desktop` (empty) and the trash `sha256sum` (`352fc789…`): the same before and after.
8. This Outcome, RUST.md Milestones item 5, desktop-plan.md (M5c row `done`, `Next:` M5d, M5c follow-ups). `bin/check` exit 0 after the record edits.

`layer …` lines: step 1 `layer move output=HEADLESS-4`, `layer new`; step 2 `layer closed`, `layer new`; step 3 `layer move output=HEADLESS-4`, `layer new`.

Start surface with `None`: a separate private headless Sway trial (`WAYLAND_DEBUG=1`, `create_output`, `--output HEADLESS-2`, same safety rules) shows that the compositor sends it a configure (serial 3, 1280 × 720 on `HEADLESS-1`). It arrives in the same read as the output events, after the second `wl_output.done` of `HEADLESS-2`; so `new_output` runs first, the move destroys the first surface, and SCTK drops its configure (no `ack_configure(3)`, no `configured 1280x720` line). The icons are made once, on the named output.

`rss_kb` of the first desktop (debug build): 14596 (`bin/check`), 14776, 14528, 14536 (the 3 runs).

Differences from Scope: none in behaviour. In the smoke steps the `pixel` lines are printed before the `smoke: run:` lines (as in the earlier blocks).

Follow-ups (also in desktop-plan.md under M5):

- A `closed` for another reason than an output loss while the `--output` output stays: the desktop goes to the compositor's choice and does not move back.
- A name change through `update_output` is ignored.
- Move back by name only: a compositor that gives the returning output a new name, or that has no output names, does not move the desktop back.
- At start the first surface gets a configure that is dropped; one surface with no buffer is made and destroyed.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
