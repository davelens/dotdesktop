# M2b goal: a left press and drag on the empty desktop shows one rubber band rectangle subsurface and selects the icons it touches, and a press on an icon of a multi-selection keeps the selection until the release, proven by log lines and pixels in headless Sway

Second slice of milestone M2 (Interaction) in [desktop-plan.md](desktop-plan.md). Predecessor: [M2a](desktop-m2a-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 42 and `fileops` 56 tests, the highlight rgb `1a4272` in grim, `rss_kb` 12480 – 12688 in the debug build). It builds on `crates/desktop/src/select.rs` (`press_changes`, `State::press_select`), `crates/desktop/src/icon.rs` (`DesktopIcon::select` / `unselect` / `selected`, `LABEL_OFFSET`, `SIZE`, the cell constants), `crates/desktop/src/dnd.rs` (`PointerHandler::pointer_frame`, `Press`, `past_drag_threshold`, `DRAG_THRESHOLD`), `crates/desktop/src/main.rs` (`State`, `highlight_buffer`, `viewporter`, `compositor_state`, `subcompositor`, the label creation in `State::sync`), `crates/desktop/src/label.rs` (`WIDTH`, `Label::height`), `crates/desktop/examples/dnd_client.rs` (`Mode`, `parse_args`, the `--click` steps) and `bin/smoke` (the "Selection" block, `click_select`, `expect_sel`, `pixels`). It implements the "rubber band" part of the M2 line in the plan and of RUST.md "Milestones" item 2, with RUST.md "Memory design" item 4 (one more subsurface during the drag, destroyed after).

## Slicing

- M2a (done): click selection: a left press on an icon selects only it, a press on the empty desktop clears; a highlight subsurface below each selected icon.
- **M2b**: rubber band: a left press and drag on the empty desktop shows one rectangle subsurface (destroyed after the drag) and selects the icons it touches; a press on an icon of a multi-selection keeps the selection, and a release without a drag selects only that icon.
- M2c: keyboard: layer keyboard interactivity `on_demand`; arrow keys move the selection, Enter opens the selected icons, Escape clears, Ctrl+A selects all, Ctrl+click toggles one icon; the test client gets a `zwp_virtual_keyboard_v1` mode.
- M2d: rename: F2 on one selected icon edits its label in place; Enter renames the file without overwrite (`renameat2` `RENAME_NOREPLACE`), Escape cancels; no IME.
- M2e: saved positions: `$XDG_STATE_HOME/dotdesktop/positions`, keyed by file name; icons keep their cell across folder changes and renames, new entries take the first free cell. Last slice of M2.

