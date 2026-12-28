# dotdesktop plan

Next: none — complete

## Ask

> This project is intended to house a Linux desktop environment that has a functional desktop with icons etc. I'm primarily on Arch Linux and Wayland, but I wouldn't be opposed to having this able to work on Void Linux as well. I want it to be as memory friendly as possible, while remaining functional. For that reason I was thinking Rust, but I'm open to suggestions (the new Blood programming language would be a contender as well, though it has literally no external packages).
>
> I need to be able to drag/drop icons from the Nautilus files app to the desktop, and vice versa. If that's not possible, I will be wanting to write my own file manager at a later time, and the desktop needs to be prepared for that to happen.

> Let's go with the Rust client for now. The drag/drop should not be Nautilus-specific per se, ideally there are events to hook into, with an adapter layer for Nautilus.
>
> If other dev compositors make sense, it would be good to accommodate the design so we can include others as we need them, and it detects which one it needs on its own.

## Reference

- Design: [docs/plans/RUST.md](../plans/RUST.md). Each slice implements the sections that it names.
- Protocols: [wayland.app](https://wayland.app/protocols/) pages for `wlr-layer-shell-unstable-v1`, `viewporter`, `single-pixel-buffer-v1`, `wlr-virtual-pointer-unstable-v1`, and the core `wl_data_device` interfaces.
- Freedesktop specs named in RUST.md "Freedesktop standards", from [specifications.freedesktop.org](https://specifications.freedesktop.org/).
- Real peer for drag and drop: Nautilus 51.2 (Arch package `nautilus`).

## Decisions

- Rust, SCTK + tiny-skia, software drawing, subsurface-per-icon memory design, as in RUST.md (approved by the user).
- Drag and drop as typed `DndEvent` hooks with `TransferFormat` adapters. Adapters are selected by MIME type, because Wayland does not identify the drag source (approved by the user).
- Compositor support by capability detection from `wl_registry`, with compositor identity from the environment for quirks only (approved by the user).
- The plan covers M0–M5. Each milestone gets its slices when `/goal-loop` reaches it (approved by the user).
- Drag and drop is verified with a test client in headless Sway. The user checks real Nautilus by hand at the M0 and M3 gates, and the slice blocks until the user confirms (approved by the user).
- Decision authority: The LLM model takes technical decisions and records them. New crates are allowed after the provenance check. Reserved for the user: commits, pushes, destructive actions outside the repository, system package installs (approved by the user).
- The desktop stays transparent above the wallpaper tool (approved by delegation: the RUST.md memory design depends on it; the user did not object).
- Toolchain pinned to Rust 1.100.1 in `rust-toolchain.toml` (approved by delegation: the installed mise toolchain).
- RSS is measured and recorded at each milestone, with no upper limit (approved by delegation: no ceiling asked).
- The multi-output behavior is decided by the user at M5 (approved by delegation). Taken at M5 while the user was away: icons on one output, the other outputs show only the wallpaper (approved by delegation (user AFK), reasons and rejected options in the [M5a brief](desktop-m5a-goal.md#decisions); the user can change it at the M5 gate). The user kept it at the M5 gate (2026-12-28, [M5d Outcome](desktop-m5d-goal.md#outcome)).
- Hyprland is not in the compositor matrix until it is installed (approved by delegation).

## Milestones

### M0 — Spike (done)

Workspace, `bin/check`, platform detection, transparent layer surface, drag and drop in both directions with a test client. Accept: `bin/check` exit 0 (includes the headless Sway smoke tests); the user confirms Nautilus ↔ desktop on Sway and on nested niri. Slices: M0a (done), M0b (done), M0c (done). Evidence: [M0c Outcome](desktop-m0c-goal.md#outcome); RSS `rss_kb=4040` after three drops and one outgoing drag in headless Sway.

### M1 — Icon grid (done)

`fileops`: desktop folder, listing, inotify, MIME, icon theme. Icon subsurfaces with labels. Double-click opens files (mimeapps) and folders (`org.freedesktop.FileManager1`). Accept: `bin/check` exit 0 with a smoke test on a fixture desktop folder. Slices: M1a (done), M1b (done), M1c (done), M1d (done), M1e (done), M1f (done). Evidence: [M1f Outcome](desktop-m1f-goal.md#outcome); RSS `rss_kb=12512`–`12708` (debug build) after the open steps in headless Sway.

Follow-ups (from the [M1b Outcome](desktop-m1b-goal.md#outcome)):

- The icon theme is fixed to `Adwaita` (then `hicolor`). Read the user's icon theme setting (for example `gtk-icon-theme-name` in `~/.config/gtk-3.0/settings.ini`, or the `org.freedesktop.appearance` portal) when another theme is needed.

Follow-ups (from the [M1c Outcome](desktop-m1c-goal.md#outcome)):

- The label font is fixed to fontconfig's `sans-serif`. Read the user's font setting (for example `gtk-font-name` or the `org.gnome.desktop.interface` `font-name` through the `org.freedesktop.appearance` portal) when another font is needed.
- Labels have no shaping and no font fallback: names in complex scripts draw wrong and chars without a glyph draw `.notdef`. Use a shaping crate and fontconfig fallback when such names matter.

Follow-ups (from the [M1d Outcome](desktop-m1d-goal.md#outcome)):

- No watch when the desktop folder is missing at start, and none again after it is deleted or moved. Watch the parent folder when that matters.
- No debounce: each wakeup lists the folder once. Coalesce bursts when large copies into the desktop folder show lag.
- Rasters stay cached after their last icon is removed. Free them when many MIME types come and go.
- A sync with new entries reads the 760 KB font file again; glibc keeps the freed buffer in its heap (dynamic mmap threshold), so `rss_kb` grows by about 700 KB once after the first change (9252 → 9960, heap 144 → 852 KB). Map the font file (`mmap`) or keep the font when this matters.

Follow-ups (from the [M1e Outcome](desktop-m1e-goal.md#outcome)):

- No MIME subclass walk: `text/x-csrc` does not fall back to `text/plain`. Load the shared-mime-info `subclasses` file when files without their own handler must open.
- `Terminal=true` entries are skipped. Add a terminal lookup when terminal apps must open files.
- No startup notification and no `XDG_ACTIVATION_TOKEN`: a new window may not get focus. Pass an xdg-activation token when that matters.
- `TryExec` is ignored: an entry whose program is missing is chosen and its spawn fails with a warning. Check `TryExec` when that matters.
- `DBusActivatable=true` entries start through `Exec`, not D-Bus `org.freedesktop.Application.Open`. Activate them over D-Bus when an app needs it.
- Double-clicks use the pointer that the data device binds: without `wl_data_device_manager` there is no pointer and no double-click. Bind the pointer without the data device when such a compositor matters.

Follow-ups (from the [M1f Outcome](desktop-m1f-goal.md#outcome)):

- No fallback to the `inode/directory` default application when `org.freedesktop.FileManager1` fails: the desktop prints a warning only. Add the fallback when a system without a FileManager1 service matters.
- `ShowFolders` gets an empty `startup_id`: the file manager window may not get focus. Pass an xdg-activation token when that matters.
- zbus costs RSS after the first folder double-click (debug `rss_kb` 12512–12708 with the call, 12360 in the run without a bus and with no D-Bus call; the other growth over M1e's 10000–10188 comes with zbus linked in, not measured further). Spawning `dbus-send` or a minimal D-Bus client is the cheaper option when this matters.

### M2 — Interaction (done)

Selection, rubber band, keyboard navigation, rename, saved positions. Accept: `bin/check` exit 0. Slices: M2a (done), M2b (done), M2c (done), M2d (done), M2e (done) (cut in the [M2a brief](desktop-m2a-goal.md#slicing), approved by delegation (user AFK)). Evidence: [M2e Outcome](desktop-m2e-goal.md#outcome); RSS `rss_kb=14136`–`14368` (debug build) after the positions steps in headless Sway.

Follow-ups (from the [M2a Outcome](desktop-m2a-goal.md#outcome)):

- Fixed highlight colour (Adwaita accent `#3584e4` at 50 %): no theme or accent setting is read. Read the accent colour when another theme is needed.
- Selection uses the same pointer as the double-click: without `wl_data_device_manager` there is no selection (the M1e pointer follow-up covers it).

Follow-ups (from the [M2b Outcome](desktop-m2b-goal.md#outcome)):

- No band rectangle without `wp_viewporter` (the `FullShm` highlight buffer is cell-size); the band still selects. Add a band-size shm buffer only when a compositor without `wp_viewporter` matters.
- The band has no outline: a fill in the highlight colour only.
- A drag from a multi-selection carries only the pressed icon's URI until M3 (outgoing drag of real icons); done in [M3d](desktop-m3d-goal.md).
- No additive band (Ctrl or Shift): the band replaces the selection until modifiers come with M2c.

Follow-ups (from the [M2c Outcome](desktop-m2c-goal.md#outcome)):

- No key repeat (`get_keyboard` without repeat): a held arrow moves one step. Add repeat with a guard so that Enter does not open files again.
- Arrow keys look only on the same column or row; with gaps in a row or column (M2e), an icon off that line is not reached by that arrow.
- No Shift range selection and no Ctrl+arrow focus move.
- No additive band: a Ctrl press on the empty desktop is a plain press (clear and band).
- Keyboards exist only with `wl_data_device_manager` (the seat is bound only with `Dnd`), the same gap as the M1e pointer follow-up.
- RSS cost of the keymap, the xkb state and the compose table: `rss_kb` 13244 – 13384 against 12652 – 12820 in M2b (approximately +550 KB, debug build). Load the compose table only at the first rename (M2d) when the memory matters.

Follow-ups (from the [M2d Outcome](desktop-m2d-goal.md#outcome)):

- No text selection and no stem preselect: F2 puts the caret at the end of the whole name (Nautilus selects the stem).
- No mouse caret and no clipboard in the edit: a press cancels it; no Ctrl+C, Ctrl+V or primary selection.
- The editor moves and deletes by chars, not grapheme clusters: a combining mark or an emoji sequence takes more than one Backspace.
- No IME (`zwp_text_input_v3`): plain keyboard input with xkb compose only.
- No `RENAME_NOREPLACE` fallback: on a filesystem without it, rename gives an error (`EINVAL`) and the edit stays open.
- No batch rename: F2 with more than one selected icon does nothing (`rename skip`).
- The font bytes are freed after an edit, but glibc keeps them in the heap after its dynamic mmap threshold has risen (the first font free in `sync`): `rss_kb` 13920 – 14796 against 13244 – 13384 in M2c. Map the font file (file-backed pages) instead of a heap read when the memory matters.

Follow-ups (from the [M2e Outcome](desktop-m2e-goal.md#outcome)):

- External renames (`mv`, Nautilus) take the first free cell: the watch reports only an event count, no inotify `MOVED_FROM` / `MOVED_TO` cookie match. Only F2 keeps the cell. Match the cookies in `Watch` when this matters.
- The key is the lossy UTF-8 file name: two non-UTF-8 names that give the same lossy string share one saved cell.
- Done in [M5a](desktop-m5a-goal.md): One grid from the first configure's height: a saved row outside a shorter grid falls back to the first free cell (M5 brings output changes). A configure with a new size now re-lays out the grid.
- No icon moves until M3 (move on the desktop) or M5 (output changes): kept icons never leave their cell. The move on the desktop is done in [M3e](desktop-m3e-goal.md).

### M3 — Drag and drop (done)

Done 2026-12-27: evidence in the [M3e Outcome](desktop-m3e-goal.md#outcome) (`bin/check` exit 0, the user's Nautilus check of both directions on Sway, `rss_kb` 14240 – 14424 in the debug build).

dnd core, `DndEvent`, `TransferFormat` registry, URI list format, drop handlers, outgoing drag of real icons, move on the desktop. Accept: `bin/check` exit 0; the user confirms both directions with Nautilus. Slices: M3a, M3b, M3c, M3d, M3e (cut in the [M3a brief](desktop-m3a-goal.md#slicing), approved by delegation (user AFK)).

Follow-ups (from the [M3b Outcome](desktop-m3b-goal.md#outcome)):

- A name conflict on a drop gives only a warning: no conflict dialog and no unique name such as `name (2).txt`.
- Copies keep content and permission bits only: no times, owner, xattrs or ACLs.
- A failed folder copy leaves the partial target in the desktop folder.
- The copy or move runs synchronously in the event loop: a large drop freezes the desktop until it ends (`shortcut:` in `drop.rs`).
- Only local `file://` URIs (empty host or `localhost`); remote URIs need GIO or a portal.

Follow-ups (from the [M3c Outcome](desktop-m3c-goal.md#outcome)):

- The desktop's own drag of a folder icon highlights that folder over its own cell, and a drop there gives the "into itself" warning (M3d and M3e change own drags). Done in [M3e](desktop-m3e-goal.md): a dragged folder is no drop target for its own drag.
- No `.desktop` launcher drop target (RUST.md "Layers" names it; no M3 slice has it).
- No spring-loaded folders: a hover over a folder icon does not open it.

Follow-ups (from the [M3d Outcome](desktop-m3d-goal.md#outcome)):

- The drag icon of a multi-selection shows only the pressed icon's raster: no stack and no count.
- No `ask` action on an outgoing drag (no menu until M4).
- An own drag dropped on the desktop still copies into the desktop folder (`File exists` warning), and a dragged folder highlights over its own cell (M3e). Done in [M3e](desktop-m3e-goal.md).

Follow-ups (from the [M3e Outcome](desktop-m3e-goal.md#outcome)):

- A moved multi-selection packs into the free cells from the drop cell in column-major order: its relative layout is not kept.
- Own-drag detection is "a drag of ours is running": a parallel drag from another seat would count as own (`shortcut:` in `dnd.rs`). Mark the source's data when multi-seat matters.
- The own drop's data goes through the compositor (the desktop reads its own source's pipe), not straight from the running source.
- The folder highlight goes off and on when the pointer crosses between the layer surface and an icon or label subsurface during a drag: Sway sends a data-device `leave` and `enter`.

### M4 — File operations (done)

Done 2026-12-28: evidence in the [M4d Outcome](desktop-m4d-goal.md#outcome) (`bin/check` exit 0, `rss_kb` 14548 – 15444 in the debug build over the M4d runs).

Clipboard copy, cut and paste with the GNOME clipboard format, trash, context menu as `xdg_popup`. Accept: `bin/check` exit 0. Slices: M4a, M4b, M4c, M4d (cut in the [M4a brief](desktop-m4a-goal.md#slicing), approved by delegation (user AFK)).

Follow-ups (from the [M4a Outcome](desktop-m4a-goal.md#outcome)):

- The clipboard offers no `text/plain` (paths as text for editors).
- A cut shows nothing on the icons (no dimmed look).
- No primary selection.
- The clipboard ends with the desktop: no clipboard manager keeps it.

Follow-ups (from the [M4b Outcome](desktop-m4b-goal.md#outcome)):

- A paste name conflict skips the entry with a `File exists` warning: no unique name such as `one (copy).txt`, also not for a paste of the desktop's own copy.
- Pasted icons take the first free cells, not the cell under the pointer (a key press has no position).
- A cut paste clears the clipboard also when some or all moves failed (as Nautilus 51.2).
- SCTK 0.21.1 calls `DataDeviceHandler::selection` only for a new offer: the desktop finds a cleared selection after each event loop dispatch (`State::selection_cleared`).
- The paste copy is synchronous in the event loop (the drop `shortcut:`).

Follow-ups (from the [M4c Outcome](desktop-m4c-goal.md#outcome)):

- Home trash only: no top-directory trash (`$topdir/.Trash/$uid`, `$topdir/.Trash-$uid`); an entry on another filesystem stays with an `Invalid cross-device link (os error 18)` warning.
- No `directorysizes` cache update.
- No NAME_MAX truncation: a name too long for its `.trashinfo` stays with a `File name too long (os error 36)` warning.
- Shift+Delete also trashes (Nautilus 51.2 deletes permanently); no permanent delete.
- No undo and no dialog after a failed trash: only a `warning: trash …` line on stderr.
- The trash rename is synchronous in the event loop.

Follow-ups (from the [M4d Outcome](desktop-m4d-goal.md#outcome)):

- No keyboard navigation in the menu: no Up, Down or Enter; every key except Escape does nothing while it is open.
- No insensitive items: Paste shows with an empty clipboard (`paste none`), Rename… with more than one selected icon (`rename skip selected=<n>`).
- Fixed look: 160 px wide, 28 px rows, white with black text and a 1 px `#c0bfbc` border; no theme, shadow, rounded corners, separators, icons or other Nautilus items.
- No hover highlight without `wp_viewporter`.
- The press that closes the menu is consumed: it does not select, start a band or a drag.
- The menu reads the font file at each open (as F2) and frees it after the draw.
- `popup_done` from the compositor is not driven by the smoke test.

### M5 — Outputs (done)

Done 2026-12-28: evidence in the [M5d Outcome](desktop-m5d-goal.md#outcome) (`bin/check` exit 0, the user's Nautilus hand check on Sway 1.12 and nested niri 26.04, `rss_kb` 14712 – 14900 for the first desktop and 12248 – 12840 under nested niri in the debug build).

Multi-output behavior (icons on one output, see Decisions), compositor matrix on each installed compositor (Sway, niri). Accept: `bin/check` exit 0; the user confirms on each compositor in the matrix. Slices: M5a, M5b, M5c, M5d (cut in the [M5a brief](desktop-m5a-goal.md#slicing), approved by delegation (user AFK)).

Follow-ups (from the [M0c Outcome](desktop-m0c-goal.md#outcome)):

- Done in [M5d](desktop-m5d-goal.md): Bug: nested niri is detected as `compositor=sway`. `Compositor::detect` checks `SWAYSOCK` first, and the nested niri inherits it from the outer Sway. Possible fix: trust `NIRI_SOCKET` first when its file name contains `.<WAYLAND_DISPLAY>.` (niri names it `niri.<display>.<pid>.sock`).
- Done in [M5d](desktop-m5d-goal.md): When the compositor quits, the desktop exits with `Error: OtherError(IoError(… BrokenPipe …))`. The connection loss is expected; the message can be cleaner.

Follow-ups (from the [M5a Outcome](desktop-m5a-goal.md#outcome)):

- No move back on a grow: icons moved by a smaller output keep their new cells (and the positions file keeps them) when the output grows again. Keep the pre-shrink cells apart from the file when a temporary smaller output matters.
- Done after the plan (2026-12-28, `icon::Grid`): the grid now has a last column with equal left and right margins, and icons outside it move. Earlier note: No column limit for a narrower output: icons in columns right of the new width stay off-screen (the grid has no last column).
- The re-layout is not unit-tested apart: it is `positions::place` with an empty saved map (covered by `place_fills_first_free` and `place_skips_bad_saved`); the smoke Outputs block tests the Wayland side.

Follow-ups (from the [M5b Outcome](desktop-m5b-goal.md#outcome)):

- The selection is lost on an output loss: the new icons start unselected. Keep the selected URIs until the next configure when this matters.
- An open menu, an open edit and a pointer press or band end on an output loss; the edit's text is lost.
- "No output left" is read from a surface closed before its first configure. A compositor that keeps such a surface without a configure is covered by `new_output` (`lost && !configured`), but this path is not tested: Sway 1.12 closes it at once.
- A `new_output` while a new surface waits for its first configure (`lost`, not `configured`) makes one more new surface. Harmless (the old one is destroyed), not tested.

Follow-ups (from the [M5c Outcome](desktop-m5c-goal.md#outcome)):

- A `closed` for another reason than an output loss while the `--output` output stays: the desktop goes to the compositor's choice and does not move back (only a new `wl_output` global with the name starts a move).
- A name change through `update_output` is ignored: only the name at `new_output` is compared.
- The move back is by name only; a compositor that gives a returning output a new name (or that lacks `wl_output` version 4 and `zxdg_output_v1` version 2 names) does not move the desktop back.
- At start with `--output`, the first surface (compositor's choice) gets a configure that SCTK ignores after the move; one surface with no buffer is made and destroyed at once.

Follow-ups (from the [M5d Outcome](desktop-m5d-goal.md#outcome)):

- The dependency's `Io error: <error>` line (wayland-backend 0.3.17 `eprintln!` without its `log` feature) still comes before `compositor connection lost: <error>`.
- The protocol-error path (`error: wayland protocol error: …`, exit 1) is not driven by a test.
- The smoke test runs niri only nested (winit backend, one window-size output); niri on its own DRM backend is checked only by hand.
- Hyprland is not in the matrix (not installed).
- An outgoing drag to Nautilus on Sway logged one `dnd source error Broken pipe (os error 32)` (Nautilus closed one of its repeated `text/uri-list` reads early); the drag still ended with `dnd source finished`. Not reproduced in a test.

## Slices

| ID | Slice | Depends on | Brief | Status |
|---|---|---|---|---|
| M0a | Workspace, `bin/check`, platform detection, transparent layer surface, headless Sway smoke test | — | [brief](desktop-m0a-goal.md) | done |
| M0b | Incoming drops: data device logs MIME types and actions, reads `text/uri-list`; test client drags onto the desktop | M0a | [brief](desktop-m0b-goal.md) | done |
| M0c | Outgoing drag from one test icon subsurface, test client receives URIs, RSS recorded, user's Nautilus and niri hand check | M0b | [brief](desktop-m0c-goal.md) | done |
| M1a | `fileops` crate, placeholder icon grid from the desktop folder, drag from any icon, fixture smoke test | M0c | [brief](desktop-m1a-goal.md) | done |
| M1b | MIME type per entry (shared-mime-info globs, `inode/directory`) and theme icons (hicolor, Adwaita; PNG and SVG), one shared raster per MIME type and size | M1a | [brief](desktop-m1b-goal.md) | done |
| M1c | Labels: the file name under the icon in a 96 px wide label subsurface (ab_glyph, fontconfig `sans-serif`) | M1b | [brief](desktop-m1c-goal.md) | done |
| M1d | inotify watch: create, delete and rename in the desktop folder update the grid | M1c | [brief](desktop-m1d-goal.md) | done |
| M1e | Double-click on a file opens it through `mimeapps.list` and its `.desktop` entry; fixture smoke test | M1d | [brief](desktop-m1e-goal.md) | done |
| M1f | Double-click on a folder calls `org.freedesktop.FileManager1.ShowFolders`; private D-Bus smoke test | M1e | [brief](desktop-m1f-goal.md) | done |
| M2a | Click selection: a left press on an icon selects only it, a press on the empty desktop clears it; a highlight subsurface below each selected icon (shared 1×1 buffer, scaled by a viewport) | M1f | [brief](desktop-m2a-goal.md) | done |
| M2b | Rubber band: a left press and drag on the empty desktop shows one rectangle subsurface (destroyed after) and selects the icons it touches; a press on an icon of a multi-selection keeps it | M2a | [brief](desktop-m2b-goal.md) | done |
| M2c | Keyboard: layer keyboard interactivity `on_demand`; arrow keys move the selection, Enter opens, Escape clears, Ctrl+A selects all, Ctrl+click toggles; test client with `zwp_virtual_keyboard_v1` | M2b | [brief](desktop-m2c-goal.md) | done |
| M2d | Rename: F2 on one selected icon edits its label in place; Enter renames the file in the desktop folder without overwrite, Escape cancels; no IME | M2c | [brief](desktop-m2d-goal.md) | done |
| M2e | Saved positions: `$XDG_STATE_HOME/dotdesktop/positions` keyed by file name; icons keep their cell across folder changes and renames, new entries take the first free cell | M2d | [brief](desktop-m2e-goal.md) | done |
| M3a | dnd core and transfer formats: `fileops::transfer` (`Transfer`, `TransferFormat`, `UriList`, `Registry`), the dnd core emits `DndEvent`s, the desktop handler logs them; no behaviour change | M2e | [brief](desktop-m3a-goal.md) | done |
| M3b | Drop on the empty desktop: copy (or move) dropped `file://` files and folders into the desktop folder without overwrite; the new icon takes the cell under the drop | M3a | [brief](desktop-m3b-goal.md) | done |
| M3c | Drop on a folder icon: highlight under the pointer during the drag (`Motion`), copy or move into that folder | M3b | [brief](desktop-m3c-goal.md) | done |
| M3d | Outgoing drag of real icons: all selected URIs, the icon raster as drag icon, `copy` and `move`, non-blocking source write | M3c | [brief](desktop-m3d-goal.md) | done |
| M3e | Move on the desktop: icons dropped on the desktop itself move to the cells under the drop; the user's Nautilus hand check (M3 gate) | M3d | [brief](desktop-m3e-goal.md) | done |
| M4a | Clipboard copy and cut: Ctrl+C and Ctrl+X set the selection to the selected URIs as `x-special/gnome-copied-files` and `text/uri-list`; data-control test client | M3e | [brief](desktop-m4a-goal.md) | done |
| M4b | Paste: Ctrl+V copies, or for `cut` moves, the clipboard's `file://` entries into the desktop folder without overwrite; a cut paste clears the selection | M4a | [brief](desktop-m4b-goal.md) | done |
| M4c | Trash: Delete moves the selected icons to the home trash (FreeDesktop Trash spec, `.trashinfo`) | M4b | [brief](desktop-m4c-goal.md) | done |
| M4d | Context menu: `xdg_popup` from the layer surface on a right press; icon items Open, Cut, Copy, Rename, Move to Trash; desktop item Paste | M4c | [brief](desktop-m4d-goal.md) | done |
| M5a | Output size: a configure with a new size re-lays out the grid; icons outside it take the first free cells; the selection stays | M4d | [brief](desktop-m5a-goal.md) | done |
| M5b | Output loss: when the layer surface is closed (its output goes), make a new one on the compositor's choice of output and build the icons on it; no exit | M5a | [brief](desktop-m5b-goal.md) | done |
| M5c | Output choice: `--output <name>` puts the desktop on that `wl_output`; it moves back when the output comes back | M5b | [brief](desktop-m5c-goal.md) | done |
| M5d | Compositor matrix and M5 gate: nested niri detection fix, clean exit on connection loss, RSS, the user's Nautilus hand check on Sway and nested niri | M5c | [brief](desktop-m5d-goal.md) | done |

## Done when

The last slice's acceptance checklist adds these and removes this plan's line from `AGENTS.md`.

1. Every milestone above reads `(done)` with a link to its last slice's evidence — Check: `grep -c '^### .*(open)' docs/briefs/desktop-plan.md`. Pass: `0`. (M5d: the earlier pattern `'(open)'` matched this check line itself.)
2. The full check passes — Check: `bin/check`. Pass: exit 0.
3. The user confirms drag and drop with Nautilus in both directions on each compositor in the matrix — Check: the user's confirmation, recorded in the last slice's Outcome. Pass: confirmed.
