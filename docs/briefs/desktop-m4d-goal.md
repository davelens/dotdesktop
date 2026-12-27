# M4d goal: a right press on an icon or on the empty desktop opens a context menu as an `xdg_popup` with the layer surface as parent (icon items Open, Cut, Copy, Rename…, Move to Trash; desktop item Paste); a left click on an item runs the same action as its key, Escape or a press outside closes the menu, proven by unit tests and a headless Sway smoke block

Fourth and last slice of milestone M4 (File operations) in [desktop-plan.md](desktop-plan.md). Predecessor: [M4c](desktop-m4c-goal.md) (done 2026-12-28, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 70 and `fileops` 94 tests, 58 `… ok` smoke lines, `rss_kb` 14548 – 14588 in the debug build). It builds on `crates/desktop/src/keys.rs` (`KeyAction`, `key_action`, `State::key`, `press_key` and its action names), `crates/desktop/src/dnd.rs` (`PointerHandler::pointer_frame`, `State::layer_pos`, `pointer_seat`, `Dnd::device`, `Dnd::set_clipboard`, `State::clipboard_set`, `State::paste`), `crates/desktop/src/select.rs` (`press_changes`, `State::selection`, `State::apply_changes`, the band subsurface in `band_motion`), `crates/desktop/src/rename.rs` (`rename_start`, `rename_cancel`, the font read at F2), `crates/desktop/src/label.rs` (`draw_line`, `advance`, `SCALE`), `crates/desktop/src/drop.rs` (`trash_selected`), `crates/desktop/src/platform.rs` (`Capabilities`, `fields`, the `OPTIONAL` test list), `crates/desktop/src/main.rs` (`State` fields, `shm_buffer`, `HIGHLIGHT`, the capability and warning lines), `crates/desktop/examples/dnd_client.rs` (`--keys`, `key_step`, `KeyStep`, `button`, `click`, `move_to`) and `bin/smoke` (`keys`, `after`, `in_order`, `logged`, `quiet_after`, `pixels`, `clip_get`, `clip_set`, `clip_wait`, `desktop_add`, `trash_done`, `expect_positions`, `paste_grid`, the "Trash" block that ends with `smoke: trash error ok`). It implements the "context menu as `xdg_popup`" item of the plan's M4 line and RUST.md "Milestones" item 4 ("Context menu as an `xdg_popup` with the layer surface as parent").

## Slicing

- M4a (done): clipboard copy and cut: Ctrl+C and Ctrl+X set the Wayland selection to the selected icons' URIs.
- M4b (done): paste: Ctrl+V copies, or for `cut` moves, the clipboard's `file://` entries into the desktop folder without overwrite; a cut paste clears the clipboard.
- M4c (done): trash: the Delete key moves the selected icons to the home trash by the FreeDesktop Trash spec.
- **M4d**: context menu: a right press on an icon or on the empty desktop opens an `xdg_popup` with the layer surface as parent (`zwlr_layer_surface_v1.get_popup`); icon items Open, Cut, Copy, Rename, Move to Trash; desktop item Paste; a click runs the same action as its key; Escape or a press outside closes it. Last slice of M4.