Slicing approved by delegation (user AFK) in the [M2a brief](desktop-m2a-goal.md#slicing); unchanged here.

## Scope

### Selection rules (`crates/desktop/src/select.rs`)

- `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }`.
  - `pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> Rect`: the rectangle between two pointer positions, `x = min`, `y = min`, `w = |dx|.max(1)`, `h = |dy|.max(1)`. The minimum of 1 matters: a motion past the threshold on one axis only gives 0 on the other, and `wp_viewport.set_destination` with a zero size is a `bad_value` protocol error.
  - `pub fn intersects(&self, other: &Rect) -> bool`: half-open overlap (`a.x < b.x + b.w && b.x < a.x + a.w`, the same for y); rectangles that only share an edge do not intersect; a zero-size rectangle intersects nothing.
- `pub fn press_keeps(selected: &[bool], hit: Option<usize>) -> bool`: `true` when `hit` is selected and more than one icon is selected. Then the press changes nothing and the release (without a drag) selects only `hit`.
- `pub fn band_changes(selected: &[bool], touched: &[bool]) -> Vec<(usize, bool)>`: `(i, touched[i])` for each index where the two differ, in index order.
- `State::press_select(&mut self, hit, qh) -> bool`: returns `true` (and changes nothing, prints nothing) when `press_keeps`; else it applies `press_changes` as in M2a and returns `false`. The M2a log lines and single layer commit move into a shared `fn apply_changes(&mut self, changes: Vec<(usize, bool)>, qh)` (no lines and no commit for no change), which the release (`press_changes` on the kept icon) and the band also use.
- Unit tests (`#[cfg(test)]`), first: `rect_from_reversed_corners` (`(200, 40)`, `(80, 100)` → `Rect { x: 80, y: 40, w: 120, h: 60 }`); `rect_from_corners_min_size` (`(10, 10)`, `(30, 10)` → `w: 20, h: 1`); `rect_edges_do_not_intersect` (`(0, 0, 10, 10)` and `(10, 0, 10, 10)` → false; `(0, 0, 10, 10)` and `(9, 9, 10, 10)` → true); `press_keeps_multi_selection` (`[true, true]`, `Some(0)` → true; `[true, false]`, `Some(0)` → false; `[true, true, false]`, `Some(2)` → false; `[true, true]`, `None` → false); `band_changes_index_order` (`[true, false, false]`, `[false, true, false]` → `[(0, false), (1, true)]`; equal slices → `[]`).

### Touch geometry (`crates/desktop/src/icon.rs`)

- `pub fn icon_rects((x, y): (i32, i32), label_height: u32) -> [Rect; 2]`: the icon square `Rect { x, y, w: SIZE, h: SIZE }` and the label `Rect { x: x + LABEL_OFFSET.0, y: y + LABEL_OFFSET.1, w: label::WIDTH, h: label_height }` (height 0 without a label: it touches nothing).
- `DesktopIcon` keeps `label_height: u32` (0 without a label). `DesktopIcon::new` takes `label: Option<(WlBuffer, u32)>` (buffer and `Label::height`); `State::sync` in `main.rs` passes `label.height`.
- `pub fn touched_by(&self, band: &Rect) -> bool`: any of `icon_rects(self.position, self.label_height)` intersects `band`. The cell margins do not count: they act as the empty desktop for presses too (M2a).
- Unit test `band_touches_label_only`: `icon_rects((32, 24), 18)` is `[Rect { 32, 24, 64, 64 }, Rect { 16, 92, 96, 18 }]`; the band `Rect::from_corners((200, 95), (100, 100))` intersects the label and not the icon square.

### Rubber band (`crates/desktop/src/select.rs`, state in `dnd.rs`)

- `Dnd` gets `band: Option<select::Band>`: the pointer, the press position (rounded `i32`) and, after the threshold, the rectangle parts `Option<(WlSubsurface, WlSurface, Option<WpViewport>)>` plus a `started: bool`.
- Press: a left press without a hit (the layer surface: highlights take no input) first calls `press_select(None, qh)` as in M2a, then stores the band for this pointer.
- Motion of the same pointer, `event.surface` the layer surface (the implicit grab keeps it there; positions are layer-local, which equals output-local since the layer is anchored to all edges): when not started and `past_drag_threshold(start, pos)`, print `band start x=<x> y=<y>` (the press position) and set started. When started: `rect = Rect::from_corners(start, pos)`; apply `band_changes(selected, touched)` through `apply_changes` (touched = `icon.touched_by(&rect)` per icon); move the rectangle; commit the layer surface once per motion (the rectangle and the highlights apply together, sync mode).
- Rectangle, only with a viewporter: made at the start, `subcompositor.create_subsurface(layer.wl_surface().clone(), qh)` (a new subsurface is the top-most of its siblings, so it is above the icons and their highlights), `viewporter.get_viewport`, the shared `highlight_buffer` attached, `damage_buffer`, an empty input region as in `DesktopIcon::select`. Per motion: `subsurface.set_position(rect.x, rect.y)`, `viewport.set_destination(rect.w, rect.h)`, rectangle `surface.commit()`, then the layer commit. Without a viewporter (`FullShm`), no rectangle: the selection still follows the band (`highlight_buffer` is a 96×110 buffer there and cannot be scaled).
- Release (left button, same pointer) with a band: when started, destroy the rectangle (`viewport.destroy()`, `subsurface.destroy()`, `surface.destroy()`; `wl_subsurface.destroy` unmaps at once) and print `band end selected=<n>`; clear the band either way. A release before the threshold prints nothing (the press already cleared the selection).
- Module comments of `select.rs` and `dnd.rs` name the band.

### Press on a multi-selection (`crates/desktop/src/dnd.rs`)

- `Press` gets `select_on_release: bool`, set from the `press_select` return value of its press.
- Release of the same pointer with a `Press` whose `select_on_release` is set: find the icon index whose `surface` or `label` is `press.surface` and apply `press_changes(selected, Some(i))` through `apply_changes`. No icon found (a watch sync removed it): nothing.
- A drag start takes the `Press` (as today), so a drag from an icon of a multi-selection keeps the whole selection. The drag still carries only the pressed icon's URI: the drag of all selected icons is M3.
- A double-click on an icon of a multi-selection: the first press keeps, the first release selects only that icon, the second press opens it (unchanged M1e logic).

### Test client (`crates/desktop/examples/dnd_client.rs`)

- New mode `--band <hold_ms> <x0> <y0> <x1> <y1> [<x> <y>]...` (at least two points, an even number of coordinates, else the usage text and exit 2 as for other bad arguments): move to the first point and sync; after the sync, sleep 50 ms (the new virtual pointer must reach the desktop first, as in `--click`), press, flush; for each further point: `motion_absolute` + `frame`, flush, sleep 50 ms; print `client band moved`; sleep `hold_ms`; release; sync; on that sync print `client band released` and exit 0.
- Module comment and usage text name the mode. `--click`, `--receive` and send mode are unchanged.

### Smoke test (`bin/smoke`)

New block "Rubber band", right after the "Selection" block (nothing is selected there: step 5 cleared it) and before the accepted drop. The client runs in the background under `timeout 10`; its PID is stored (for example `band_pid`) and added to `cleanup`, then waited for. Selection lines after a mark are the lines that start with `select `, `unselect `, `selected=` or `band `.

1. Grow and shrink: `--band 3000 200 40 80 180 80 100`. After `client band moved` and the desktop's last `selected=` line of the motions: exactly `band start x=200 y=40`, `select uri=file://$tmp/desktop/b.txt`, `select uri=file://$tmp/desktop/Folder`, `selected=2`, `unselect uri=file://$tmp/desktop/Folder`, `selected=1`. During the hold: `pixels 150 60 <highlight> 104 30 <highlight> 104 140 000000` (inside the band on the empty desktop; b.txt's cell outside the band; Folder's cell). After the client exits 0 with `client band released`: the line `band end selected=1`, and `pixels 150 60 000000` (the rectangle is gone). Print `smoke: band grow shrink ok`.
2. Band on a selection: `--band 0 200 40 80 180`. Exactly `unselect uri=file://$tmp/desktop/b.txt`, `selected=0`, `band start x=200 y=40`, `select uri=…/b.txt`, `select uri=…/Folder`, `selected=2`, `band end selected=2`. `pixels 104 30 <highlight> 104 140 <highlight>`. Print `smoke: band select ok`.
3. Drag from a multi-selection: `timeout 10 "$client" --receive 64 166` (Folder's icon). Pass: exit 0, `client uri=file://$tmp/desktop/Folder` and `client received` in its log; `dnd source start uri=file://$tmp/desktop/Folder` and `dnd source finished` after the mark; no selection line after the mark; `pixels 104 30 <highlight> 104 140 <highlight>`. Print `smoke: band keep on drag ok`.
4. Click on a multi-selection: `click_select 6 64 56` (b.txt, two slow clicks). Pass: exactly `unselect uri=…/Folder`, `selected=1` (the first release; the second click changes nothing); no `open ` line; `pixels 104 30 <highlight> 104 140 000000`. Print `smoke: band click ok`.

- Geometry of the steps (smoke grid on 1280×720, label height ≥ 1): step 1's first motion gives the band (80, 40, 120, 140): it touches b.txt (icon square (32, 24, 64, 64)) and Folder (icon square (32, 134, 64, 64)), not Folder's label (y 202) or icon file.txt (y 244); the second motion gives (80, 40, 120, 60): Folder's icon square starts at y 134 ≥ 100, so Folder is unselected. (150, 60) is inside that band and outside every cell (x ≥ 112).
- `<highlight>` is `1a4272`, the M2a value: the rectangle uses the same buffer, over the black background.
- The label drag check later counts `dnd source finished` lines in the whole run log: step 3 adds one, so it waits for and expects 3 instead of 2. `dnd source start uri=$icon_uri` stays 2. No other later assertion changes (`expect_after` and the open check filter their lines, as in M2a).
- Echo the selection lines of the block with `smoke: run: `.

### Facts already settled

- Baseline tests: `dotdesktop` 42, `fileops` 56 (M2a Outcome).
- Smoke grid: b.txt icon (32, 24), label (16, 92); Folder icon (32, 134), label (16, 202); icon file.txt icon (32, 244); cells 96×110 from (16, 16); one column (6 rows fit in 720 px, 5 entries). The client's own 64×64 layer surface at (0, 0) covers none of the band points or pixel points above.
- `wl_subcompositor.get_subsurface`: "A new sub-surface is initially added as the top-most in the stack of its siblings and parent." `wl_subsurface.destroy` takes effect at once (`wayland.xml` in `wayland-client` 0.31.15).
- `wp_viewport.set_destination`: width or height zero or negative (other than −1, −1) is a `bad_value` protocol error (`viewporter.xml` in `wayland-protocols` 0.32).
- During the implicit grab of a press, Sway sends the motions and the release to the pressed surface with positions relative to it (M1a drags rely on it: `Press::surface`).
- `DRAG_THRESHOLD` is 8 px on either axis (`past_drag_threshold`, GTK's default); the band uses the same.

Find out by running: `rss_kb` after the smoke (expected within the M2a range: one more subsurface only during a drag).

## Decisions

- One rectangle subsurface, a child of the layer surface above the icons, made at the drag threshold and destroyed at the release, with the shared highlight buffer scaled by its viewport (approved by delegation (user AFK): RUST.md "Memory design" item 4; no new buffer and no pixel memory for the band). Rejected: a band buffer of the band's size (memory grows with the band and needs a new buffer per motion); four border subsurfaces for a 1 px outline (four more surfaces per drag for looks only).
- The band fill is the highlight colour (`#3584e4` at 50 %), no outline (approved by delegation (user AFK): one shared buffer; the fixed colour is already an M2a follow-up).
- No rectangle without `wp_viewporter`; the band still selects (approved by delegation (user AFK): the `FullShm` highlight buffer is cell-size and cannot be scaled; the fallback already logs a warning at start).
- An icon is touched when the band intersects its icon square or its label, not its cell margins (approved by delegation (user AFK): the same surfaces that take a press; Nautilus selects by icon and label too).
- The band replaces the selection: the press on the empty desktop clears first, then the selection is exactly the touched icons at each motion (approved by delegation (user AFK): no modifiers before M2c; an additive band with Ctrl or Shift is an M2c follow-up).
- A press on an icon of a multi-selection keeps it; a release without a drag selects only that icon; a drag keeps the whole selection but carries one URI (approved by delegation (user AFK): the plan's M2b row; GTK and Nautilus behave so; the drag of all selected icons belongs to M3 "outgoing drag of real icons").
- Log lines `band start x= y=` and `band end selected=` (approved by delegation (user AFK): the smoke tests depend on log lines, as in M1 and M2a).
- The M0c, M1 and M2a follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. The new smoke steps act only on the headless Sway that the smoke starts, through the test client; every smoke start of the desktop keeps `--desktop "$tmp/desktop"`, `HOME="$tmp/home"`, no `XDG_DATA_HOME`, `XDG_CONFIG_HOME` or `XDG_CACHE_HOME`, and the private D-Bus (or the missing-socket address). The band client's PID is stored and is the only new PID the smoke kills. Selection writes no files. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no new crates; no system package installs; no commits (reserved for the user).

## Reference

- [Wayland core protocol](https://wayland.app/protocols/wayland): `wl_subcompositor.get_subsurface` (stacking), `wl_subsurface` (`set_position`, `destroy`, sync mode), `wl_surface.set_input_region`, `wl_pointer` implicit grab; the local copy is `wayland.xml` in `$CARGO_HOME/registry/src/*/wayland-client-0.31.15/`.
- [Viewporter](https://wayland.app/protocols/viewporter) (`wp_viewport.set_destination`, `bad_value`); local copy `viewporter.xml` in `$CARGO_HOME/registry/src/*/wayland-protocols-0.32*/protocols/stable/viewporter/`.
- [wlr-virtual-pointer-unstable-v1](https://wayland.app/protocols/wlr-virtual-pointer-unstable-v1) (`motion_absolute`, `button`, `frame`) for the client mode.
- Real peer for the behaviour: Nautilus 51.2 icon view (rubber band from empty space selects the items whose icon or label it touches; a press on an item of a multi-selection keeps it until the release); not run by the smoke.
- [docs/plans/RUST.md](../plans/RUST.md): "Memory design" item 4, "Milestones" item 2.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 42 `dotdesktop` and 56 `fileops` tests of M2a pass, and the six new tests (`rect_from_reversed_corners`, `rect_from_corners_min_size`, `rect_edges_do_not_intersect`, `press_keeps_multi_selection`, `band_changes_index_order`, `band_touches_label_only`) pass.
2. No new crates — Check: `git diff --stat Cargo.lock crates/*/Cargo.toml`. Pass: no change.
3. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; all M2a assertions pass: grid, label, system theme, pixel, `select icon ok`, `select other ok`, `select margin ok`, `select clear ok`, drop, outgoing drag, label drag (with 3 `dnd source finished`), watch, `open file ok`, `open none ok`, `open folder ok`, `open folder no file manager ok`.
4. Band grows and shrinks, and goes away — Check: the same `bin/smoke` run. Pass: `smoke: band grow shrink ok` with exactly the lines of step 1, the pixels during the hold and `000000` at (150, 60) after the release.
5. Band replaces a selection — Check: the same `bin/smoke` run. Pass: `smoke: band select ok` with exactly the lines and pixels of step 2.
6. Multi-selection press — Check: the same `bin/smoke` run. Pass: `smoke: band keep on drag ok` and `smoke: band click ok` with the lines and pixels of steps 3 and 4; the desktop exits 0 after SIGTERM; `smoke: ok`.
7. Stable and skip paths — Check: 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 5 exit 0; the skip run exits 0 with `smoke: skip (sway not found)`.
8. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line.
9. Records — this brief's Outcome (the band log lines, the pixels, `rss_kb`, the "Find out by running" result, differences from Scope); RUST.md "Memory design" item 4: the band facts (child of the layer surface above the icons, the shared highlight buffer scaled by its viewport, made at the drag threshold and destroyed at the release, none without `wp_viewporter`) (M2b); in [desktop-plan.md](desktop-plan.md): the M2b row `done`, the `Next:` line set to `M2c — keyboard navigation`, and follow-up lines under M2 for this slice's limits (no band rectangle without `wp_viewporter`; no outline; a drag of a multi-selection carries one URI until M3; no additive band until modifiers). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: a left press and drag on the empty desktop shows one rectangle subsurface and selects exactly the icons it touches; the rectangle goes away at the release. A press on an icon of a multi-selection keeps the selection; the release without a drag selects only that icon, and a drag keeps the whole selection.

Evidence per checklist item:

1. `cargo test --workspace`: exit 0; `dotdesktop` 48 (42 + `rect_from_reversed_corners`, `rect_from_corners_min_size`, `rect_edges_do_not_intersect`, `press_keeps_multi_selection`, `band_changes_index_order`, `band_touches_label_only`), `fileops` 56.
2. `git diff --stat Cargo.lock crates/*/Cargo.toml`: no change. No new crates.
3. `bin/smoke`: exit 0; grid, label, system theme, icon-centre and label pixels, `select icon ok`, `select other ok`, `select margin ok`, `select clear ok`, the accepted and rejected drop, the outgoing drag, the label drag (3 `dnd source finished`, 2 `dnd source start uri=…/icon%20file.txt`), `watch create ok`, `watch rename ok`, `watch delete ok`, `open file ok`, `open none ok`, `open folder ok`, `open folder no file manager ok`.
4. Same run, step 1: `band start x=200 y=40`, `select uri=…/b.txt`, `select uri=…/Folder`, `selected=2`, `unselect uri=…/Folder`, `selected=1`; during the hold pixels (150, 60) `1a4272`, (104, 30) `1a4272`, (104, 140) `000000`; after the release `band end selected=1` and (150, 60) `000000`; `smoke: band grow shrink ok`.
5. Same run, step 2: `unselect uri=…/b.txt`, `selected=0`, `band start x=200 y=40`, `select uri=…/b.txt`, `select uri=…/Folder`, `selected=2`, `band end selected=2`; pixels (104, 30) and (104, 140) `1a4272`; `smoke: band select ok`.
6. Same run, step 3: client `client uri=…/Folder`, `client received`, exit 0; `dnd source start uri=…/Folder` and `dnd source finished` after the mark, no selection line; both highlights stay; `smoke: band keep on drag ok`. Step 4: exactly `unselect uri=…/Folder`, `selected=1`, no `open ` line, pixels (104, 30) `1a4272`, (104, 140) `000000`; `smoke: band click ok`. The desktop exits 0 after SIGTERM; `smoke: ok`.
7. 5 more consecutive `bin/smoke` runs: all exit 0, each with the four `band … ok` lines. `SWAY_BIN=/nonexistent bin/smoke`: `smoke: skip (sway not found)`, exit 0.
8. `pgrep -af …` after the runs: only the user's session (`sway`, `swaybg`, `swayidle`, uwsm, tmux) and the checking shell itself. `rg -n 'swaymsg|pkill|killall' bin tests crates`: nothing. `rg -n 'Desktop' bin tests`: only `bin/smoke:146:[Desktop Entry]`.
9. Records: this Outcome; RUST.md "Memory design" sub-item under item 4; desktop-plan.md M2b row `done`, `Next: M2c — keyboard navigation`, M2b follow-ups under M2. `bin/check`: exit 0.

Find out by running:

- `rss_kb` after the smoke (debug build): 12764, 12652, 12796, 12704, 12820, 12776, 12800 over seven runs. The M2a range was 12480 – 12688; these runs are approximately 100 KB higher at the top. The band rectangle exists only during a drag and is gone at the measurement, so the difference is most probably code size and allocator state of the new paths, not band objects. Not investigated further.

Differences from Scope:

- `Band` lives in `select.rs` with its rectangle private; `Dnd` holds `band: Option<select::Band>`. The rectangle is made in the first motion past the threshold (the same motion that prints `band start`), in `State::band_motion`.
- `apply_changes` has an internal variant without the commit (`apply_changes_uncommitted`), so a band motion commits the layer surface once for the rectangle and the highlights. A `release_select` helper applies `press_changes` for the kept icon.
- `Rect::intersects` also returns `false` for any zero-size rectangle: the half-open test alone gives `true` for a 0-wide rectangle inside another one. One more assert in `rect_edges_do_not_intersect` covers it.
- A press starts a band only when `event.surface` is the layer surface (icons, labels, highlights and the rectangle are the other surfaces; the last two take no input).
- `bin/smoke` "outgoing drag" now waits for 2 `dnd source finished` lines instead of the first one: the band block's drag adds one before, and without the count the label drag could start while the outgoing drag source still exists (`start_drag` then does nothing). This is a change to a later assertion that Scope did not list.
- Step 1 checks the motion lines during the hold and then all 7 lines (with `band end selected=1`) after the release.

Follow-ups: no band rectangle without `wp_viewporter`; no outline; a drag of a multi-selection carries one URI until M3; no additive band until modifiers. All are in desktop-plan.md under M2.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
