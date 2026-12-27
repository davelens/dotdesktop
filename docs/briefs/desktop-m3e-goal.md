# M3e goal: desktop icons dropped on the desktop itself move to the free cells from the one under the drop (or into a folder icon that is not dragged), with no file operation and the cells saved, proven by unit tests, four move blocks and the restart in headless Sway, and the user's Nautilus check of both directions (the M3 gate)

Fifth and last slice of milestone M3 (Drag and drop) in [desktop-plan.md](desktop-plan.md). Predecessor: [M3d](desktop-m3d-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 68 and `fileops` 80 tests, `smoke: band keep on drag ok`, `smoke: dnd source move ok`, drag icon pixel `26a269`, `rss_kb` 14112 – 14320 in the debug build). It builds on `crates/desktop/src/dnd.rs` (`Dnd::source`, `DataDeviceHandler::enter` and its `offer.set_actions`, `drop_performed`, `State::dnd_event`, `State::layer_pos`), `crates/desktop/src/dnd/machine.rs` (`Core::enter`, `Incoming`, `Dropped`, `Core::received`, `DndEvent::Drop`), `crates/desktop/src/drop.rs` (`State::drop_folder`, `State::drop_hover`, `State::drop_files`), `crates/desktop/src/positions.rs` (`Cell`, `cells_from`), `crates/desktop/src/icon.rs` (`DesktopIcon`: `cell`, `position`, `subsurface`; `cell_position`, `cell_at`, `grid_rows`), `crates/desktop/src/main.rs` (`State::save_positions`, `State::height`), `crates/desktop/examples/dnd_client.rs` (`--band <hold_ms> <x0> <y0> <x1> <y1> [<x> <y>]...`: press, motions 50 ms apart, hold, release) and `bin/smoke` (`band_start`, `band_wait`, `after`, `logged`, `quiet_after`, `expect_after`, `expect_positions`, `pixels`, the "Drops on folder icons" blocks and the "Restart" block). It implements the "move on the desktop" item of the plan's M3, RUST.md "Milestones" item 3 ("move on the desktop") and the M3 gate (the user's Nautilus check of both directions).

## Slicing

- M3a (done): dnd core and transfer formats: `fileops::transfer`, the dnd core (`dnd/machine.rs`) that emits `DndEvent`s, the desktop handler that logs them.
- M3b (done): drop on the empty desktop: copy or move into the desktop folder without overwrite; the new icon takes the cell under the drop.
- M3c (done): drop on a folder icon: highlight under the pointer during the drag, copy or move into that folder.
- M3d (done): outgoing drag of real icons: the URIs of all selected icons, the icon raster as the drag icon, `copy` and `move`, the non-blocking source write.
- **M3e**: move on the desktop: a drag of desktop icons dropped on the desktop itself moves them to the cells under the drop (saved positions, no file operation); the user's Nautilus hand check of both directions (the M3 gate: the slice blocks until the user confirms). Last slice of M3.