Slicing approved by delegation (user AFK) in the [M4a brief](desktop-m4a-goal.md#slicing); unchanged here.

## Scope

### Capability (`crates/desktop/src/platform.rs`, `crates/desktop/src/main.rs`)

- `Capabilities` gets `xdg_shell: bool` = the `xdg_wm_base` global, as the last field; `fields()` gives 7 entries, so the desktop prints `capability xdg_shell=yes|no` after `capability data_device=…`.
- `main.rs`: with `caps.xdg_shell`, `State.xdg_shell = Some(XdgShell::bind(&globals, &qh)?)` (SCTK `shell::xdg::XdgShell`, which answers `ping`); else `None` and the warning `warning: compositor lacks xdg_wm_base; the context menu is off` (stderr), next to the `wl_data_device_manager` warning.
- Unit tests first: the test list `OPTIONAL` gets `xdg_wm_base` (so `all_globals_give_all_capabilities` covers the field); new test `no_xdg_shell_is_not_an_error`: without `xdg_wm_base`, `from_globals` is `Ok` and `xdg_shell` is `false`.

### Key actions by seat (`crates/desktop/src/keys.rs`, `crates/desktop/src/dnd.rs`)

A menu click has a pointer, not a keyboard. The clipboard and paste calls take the seat:

- `Dnd::device(&self, seat: &WlSeat)`; `Dnd::set_clipboard(qh, seat, serial, transfer)`; `State::clipboard_set(intent, seat, serial, qh)`; `State::paste(seat, serial)`; `State::key(action, seat, serial, qh)`. `press_key` takes the seat from `KeyboardData::seat` of the keyboard. The `serial` is the key press serial (keys) or the button release serial (menu); wlroots accepts each serial it sent to the client.
- `KeyAction::name(self) -> &'static str`: the names of the `key action=` lines (`up`, `down`, `left`, `right`, `open`, `clear`, `select-all`, `rename`, `copy`, `cut`, `paste`, `trash`); `press_key` uses it. No key binding changes.
- Unit test: `key_actions_map` gets `KeyAction::Trash.name() == "trash"` and `KeyAction::SelectAll.name() == "select-all"` (no new test).

### Menu (`crates/desktop/src/menu.rs`, new)

Module comment: the context menu: a right press opens an `xdg_popup` with the layer surface as parent; a left release on an item runs the item's key action; Escape, a press outside the menu, or the compositor's `popup_done` closes it. No keyboard navigation in the menu.

- `pub enum Kind { Icon, Desktop }`; `pub fn items(kind) -> &'static [(KeyAction, &'static str)]`: `Icon` → `[(Open, "Open"), (Cut, "Cut"), (Copy, "Copy"), (Rename, "Rename…"), (Trash, "Move to Trash")]`; `Desktop` → `[(Paste, "Paste")]`. Labels and order as the Nautilus 51.2 `selection-menu` and `background-menu` (mnemonics removed).
- Look: `pub const WIDTH: i32 = 160`, `pub const ITEM_H: i32 = 28`, a 1 px border; menu height `2 + ITEM_H * n`. Row `i` covers `x` in `1..WIDTH-1` and `y` in `1 + ITEM_H*i .. 1 + ITEM_H*(i+1)`.
- `pub fn row_at(x: f64, y: f64, n: usize) -> Option<usize>`: the item row under a popup-local position; `None` on the border and outside.
- `pub fn right_press_changes(selected: &[bool], hit: Option<usize>) -> Vec<(usize, bool)>`: an unselected hit icon → `press_changes(selected, Some(i))` (only it selected); a selected hit icon or no hit → no change (Nautilus 51.2: `select_single_item_if_not_selected` on an item; "don't unselect when right clicking" on the background).
- `pub struct Menu`: the SCTK `Popup`, the `Kind`, its menu buffer (`WlBuffer`, destroyed with the menu), the hover parts (subsurface, surface, viewport; `None` without `wp_viewporter`), the hovered row.
- `State::menu_open(&mut self, pointer, surface, position, serial, qh)` on a right press (`BTN_RIGHT` = `0x111`) when no menu is open:
  1. `self.rename_cancel()` (as a left press).
  2. `hit` = the icon whose surface or label is `surface` (as the left press); `apply_changes(right_press_changes(..))`; a hit icon becomes the cursor.
  3. `self.xdg_shell` is `None` → nothing more. `(x, y) = self.layer_pos(surface, position)`.
  4. Pixels: `label::render_menu` with the font read now from `self.font` (as `rename_start`; the bytes are freed after the draw); a missing or bad font draws no text (`warning: menu: no font` once per open). A buffer through `shm_buffer`.
  5. `XdgPositioner`: `set_size(WIDTH, h)`, `set_anchor_rect(x, y, 1, 1)`, `set_anchor(TopLeft)`, `set_gravity(BottomRight)`, `set_constraint_adjustment(FlipX | FlipY | SlideX | SlideY)`.
  6. `Surface::new(&self.compositor_state, qh)`, `Popup::from_surface(None, &positioner, qh, surface, xdg_shell)`, `self.layer.get_popup(popup.xdg_popup())`, `popup.xdg_popup().grab(pointer seat, serial)` (the right press serial), then the first commit without a buffer. An error → `warning: menu: <error>`, no menu.
  7. `menu open kind=<icon|desktop> x=<x> y=<y> items=<names>` (`KeyAction::name`, comma-separated, for example `items=open,cut,copy,rename,trash`).
- `PopupHandler for State` (in `menu.rs`):
  - `configure`: attach the menu buffer, damage, commit; `menu configure x=<x> y=<y> w=<w> h=<h>` (the configure's position relative to the layer surface and its size).
  - `done` for the open menu: close with `menu close reason=done`.
- `State::menu_pointer(&mut self, pointer, event, qh) -> bool`, called first for each event in `pointer_frame`; `true` means the event is consumed. With no menu: `false`, except a `BTN_RIGHT` press, which calls `menu_open` and is consumed.
  - On the popup surface: `Enter` and `Motion` set the hovered row (`row_at`); a change prints `menu hover item=<name|none>` and moves the hover subsurface (`HIGHLIGHT` buffer, viewport `WIDTH - 2` × `ITEM_H`, at `(1, 1 + ITEM_H*row)`, empty input region, as the band in `select.rs`) or unmaps it. `Leave` → hover none. A `BTN_LEFT` release on a row → `menu activate item=<name>`, close with `menu close reason=activate`, then `self.key(action, pointer seat, release serial, qh)`. Presses on the popup and releases outside rows do nothing. All popup events are consumed.
  - A press of any button on another surface (the layer surface, an icon, a label): close with `menu close reason=press`; consumed (no select, band, drag or double-click).
  - Other events on other surfaces: not consumed.
- `State::menu_close(reason)`: drops the `Popup` (its `xdg_popup`, `xdg_surface` and `wl_surface` are destroyed), destroys the hover parts and the menu buffer, prints the `menu close` line.
- Keys (`keys.rs` `press_key`): with a menu open, Escape closes it with `menu close reason=escape`, every other key does nothing; this check runs before the edit check.
- `main.rs`: `mod menu;`; `State` gets `xdg_shell: Option<XdgShell>` and `menu: Option<menu::Menu>`.
- Unit tests first: `menu_items` (the labels and actions of both kinds); `menu_row_at` (`n = 5`: `(80, 0)` → `None`, `(80, 1)` → `Some(0)`, `(80, 28.9)` → `Some(0)`, `(80, 29)` → `Some(1)`, `(80, 140.9)` → `Some(4)`, `(80, 141)` → `None`, `(0, 15)` → `None`, `(158.9, 15)` → `Some(0)`, `(159, 15)` → `None`); `right_press_changes` (`[false, true, false]` with hit 2 → `[(1, false), (2, true)]`; `[true, true]` with hit 1 → `[]`; `[true, false]` with no hit → `[]`).

### Menu pixels (`crates/desktop/src/label.rs`)

- `draw_line` gets the buffer width as a parameter (callers pass `WIDTH`).
- `pub fn render_menu(font: Option<&FontRef>, labels: &[&str]) -> Vec<u8>`: premultiplied ARGB8888, `menu::WIDTH × (2 + ITEM_H * n)`; opaque white inside, a 1 px opaque border `#c0bfbc`, each label in black at `SCALE`, left edge at `x = 13`, centred in its row by the font's ascent and descent; no shadow, no elision (the labels fit). `None` font: no text.
- Unit test: `menu_pixels_without_font`: `render_menu(None, &["Open", "Cut"])` has `160 × 58 × 4` bytes; pixels `(0, 0)`, `(159, 57)` and `(80, 0)` are `#c0bfbc`; `(80, 15)` and `(80, 29)` are `#ffffff`.

### Test client (`crates/desktop/examples/dnd_client.rs`)

- Key steps `rclick:<x>:<y>` (move, then a `BTN_RIGHT` press and release) and `move:<x>:<y>` (motion only). `button` takes the button code. Module comment and usage line list them.

### Smoke test (`bin/smoke`)

- The probe check gets `capability xdg_shell=yes`.
- `keys` collects `menu ` lines too (its regex gets `menu `).
- A "Menu" block after `smoke: trash error ok` and before the `rss_kb` line. Grid: `paste_grid` (7 icons), nothing selected, the desktop has keyboard focus. Points: empty desktop (700, 300); three.txt centre (448, 166); one.txt centre (64, 606); the first free cell (0, 2), centre (64, 276). A menu at `(x0, y0)` has row `i` centred at `y0 + 15 + 28*i`; clicks go to `x0 + 60`, pixel checks to `x0 + 150` (right of the text). Each step waits for the `menu configure` line before it clicks into the menu. Menu lines after each mark are echoed as `smoke: run: …` lines.
  1. Desktop menu and Escape: `keys` with `rclick:700:300`. In order: `menu open kind=desktop x=700 y=300 items=paste`, `menu configure x=700 y=300 w=160 h=30`; no `select`, `unselect` or `selected=` line (`quiet_after`). `pixels 850 315 ffffff`. Then `keys` with `escape`: `menu close reason=escape`; no `key action=` line after that mark; `pixels 850 315 000000`. `smoke: menu desktop escape ok`.
  2. Press outside: `keys` with `click:64:606 rclick:700:300`: in order `select uri=$one_uri`, `selected=1`, `menu open kind=desktop x=700 y=300 items=paste`, `menu configure …`; no `unselect` line. Then `keys` with `click:1000:300`: `menu close reason=press`; no `select`, `unselect`, `selected=` or `band ` line after that mark (`quiet_after`). `smoke: menu press outside ok`.
  3. Keep selection: `keys` with `ctrl+click:448:166 rclick:448:166`: in order `select uri=$three_uri`, `selected=2`, `menu open kind=icon x=448 y=166 items=open,cut,copy,rename,trash`, `menu configure x=448 y=166 w=160 h=142`; no `unselect` line. `smoke: menu keep selection ok`.
  4. Hover: `keys` with `move:508:237`: `menu hover item=copy`; `pixels 598 237 99c1f1 598 181 ffffff` (`HIGHLIGHT` over white); with `labels -gt 0` and `grim`: the region `461,167 88x28` (row 0 text) has a pixel that is not `ffffff`. `smoke: menu hover ok`.
  5. Copy: `keys` with `click:508:237`: in order `menu activate item=copy`, `menu close reason=activate`, `clipboard set intent=copy uris=2`, `clipboard uri=$one_uri`, `clipboard uri=$three_uri`; `clip_get` with `x-special/gnome-copied-files` gives `copy\n$one_uri\n$three_uri`. `smoke: menu copy ok`.
  6. Cut: `keys` with `rclick:448:166` (both stay selected), then `keys` with `click:508:209`: in order `menu activate item=cut`, `menu close reason=activate`, `clipboard set intent=cut uris=2`. `smoke: menu cut ok`.
  7. Open: `keys` with `click:448:166 rclick:448:166` (three.txt only), then `keys` with `click:508:181`: in order `menu activate item=open`, `menu close reason=activate`, `open uri=$three_uri mime=text/plain app=smoke-open.desktop pid=<pid>`; then `smoke-open argc=1 arg=$tmp/desktop/three.txt …` and `child pid=<pid> exit=0`. `smoke: menu open ok`.
  8. Rename (only with `labels -gt 0`, else `smoke: skip menu rename check (fc-match not found)`): `keys` with `rclick:448:166`, then `keys` with `click:508:265`: in order `menu activate item=rename`, `menu close reason=activate`, `rename start uri=$three_uri text=three.txt caret=9`. Then `keys` with `escape`: `rename cancel uri=$three_uri` (the keys reach the edit after the menu). `smoke: menu rename ok`.
  9. Trash: `printf m2 >"$tmp/src/m2.txt"`; `desktop_add "$tmp/src/m2.txt" 8` (cell (0, 2)). `keys` with `rclick:64:276`: in order `unselect uri=$three_uri`, `select uri=$m2_uri`, `selected=1`, `menu open kind=icon x=64 y=276 items=open,cut,copy,rename,trash`; then `keys` with `click:124:403`: in order `menu activate item=trash`, `menu close reason=activate`, `trash uris=1`, `trash uri=$m2_uri to=file://$trash/files/m2.txt`; `trash_done`; `$trash/files/m2.txt` has `m2`. `smoke: menu trash ok`.
  10. Paste: `printf m1 >"$tmp/src/m1.txt"`; `clip_set menu x-special/gnome-copied-files "cut\\nfile://$tmp/src/m1.txt"`; `keys` with `rclick:700:300`, then `keys` with `click:760:315`: in order `menu activate item=paste`, `menu close reason=activate`, `paste mime=x-special/gnome-copied-files`, `paste intent=cut uris=1`, `paste move uri=file://$tmp/src/m1.txt to=file://$tmp/desktop/m1.txt`, `paste clear`, `clipboard offer none`; `icons=8` and `positions saved=8`; `$tmp/desktop/m1.txt` has `m1`; `clip_wait menu` and its log has `client clip cancelled`. Then `rm "$tmp/desktop/m1.txt"`, wait for `icons=7` and `positions saved=7`; `expect_positions "${paste_grid[@]}"`, so the restart block stays unchanged. `smoke: menu paste ok`.
- Trace in the run: which surface has keyboard focus while the menu is open and after it closes (the `keyboard enter` and `keyboard leave` lines); record it in the Outcome.

## Decisions

- The slicing of the [M4a brief](desktop-m4a-goal.md#slicing) is kept (approved by delegation (user AFK)).
- Right press selection as Nautilus 51.2: an unselected icon becomes the only selected one, a selected icon keeps the selection, the empty desktop keeps the selection (approved by delegation (user AFK): `nautilus-list-base.c` `open_context_menu_on_press` and `on_view_click_pressed`).
- Item labels and order from the Nautilus 51.2 context menus (`Open`, `Cut`, `Copy`, `Rename…`, `Move to Trash`; `Paste`), without mnemonics; no other Nautilus items (approved by delegation (user AFK): the plan names only these items).
- No insensitive items: Paste shows also with an empty clipboard (`paste none`), Rename… also with more than one selected icon (`rename skip selected=<n>`) (approved by delegation (user AFK): the same lines as the keys; greying needs a clipboard check before the open).
- A left release on an item runs it; a press on the menu does nothing (approved by delegation (user AFK): GTK popover menus activate on release).
- The item runs after the menu closes (approved by delegation (user AFK): the rename edit and the selection requests then do not race the popup grab).
- A press on another surface of the desktop closes the menu and does nothing else (approved by delegation (user AFK): GTK 4 autohide popovers consume the closing click; wlroots gives presses on the client's own surfaces to the client during the grab, so the desktop must close the menu itself).
- Only Escape works in the menu; no Up, Down or Enter in the menu; other keys do nothing while it is open (approved by delegation (user AFK): smallest complete menu; listed as a follow-up).
- Fixed look: 160 px wide, 28 px rows, white with black text, a 1 px `#c0bfbc` border, the selection `HIGHLIGHT` as hover; no shadow, rounded corners, separators or icons; no theme read (approved by delegation (user AFK): the existing fixed accent and font follow-ups cover the theme).
- No hover highlight without `wp_viewporter` (approved by delegation (user AFK): the same limit as the band in M2b).
- `xdg_wm_base` is an optional capability (`xdg_shell`); without it the desktop runs without a context menu and prints a warning (approved by delegation (user AFK): capability detection by `wl_registry` (coding standards); the other features do not need it).
- SCTK `XdgShell::bind`, `XdgPositioner`, `Popup::from_surface(None, …)` and `LayerSurface::get_popup`; no new crate (approved by delegation (user AFK): SCTK 0.21.1 has them; `XdgShell` answers `ping`).
- The positioner anchors a 1×1 rectangle at the press, anchor `top_left`, gravity `bottom_right`, flip and slide on both axes (approved by delegation (user AFK): the menu opens below and right of the pointer as GTK context menus do, and stays on the output).
- The popup grabs with the right press serial (approved by delegation (user AFK): xdg-shell requires a grab in answer to a user action for the compositor to dismiss the popup).
- The font is read at each open and freed after the draw (approved by delegation (user AFK): as `rename_start`; no resident font).
- The clipboard, paste and key calls take a `WlSeat`, not a `WlKeyboard` (approved by delegation (user AFK): a menu click has only a pointer; the seat finds the same data device).
- New module `menu.rs`; the pointer routing in `dnd.rs` only calls `menu_pointer` first (approved by delegation (user AFK): `dnd.rs` has 1050 lines).
- `popup_done` from the compositor is not driven by the smoke test (approved by delegation (user AFK): the smoke's only other client surface is the keys client's 64×64 surface; the path is one `menu_close` call).
- Safety scope: as in `docs/memory/safety.md`. The smoke's desktop starts keep `-u XDG_STATE_HOME`, `-u XDG_DATA_HOME` and `HOME="$tmp/home"`; every pasted, trashed and opened entry is in `$tmp`; the clipboard is the private headless Sway's. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no commits (reserved for the user).

## Reference

- [xdg-shell](https://wayland.app/protocols/xdg-shell) (wayland-protocols, stable): `xdg_positioner` (`set_size`, `set_anchor_rect`, `set_anchor`, `set_gravity`, `set_constraint_adjustment`), `xdg_surface.get_popup` with a null parent, `xdg_popup.grab` (serial of a user action, before the first commit), `popup_done`, the destroy order.
- [wlr-layer-shell-unstable-v1](https://wayland.app/protocols/wlr-layer-shell-unstable-v1): `zwlr_layer_surface_v1.get_popup` ("must be called before the popup is committed").
- wlroots 0.20.3 (Arch `wlroots0.20` 0.20.3-2, used by Sway 1.12) [`types/xdg_shell/wlr_xdg_popup.c`](https://gitlab.freedesktop.org/wlroots/wlroots/-/raw/0.20.3/types/xdg_shell/wlr_xdg_popup.c): the popup grab (pointer enter only on the grabbing client's surfaces, button presses to that client, `popup_done` on a press with no client focus; the keyboard grab and focus).
- Nautilus 51.2 [`src/nautilus-list-base.c`](https://gitlab.gnome.org/GNOME/nautilus/-/raw/51.2/src/nautilus-list-base.c) (`select_single_item_if_not_selected`, `open_context_menu_on_press`, `on_view_click_pressed`) and [`src/resources/menu/nautilus-files-view-context-menus.ui`](https://gitlab.gnome.org/GNOME/nautilus/-/raw/51.2/src/resources/menu/nautilus-files-view-context-menus.ui) (`background-menu`, `selection-menu` labels and order).
- SCTK 0.21.1 (`~/.local/share/cargo/registry/src/index.crates.io-*/smithay-client-toolkit-0.21.1`): `src/shell/xdg/popup.rs` (`Popup::from_surface`, `PopupHandler`, `PopupConfigure`), `src/shell/xdg/mod.rs` (`XdgShell::bind`, `XdgPositioner`), `src/shell/wlr_layer/mod.rs` (`LayerSurface::get_popup`).
- [docs/plans/RUST.md](../plans/RUST.md): "Milestones" item 4, "Compositor support" (optional globals table), "Workspace layout".
- The M4c behaviour of `bin/smoke` (58 `… ok` lines) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 75 (70 + `no_xdg_shell_is_not_an_error`, `menu_items`, `menu_row_at`, `right_press_changes`, `menu_pixels_without_font`; `key_actions_map` and `all_globals_give_all_capabilities` extended); `fileops` 94.
2. No new crate — Check: `git diff Cargo.lock`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Layers — Check: `rg -n 'get_popup|grab\(' crates/desktop/src`; `rg -n 'WlKeyboard' crates/desktop/src/dnd.rs`. Pass: the first finds the `get_popup` and `grab` calls only in `menu.rs`; the second finds no `WlKeyboard` parameter of `device`, `set_clipboard`, `clipboard_set` or `paste`.
4. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the M4c baseline (58) with all their existing checks; the probe has `capability xdg_shell=yes`.
5. Menu open and close — Check: the same `bin/smoke` run. Pass: `smoke: menu desktop escape ok`, `smoke: menu press outside ok`, `smoke: menu keep selection ok` and `smoke: menu hover ok`, each with exactly the lines and pixels of Scope ("Smoke test" steps 1–4); no `menu close reason=done` line in the run log.
6. Menu items — Check: the same `bin/smoke` run. Pass: `smoke: menu copy ok`, `smoke: menu cut ok`, `smoke: menu open ok`, `smoke: menu rename ok`, `smoke: menu trash ok` and `smoke: menu paste ok`, each with exactly the lines and files of Scope (steps 5–10); `smoke: ok`; 68 `… ok` lines (with `fc-match`).
7. Parity with the protocols and Nautilus — Check: fetch the Reference xdg-shell and layer-shell pages, wlroots 0.20.3 `wlr_xdg_popup.c`, and the two Nautilus 51.2 files; compare them with `menu.rs`. Pass: `get_popup` and `grab` before the popup's first commit; a 1×1 anchor rectangle; the buffer only after the first configure, with `ack_configure`; the right press selection and the item labels and order as Nautilus; the wlroots grab behaviour matches the press-outside handling; every difference is one of Decisions or is listed in the Outcome with its reason.
8. Stable, skip paths and session — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; `pgrep -af 'sway|dotdesktop|dnd_client|clip_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `rg -c -- '-u XDG_DATA_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop`, `ls -A ~/Desktop` and `find ~/.local/share/Trash -maxdepth 2 2>/dev/null | sha256sum` before and after the runs. Pass: all 3 exit 0, each with the ten `smoke: menu … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`; pgrep shows only the user's session processes; the `rg` finds nothing; the counts are 3 each; all three before/after results are the same.
9. Records — this brief's Outcome (the `menu` lines, the keyboard focus trace, `rss_kb`, differences from Scope, follow-ups: at least no keyboard navigation in the menu, no insensitive items, fixed look, no hover without `wp_viewporter`, the closing press is consumed, the font read per open); RUST.md "Compositor support" optional globals table (`xdg_wm_base`: context menu; fallback: no context menu and a warning) and "Workspace layout" (`menu.rs`); in [desktop-plan.md](desktop-plan.md): the M4d row `done` with a link to this brief, M4 `(done)` with a link to this brief's evidence and the `rss_kb` range, the `Next:` line set to `M5 — outputs (the user decides the multi-output behavior first)`, and follow-up lines under M4 for this slice's limits. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-28. Evidence per checklist item:

1. Unit tests: `cargo test --workspace` exit 0; `dotdesktop` 75 passed (new: `no_xdg_shell_is_not_an_error`, `menu_items`, `menu_row_at`, `right_press_changes`, `menu_pixels_without_font`; `key_actions_map` and `all_globals_give_all_capabilities` extended), `fileops` 94 passed.
2. No new crate: `git diff Cargo.lock` and `git diff crates/*/Cargo.toml` are empty.
3. Layers: `rg -n 'get_popup|grab\(' crates/desktop/src` finds only `menu.rs:199` (`get_popup`) and `menu.rs:200` (`grab`); `rg -n 'WlKeyboard' crates/desktop/src/dnd.rs` finds only the import and the `keyboards: Vec<WlKeyboard>` field. `device`, `set_clipboard`, `clipboard_set`, `paste` and `State::key` take a `WlSeat`.
4. Earlier behaviour: `bin/smoke` exit 0 with all 58 M4c `… ok` lines and their checks; the probe has `capability xdg_shell=yes`.
5. and 6. Menu: the same runs have the ten `smoke: menu … ok` lines, `smoke: ok`, 68 `… ok` lines (with `fc-match`), and no `menu close reason=done` line (checked in the smoke). Menu lines of a run:
   - `menu open kind=desktop x=700 y=300 items=paste`, `menu configure x=700 y=300 w=160 h=30`, `menu close reason=escape`, `menu close reason=press`
   - `menu open kind=icon x=448 y=166 items=open,cut,copy,rename,trash`, `menu configure x=448 y=166 w=160 h=142`, `menu hover item=copy`, `menu activate item=copy`, `menu close reason=activate`
   - `menu activate item=cut`, `menu activate item=open`, `menu activate item=rename`, `menu open kind=icon x=64 y=276 items=open,cut,copy,rename,trash`, `menu activate item=trash`, `menu activate item=paste`
   - Pixels: `850 315` is `ffffff` with the menu and `000000` after Escape; `598 237` is `99c1f1` (hover) and `598 181` `ffffff`; row 0 text region has 513 non-`0xff` bytes.
7. Parity (fetched: wayland.app xdg-shell and wlr-layer-shell pages, wlroots 0.20.3 `wlr_xdg_popup.c`, Nautilus 51.2 `nautilus-list-base.c` and `nautilus-files-view-context-menus.ui`):
   - `menu_popup` calls `LayerSurface::get_popup` and `xdg_popup.grab` (right press serial) before the popup's first commit, which has no buffer (layer-shell: "must be invoked before committing the popup's initial state"; xdg-shell grab "in response to some sort of user action"). The positioner has a 1×1 anchor rectangle at the press, anchor `top_left`, gravity `bottom_right`, flip and slide on both axes.
   - The buffer is attached only in `PopupHandler::configure`; SCTK 0.21.1 sends `ack_configure` before it calls `configure`.
   - wlroots grab: `xdg_pointer_grab_enter` gives pointer focus only to the grabbing client's surfaces; `xdg_pointer_grab_button` sends a press to the focused surface of that client, and only with no client focus ends the grab (`popup_done`). So a press on the desktop's own layer surface or icons reaches the desktop, which closes the menu itself (`reason=press`). `xdg_keyboard_grab_enter` is a no-op: keyboard focus does not move during the grab.
   - Nautilus: `select_single_item_if_not_selected` (an unselected item becomes the only selected one, else no change) and "don't unselect when right clicking" on the background match `right_press_changes`. Labels and order `_Open`, `Cu_t`, `_Copy`, `Rena_me…`, `Mo_ve to Trash` (`selection-menu`) and `_Paste` (`background-menu`) match `items` without mnemonics.
   - Differences: (a) xdg-shell says "the parent of a grabbing popup must either be an xdg_toplevel surface or another xdg_popup with an explicit grab". Here the parent is a layer surface (layer-shell `get_popup`). wlroots 0.20.3 `xdg_popup_handle_grab` does not check the parent role, and the grab is necessary for the compositor to dismiss the popup. (b) Nautilus moves the cursor only when the right-pressed item was not selected; the desktop makes every hit icon the cursor (Scope). The only effect is where arrow keys start.
8. Stable, skip paths and session: 3 more consecutive `bin/smoke` runs exit 0, each with the ten `smoke: menu … ok` lines (68 `… ok`); `SWAY_BIN=/nonexistent bin/smoke` exit 0 with `smoke: skip (sway not found)`; `pgrep -af …` after the runs shows only the user's Sway session processes (sway, swaybg, swayidle, uwsm, tmux) and the check shell; `rg -n 'swaymsg|pkill|killall' bin tests crates` finds nothing; `-u XDG_STATE_HOME` and `-u XDG_DATA_HOME` each count 3 in `bin/smoke`; `ls ~/.local/state/dotdesktop` (absent), `ls -A ~/Desktop` and the `~/.local/share/Trash` hash are the same before and after.
9. Records: this Outcome; RUST.md "Compositor support" optional globals row `xdg_wm_base` and "Workspace layout" `menu.rs`; desktop-plan.md M4d row `done`, M4 `(done)` with the evidence link and the `rss_kb` range, `Next:` set to M5, M4d follow-ups. `bin/check` exit 0 (fmt, clippy, 75 + 94 tests, smoke with 68 `… ok` lines and `smoke: ok`).

Keyboard focus trace: the `keyboard enter` and `keyboard leave` lines come only when a keys client's virtual keyboard comes or goes (one enter per client, two leaves when it exits), never at `menu open` or `menu close`. A temporary debug run (reverted) printed the surface of each `keyboard enter`: all 59 went to the layer surface, 9 of them while a menu was open. The popup never had keyboard focus; Escape while the menu is open and the rename keys after it reach the desktop.

`rss_kb`: 14548 – 15444 in the debug build (runs: 14548, 14592, 15444, 14660, 14552 in `bin/check`).

Differences from Scope:

- Smoke step 4 (hover) starts the keys client in the background with a new key step `wait:<ms>` (`move:508:237 wait:4000`) and checks the pixels while the client runs. When a keys client exits, its virtual pointer goes, the seat loses the pointer capability, and the popup gets a `leave`, so `menu hover item=none` follows and the highlight goes. The `keys` function waits for the exit, so the pixels would always be white. `bin/smoke` has a `keys_pid` for this client in `cleanup`.
- `XdgShell::bind` also binds `zxdg_decoration_manager_v1`, whose SCTK dispatch needs `State: WindowHandler`; `menu.rs` has an empty `WindowHandler` impl (the desktop makes no windows).
- `State::layer_pos` keeps its `(surface, x, y)` signature; `menu_open` gets the position as a tuple.
- Extra smoke checks: step 6 also checks no `select`/`unselect` line after the right press; step 7 also checks `unselect uri=$one_uri`, `selected=1` before the menu opens.
- The `menu ` lines appear twice in the smoke output: the `keys` echo and the step's `menu_lines` echo.

Follow-ups: no keyboard navigation in the menu (no Up, Down, Enter); no insensitive items (Paste with an empty clipboard, Rename… with more than one selected icon); fixed look (no theme, shadow, rounded corners, separators, icons, other Nautilus items); no hover highlight without `wp_viewporter`; the press that closes the menu is consumed (no select, band or drag); the font file is read at each open; `popup_done` is not driven by the smoke test.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
