# M2a goal: a left press on an icon selects only that icon and shows a highlight subsurface below its grid cell, a left press on the empty desktop clears the selection, proven by log lines and pixels in headless Sway

First slice of milestone M2 (Interaction) in [desktop-plan.md](desktop-plan.md). Predecessor: [M1f](desktop-m1f-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, a double-click on `Folder` calls the fake `org.freedesktop.FileManager1`, `rss_kb` 12512 – 12708 in the debug build). It builds on `crates/desktop/src/dnd.rs` (`PointerHandler::pointer_frame`, which today looks only for presses on icon and label surfaces), `crates/desktop/src/icon.rs` (`DesktopIcon`, `grid_position`, the cell constants), `crates/desktop/src/main.rs` (`State`, `BackgroundStrategy`, the 1×1 background buffer and its `WpViewport`, `solid_shm_buffer`), `crates/desktop/src/platform.rs` (`Capabilities::background`), `crates/desktop/examples/dnd_client.rs` (`--click` mode, unchanged) and `bin/smoke`. It implements the "Selection" part of the M2 line in the plan and of RUST.md "Milestones" item 2, with the memory rules of RUST.md "Memory design" (no per-icon pixel buffer for the selection).

## Slicing

- **M2a**: click selection: a left press on an icon selects only it, a press on the empty desktop clears; a highlight subsurface below each selected icon.
- M2b: rubber band: a left press and drag on the empty desktop shows one rectangle subsurface (destroyed after the drag) and selects the icons it touches; a press on an icon of a multi-selection keeps the selection, and a release without a drag selects only that icon.
- M2c: keyboard: layer keyboard interactivity `on_demand`; arrow keys move the selection, Enter opens the selected icons, Escape clears, Ctrl+A selects all, Ctrl+click toggles one icon; the test client gets a `zwp_virtual_keyboard_v1` mode.
- M2d: rename: F2 on one selected icon edits its label in place (text, cursor, Backspace, Delete, Left, Right, Home, End); Enter renames the file in the desktop folder without overwrite (`renameat2` `RENAME_NOREPLACE`), Escape cancels; no IME (`zwp_text_input_v3` is a follow-up).
- M2e: saved positions: `$XDG_STATE_HOME/dotdesktop/positions` (default `~/.local/state/dotdesktop/positions`, RUST.md "Freedesktop standards"), keyed by file name; icons keep their cell across folder changes and desktop renames, new entries take the first free cell; tests and smoke use a temporary `XDG_STATE_HOME`. Last slice of M2. M3 "move on the desktop" writes new positions.

Slicing approved by delegation (user AFK): the plan lets each milestone be cut when `/goal-loop` reaches it; one slice per M2 item of the plan, in the plan's order, each with one user-visible flow. Ctrl+click is in M2c and not in M2a or M2b, because modifiers arrive only through `wl_keyboard`, and the layer surface gets no keyboard before `on_demand`. Rename comes before saved positions, so M2e covers the position of a renamed file.

## Scope

### Selection rule (`crates/desktop/src/select.rs`, new)

- `pub fn press_changes(selected: &[bool], hit: Option<usize>) -> Vec<(usize, bool)>`: the changes of a left press, as `(icon index, new selected state)`. `hit` is the index of the pressed icon, `None` for the empty desktop. Rule: every selected icon other than `hit` becomes unselected (in index order), then `hit` becomes selected when it is not selected yet. A press on the only selected icon, or on the empty desktop with nothing selected, gives no change.
- `impl State { pub fn press_select(&mut self, hit: Option<usize>, qh: &QueueHandle<State>) }`: applies `press_changes` to `self.icons`. For each change it prints `unselect uri=<uri>` or `select uri=<uri>` (stdout), in the order of the changes. When there was a change it prints `selected=<n>` (the number of selected icons after the press) and commits the layer surface once; with no change it prints nothing and does not commit.
- Unit tests in `select.rs` (`#[cfg(test)]`), first: a press on an unselected icon with another selected (`[true, false]`, `Some(1)` → `[(0, false), (1, true)]`); a press on the only selected icon (`[false, true]`, `Some(1)` → `[]`); a press on the empty desktop with two selected (`[true, false, true]`, `None` → `[(0, false), (2, false)]`); a press on the empty desktop with nothing selected (`[false, false]`, `None` → `[]`); a press on an icon with nothing selected (`[false, false]`, `Some(0)` → `[(0, true)]`).