Slicing approved by delegation (user AFK) in the [M3a brief](desktop-m3a-goal.md#slicing); this slice keeps it.

## Scope

### dnd core (`crates/desktop/src/dnd/machine.rs`)

- `Core::enter(&mut self, mimes, source_actions, pos, own: bool)`: `own` is true when the offer enters while the desktop's own drag runs. `Incoming` and `Dropped` get `own: bool`; `Core::drop` copies it into `Dropped`; `Core::received` gives `DndEvent::Drop { transfer, action, pos, own }`.
- `DndEvent::Drop` gets `own: bool`. The `Enter` event does not change.
- Existing tests: every `enter` call gets `false`; `drop_decodes_accepted_format` expects `own: false`.
- Unit test first: `own_drop_keeps_flag`: `enter(NAUTILUS, Copy | Move, (1, 2), true)`, `selected_action(Move)`, `drop((5, 6))`, `received(…, b"file:///a\r\n")` gives `Drop { transfer: ["file:///a"], action: Move, pos: (5, 6), own: true }`; a following `enter(…, false)`, `drop`, `received` gives `own: false`.
- Module comment and the `Drop` doc: `own` marks a drop of the desktop's own drag.

### Wayland glue (`crates/desktop/src/dnd.rs`)

- `DataDeviceHandler::enter`: `let own = self.dnd().source.is_some();` passed to `core.enter`. An accepted own offer sets `offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move)` (preferred `move`); other offers keep `Copy` as the preferred action. Comment on the `own` line: `// shortcut: an offer that enters during the desktop's own drag counts as its own; another seat's parallel drag would too. Mark the source's data when multi-seat matters.`
- `pub fn dragged(&self) -> &[String]` on `State` (or `Dnd`): the URIs of the running outgoing drag (`source`'s `Transfer`), empty without one (also without `Dnd`).
- `State::dnd_event` `Drop` arm: passes `own` to `drop_files`. The log lines do not change (`dnd event drop action=… x=… y=… uris=…`, `dnd uri=…`).
- The data of an own drop still goes through `drop_performed` and the pipe reader (the desktop reads its own source's pipe; the source write is the non-blocking calloop source of M3d). No new path in the glue.
- Module comment: an own drag dropped on the desktop moves the dragged icons (`drop.rs`).

### Cells (`crates/desktop/src/positions.rs`)

- `pub fn move_cells(icons: &[(Cell, bool)], start: Cell, rows: u32) -> Vec<Cell>`: `icons` is `(cell, moving)` in icon order; the result is each icon's new cell, in the same order. Kept icons keep their cell; moving icons, in order, take the cells from `start` in column-major order (`cells_from`) that no kept icon holds. The cell of a moving icon is free for the moving icons (a drop on the icon's own cell keeps it there).
- Unit test first: `move_cells_from_drop`, rows 3: `[((0,0),false), ((0,1),true), ((0,2),true), ((1,0),false)]` from `(0,2)` gives `[(0,0), (0,2), (1,1), (1,0)]`; `[((0,1),true)]` from `(0,1)` gives `[(0,1)]`; `[((0,0),false), ((0,1),true)]` from `(0,0)` gives `[(0,0), (0,1)]`; `[((0,0),true), ((0,1),true)]` from `(2,2)` gives `[(2,2), (3,0)]`.
- Module comment: a move on the desktop gives the moved icons the free cells from the one under the drop.

### Icons (`crates/desktop/src/icon.rs`)

- `pub fn move_to(&mut self, cell: Cell)`: `subsurface.set_position` at `cell_position(cell)`, sets `cell` and `position`. Sync mode: the layer surface's next commit applies it. The label, the selection highlight and the target highlight are children of the icon surface and move with it.

### Drop handler (`crates/desktop/src/drop.rs`)

- `drop_folder(&self, pos, skip: &[String])`: the folder icon under `pos` whose URI is not in `skip`.
- `drop_hover` uses `skip = self.dragged()`: a dragged folder is never highlighted for its own drag; other folder icons are.
- `drop_files(&mut self, uris, action, pos, own: bool)`: when `own`, print `drop own uris=<n>` first and use `skip = uris` for `drop_folder`. An own drop on a folder icon that is not dragged goes the existing way (copy or move into that folder with the negotiated action, which is `move` for own drags). An own drop elsewhere calls `move_icons(uris, pos)` and returns: no file operation, no `dropped` cells.
- `fn move_icons(&mut self, uris: &[String], pos: (i32, i32))`: `rows = icon::grid_rows(self.height)`; `positions::move_cells` with `(icon.cell, uris.contains(&icon.uri))` for each icon in `self.icons` and `start = icon::cell_at(pos, rows)`; each icon whose cell changes gets `move_to` and the line `move uri=<uri> x=<x> y=<y>` (its new `position`); then `self.layer.commit()` and `self.save_positions()` (it saves only when a cell changed). A dragged URI without an icon (a watch sync removed it) moves nothing.
- Module comment: an own drag dropped on the desktop moves the dragged icons to the free cells from the one under the drop; a dragged folder is no drop target for its own drag.

### Smoke test (`bin/smoke`)

New blocks after "drop folder self" and before the `rss_kb` line. Each runs the band client through `band_start <step> <hold_ms> <x> <y>...` and `band_wait <step>` (a press on an icon, motions, hold, release; the first motion is 20 px from the press, past the drag threshold). Each press is on an icon that is not selected, so each drag carries only the pressed icon. The `^dnd ` lines of an own drag mix source and target events in a compositor order that this brief does not fix: the blocks check them with `logged` (presence after `mark`) and `after`, not `expect_dnd`.

- "Move one": `band_start move1 300 640 606 660 606 400 140` (`three.txt`, cell `(6, 5)`, icon `(608, 574)`, to the empty cell `(4, 1)`); `band_wait move1`; `after "$mark" '^dnd event source-finished action=move$'`; `logged "$mark"` with `dnd source start uris=1 icon=32,32`, `dnd source uri=file://$tmp/desktop/three.txt`, `dnd enter mimes=text/uri-list source_actions=copy,move`, `dnd action=move`, `dnd source action=move`, `dnd drop x=400 y=140`, `dnd event drop action=move x=400 y=140 uris=1`, `dnd uri=file://$tmp/desktop/three.txt`, `dnd finished`, `dnd source finished`, `drop own uris=1`, `move uri=file://$tmp/desktop/three.txt x=416 y=134`, `positions saved=8`; no `dnd source cancelled` after `mark`; `quiet_after "$mark" '^(watch entries=|drop copy|drop move|drop target|warning: drop)'`; `$tmp/desktop/three.txt` still holds `three`; `expect_positions "0 0 $first" "0 1 Folder" "0 2 c.txt" "0 3 $fourth" "0 4 $long_name" "4 1 three.txt" "6 3 one.txt" "6 4 dir"`; `pixels 448 166 26a269 640 606 000000`. Print `smoke: move one ok`.
- "Move taken": `band_start move2 300 640 386 660 386 64 276` (`one.txt`, cell `(6, 3)`, icon `(608, 354)`, dropped on the `c.txt` icon in cell `(0, 2)`; `(0, 3)` and `(0, 4)` are taken, `(0, 5)` is the next free cell); `band_wait move2`; `after "$mark" '^dnd event source-finished action=move$'`; `logged "$mark"` with `dnd drop x=64 y=276`, `dnd event drop action=move x=64 y=276 uris=1`, `drop own uris=1`, `move uri=file://$tmp/desktop/one.txt x=32 y=574`, `positions saved=8`; exactly one `move uri=` line after `mark`; the same `quiet_after` regex; `expect_positions "0 0 $first" "0 1 Folder" "0 2 c.txt" "0 3 $fourth" "0 4 $long_name" "0 5 one.txt" "4 1 three.txt" "6 4 dir"`; `pixels 64 606 26a269 64 276 26a269 640 386 000000`. Print `smoke: move taken ok`.
- "Move folder self": `band_start move3 300 640 496 660 496 660 530` (`dir`, cell `(6, 4)`, icon `(608, 464)`, dropped in its own cell); `band_wait move3`; `after "$mark" '^dnd event source-finished action=move$'`; `logged "$mark"` with `dnd event drop action=move x=660 y=530 uris=1`, `dnd uri=file://$tmp/desktop/dir`, `drop own uris=1`; `quiet_after "$mark" '^(watch entries=|drop copy|drop move|drop target|warning: drop|move uri=|positions saved)'`; `ls -A "$tmp/desktop/dir"` is still `four.txt` and `inner.txt`; the positions file is the same as after "Move taken". Print `smoke: move folder self ok`.
- "Move into folder": `band_start move4 1500 64 276 84 276 640 496` (`c.txt`, cell `(0, 2)`, dropped on the `dir` icon); `wait_for "$tmp/client-bandmove4.log" '^client band moved$'`; `after "$mark" "^drop target uri=file://$tmp/desktop/dir\$"`; `pixels 680 470 $highlight` (the right margin of the `dir` cell, as in "drop folder hover"); `band_wait move4`; `after "$mark" '^dnd event source-finished action=move$'`; `logged "$mark"` with `dnd event drop action=move x=640 y=496 uris=1`, `drop own uris=1`, `drop target uri=file://$tmp/desktop/dir`, `drop move uri=file://$tmp/desktop/c.txt to=file://$tmp/desktop/dir/c.txt`, `drop target none`; no `move uri=` line after `mark`; `expect_after "$mark" "watch entries=7" "remove uri=file://$tmp/desktop/c.txt" "icons=7 rasters=2 labels=$((labels > 0 ? 7 : 0))"`; `after "$mark" '^positions saved=7$'`; `$tmp/desktop/dir/c.txt` exists and `$tmp/desktop/c.txt` does not; `expect_positions "0 0 $first" "0 1 Folder" "0 3 $fourth" "0 4 $long_name" "0 5 one.txt" "4 1 three.txt" "6 4 dir"`; `pixels 680 470 000000 64 276 000000`. Print `smoke: move into folder ok`.
- "Restart" (changed oracle; the moved cells now prove that the move is saved): `before_configured` with `positions path=$pos_file loaded=7` and `positions saved=8`; the expected icon lines lose the `c.txt` line; `d.txt` becomes `icon x=32 y=244 …` (the first free cell `(0, 2)`), `one.txt` `icon x=32 y=574 …`, `three.txt` `icon x=416 y=134 …`; `icons=8 rasters=2 labels=$((labels > 0 ? 8 : 0))`; `expect_positions "0 0 $first" "0 1 Folder" "0 2 d.txt" "0 3 $fourth" "0 4 $long_name" "0 5 one.txt" "4 1 three.txt" "6 4 dir"`; `pixels 64 386 3584e4 64 606 26a269 64 276 26a269 448 166 26a269 640 386 000000`. The `echo` line stays `smoke: positions restart ok`.
- All other existing checks stay as they are.

### Hand check (the user, at the M3 gate)

The run does not start the desktop or Nautilus in the user's session. It writes these steps into the `Blocked:` line of the Outcome and stops; the user does them and reports the terminal lines.

1. Setup: `cargo build`, then `rm -rf /tmp/dotdesktop-check && mkdir -p /tmp/dotdesktop-check/desktop/folder /tmp/dotdesktop-check/files/target /tmp/dotdesktop-check/state && echo one > /tmp/dotdesktop-check/files/one.txt && echo two > /tmp/dotdesktop-check/desktop/two.txt`.
2. Sway, on an empty workspace: `XDG_STATE_HOME=/tmp/dotdesktop-check/state target/debug/dotdesktop --desktop /tmp/dotdesktop-check/desktop` (the positions file stays in `/tmp/dotdesktop-check/state`). Open `nautilus /tmp/dotdesktop-check/files` and float it (`floating toggle`) away from the icons at the top left.
   - Nautilus → desktop: drag `one.txt` from Nautilus to an empty desktop area. Expected: `drop copy uri=file:///tmp/dotdesktop-check/files/one.txt to=file:///tmp/dotdesktop-check/desktop/one.txt` and the `one.txt` icon in the cell under the drop.
   - Nautilus → folder icon: drag `one.txt` from Nautilus onto the `folder` icon. Expected: `drop target uri=file:///tmp/dotdesktop-check/desktop/folder` and `drop copy … to=file:///tmp/dotdesktop-check/desktop/folder/one.txt`.
   - Desktop → Nautilus: drag the `two.txt` icon into the `target` folder in the Nautilus window. Expected: `files/target/two.txt` exists, and the terminal has `dnd source send mime=text/uri-list` and `dnd source finished`. Nautilus picks the action: after `dnd source action=move`, the `two.txt` icon goes (`remove uri=…/two.txt`).
   - Move on the desktop: drag the `one.txt` desktop icon to another empty area. Expected: `drop own uris=1`, `move uri=file:///tmp/dotdesktop-check/desktop/one.txt x=… y=…`, `positions saved=…`, and no new file in Nautilus. Stop the desktop (Ctrl+C) and start it again with the same command: `one.txt` is in its new cell.
3. Report the `dnd …`, `drop …`, `move …` and `remove …` terminal lines of each step, and whether `files/target/two.txt` appeared.

### Facts already settled

- Baseline (this brief's run of `bin/check` before any change): exit 0, 41 `… ok` lines, `labels=9` after the restart, `rss_kb=14144`. Tests: `dotdesktop` 68, `fileops` 80. This slice adds 2 to `dotdesktop` (→ 70: `own_drop_keeps_flag`, `move_cells_from_drop`) and none to `fileops`.
- Grid: output 1280×720, 6 rows; `cell_position((c, r)) = (32 + 96c, 24 + 110r)`; `cell_at((400, 140)) = (4, 1)`, `cell_at((64, 276)) = (0, 2)`, `cell_at((660, 530)) = (6, 4)`, `cell_at((640, 496)) = (6, 4)`.
- Before the new blocks the positions file is `drop_lines`: `(0,0)` `$first`, `(0,1)` `Folder`, `(0,2)` `c.txt`, `(0,3)` `$fourth`, `(0,4)` `$long_name`, `(6,3)` `one.txt`, `(6,4)` `dir`, `(6,5)` `three.txt`; `(0,5)` and `(4,1)` are free. `$first`, `$fourth` and the labels count differ with and without `fc-match`; the cells do not.
- Selection before the new blocks: `0notes.qqq` (labels) or `b.txt` and `notes.qqq` (no labels); `three.txt`, `one.txt`, `dir` and `c.txt` are not selected when pressed (each press selects only its icon), so each drag carries one URI.
- Hotspots: each press is at the centre of its 64×64 icon: `icon=32,32`.
- The desktop gets a data-device `enter` for its own drag when the drag starts over its own surface (M0c Outcome: three drags released on the desktop gave `dnd enter`, `dnd drop`, `dnd uri=`, `dnd finished`, `dnd source finished`). The M3d receive blocks move straight onto the client surface and get none; their `expect_dnd` lists stay exact.
- The desktop's own source offers `copy,move` (M3d); with the preferred action `move`, the negotiated action of an own drag is `move`, so `drop_files` moves into a folder icon with `fileops::move_into` (a rename in `$tmp`).
- `expect_after` collects `^(watch|icon |icons=|label|move|remove)` lines: the new `move uri=` lines appear only in the "Move one" and "Move taken" windows, which use `logged`, not `expect_after`.
- The highlight colour over the black background is `1a4272` (`$highlight`); the text raster is `26a269`; the `0notes.qqq` / `notes.qqq` placeholder is `3584e4`.
- `fileops::state_home` takes `XDG_STATE_HOME` when it is an absolute path: the hand check's positions file stays in `/tmp/dotdesktop-check/state`.
- No new crate.

Find out by running:

- The full `^dnd ` sequence of "Move one" (the `dnd enter` position and the order of source and target lines); record it in the Outcome.
- `rss_kb` after the smoke (expected near 14144: no new buffer).

## Decisions

- An offer that enters while the desktop's own drag runs is its own drag (approved by delegation (user AFK): Wayland does not name the source (RUST.md "What Wayland gives us"), and one seat runs one drag; a `shortcut:` comment names the multi-seat limit).
- An own drag prefers `move` (approved by delegation (user AFK): a drag inside one folder is a move in Nautilus and in other desktops; the desktop's source already offers `move` and deletes nothing after it).
- An own drop on a folder icon that is not dragged moves the dragged entries into it; a dragged folder is no drop target for its own drag, so a drop on its own cell keeps it there (approved by delegation (user AFK): this closes the M3c and M3d follow-ups, the highlight of a dragged folder over its own cell and the "into itself" warning).
- Moved icons take the free cells from the one under the drop in column-major order, in icon order, the rule RUST.md "Icon positions" gives dropped entries; the relative layout of a multi-selection is not kept (approved by delegation (user AFK): one rule for all drops, and the same `cells_from` code; relative layout is a follow-up).
- The own drop's data still goes through the pipe from the desktop's own source (approved by delegation (user AFK): no second path in the glue; the M3d write is non-blocking, so the read and the write share the event loop).
- `DndEvent::Drop` gets `own: bool`; the `dnd event drop` log line does not change, and the handler logs `drop own uris=<n>` and `move uri=<uri> x=<x> y=<y>` (approved by delegation (user AFK): the existing smoke oracles stay; new lines carry the new facts).
- The hand check is on Sway only (approved by delegation (user AFK): the M3 accept line names Nautilus, not compositors; the compositor matrix is M5). The run blocks until the user reports it (approved by the user with the plan).
- The other M3 follow-ups (conflict dialog, copy metadata, synchronous copy, remote URIs, `.desktop` launcher target, spring-loaded folders, multi-selection drag icon, `ask`) are not in this slice (approved by delegation (user AFK): not in the plan's M3e row).
- Safety scope: as in `docs/memory/safety.md`. The smoke runs only in its own headless Sway; every desktop start keeps `-u XDG_STATE_HOME` and `HOME="$tmp/home"`; the moves act only on icons and files in `$tmp/desktop`; the band clients run under `timeout` with their PID in `band_pid`, so `cleanup` kills only stored PIDs. The new unit tests are pure and write no files. The run does not start the desktop or Nautilus in the user's session; the hand check is the user's, in `/tmp/dotdesktop-check`. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no new crate; no commits (reserved for the user).

## Reference

- [wayland.app `wl_data_device`](https://wayland.app/protocols/wayland#wl_data_device): `start_drag`, `enter`, `motion`, `drop`; [`wl_data_offer`](https://wayland.app/protocols/wayland#wl_data_offer): `set_actions` (preferred action), `receive`, `finish`; [`wl_data_source`](https://wayland.app/protocols/wayland#wl_data_source): `send`, `action`, `dnd_finished`.
- [docs/plans/RUST.md](../plans/RUST.md): "Drag and drop design" ("What Wayland gives us", "Hooks: `DndEvent`"), "Freedesktop standards" (icon positions), "Milestones" item 3.
- Real peer: Nautilus 51.2 (Arch package `nautilus`) on Sway 1.12, for the hand check.
- The M3d behaviour of `bin/smoke` (the baseline run above) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 70 (68 + `own_drop_keeps_flag` + `move_cells_from_drop`); `fileops` 80.
2. No new crate — Check: `git diff Cargo.lock`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the baseline run (41), with all their existing checks except the "Restart" lines that Scope ("Smoke test") changes.
4. Move on the desktop — Check: the same `bin/smoke` run. Pass: `smoke: move one ok`, `smoke: move taken ok`, `smoke: move folder self ok`, `smoke: move into folder ok` and `smoke: positions restart ok`, each with exactly the lines, files, positions and pixels of Scope ("Smoke test"); `smoke: ok`; 45 `… ok` lines.
5. Stable and skip paths — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 3 exit 0, each with the four `smoke: move … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`.
6. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop` and `ls ~/Desktop` before and after the runs. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the third gives 3; both `ls` results are the same before and after.
7. Hand check — Check: the user does the steps of Scope ("Hand check") and reports the terminal lines. Pass: the Nautilus drop logs `drop copy … to=file:///tmp/dotdesktop-check/desktop/one.txt`; the folder drop logs `drop copy … to=file:///tmp/dotdesktop-check/desktop/folder/one.txt`; the icon drag puts `two.txt` into `files/target` with `dnd source finished`; the move logs `drop own uris=1` and `move uri=…/one.txt`, and `one.txt` keeps its new cell after the restart. Until the user reports it: write `Blocked: waiting for the user's hand check` with the steps and the evidence of items 1–6 in the Outcome, and stop.
8. Records — this brief's Outcome (the "Move one" `dnd` sequence, `rss_kb`, the user's hand check lines, differences from Scope, follow-ups: at least the column-major packing of a multi-selection (no relative layout), the own-drag detection by the running source (multi-seat), the own drop's read through the compositor); RUST.md: "Hooks: `DndEvent`" (`Drop` with `own`; an own drag prefers `move`, moves the icons or moves into a folder icon that is not dragged; a dragged folder is no drop target for its own drag) and "Freedesktop standards" icon positions (moved icons take the free cells from the one under the drop, column-major); in [desktop-plan.md](desktop-plan.md): the M3e row `done` with a link to this brief, M3 set to `(done)` with a link to this brief's evidence and its RSS, the M3c and M3d own-drag follow-ups marked done in M3e, follow-up lines under M3 for this slice's limits, and the `Next:` line set to `M4 — file operations (cut into slices first)`; `docs/memory/coding-standards.md` unchanged (no new crate). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: all checklist items pass. The run blocked on item 7 until the user reported the hand check (below); then the plan got M3e and M3 `done` and `Next: M4`.

Hand check steps (on Sway; the run started no desktop or Nautilus in the user's session):

1. Setup: `cargo build`, then `rm -rf /tmp/dotdesktop-check && mkdir -p /tmp/dotdesktop-check/desktop/folder /tmp/dotdesktop-check/files/target /tmp/dotdesktop-check/state && echo one > /tmp/dotdesktop-check/files/one.txt && echo two > /tmp/dotdesktop-check/desktop/two.txt`.
2. On an empty workspace: `XDG_STATE_HOME=/tmp/dotdesktop-check/state target/debug/dotdesktop --desktop /tmp/dotdesktop-check/desktop`. Open `nautilus /tmp/dotdesktop-check/files` and float it (`floating toggle`) away from the icons at the top left.
   - Nautilus → desktop: drag `one.txt` from Nautilus to an empty desktop area. Expected: `drop copy uri=file:///tmp/dotdesktop-check/files/one.txt to=file:///tmp/dotdesktop-check/desktop/one.txt`; the icon in the cell under the drop.
   - Nautilus → folder icon: drag `one.txt` from Nautilus onto the `folder` icon. Expected: `drop target uri=file:///tmp/dotdesktop-check/desktop/folder` and `drop copy … to=file:///tmp/dotdesktop-check/desktop/folder/one.txt`.
   - Desktop → Nautilus: drag the `two.txt` icon into the `target` folder in Nautilus. Expected: `files/target/two.txt` exists; `dnd source send mime=text/uri-list` and `dnd source finished`. After `dnd source action=move`, the icon goes (`remove uri=…/two.txt`).
   - Move on the desktop: drag the `one.txt` desktop icon to another empty area. Expected: `drop own uris=1`, `move uri=file:///tmp/dotdesktop-check/desktop/one.txt x=… y=…`, `positions saved=…`, no new file in Nautilus. Ctrl+C, start again with the same command: `one.txt` is in its new cell.
3. Report the `dnd …`, `drop …`, `move …` and `remove …` terminal lines of each step, and whether `files/target/two.txt` appeared.

Evidence (2026-12-27):

1. Unit tests: `cargo test --workspace` exit 0; `dotdesktop` 70 (with `own_drop_keeps_flag`, `move_cells_from_drop`, both written first), `fileops` 80.
2. No new crate: `git diff Cargo.lock crates/*/Cargo.toml` is empty.
3. and 4. `bin/smoke` exit 0: 45 `… ok` lines (the 41 baseline lines plus `smoke: move one ok`, `smoke: move taken ok`, `smoke: move folder self ok`, `smoke: move into folder ok`), `smoke: positions restart ok` with the changed oracle, `smoke: ok`.
5. Three more consecutive `bin/smoke` runs: exit 0, each with the four `smoke: move … ok` lines. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`.
6. `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after the runs: only the user's session (`sway`, `swaybg`, `swayidle`, the uwsm envelope, the `davelens/dotdesktop` tmux session) and the pgrep shell. `rg -n 'swaymsg|pkill|killall' bin tests crates`: nothing. `rg -n 'Desktop' bin tests`: only `bin/smoke:192:[Desktop Entry]`. `rg -c -- '-u XDG_STATE_HOME' bin/smoke`: 3. `~/.local/state/dotdesktop` does not exist and `~/Desktop` is empty, before and after.
7. Hand check (the user, Sway 1.12, Nautilus 51.2; the user reports that everything behaved as expected and the files appeared where the steps said):
   - Nautilus → desktop: `dnd enter mimes=application/x-gtk-local-dnd,text/plain;charset=utf-8,text/uri-list,application/vnd.portal.filetransfer,application/vnd.portal.files source_actions=copy,move,ask`, `dnd action=copy`, `dnd drop x=415 y=331`, `drop copy uri=file:///tmp/dotdesktop-check/files/one.txt to=file:///tmp/dotdesktop-check/desktop/one.txt`, `dnd finished`, `positions saved=3`.
   - Nautilus → folder icon: `drop target uri=file:///tmp/dotdesktop-check/desktop/folder`, `dnd drop x=56 y=74`, `drop target none`, `drop copy uri=file:///tmp/dotdesktop-check/files/one.txt to=file:///tmp/dotdesktop-check/desktop/folder/one.txt`, `dnd finished`; `desktop/folder/one.txt` exists.
   - Desktop → Nautilus: a first short drag of `two.txt` was released in its own cell (`dnd drop x=93 y=189`, `drop own uris=1`, no `move uri=`, no save: correct). The drag into `target`: `dnd source start uris=1 icon=35,40`, `dnd source send mime=text/uri-list` (twice), `dnd source action=copy`, `dnd source dropped`, `dnd source finished`, `dnd event source-finished action=copy`; `files/target/two.txt` exists. Nautilus chose `copy`, so the `two.txt` icon stays (no `remove`), as Scope allows.
   - Move on the desktop: three moves of `one.txt`, each with `drop own uris=1`, one `move uri=file:///tmp/dotdesktop-check/desktop/one.txt` line (`x=224 y=464`, `x=608 y=464`, `x=128 y=244`) and `positions saved=3`; no new file in Nautilus. Restart: `positions path=/tmp/dotdesktop-check/state/dotdesktop/positions loaded=3`; the user saw `one.txt` in its new cell; the positions file is `0 0 folder`, `0 1 two.txt`, `1 2 one.txt`.
8. `bin/check` exit 0 after the records (tests 70 + 80, smoke `smoke: ok`), again after the hand check records.

The "Move one" `^dnd ` sequence (first run): `dnd source start uris=1 icon=32,32`, `dnd source uri=file://$tmp/desktop/three.txt`, `dnd enter mimes=text/uri-list source_actions=copy,move`, `dnd event enter formats=text/uri-list source_actions=copy,move x=660 y=606`, `dnd source action=move`, `dnd action=move`, `dnd leave`, `dnd event leave`, `dnd source action=none`, `dnd enter mimes=text/uri-list source_actions=copy,move`, `dnd event enter formats=text/uri-list source_actions=copy,move x=400 y=140`, `dnd source action=move`, `dnd action=move`, `dnd drop x=400 y=140`, `dnd source dropped`, `dnd event source-dropped action=move`, `dnd source send mime=text/uri-list`, `dnd event drop action=move x=400 y=140 uris=1`, `dnd uri=file://$tmp/desktop/three.txt`, `dnd finished`, `dnd source finished`, `dnd event source-finished action=move`. The first enter is at the first motion (on the `three.txt` icon subsurface); the pointer then goes from that subsurface to the layer surface, so Sway sends a leave and a second enter (the action drops to `none` in between).

`rss_kb` after the smoke: 14240, 14268, 14424, 14376 and 14296 (the `bin/check` run); near the 14144 baseline (no new buffer).

Differences from Scope:

- The M3 `(done)` mark and the `Next: M4` line in the plan waited for the hand check (the M3 gate is the user's confirmation); they were set after the report.
- `bin/smoke` has a small `own_done <step>` helper (`band_wait`, then `after … source-finished action=move`) and an `own_drop` regex shared by the blocks; the checks are those of Scope.

Follow-ups (also in the plan under M3): the column-major packing of a moved multi-selection (no relative layout); own-drag detection by the running source (a parallel drag from another seat counts as own; `shortcut:` in `dnd.rs`); the own drop's data is read through the compositor, not straight from the source; a pointer that crosses between the layer surface and an icon or label subsurface during a drag gets a data-device `leave` and `enter` from Sway, so the folder highlight goes off and on again (`drop target none`, `drop target uri=…`) while the pointer stays on the folder cell (seen in the hand check).

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
