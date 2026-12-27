# M3c goal: while an accepted drag moves over the desktop, the folder icon in the cell under the pointer is highlighted (`DndEvent::Motion`), and a drop there copies (or moves) the `file://` entries into that folder without overwrite, proven by a core unit test and by drop folder hover, move and self blocks in headless Sway

Third slice of milestone M3 (Drag and drop) in [desktop-plan.md](desktop-plan.md). Predecessor: [M3b](desktop-m3b-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 65 and `fileops` 80 tests, `smoke: drop copy ok`, `smoke: drop move ok`, `smoke: drop conflict ok`, `rss_kb` 14140 – 14360 in the debug build). It builds on `crates/desktop/src/dnd/machine.rs` (`Core`, `Incoming`, `DndEvent`), `crates/desktop/src/dnd.rs` (`State::dnd_event`, `State::layer_pos`, `DataDeviceHandler::enter`, `leave`, `motion`, `drop_performed`, the source handlers that call `dnd_event`), `crates/desktop/src/drop.rs` (`State::drop_files`), `crates/desktop/src/icon.rs` (`DesktopIcon`, `Highlight`, `select`, `unselect`, `destroy`, `cell_at`, `grid_rows`), `crates/desktop/src/main.rs` (`State::highlight_buffer`, `viewporter`, `subcompositor`, `compositor_state`, `layer`), `fileops::Kind`, `fileops::copy_into` and `move_into`, `crates/desktop/examples/dnd_client.rs` (send mode, `Step::DragSync`, `Step::TargetSync`, `Client::points`) and `bin/smoke` (`drop_client`, `logged`, `quiet_after`, `pixels`, `band_start` / `band_wait`, the "Drop" blocks). It implements the "desktop handlers: drop … on folder" line of RUST.md "Layers" and the `Motion` line of RUST.md "Hooks: `DndEvent`".

## Slicing

- M3a (done): dnd core and transfer formats: `fileops::transfer`, the dnd core (`dnd/machine.rs`) that emits `DndEvent`s, the desktop handler that logs them.
- M3b (done): drop on the empty desktop: copy or move into the desktop folder without overwrite; the new icon takes the cell under the drop.
- **M3c**: drop on a folder icon: the folder icon under the pointer is highlighted while an accepted drag moves over it (`DndEvent::Motion`), and a drop copies or moves into that folder.
- M3d: outgoing drag of real icons: the URIs of all selected icons, the icon raster as the drag icon, actions `copy` and `move`, the source write through a calloop source instead of a blocking write.
- M3e: move on the desktop: a drag of desktop icons dropped on the desktop itself moves them to the cells under the drop (saved positions, no file operation); the user's Nautilus hand check of both directions (the M3 gate). Last slice of M3.