### Highlight (`crates/desktop/src/icon.rs`)

- `DesktopIcon` gets `highlight: Option<Highlight>` with `struct Highlight { subsurface: WlSubsurface, surface: WlSurface, viewport: Option<WpViewport> }`, and `pub fn selected(&self) -> bool`.
- `pub fn select(&mut self, …)` (no-op when selected): `subcompositor.create_subsurface(self.surface.clone(), qh)`; `subsurface.set_position(-ICON_X, -ICON_Y)` (the cell's top-left corner relative to the icon square); `subsurface.place_below(&self.surface)` (the parent is a valid reference surface; the label, a later child, stays above the icon); with a viewporter, `viewporter.get_viewport(&surface, qh, ())` and `set_destination(CELL_W, CELL_H)`; attach the shared highlight buffer; `damage_buffer`; an empty input region (`smithay_client_toolkit::compositor::Region::new(compositor_state)`, `surface.set_input_region(Some(region.wl_region()))`, the region dropped after: the surface keeps its copy), so a press on the cell margin goes to the layer surface as an empty desktop press; `surface.commit()`, then `self.surface.commit()` (sync mode: the layer surface's commit in `press_select` applies both).
- `pub fn unselect(&mut self)` (no-op when not selected): `viewport.destroy()`, `subsurface.destroy()`, `surface.destroy()`. A destroyed subsurface is unmapped at once (`wl_subsurface.destroy`), so no commit is needed for it; `press_select` commits the layer surface anyway when it also selects.
- `DesktopIcon::destroy` calls `unselect` first, so a watch sync that removes a selected icon destroys its highlight with it. A watch sync keeps the icons of equal entries, so their selection and highlight stay; the highlight is a child of the icon, so a `move` takes it along.
- Module comment of `icon.rs` names the highlight.

### Shared highlight buffer and state (`crates/desktop/src/main.rs`)

- Colour: Adwaita accent blue `#3584e4` at alpha `0x80`, premultiplied: ARGB `0x801A4272`.
- One buffer, made at start next to the background buffer, by the same `BackgroundStrategy`:
  - `SinglePixel`: `create_u32_rgba_buffer(0x1A1A1A1A, 0x42424242, 0x72727272, 0x80808080, …)`, scaled by each highlight's viewport.
  - `TinyShm`: `solid_shm_buffer(&shm, 1, 1, 0x801A4272, …)`, scaled by each highlight's viewport.
  - `FullShm` (no `wp_viewporter`): `solid_shm_buffer(&shm, CELL_W, CELL_H, 0x801A4272, …)` (42 240 bytes, shared by all highlights), no viewport.
- `State` keeps what `select` needs: the highlight buffer, the bound `WpViewporter` (`Option`, `None` for `FullShm`; today it is a temporary in `main`) and the `CompositorState` (for `Region::new`; today a local in `main`). `CELL_W`, `CELL_H`, `ICON_X` and `ICON_Y` become `pub` in `icon.rs` where `main.rs` needs them.
- `WlBuffer` `release` stays ignored (`delegate_noop!(State: ignore WlBuffer)`): the highlight buffer is never written after creation.

### Pointer (`crates/desktop/src/dnd.rs`)

- In `pointer_frame`, `PointerEventKind::Press { button: BTN_LEFT, .. }`: find the index of the icon whose `surface` or `label` is `event.surface`. Call `self.press_select(hit, qh)` first, for both cases. Then, with a hit, the double-click and drag-press logic runs unchanged (a double-click's first press selects, its second press opens; a drag's press selects); without a hit, `continue` as today.
- Other buttons do not change the selection (the M4 context menu decides the right button).
- Module comment of `dnd.rs` names the selection call.
- Without `wl_data_device_manager` there is no pointer and so no selection: the same gap as the M1e double-click follow-up.

### Smoke test (`bin/smoke`)

