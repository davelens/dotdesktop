# M5a goal: a layer configure with a new output size re-lays out the grid (icons outside the new grid take the first free cells, the selection stays, the positions file takes the new cells), proven by a headless Sway smoke block that changes the output resolution

First slice of milestone M5 (Outputs) in [desktop-plan.md](desktop-plan.md). Predecessor: [M4d](desktop-m4d-goal.md) (done 2026-12-28, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 75 and `fileops` 94 tests, 68 `… ok` smoke lines with `fc-match`, `rss_kb` 14548 – 15444 in the debug build). It builds on `crates/desktop/src/main.rs` (`LayerShellHandler::configure` and its `shortcut: layout from the first configure, re-lay out on output changes in M5`, `State.height`, `State::sync`, `State::save_positions`), `crates/desktop/src/positions.rs` (`place`), `crates/desktop/src/icon.rs` (`grid_rows`, `cell_position`, `DesktopIcon::move_to`), `crates/desktop/src/drop.rs` (`move_icons` and its `move uri=… x=… y=…` line) and `bin/smoke` (`keys`, `after`, `in_order`, `quiet_after`, `pixels`, `expect_positions`, `pos_file`, `highlight`, the restart block that ends with `smoke: positions restart ok`). It removes the M2e follow-up "One grid from the first configure's height".

## Slicing

M5 has no slices yet; this brief cuts them. The multi-output behaviour is "icons on one output" (see Decisions).

- **M5a**: output size: a layer configure with a new size re-lays out the grid; icons outside the new grid take the first free cells; the selection stays; the positions file takes the new cells. Smoke: `swaymsg -s "$SWAYSOCK" output HEADLESS-1 resolution …` on the private headless Sway.
- M5b: output loss: when the compositor closes the layer surface (its output goes), the desktop does not exit; it makes a new layer surface on the compositor's choice of output and builds the icons on it (with no output left, it waits for the next `wl_output`). Smoke: `create_output`, then `output HEADLESS-1 unplug`. Evidence for the need: on Sway 1.12, `output HEADLESS-1 unplug` makes the desktop exit now (`LayerShellHandler::closed` sets `exit`; seen in a headless trial run while this brief was written).
- M5c: output choice: `--output <name>` puts the desktop on the `wl_output` with that name (`wl_output` version 4 `name`, SCTK `OutputInfo::name`); without it the compositor chooses (as now); when the named output comes back after a loss, the desktop moves back to it.
- M5d: compositor matrix and M5 gate: the nested niri detection fix (M0c follow-up), a clean exit when the compositor quits (M0c follow-up), RSS of the milestone, the user's hand check of drag and drop with Nautilus on Sway and on nested niri (the slice blocks until the user confirms), the plan's "Done when" items, and the plan line removed from `AGENTS.md`.

Slicing approved by delegation (user AFK): the plan lets each milestone be cut when `/goal-loop` reaches it. One slice per output event (size, loss, choice), smallest first; M5b and M5c re-use the re-layout of M5a when the new output has another size. The compositor matrix and the hand check come last, so the user checks the finished milestone once.

## Scope

### Re-layout on a new size (`crates/desktop/src/main.rs`)

- `State` gets `width: u32` next to `height` (both from the last configure; `height` keeps its doc line updated: "Output height of the last configure: the grid height.").
- `LayerShellHandler::configure`, after the first configure, when `configure.new_size` differs from `(self.width, self.height)`:
  1. `self.width, self.height = w, h`; print `resize <w>x<h> rows=<grid_rows(h)>`.
  2. Re-lay out (new `State::relayout(&mut self)` in `main.rs`): `rows = icon::grid_rows(self.height)`; `taken` = the cells of the icons with `cell.1 < rows`; the icons with `cell.1 >= rows`, in `self.icons` order, get `positions::place(&names, &HashMap::new(), &taken, rows)`; each moved icon calls `move_to(cell)` and prints `move uri=<uri> x=<x> y=<y>` (the `drop.rs` `move_icons` line). Then `self.save_positions()` (prints `positions saved=<n>` only when a cell changed).
  3. The configure's existing `self.layer.commit()` applies the moves (sync mode subsurfaces, as `move_icons`).