Slicing approved by delegation (user AFK) in the [M3a brief](desktop-m3a-goal.md#slicing); this slice keeps it.

## Scope

### dnd core (`crates/desktop/src/dnd/machine.rs`)

- `DndEvent::Motion { pos: (i32, i32) }`, between `Enter` and `Leave`; doc comment: a motion of an accepted incoming drag, layer-surface coordinates.
- `Core::motion(&self, pos: (i32, i32)) -> Option<DndEvent>`: `Some(Motion { pos })` only when there is an incoming drag with an accepted format (`incoming.format.is_some()`); else `None` (no drag, a rejected offer, or after `drop`).
- The `Incoming` comment becomes: no position: `motion` and `drop` get their own.
- Unit test first: `motion_only_for_accepted_offer`: `None` before any `enter`; `None` after an `enter` with `["text/plain"]`; `Some(DndEvent::Motion { pos: (5, 6) })` after an `enter` with `NAUTILUS`; `None` after `drop((0, 0))`.

### Wayland glue (`crates/desktop/src/dnd.rs`)

- `dnd_event(&mut self, event: DndEvent, qh: &QueueHandle<State>)`: every caller passes its `qh` (the `enter`, `leave` and source handlers; `drop_performed` takes its `qh` parameter and moves a `qh.clone()` into the pipe reader closure).
- `DataDeviceHandler::motion(&mut self, _, qh, data_device, x, y)`: `drag_offer(data_device)`, else return; `pos = self.layer_pos(&offer.surface, x, y)`; `self.dnd().core.motion(pos)` → `dnd_event`.
- `DataDeviceHandler::leave`: after its current body, `self.drop_hover(None, qh)`. A leave follows each drop and each pointer move between the layer surface and an icon or label subsurface, so the highlight goes on every exit, also when the drop's pipe read fails.
- `dnd_event` arms: `Enter` with non-empty `formats` → `self.drop_hover(Some(pos), qh)` after its line; `Motion { pos }` → `self.drop_hover(Some(pos), qh)`, no log line; `Leave`, `Drop` and the source arms stay as they are.
- Module comment: `Motion` and accepted `Enter` events highlight the folder icon under the pointer (`drop.rs`).

### Drop target highlight (`crates/desktop/src/icon.rs`)

- `Highlight::new(icon: &WlSurface, subcompositor, compositor, viewporter, buffer, qh) -> Highlight` and `Highlight::destroy(self)`: the current bodies of `select` (from `create_subsurface` to `surface.commit()` and `icon.commit()`) and `unselect`, moved, unchanged.
- `DesktopIcon` gets `target: Option<Highlight>` (`None` at creation) beside `highlight`; `select` and `unselect` use `Highlight::new` and `destroy`.
- `pub fn targeted(&self) -> bool` and `pub fn set_target(&mut self, on: bool, subcompositor, compositor, viewporter, buffer, qh)`: `on` and not targeted → `Highlight::new`; not `on` → the target's `destroy`; same state → nothing. Sync mode: the parent's next commit applies it.
- `destroy` also destroys `target`. Module comment: an icon under an accepted drag that a drop goes into (a folder) has a drop target highlight, the same subsurface as the selection highlight.

### Desktop handler (`crates/desktop/src/drop.rs`)

- `fn drop_folder(&self, pos: (i32, i32)) -> Option<usize>`: the icon whose `cell == icon::cell_at(pos, icon::grid_rows(self.height))` and whose `entry.kind == fileops::Kind::Folder` (a symlink to a folder is a folder, as `fileops::list` gives it).
- `pub fn drop_hover(&mut self, pos: Option<(i32, i32)>, qh: &QueueHandle<State>)`: `target = pos.and_then(|p| self.drop_folder(p))`; each icon whose `targeted()` differs from `Some(i) == target` gets `set_target`; with no change, nothing; with a change, one `self.layer.commit()` and the line `drop target uri=<icon.uri>` (or `drop target none` when `target` is `None`).
- `drop_files`: `match self.drop_folder(pos)`: `Some(i)` → the destination is `self.icons[i].entry.path`, no cells go into `dropped` (the watch sees no change of the desktop folder); `None` → as now (the desktop folder and the free cells from the cell under the drop). The log lines and warnings stay `drop copy uri=… to=…`, `drop move uri=… to=…`, `warning: drop <uri>: <error>`.
- Module comment: drops on the desktop go into the folder icon under the drop, else into the desktop folder; the folder under an accepted drag is highlighted.

### Test client (`crates/desktop/examples/dnd_client.rs`)

- Send mode flags, in any order before `<x> <y>`: `--move`, `--mime <type>`, `--hold <ms>` (sleep this long before the release at the target; default 0), `--via <x> <y>` (repeatable: points that the pointer visits, in order, after the drag starts and before the target). `Mode::Send(DndAction, u64)` carries the actions and the hold; the via points go into `Client::points`.
- `Step::DragSync`: for each via point, `move_to`, flush, sleep 50 ms (as the band motions); then `step = Step::Target` and `move_to(target)`. `Step::TargetSync`: when the hold is above 0, flush and sleep the hold; then the release.
- Usage line and module comment: `dnd_client [--move] [--mime <type>] [--hold <ms>] [--via <x> <y>]... <x> <y> <uri>...`.

### Smoke test (`bin/smoke`)

- Fixture sources (with the M3b ones): `$tmp/src/four.txt` (content `four`), `$tmp/src/five.txt` (content `five`).
- `drop_pid=` with the other PIDs and in the `cleanup` list.
- New blocks after "Drop conflict" and before the `rss_kb` line, on the grid after M3b: `Folder` in `(0, 1)` (icon `(32, 134)`), `dir` in `(6, 4)` (icon `(608, 464)`, cell `(592, 456)` – `(688, 566)`). `dir` is never selected (it came with "Drop copy" and no later block selects); `(600, 500)` is on the layer surface in the cell margin of `dir` (left of the icon square, above the label at `y=532`). `cell_at((200, 600), 6) = (1, 5)` is empty.
- "Drop folder hover": `mark`; `timeout 10 "$client" --hold 3000 --via 200 600 600 500 "file://$tmp/src/four.txt" >"$tmp/client-drop-hover.log" 2>&1 &`, `drop_pid=$!`; `after "$mark" "^drop target uri=file://$tmp/desktop/dir\$"`; `pixels 600 500 $highlight`; then `wait "$drop_pid"` exits 0 (then `drop_pid=`), the client log has `client finished`, `after "$mark" '^dnd finished$'`; `expect_dnd "$mark"` with `dnd enter mimes=text/uri-list,text/plain;charset=utf-8 source_actions=copy,move`, `dnd event enter formats=text/uri-list source_actions=copy,move x=200 y=600`, `dnd action=copy`, `dnd drop x=600 y=500`, `dnd event drop action=copy x=600 y=500 uris=1`, `dnd uri=file://$tmp/src/four.txt`, `dnd finished`; `logged "$mark"` with `drop target uri=file://$tmp/desktop/dir`, `drop copy uri=file://$tmp/src/four.txt to=file://$tmp/desktop/dir/four.txt`, `drop target none`; `quiet_after "$mark" '^(watch entries=|icon |drop move)'`; `$tmp/desktop/dir/four.txt` is `four` and `$tmp/src/four.txt` still exists; `expect_positions "${drop_lines[@]}"`; `pixels 600 500 000000`. Print `smoke: drop folder hover ok`.
- "Drop folder move": `drop_client folder-move --move 64 166 "file://$tmp/src/five.txt"` (the `Folder` icon subsurface; `layer_pos` gives `(64, 166)`); `expect_dnd "$mark"` with `dnd enter mimes=text/uri-list,text/plain;charset=utf-8 source_actions=move`, `dnd event enter formats=text/uri-list source_actions=move x=64 y=166`, `dnd action=move`, `dnd drop x=64 y=166`, `dnd event drop action=move x=64 y=166 uris=1`, `dnd uri=file://$tmp/src/five.txt`, `dnd finished`; `logged "$mark"` with `drop target uri=file://$tmp/desktop/Folder`, `drop move uri=file://$tmp/src/five.txt to=file://$tmp/desktop/Folder/five.txt`, `drop target none`; `quiet_after "$mark" '^(watch entries=|icon |drop copy)'`; `$tmp/src/five.txt` is gone and `$tmp/desktop/Folder/five.txt` is `five`; `expect_positions "${drop_lines[@]}"`. Print `smoke: drop folder move ok`.
- "Drop folder self": `drop_client folder-self 640 496 "file://$tmp/desktop/dir"` (the `dir` icon subsurface); `logged "$mark"` with `dnd event drop action=copy x=640 y=496 uris=1`, `drop target uri=file://$tmp/desktop/dir`, `warning: drop file://$tmp/desktop/dir: cannot copy a folder into itself`, `drop target none`; `quiet_after "$mark" '^(watch entries=|icon |drop copy|drop move)'`; `ls -A "$tmp/desktop/dir"` gives exactly `four.txt` and `inner.txt`; `expect_positions "${drop_lines[@]}"`. Print `smoke: drop folder self ok`.
- The restart block stays as it is: the desktop folder has the same entries (only `dir` and `Folder` got new contents).
- All other existing checks stay as they are.

### Facts already settled

- Baseline (this brief's run of `bin/check` before any change): exit 0, every M3b `… ok` line, `labels=9`, `rss_kb=14372`. Tests: `dotdesktop` 65, `fileops` 80. This slice adds 1 to `dotdesktop` (→ 66: `motion_only_for_accepted_offer`) and none to `fileops`.
- `$highlight` in `bin/smoke` is `1a4272` (the 50 % Adwaita accent over the black headless output); an unhighlighted margin pixel is `000000` (the band blocks check both).
- The watch (`fileops::Watch`) has only `CREATE`, `DELETE`, `MOVED_FROM`, `MOVED_TO`, `DELETE_SELF`, `MOVE_SELF` on the desktop folder itself: a copy or move into a subfolder gives no event, so no `watch entries=` line and no `positions saved=` line.
- `copy_into` of a folder into itself gives `InvalidInput` with the message `cannot copy a folder into itself` (`crates/fileops/src/copy.rs`), before anything is made.
- wlroots sends `wl_data_device.leave` after each `drop` (SCTK's `leave` comment in `dnd.rs`: the offer stays after a leave only when it was dropped) and on each move of the pointer between surfaces of the desktop; `motion` comes only within the entered surface, in its local coordinates (`offer.surface`).
- The send client moves the pointer straight to each point; with `--via 200 600` the enter comes on the layer surface at `(200, 600)` (cell `(1, 5)`, no icon, no target), and the move to `(600, 500)` is a `motion` on the same surface: the `drop target uri=…/dir` line comes only from `Motion`.
- The `drop target` lines start with `drop `, not `dnd `: `expect_dnd` lists of earlier blocks stay exact. The earlier drops do not hit a folder cell: `(640, 360)` and `(640, 386)` are cell `(6, 3)` (`one.txt` from "Drop copy"), `(200, 600)` is `(1, 5)`.
- The outgoing drags of the source blocks (`--receive`) move the pointer straight from the pressed icon to the client surface: the desktop gets no data-device `enter` for its own drags there, so no `drop target` line and no pixel change.
- No new crate.

Find out by running:

- `rss_kb` after the smoke (expected near 14372).

## Decisions

- The drop target is the folder icon whose grid cell is under the pointer, not only the icon square and the label (approved by delegation (user AFK): the highlight covers the whole cell, so the target area is what the user sees; M3b already places drops by the cell under the pointer).
- The drop target highlight is a second `Highlight` on the icon, the same subsurface and shared buffer as the selection highlight; a selected folder under a drag shows both, stacked (approved by delegation (user AFK): no new buffer or colour; the icon owns it, so a sync that removes the icon removes the highlight).
- `Motion` is emitted only for an accepted offer, and the handler logs no line per motion; the highlight changes log `drop target uri=…` / `drop target none` (approved by delegation (user AFK): a real drag gives hundreds of motions; the `drop ` prefix keeps the `dnd ` oracles of M3a and M3b exact).
- The highlight goes on each data-device `leave` in the Wayland glue, not on the `Leave` or `Drop` event (approved by delegation (user AFK): a leave follows every drop, also one whose pipe read fails, so the highlight never stays; the core keeps M3a's `Leave` semantics).
- A drop on a folder copies or moves into it with M3b's `copy_into` / `move_into` (no overwrite, no folder into itself); entries take no desktop cell (approved by delegation (user AFK): the plan's M3c row; the file operations stay in `fileops`).
- The desktop's own drag of a folder icon highlights that folder when it passes over its own cell, and a drop there gives the "into itself" warning (approved by delegation (user AFK): M3d and M3e change own drags; no extra exclusion code for this slice).
- The test client gets `--hold` and `--via` in send mode (approved by delegation (user AFK): the highlight is only visible during the drag; the band client already holds in the same way).
- No `.desktop` launcher drop target (RUST.md "Layers" names it; the plan's M3 has no slice for it) (approved by delegation (user AFK): not in the plan's M3 items).
- The M3b and earlier follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. The smoke runs only in its own headless Sway; every desktop start keeps `-u XDG_STATE_HOME` and `HOME="$tmp/home"`; the dropped URIs point into `$tmp/src` or `$tmp/desktop`, the copy and the move write only in `$tmp/desktop/dir` and `$tmp/desktop/Folder` and remove only `$tmp/src/five.txt`; the background hover client runs under `timeout` with its PID stored in `drop_pid`, so `cleanup` kills only stored PIDs. The new unit test is pure. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no new crate; no commits (reserved for the user).

## Reference

- [wayland.app `wl_data_device`](https://wayland.app/protocols/wayland#wl_data_device): `enter`, `leave`, `motion` (surface-local coordinates), `drop`; [`wl_data_offer`](https://wayland.app/protocols/wayland#wl_data_offer): `accept`, `set_actions`, `finish`.
- [docs/plans/RUST.md](../plans/RUST.md): "Drag and drop design" ("Layers": drop on folder; "Hooks: `DndEvent`": `Motion`), "Freedesktop standards" (icon positions).
- The M3b behaviour of `bin/smoke` (the baseline run above) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 66 (65 + `motion_only_for_accepted_offer`); `fileops` 80.
2. No new crate — Check: `git diff Cargo.lock | grep '^+name = '`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Layers kept — Check: `rg -n 'std::fs|fileops::(copy_into|move_into)|Kind::Folder' crates/desktop/src/dnd.rs crates/desktop/src/dnd/machine.rs`; `rg -n 'Motion' crates/desktop/src/dnd/machine.rs`. Pass: the first finds nothing (folder lookup and file operations are in `drop.rs`); the second finds the variant, `Core::motion` and the test.
4. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the baseline run (system theme, label pixel, 4 select, 4 band, 3 dnd events, `drop missing`, 3 watch, 4 open, 4 keys, 5 rename, 4 positions, `drop copy`, `drop move`, `drop conflict`, `positions restart`) with all their existing checks.
5. Drops on folders — Check: the same `bin/smoke` run. Pass: `smoke: drop folder hover ok`, `smoke: drop folder move ok` and `smoke: drop folder self ok`, each with exactly the lines, files, positions and pixels of Scope ("Smoke test"); `smoke: ok`.
6. Stable and skip paths — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 3 exit 0, each with the three `drop folder … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`.
7. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop` and `ls ~/Desktop` before and after the runs. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the third gives 3; both `ls` results are the same before and after.
8. Records — this brief's Outcome (the `drop target` and `drop` lines, `rss_kb`, differences from Scope, follow-ups: at least the own-drag highlight of a dragged folder, no `.desktop` launcher target, no spring-loaded folders); RUST.md: "Hooks: `DndEvent`" has `Motion { pos }` as a real variant (accepted offers only) and says that `drop.rs` copies or moves into the folder icon under the drop, else into the desktop folder, and highlights that folder during the drag; in [desktop-plan.md](desktop-plan.md): the M3c row `done` with a link to this brief, the `Next:` line set to `M3d — outgoing drag of real icons`, and the follow-up lines under M3 for this slice's limits. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27:

1. Unit tests: `cargo test --workspace` exit 0; `dotdesktop` 66 (with `motion_only_for_accepted_offer`), `fileops` 80.
2. No new crate: `git diff Cargo.lock | grep '^+name = '` and `git diff crates/*/Cargo.toml` are empty.
3. Layers kept: the first `rg` finds nothing in `dnd.rs` and `dnd/machine.rs`; the second finds the `Motion` variant (line 16), `Core::motion` (line 106) and the test (line 229).
4. Earlier behaviour unchanged: `bin/smoke` exit 0 with all 37 baseline `… ok` lines.
5. Drops on folders: `smoke: drop folder hover ok`, `smoke: drop folder move ok`, `smoke: drop folder self ok`, `smoke: ok`. Run log lines: `drop target uri=file://$tmp/desktop/dir`, `drop copy uri=file://$tmp/src/four.txt to=file://$tmp/desktop/dir/four.txt`, `drop target none`; `drop target uri=file://$tmp/desktop/Folder`, `drop move uri=file://$tmp/src/five.txt to=file://$tmp/desktop/Folder/five.txt`, `drop target none`; `drop target uri=file://$tmp/desktop/dir`, `warning: drop file://$tmp/desktop/dir: cannot copy a folder into itself`, `drop target none`. Pixel `(680, 470)`: `1a4272` during the hover, `000000` after the drop.
6. Stable and skip paths: `bin/check` (with one smoke run) exit 0, then 3 more `bin/smoke` runs exit 0, each with the three `drop folder … ok` lines; `SWAY_BIN=/nonexistent bin/smoke` exit 0 with `smoke: skip (sway not found)`.
7. User session untouched: `pgrep` shows only the user's session (`sway` 3418, `swaybg`, `swayidle`, uwsm, tmux); `rg 'swaymsg|pkill|killall'` finds nothing; `rg Desktop bin tests` finds only `bin/smoke:191:[Desktop Entry]`; `-u XDG_STATE_HOME` count 3; `ls ~/.local/state/dotdesktop` (missing) and `ls ~/Desktop` are the same before and after.
8. Records: this Outcome; RUST.md "Hooks: `DndEvent`" (`Motion` is real, accepted offers only; `drop.rs` goes into the folder icon under the drop, else the desktop folder, and highlights that folder) and the `drop.rs` layout line; desktop-plan.md (M3c `done`, `Next: M3d — outgoing drag of real icons`, M3c follow-ups). `bin/check` exit 0 after the records.

`rss_kb` (debug build): 14316, 14160, 14064, 14264 (baseline 14372).

Differences from Scope:

- The hover block checks the pixel `(680, 470)` (right margin of the `dir` cell), not `(600, 500)`: the pointer is at `(600, 500)` and the headless output draws the software cursor there (`rgb=547194` in the first run) (approved by delegation (user AFK): the same cell margin, away from the pointer).
- The new smoke blocks also print `echo_run` lines (diagnostics only), as the M3b blocks do.

Follow-ups (also in desktop-plan.md under M3): the own drag of a folder icon highlights that folder over its own cell and a drop there gives the "into itself" warning (M3d/M3e); no `.desktop` launcher drop target; no spring-loaded folders.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