New block "Selection", after the first pixel check and before the accepted drop, so the state is the fresh M1c grid with nothing selected. Each step runs `timeout 10 "$client" --click <x> <y> 600 >"$tmp/client-sel<n>.log"` (two slow clicks, no double-click; the client exits 0 after `client clicked`, and its 64×64 surface at (0, 0) is gone before the pixel checks), waits for the `selected=` line after a mark, and then checks the lines after the mark that start with `select `, `unselect ` or `selected=`:

1. b.txt icon: `--click 64 56 600`. Pass: exactly `select uri=file://$tmp/desktop/b.txt`, `selected=1` (the second click changes nothing); no `open ` line after the mark. `pixels 104 30 <highlight> 104 140 000000` (b.txt's cell right of its icon; Folder's cell right of its icon).
2. Folder icon: `--click 64 166 600`. Pass: exactly `unselect uri=file://$tmp/desktop/b.txt`, `select uri=file://$tmp/desktop/Folder`, `selected=1`. `pixels 104 30 000000 104 140 <highlight>`.
3. Folder's cell margin: `--click 104 140 600` (in the highlight, outside the icon and the label). Pass: exactly `unselect uri=file://$tmp/desktop/Folder`, `selected=0`. `pixels 104 140 000000`. This proves the highlight takes no input.
4. Empty desktop: `--click 64 56 600` again (select b.txt), then `--click 640 360 600`. Pass: after the second mark exactly `unselect uri=file://$tmp/desktop/b.txt`, `selected=0`.

- `<highlight>` is the rgb that grim reads over the black headless background; expected `1a4272` (premultiplied over black). The run finds out the exact value (wlroots may draw a single-pixel buffer as a rectangle with a float colour and round it) and the smoke asserts that exact value.
- The icon centre pixels of the earlier and later checks stay unchanged: the fixture rasters and placeholders are opaque, and the highlight is below the icon.
- Print `smoke: select icon ok`, `smoke: select other ok`, `smoke: select margin ok`, `smoke: select clear ok`, and echo the `select`, `unselect` and `selected=` lines of the block with `smoke: run: `.
- The later steps keep their assertions: `expect_after` takes only lines that start with `watch`, `icon `, `icons=`, `label`, `move` or `remove`, and the open check takes only `open ` lines, so the `select` lines of the later drags and clicks do not change them.

### Facts already settled

- Baseline tests: `dotdesktop` 37, `fileops` 56 (M1f Outcome).
- Grid geometry (`icon.rs`): cell 96×110 (`CELL_W`, `CELL_H`), `MARGIN` 16, icon square at (16, 8) in its cell (`ICON_X`, `ICON_Y`), label at (−16, 68) from the icon square, at most two lines of a 13 px font (≤ 34 px high, so it ends within the cell). Smoke grid on 1280×720: b.txt icon at (32, 24), cell (16, 16)–(112, 126); Folder icon at (32, 134), cell (16, 126)–(112, 236). (104, 30) and (104, 140) are inside these cells and outside the icons (x 32–96) and labels (y ≥ 92 and ≥ 202).
- `wl_subsurface.place_above` / `place_below`: "The reference surface must be one of the sibling surfaces, or the parent surface"; z-order is double-buffered state of the parent. `wl_subsurface.destroy` "takes effect immediately" (wayland.xml in `wayland-client` 0.31.15).
- SCTK 0.21.1 `compositor::Region::new(&CompositorState)` makes a `wl_region` with its own object data (no `Dispatch` needed) and destroys it on drop.
- wlroots wl_subsurface default input region is the whole surface; an empty `wl_region` makes the surface take no pointer input, so the press goes to the surface below (the layer surface, input region = full surface, RUST.md "Memory design" item 2).
- The test client's `--click` mode moves the virtual pointer to the position, then presses and releases twice with the gap; its own layer surface is 64×64 at the top-left corner of the output, so none of the click positions above hit it.

Find out by running: the highlight rgb in grim; `rss_kb` after the smoke (expected within the M1f range, a few protocol objects per selected icon).

## Decisions