- The first configure sets `width` too. Remove the `shortcut:` comment in `configure`.
- The selection, the cursor, an open rename edit and an open menu stay: highlights and labels are children of their icon and move with it; nothing is unselected or cancelled.
- A configure with the same size as the last one does nothing new (no `resize` line). A grow moves no icon back.
- Width changes only update `width` and print the `resize` line; icons in columns right of a narrower output stay off-screen (the grid has no last column).
- No new unit test: the re-layout is `positions::place` with an empty `saved` map, which `place_fills_first_free` and `place_skips_bad_saved` (a saved row outside the grid) already cover; the smoke block below tests the Wayland side.

### Smoke test (`bin/smoke`)

A new "Outputs" block after `smoke: positions restart ok` and before `smoke: ok`, with a third desktop start on a new fixture folder:

1. `mv "$tmp/run.log" "$tmp/run1.log"` (the first desktop has exited; `keys`, `after`, `in_order` and `quiet_after` read `$tmp/run.log`). `rm "$pos_file"` (the restart desktop has exited). `mkdir "$tmp/out"`; `touch "$tmp/out/o"{1..8}.txt`; `out_uri=file://$tmp/out`.
2. Start the desktop as the other starts: `env -u XDG_DATA_HOME -u XDG_CONFIG_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME HOME="$tmp/home" XDG_DATA_DIRS="$share" XDG_CONFIG_DIRS="$tmp/xdg" "$bin" --desktop "$tmp/out" >"$tmp/run.log" 2>&1 &`, `desk_pid=$!`. Wait for `configured 1280x720`; `before_configured "$tmp/run.log" "positions path=$pos_file loaded=0" "positions saved=8"`; `expect_positions "0 0 o1.txt" "0 1 o2.txt" "0 2 o3.txt" "0 3 o4.txt" "0 4 o5.txt" "0 5 o6.txt" "1 0 o7.txt" "1 1 o8.txt"`.
3. Select o5: `keys out1 2 click:64:496`; `in_order` `select uri=$out_uri/o5.txt`, `selected=1`.
4. Shrink: `mark=$(wc -l <"$tmp/run.log")`; `swaymsg -s "$SWAYSOCK" output HEADLESS-1 resolution 1280x400 >/dev/null`; `after "$mark" '^positions saved='`; `in_order "$mark"` `resize 1280x400 rows=3`, `move uri=$out_uri/o4.txt x=128 y=244`, `move uri=$out_uri/o5.txt x=224 y=24`, `move uri=$out_uri/o6.txt x=224 y=134`, `positions saved=8`; exactly 3 `move ` lines after the mark; `quiet_after "$mark" '^(unselect|select |selected=|remove )'`; `expect_positions "0 0 o1.txt" "0 1 o2.txt" "0 2 o3.txt" "1 0 o7.txt" "1 1 o8.txt" "1 2 o4.txt" "2 0 o5.txt" "2 1 o6.txt"`; `pixels 160 276 26a269 256 56 26a269 256 166 26a269 64 386 000000 212 20 $highlight` (o4, o5 and o6 at their new cells, the old o4 cell empty, o5's highlight moved with it). Echo the lines after the mark as `smoke: run: …`. `smoke: outputs shrink ok`.
5. Grow: `mark=…`; `swaymsg -s "$SWAYSOCK" output HEADLESS-1 resolution 1280x720 >/dev/null`; `after "$mark" '^resize 1280x720 rows=6$'`; `quiet_after "$mark" '^(move |positions saved=|unselect|remove )'`; the positions file is the same as after step 4; `pixels 160 276 26a269 64 386 000000 64 496 000000 64 606 000000 212 20 $highlight`. `smoke: outputs grow ok`.
6. `kill -TERM "$desk_pid"`, `wait`, `desk_pid=`; exit 0 (as the restart block).

Numbers: `MARGIN` 16, cell 96 × 110, icon offset (16, 8): `grid_rows(400)` = 3, `grid_rows(720)` = 6; cell (1, 2) → icon (128, 244), centre (160, 276); (2, 0) → (224, 24), centre (256, 56); (2, 1) → (224, 134), centre (256, 166); cell (2, 0) spans (208, 16) – (304, 126), and (212, 20) is outside the icon and the label. `26a269` is the fixture `text-x-generic.svg` centre (the first pixel checks); `$highlight` is `1a4272`.

Settled in a trial run while this brief was written (private headless Sway 1.12 with `tests/smoke/sway.conf`, `swaymsg -s` to its socket): `output HEADLESS-1 resolution 1280x400` gives `success: true` and `get_outputs` shows the 1280 × 400 mode. The desktop gets the new configure size in the run (trace it with the `resize` line).

## Decisions

- Multi-output behaviour: icons on one output; the other outputs show only the wallpaper (approved by delegation (user AFK): memory use is a primary requirement, and one output keeps one set of icon, label and highlight subsurfaces, one grid and one positions file. Rejected: the same icons on every output (each output multiplies the subsurfaces and label buffers, and one file shows more than once for selection and drops); one grid across all outputs (one layer surface per output, and a drag between outputs crosses surfaces; no memory gain). The user can change this at the M5 gate in M5d.) This replaces the plan decision "The multi-output behavior is decided by the user at M5".
- The slicing M5a – M5d above (approved by delegation (user AFK): see Slicing).
- Icons inside the new grid keep their cells; icons outside take the first free cells in column-major order, in icon order (approved by delegation (user AFK): the same rule as new entries in RUST.md "Icon positions"; `positions::place` already does it).
- The positions file takes the new cells; a grow moves no icon back (approved by delegation (user AFK): the smallest rule that keeps the file equal to the screen; a temporary smaller output moving icons for good is a follow-up).
- No column limit for a narrower output (approved by delegation (user AFK): the grid has no last column, and drops and moves already place icons right of the output; a follow-up).
- The selection, an open edit and an open menu stay over a re-layout (approved by delegation (user AFK): they are children of the icon or of the layer surface and need no change).
- The smoke changes the output with `swaymsg -s "$SWAYSOCK"`, where `SWAYSOCK` is the private headless Sway's socket that `bin/smoke` sets from its own Sway PID (approved by delegation (user AFK): `docs/memory/safety.md` allows `swaymsg` with an explicit nested `-s` socket; a wrong socket path fails the command and reaches no other Sway).
- The Outputs block runs last on a new fixture folder with a fresh positions file, so every earlier block and its oracle stay unchanged (approved by delegation (user AFK)).
- Safety scope: as in `docs/memory/safety.md`. The new desktop start keeps `-u XDG_STATE_HOME`, `-u XDG_DATA_HOME` and `HOME="$tmp/home"`; the fixture folder and the positions file are in `$tmp`. No IPC to the user's Sway session (every `swaymsg` has `-s "$SWAYSOCK"` of the private Sway); no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no commits (reserved for the user).

## Reference

- [wlr-layer-shell-unstable-v1](https://wayland.app/protocols/wlr-layer-shell-unstable-v1): `zwlr_layer_surface_v1.configure` (a new size at any time; the client acks and commits).
- Sway 1.12 `sway-output(5)` (`man 5 sway-output`): `output <name> resolution <width>x<height>`.
- [docs/plans/RUST.md](../plans/RUST.md): "Icon positions" (first free cell in column-major order), "Milestones" item 5 and "Open questions" item 2.
- The M4d behaviour of `bin/smoke` (68 `… ok` lines with `fc-match`) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 75, `fileops` 94.
2. No new crate — Check: `git diff Cargo.lock`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the M4d baseline with all their existing checks, the restart block unchanged.
4. Shrink — Check: the same `bin/smoke` run. Pass: `smoke: outputs shrink ok` with exactly the lines, positions file and pixels of Scope step 4.
5. Grow — Check: the same `bin/smoke` run. Pass: `smoke: outputs grow ok` with Scope step 5; the third desktop exits 0 after SIGTERM; `smoke: ok`; two more `… ok` lines than the M4d baseline.
6. Code — Check: `rg -n 'shortcut: layout from the first configure' crates`; `rg -n 'fn relayout' crates/desktop/src/main.rs`. Pass: the first finds nothing; the second finds one line.
7. Stable, skip paths and session — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; `pgrep -af 'sway|dotdesktop|dnd_client|clip_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a run; `rg -n 'pkill|killall' bin tests crates`; `rg -n 'swaymsg' bin tests crates`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `rg -c -- '-u XDG_DATA_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop`, `ls -A ~/Desktop` and `find ~/.local/share/Trash -maxdepth 2 2>/dev/null | sha256sum` before and after the runs. Pass: all 3 exit 0, each with both `smoke: outputs … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`; pgrep shows only the user's session processes; `pkill|killall` finds nothing; every `swaymsg` line has `swaymsg -s "$SWAYSOCK"`; the counts are 4 each; all three before/after results are the same.
8. Records — this brief's Outcome (the `resize` and `move` lines, `rss_kb` of the first desktop, differences from Scope, follow-ups: at least no move back on a grow, no column limit for a narrower output); RUST.md "Milestones" item 5 and "Open questions" item 2 (icons on one output; the grid re-lays out on a new size); in [desktop-plan.md](desktop-plan.md): the M5a row `done` with a link to this brief, the `Next:` line set to `M5b — …` (its row), the M2e follow-up "One grid from the first configure's height" marked done in M5a, and follow-up lines under M5 for this slice's limits. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-28: a layer configure with a new size re-lays out the grid (`State::relayout` in `crates/desktop/src/main.rs`); the headless Sway Outputs block proves shrink and grow.

Evidence per checklist item:

1. `cargo test --workspace`: exit 0; `dotdesktop` 75 passed, `fileops` 94 passed.
2. `git diff --stat Cargo.lock crates/*/Cargo.toml`: empty. No new crate.
3. `bin/check` (in it `bin/smoke`): exit 0; every M4d `… ok` line, the restart block unchanged (`smoke: positions restart ok`).
4. `smoke: outputs shrink ok`. Lines after the mark: `resize 1280x400 rows=3`, `move uri=file://$tmp/out/o4.txt x=128 y=244`, `move uri=file://$tmp/out/o5.txt x=224 y=24`, `move uri=file://$tmp/out/o6.txt x=224 y=134`, `positions saved=8` (exactly 3 `move` lines, no select or remove line). Positions file `0 0 o1.txt`, `0 1 o2.txt`, `0 2 o3.txt`, `1 0 o7.txt`, `1 1 o8.txt`, `1 2 o4.txt`, `2 0 o5.txt`, `2 1 o6.txt`. Pixels (160, 276), (256, 56), (256, 166) `26a269`; (64, 386) `000000`; (212, 20) `1a4272` (o5's highlight moved with it).
5. `smoke: outputs grow ok`: only `resize 1280x720 rows=6`; no move, save, unselect or remove line; positions file unchanged; pixels (160, 276) `26a269`, (64, 386), (64, 496), (64, 606) `000000`, (212, 20) `1a4272`. The third desktop exits 0 after SIGTERM; `smoke: ok`; 70 `… ok` lines (M4d: 68).
6. `rg -n 'shortcut: layout from the first configure' crates`: nothing. `rg -n 'fn relayout' crates/desktop/src/main.rs`: `541:    fn relayout(&mut self) {`.
7. 3 more `bin/smoke` runs: each exit 0, 70 `… ok` lines, both `smoke: outputs … ok` lines. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`. `pgrep -af …` after the runs: only the user's session processes (`sway`, `swaybg`, `swayidle`, uwsm, tmux) and the check shell. `rg -n 'pkill|killall' bin tests crates`: nothing. `rg -n 'swaymsg' bin tests crates`: 2 lines, both `swaymsg -s "$SWAYSOCK" output HEADLESS-1 resolution …`. `-u XDG_STATE_HOME` and `-u XDG_DATA_HOME` counts in `bin/smoke`: 4 each. `ls ~/.local/state/dotdesktop` (missing), `ls -A ~/Desktop` and the trash `sha256sum`: the same before and after the runs.
8. Records: this Outcome; RUST.md "Milestones" item 5 and "Open questions" item 2; `desktop-plan.md` M5a row `done`, `Next:` M5b, the M2e follow-up "One grid from the first configure's height" marked done in M5a, M5a follow-ups under M5. Final `bin/check`: exit 0.

`rss_kb` of the first desktop (debug build): 14536 – 14720 over 4 runs (M4d: 14548 – 15444).

Differences from Scope:

- The grow step compares the positions file with the content saved after the shrink (`shrunk=$(cat "$pos_file")`) instead of a second `expect_positions` list.
- The shrink and grow steps fail with a message when `after` times out (`|| fail …`), as the other blocks.

Follow-ups:

- No move back on a grow: icons moved by a smaller output keep their new cells, in the positions file too.
- No column limit for a narrower output: icons right of the new width stay off-screen.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