- One highlight subsurface per selected icon, a child of the icon placed below it, covering the whole 96×110 cell, with one shared buffer scaled by a viewport (approved by delegation (user AFK): RUST.md "Memory design" grows memory only with icons, not with pixels; a shared 1×1 buffer costs no pixel memory per selection; as a child of the icon the highlight moves with it in watch syncs). Rejected: a selected copy of each icon raster (16 KB per MIME type and a second label buffer per selected icon); a highlight subsurface for each icon made at start and unmapped when not selected (protocol objects for every icon while idle); drawing the highlight into the layer surface (needs a full-size buffer).
- The highlight is created on select and destroyed on unselect (approved by delegation (user AFK): same rule as the rubber band in RUST.md "Memory design" item 4).
- The highlight takes no input (empty input region) (approved by delegation (user AFK): the cell margin of a selected icon acts as the empty desktop, the same as for an unselected icon).
- Colour `#3584e4` at 50 % (approved by delegation (user AFK): the Adwaita accent colour, matches the Adwaita icon theme; no theme setting is read, the same as the fixed icon theme and font).
- A press selects at once, before the double-click and drag logic (approved by delegation (user AFK): GTK and Nautilus select on press; the first press of a double-click and the press of a drag select too). The multi-selection rules (keep on press, select only on release) come with M2b, where a multi-selection first exists.
- Log lines `select`, `unselect`, `selected=` only on a change (approved by delegation (user AFK): the smoke tests depend on log lines, as in M1; no lines for a press that changes nothing).
- No selection without `wl_data_device_manager` (approved by delegation (user AFK): the pointer is bound with the data device; the M1e follow-up covers it).
- The M0c and M1 follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. The new smoke steps click only on the headless Sway that the smoke starts, through the existing test client; every smoke start of the desktop keeps `--desktop "$tmp/desktop"`, `HOME="$tmp/home"`, no `XDG_DATA_HOME`, `XDG_CONFIG_HOME` or `XDG_CACHE_HOME`, and the private D-Bus (or the missing-socket address). Selection writes no files. Only the stored PIDs are killed; no IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no new crates; no system package installs; no commits (reserved for the user).

## Reference

- [Wayland core protocol](https://wayland.app/protocols/wayland): `wl_subsurface` (`set_position`, `place_below`, `destroy`, sync mode), `wl_surface.set_input_region`, `wl_compositor.create_region`; the local copy is `wayland.xml` in `$CARGO_HOME/registry/src/*/wayland-client-0.31.15/`.
- [Viewporter](https://wayland.app/protocols/viewporter) (`wp_viewport.set_destination`) and [Single-pixel buffer](https://wayland.app/protocols/single-pixel-buffer-v1) (`create_u32_rgba_buffer`, premultiplied 32-bit channels).
- SCTK 0.21.1 source in `$CARGO_HOME/registry/src/*/smithay-client-toolkit-0.21.1/` (`src/compositor.rs` `Region`, `src/subcompositor.rs` `create_subsurface`).
- Real peer for the look: Nautilus 51.2 desktop-like icon view selection (press selects, click on empty space clears); not run by the smoke.
- [docs/plans/RUST.md](../plans/RUST.md): "Memory design", "Milestones" item 2.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 37 `dotdesktop` and 56 `fileops` tests of M1f pass, and the five new `select.rs` tests pass.
2. No new crates — Check: `git diff --stat Cargo.lock crates/*/Cargo.toml`. Pass: no change.
3. Grid, watch, drags and open unchanged — Check: `bin/smoke`. Pass: exit 0; all M1f grid, label, system theme, pixel, watch, drop, outgoing drag, label drag, `open file ok`, `open none ok`, `open folder ok` and `open folder no file manager ok` assertions pass.
4. Select and switch — Check: the same `bin/smoke` run. Pass: `smoke: select icon ok` and `smoke: select other ok` with exactly the log lines of steps 1 and 2, and the highlight and black pixels at (104, 30) and (104, 140).
5. Margin and empty desktop clear — Check: the same `bin/smoke` run. Pass: `smoke: select margin ok` and `smoke: select clear ok` with exactly the log lines of steps 3 and 4 and the black pixel at (104, 140); the desktop exits 0 after SIGTERM; `smoke: ok`.
6. Stable and skip paths — Check: 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 5 exit 0; the skip run exits 0 with `smoke: skip (sway not found)`.
7. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line.
8. Records — this brief's Outcome (the select log lines, the highlight rgb, `rss_kb`, the "Find out by running" results, differences from Scope); RUST.md "Memory design": a line after item 3 for the selection highlight (one subsurface per selected icon, below it, the shared 1×1 buffer scaled by its viewport, made on select and destroyed on unselect); in [desktop-plan.md](desktop-plan.md): the M2a row `done`, the `Next:` line set to `M2b — rubber band selection`, and follow-up lines under M2 for this slice's limits (fixed highlight colour; no selection without `wl_data_device_manager`, if not already covered by the M1e line). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: a left press on an icon selects only that icon and shows its highlight; a press on the cell margin or the empty desktop clears.

Evidence per checklist item:

1. `cargo test --workspace`: exit 0; `dotdesktop` 42 (37 + the five `select.rs` tests), `fileops` 56.
2. `git diff --stat Cargo.lock crates/*/Cargo.toml`: no change. No new crates.
3. `bin/smoke`: exit 0; `system theme ok`, `label pixel x=16 y=92 ok`, all grid, label and icon-centre pixel lines, `watch create ok`, `watch rename ok`, `watch delete ok`, the accepted, rejected, outgoing and label drag checks, `open file ok`, `open none ok`, `open folder ok`, `open folder no file manager ok`.
4. Same run: step 1 lines `select uri=file://$tmp/desktop/b.txt`, `selected=1`, pixels (104, 30) `1a4272`, (104, 140) `000000`, `smoke: select icon ok`; step 2 lines `unselect uri=…/b.txt`, `select uri=…/Folder`, `selected=1`, pixels (104, 30) `000000`, (104, 140) `1a4272`, `smoke: select other ok`. All pixel checks pass on the first try.
5. Same run: step 3 lines `unselect uri=…/Folder`, `selected=0`, pixel (104, 140) `000000`, `smoke: select margin ok`; step 4 lines `select uri=…/b.txt`, `selected=1`, then `unselect uri=…/b.txt`, `selected=0`, `smoke: select clear ok`; exit 0 after SIGTERM; `smoke: ok`.
6. 5 more consecutive `bin/smoke` runs: all exit 0. `SWAY_BIN=/nonexistent bin/smoke`: `smoke: skip (sway not found)`, exit 0.
7. `pgrep -af …` after the runs: only the user's session (`sway`, `swaybg`, `swayidle`, uwsm, tmux) and the checking shell itself. `rg -n 'swaymsg|pkill|killall' bin tests crates`: nothing. `rg -n 'Desktop' bin tests`: only `bin/smoke:145:[Desktop Entry]`.
8. Records: this Outcome; RUST.md "Memory design" sub-item under item 3; desktop-plan.md M2a row `done`, `Next: M2b — rubber band selection`, M2a follow-ups under M2. `bin/check`: exit 0.

Find out by running:

- Highlight rgb in grim over the black headless background (pixman renderer, single-pixel buffer): `1a4272`, the same as the premultiplied value. No rounding difference.
- `rss_kb` after the smoke (debug build): 12480, 12524, 12660, 12484, 12560, 12688 over six runs; within the M1f range 12512 – 12708 (lower at times). No measurable cost for the highlight objects.

Differences from Scope:

- `ICON_X` and `ICON_Y` stay private: `main.rs` needs only `CELL_W` and `CELL_H` (for the `FullShm` highlight buffer).
- The single-pixel channels come from the `HIGHLIGHT` constant (`0x801A4272`, each byte × `0x01010101`), so the values are the same as in Scope but in one place.
- `Region::new` returns a `Result` (the compositor global is bound at start, so it does not fail in practice); on an error `select` prints a warning and keeps the default input region.
- The smoke uses a helper per click (`click_select`) with logs `client-sel1.log` … `client-sel5.log`; every step also checks that no `open ` line follows its mark (Scope asked it only for step 1).

Follow-ups: fixed highlight colour; no selection without `wl_data_device_manager` (covered by the M1e pointer line). Both are in desktop-plan.md under M2.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
