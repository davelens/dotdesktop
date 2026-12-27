# M4a goal: Ctrl+C and Ctrl+X put the selected icons on the Wayland clipboard as `x-special/gnome-copied-files` (with `copy` or `cut`) and `text/uri-list`, proven by unit tests of the GNOME clipboard format and by a data-control test client that reads the clipboard in headless Sway

First slice of milestone M4 (File operations) in [desktop-plan.md](desktop-plan.md). Predecessor: [M3e](desktop-m3e-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 70 and `fileops` 80 tests, 45 `… ok` smoke lines, the user's Nautilus check of both drag directions, `rss_kb` 14240 – 14424 in the debug build). It builds on `crates/fileops/src/transfer.rs` (`Transfer`, `TransferFormat`, `UriList`, `Registry`), `crates/desktop/src/dnd.rs` (`Dnd`: `manager`, `devices`, `keyboards`, `loop_handle`, `source`; `DataSourceHandler::send_request` and `cancelled`, `write_some`, `release_keyboards` and its `KeyboardData::seat` lookup), `crates/desktop/src/dnd/machine.rs` (the two `Transfer { … }` literals in its tests), `crates/desktop/src/keys.rs` (`KeyAction`, `key_action`, `State::key`, `press_key`), `crates/desktop/src/select.rs` (`State::selection`), `crates/desktop/examples/dnd_client.rs` (`--keys`, `KeyStep::CtrlA`, `char_code`, `key_step`) and `bin/smoke` (`keys`, `logged`, `after`, `quiet_after`, the "Drops on folder icons" blocks that end with `smoke: move into folder ok`). It implements the "copy" and "cut" half of the plan's M4 clipboard item, RUST.md "Milestones" item 4 (clipboard copy and cut with the GNOME clipboard format) and the GNOME clipboard row of RUST.md "Adapters: transfer formats".

## Slicing

- **M4a**: clipboard copy and cut: Ctrl+C and Ctrl+X set the Wayland selection to the selected icons' URIs (`x-special/gnome-copied-files` with `copy` or `cut`, and `text/uri-list`); `fileops::GnomeCopiedFiles`, `Transfer::intent`; the `clip_client` test client (wlr data-control) reads and sets the clipboard.
- M4b: paste: Ctrl+V reads the selection offer (`x-special/gnome-copied-files` first, else `text/uri-list` as `copy`) and copies, or for `cut` moves, the `file://` entries into the desktop folder without overwrite; after a `cut` paste the desktop clears the selection, as Nautilus does.
- M4c: trash: the Delete key moves the selected icons to the home trash by the FreeDesktop Trash spec (`fileops::trash`: `$XDG_DATA_HOME/Trash/files` and a `.trashinfo` in `Trash/info`); the watch removes the icons.
- M4d: context menu: a right press on an icon or on the empty desktop opens an `xdg_popup` with the layer surface as parent (`zwlr_layer_surface_v1.get_popup`); icon items Open, Cut, Copy, Rename, Move to Trash; desktop item Paste; a click runs the same action as its key; Escape or a press outside closes it. Last slice of M4.

Slicing approved by delegation (user AFK): the plan lets each milestone be cut when `/goal-loop` reaches it. One slice per user-visible flow of the M4 line, in dependency order: the clipboard source first (it brings the format), then paste (it reads the format back), then trash (an independent file operation), then the menu, which only calls the actions of the earlier slices. No slice has a hand check: the plan puts the user's Nautilus checks at the M0 and M3 gates only.

## Scope

### GNOME clipboard format (`crates/fileops/src/transfer.rs`)

- `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Intent { Copy, Cut }`.
- `Transfer` gets `pub intent: Option<Intent>` (RUST.md "Hooks: `DndEvent`" sketch): `None` when the format carries no intent. `UriList::decode` gives `intent: None`; `UriList::encode` ignores it. The `Transfer { uris }` literals in `transfer.rs`, `crates/desktop/src/dnd.rs` (`start_drag`) and `crates/desktop/src/dnd/machine.rs` (tests) get `intent: None`.
- `pub struct GnomeCopiedFiles;` with `mime` `"x-special/gnome-copied-files"`. The format is Nautilus 51.2's `nautilus_clipboard_to_string` and `nautilus_clipboard_from_string` (`src/nautilus-clipboard.c`):
  - `encode`: `copy` or `cut` (`intent`, `None` as `copy`), then `\n` and the URI for each URI; no line end after the last URI (Nautilus' parser rejects empty lines).
  - `decode`: `str::from_utf8` (else `None`); lines split on `\n` with one trailing `\r` stripped; empty lines skipped; the first line must be `copy` or `cut` (else `None`); the other lines are the URIs; `None` when no URI is left.
- `Registry::clipboard() -> Registry`: `[GnomeCopiedFiles, UriList]` in that priority order. `Registry::default()` stays `[UriList]` for drag and drop.
- Module comment: the same formats serve drag and drop (`Registry::default`) and the clipboard (`Registry::clipboard`).
- `lib.rs`: `pub use transfer::{GnomeCopiedFiles, Intent, Registry, Transfer, TransferFormat, UriList};`.
- Unit tests first:
  - `gnome_encode`: `[file:///a, file:///b%20c]` with `Some(Copy)` → `b"copy\nfile:///a\nfile:///b%20c"`; with `Some(Cut)` → `b"cut\nfile:///a\nfile:///b%20c"`; with `None` → the `copy` bytes; `decode(encode(t)) == Some(t)` for the `Copy` and `Cut` transfers.
  - `gnome_decode`: `b"cut\nfile:///a\nfile:///b%20c\n"` → `Cut`, `[file:///a, file:///b%20c]`; `b"copy\r\nfile:///a\r\n\r\nfile:///b\r\n"` → `Copy`, `[file:///a, file:///b]`.
  - `gnome_decode_rejects`: `b""`, `b"copy"`, `b"copy\n"`, `b"move\nfile:///a"`, `b"x-special/nautilus-clipboard\ncopy\nfile:///a"` and `b"copy\nfile:///a\xff"` → `None`.
  - `registry_clipboard_formats`: `Registry::clipboard().mimes()` → `[x-special/gnome-copied-files, text/uri-list]`; its `known` of `[text/uri-list, x-special/gnome-copied-files]` → `[x-special/gnome-copied-files, text/uri-list]`; `Registry::default().mimes()` → `[text/uri-list]`.
  - The existing `uri_list_*` and `registry_known_formats` tests pass with `intent: None`.

### Keys (`crates/desktop/src/keys.rs`)

- `KeyAction::Copy` (`Keysym::c | Keysym::C` with Ctrl) and `KeyAction::Cut` (`Keysym::x | Keysym::X` with Ctrl); keysyms, not keycodes, as for Ctrl+A. Log names `copy` and `cut` (`key action=copy`, `key action=cut`).
- `press_key` passes its `serial` and the `WlKeyboard` to `State::key`; `Copy` and `Cut` call the clipboard glue with `Intent::Copy` or `Intent::Cut`. While a rename edit is open, every key still goes to the edit only (unchanged).
- `key_actions_map` gets: Ctrl+`c` and Ctrl+`C` → `Copy`; Ctrl+`x` and Ctrl+`X` → `Cut`; `c` and `x` without Ctrl → `None`.
- Module comment: Ctrl+C and Ctrl+X copy or cut the selected icons to the clipboard.

### Clipboard source (`crates/desktop/src/dnd.rs`)

- `Dnd` gets `clipboard: Option<(CopyPasteSource, Transfer)>` (the desktop's current selection source and its data) and `clipboard_formats: Registry` (`Registry::clipboard()`).
- Setting the selection: the URIs of the selected icons in icon order (`State::selection` zipped with `icons`, as `KeyAction::Open` does).
  - Nothing selected: `clipboard skip selected=0`, no request; the current clipboard stays.
  - Else: the data device of the keyboard's seat (`KeyboardData::seat`, as in `release_keyboards`); without one, `clipboard error no data device`. `manager.create_copy_paste_source(qh, clipboard_formats.mimes())`, `set_selection(device, serial)` with the key press serial (wlroots rejects a serial it never gave the client), then `clipboard = Some((source, Transfer { uris, intent: Some(intent) }))`; the replaced source is dropped (SCTK destroys it). Lines: `clipboard set intent=<copy|cut> uris=<n>`, then `clipboard uri=<uri>` per URI.
- `send_request`: the drag source (`source`) keeps its code and its `dnd source send mime=…` line; a request for the clipboard source prints `clipboard send mime=<mime>`, encodes with `clipboard_formats.get(mime)` (an unknown MIME writes nothing and closes the pipe) and writes through the same non-blocking calloop path (`fcntl_setfl` `NONBLOCK`, `write_some`); write errors print `clipboard error <e>`. A request for neither source writes nothing.
- `cancelled`: for the current clipboard source, `clipboard cancelled` and `clipboard = None`; the drag source keeps its code; a cancel of an older source prints nothing (the desktop replaced it itself).
- The desktop deletes nothing after a cut: the paster moves the files (Nautilus 51.2 `handle_clipboard_data`).
- Module comment of `dnd.rs`: the data device also carries the clipboard source.

### Clipboard test client (`crates/desktop/examples/clip_client.rs`, new)

A Wayland client with no surface that uses `zwlr_data_control_manager_v1` (`smithay_client_toolkit::reexports::protocols_wlr::data_control::v1::client`, already compiled with SCTK; data-control needs no focus and no serial). It binds the first `wl_seat` and the manager (version 1 – 2) and gets a `zwlr_data_control_device_v1`. Exit 2 on a setup error (`client: missing zwlr_data_control_manager_v1`). Module comment with both modes.

- `clip_client --get <mime>...`: waits for the device's first `selection` event; prints `client clip mimes=<m1>,<m2>,…` (the offer's MIME types in offer order) or `client clip none`; then for each given MIME offered: `receive` into a `std::io::pipe()`, flush, close the write end, read to EOF and print `client clip mime=<mime> data=<data>`, with each CR written as the two chars `\r` and each LF as `\n`. A given MIME not offered prints `client clip mime=<mime> missing`. Exit 0 after all reads (also after `none` with no MIME read), 1 on a missing MIME or a read error.
- `clip_client --set <mime> <text> <hold_ms>`: creates a data-control source with one MIME, sets the selection and prints `client clip set mime=<mime>`; for `hold_ms` it serves each `send` with `<text>` (the escapes `\r` and `\n` turned back into CR and LF; prints `client clip sent mime=<mime>`) and prints `client clip cancelled` on `cancelled`; then exits 0. M4b uses it as the paste source.

### Keys test client (`crates/desktop/examples/dnd_client.rs`)

- `KeyStep::CtrlA` becomes `KeyStep::Ctrl(code)` for `ctrl+<a-z>` (code from `char_code`): Control press, modifiers, key press and release, Control release, modifiers cleared, as `CtrlA` does now. `ctrl+a` keeps its behaviour. The usage text and the module comment name `ctrl+<a-z>`.

### Smoke test (`bin/smoke`)

A "Clipboard" block after `smoke: move into folder ok` and before the `rss_kb` line. The grid is then: `one.txt` in (0, 5) (icon centre (64, 606)), `three.txt` in (4, 1) (icon centre (448, 166)); (1200, 700) is empty desktop. `clip=target/debug/examples/clip_client`, run under `timeout 10` in the foreground. `rg -n 'clipboard|client clip'` lines are echoed as `smoke: run: …` lines.

1. Skip: `keys` with `click:1200:700 ctrl+c`. The run log after the mark has `key action=copy` and `clipboard skip selected=0`, and no `clipboard set` line. `clip_client --get` exits 0 with `client clip none` (no source has set a selection in this Sway). `smoke: clipboard skip ok`.
2. Copy: `keys` with `click:64:606 ctrl+click:448:166 ctrl+c`. The run log after the mark has, in this order: `select uri=file://$tmp/desktop/one.txt`, `selected=1`, `select uri=file://$tmp/desktop/three.txt`, `selected=2`, `key action=copy`, `clipboard set intent=copy uris=2`, `clipboard uri=file://$tmp/desktop/one.txt`, `clipboard uri=file://$tmp/desktop/three.txt`. `clip_client --get x-special/gnome-copied-files text/uri-list` exits 0 with exactly the lines `client clip mimes=x-special/gnome-copied-files,text/uri-list`, `client clip mime=x-special/gnome-copied-files data=copy\nfile://$tmp/desktop/one.txt\nfile://$tmp/desktop/three.txt`, `client clip mime=text/uri-list data=file://$tmp/desktop/one.txt\r\nfile://$tmp/desktop/three.txt\r\n` (backslash pairs literal); the run log gets `clipboard send mime=x-special/gnome-copied-files` and `clipboard send mime=text/uri-list`. `smoke: clipboard copy ok`.
3. Cut: `keys` with `ctrl+x`. The run log after the mark has `key action=cut`, `clipboard set intent=cut uris=2` and the same two `clipboard uri=` lines, and no `clipboard cancelled` line (`quiet_after`). `clip_client --get x-special/gnome-copied-files` gives `client clip mime=x-special/gnome-copied-files data=cut\nfile://$tmp/desktop/one.txt\nfile://$tmp/desktop/three.txt`. `$tmp/desktop/one.txt` and `$tmp/desktop/three.txt` still exist. `smoke: clipboard cut ok`.
4. Cancel: `clip_client --set text/plain hello 300` exits 0 with `client clip set mime=text/plain`; the run log after the mark gets `clipboard cancelled`. After it exits, `clip_client --get` gives `client clip none` (Sway clears the selection of a destroyed source; the desktop does not take it back). `smoke: clipboard cancel ok`.

## Decisions

- M4 is cut into M4a – M4d as in Slicing (approved by delegation (user AFK): one slice per user-visible flow, in dependency order; the menu last because it only calls the earlier actions).
- The clipboard formats are `Registry::clipboard()` = `[GnomeCopiedFiles, UriList]`; `Registry::default()` stays `[UriList]` for drag and drop (approved by delegation (user AFK): outgoing drags keep offering only `text/uri-list`, so every M3 smoke `dnd` line stays the same; Nautilus' drags carry no GNOME clipboard format).
- `Transfer` gets `intent: Option<Intent>` as RUST.md sketches (approved by delegation (user AFK): the planned shape; M4b reads `cut` from it).
- The GNOME format follows Nautilus 51.2's code exactly on encode (no final line end) and is lenient on decode (CR and empty lines skipped) (approved by delegation (user AFK): Nautilus' parser rejects empty lines, so the encoder must not write one; other writers such as Nemo and Caja may end with a line end).
- The transfer formats stay in one file, `crates/fileops/src/transfer.rs`, and not in the `transfer/` folder that the M3a brief planned for M4 (approved by delegation (user AFK): two formats, under 300 lines; RUST.md "Workspace layout" is updated to match).
- The clipboard offers `x-special/gnome-copied-files` and `text/uri-list` only, as Nautilus 51.2 does (`NAUTILUS_TYPE_CLIPBOARD` and `GDK_TYPE_FILE_LIST`); no `text/plain` (approved by delegation (user AFK): the plan names the GNOME format; paths as text for editors is a follow-up).
- Ctrl+C or Ctrl+X with nothing selected keeps the old clipboard (approved by delegation (user AFK): Nautilus disables copy and cut with no selection, so a key press there changes nothing).
- A cut shows nothing on the icons and deletes nothing (approved by delegation (user AFK): the paster moves the files; dimmed cut icons are a follow-up).
- The glue stays in `dnd.rs` with the other data-device code (approved by delegation (user AFK): `Dnd` owns the manager, the devices and the `DataSourceHandler` that both sources share).
- The test client uses `zwlr_data_control_manager_v1` in a new example, not `wl-clipboard` (approved by delegation (user AFK): no external tool in the smoke; the protocol code is already compiled with SCTK, as the virtual pointer is; data-control needs no focus or serial, so the client can read while the desktop keeps focus).
- No primary selection, no clipboard manager: the clipboard is gone when the desktop exits (approved by delegation (user AFK): Wayland selection semantics; not in the plan).
- The M3 follow-ups are not in this slice (approved by delegation (user AFK): not in the plan's M4a row).
- Safety scope: as in `docs/memory/safety.md`. The smoke runs only in its own headless Sway, and `clip_client` runs only from `bin/smoke` after `WAYLAND_DISPLAY` points to it, so it never reads or sets the user's clipboard; the desktop start keeps `-u XDG_STATE_HOME` and `HOME="$tmp/home"`; the clipboard URIs point into `$tmp/desktop` and nothing opens, copies or deletes them; all clients run in the foreground under `timeout`, so `cleanup` kills only stored PIDs. The new unit tests are pure and write no files. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no new crate; no commits (reserved for the user).

## Reference

- Nautilus 51.2 source, [`src/nautilus-clipboard.c`](https://gitlab.gnome.org/GNOME/nautilus/-/raw/51.2/src/nautilus-clipboard.c): `nautilus_clipboard_to_string`, `nautilus_clipboard_from_string`, `nautilus_clipboard_prepare_for_files` (the two offered types), and [`src/nautilus-files-view.c`](https://gitlab.gnome.org/GNOME/nautilus/-/raw/51.2/src/nautilus-files-view.c) `handle_clipboard_data` (the paster moves a cut and clears the clipboard).
- [wayland.app `wl_data_device`](https://wayland.app/protocols/wayland#wl_data_device): `set_selection` (serial), `selection`; [`wl_data_source`](https://wayland.app/protocols/wayland#wl_data_source): `offer`, `send`, `cancelled`.
- [wayland.app `wlr-data-control-unstable-v1`](https://wayland.app/protocols/wlr-data-control-unstable-v1): `get_data_device`, `create_data_source`, `set_selection`, `data_offer`, `selection`, `receive`.
- [docs/plans/RUST.md](../plans/RUST.md): "Adapters: transfer formats" (the GNOME clipboard row), "Hooks: `DndEvent`" (`Transfer::intent`), "Milestones" item 4.
- The M3e behaviour of `bin/smoke` (45 `… ok` lines) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 70 (`key_actions_map` extended, no new test); `fileops` 84 (80 + `gnome_encode`, `gnome_decode`, `gnome_decode_rejects`, `registry_clipboard_formats`).
2. No new crate — Check: `git diff Cargo.lock`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Layers — Check: `rg -n 'gnome-copied-files' crates/desktop/src`; `rg -n 'Registry::default\(\)' crates/desktop/src`. Pass: the first finds nothing (the format code is only in `fileops`); the second finds only the `Core::new` line in `dnd.rs`.
4. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the M3e baseline (45) with all their existing checks.
5. Clipboard — Check: the same `bin/smoke` run. Pass: `smoke: clipboard skip ok`, `smoke: clipboard copy ok`, `smoke: clipboard cut ok` and `smoke: clipboard cancel ok`, each with exactly the lines and files of Scope ("Smoke test"); `smoke: ok`; 49 `… ok` lines.
6. Parity with Nautilus — Check: fetch the Reference `nautilus-clipboard.c` at tag 51.2 and compare it with `GnomeCopiedFiles`. Pass: `encode` writes the bytes `nautilus_clipboard_to_string` writes for the same files and `cut` flag; `decode` accepts every string `nautilus_clipboard_from_string` accepts that has at least one URI, with the same URIs and `cut` flag; the desktop offers the same two MIME types as `nautilus_clipboard_prepare_for_files`.
7. Stable and skip paths — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 3 exit 0, each with the four `smoke: clipboard … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`.
8. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|clip_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `rg -n 'clip_client|\$clip' bin/smoke` (each use after the `export WAYLAND_DISPLAY=$display` line); `ls ~/.local/state/dotdesktop` and `ls ~/Desktop` before and after the runs. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the third gives 3; every `clip_client` use is after the export; both `ls` results are the same before and after.
9. Records — this brief's Outcome (the clipboard `clipboard` and `client clip` lines, `rss_kb`, differences from Scope, follow-ups: at least no `text/plain` offer, no cut look on the icons, no primary selection, the clipboard ends with the desktop); RUST.md: "Adapters: transfer formats" (`GnomeCopiedFiles`, `Registry::clipboard()`, the GNOME row's "When" set to M4a (copy, cut) and M4b (paste), a line that Ctrl+C and Ctrl+X set the selection with both formats), "Hooks: `DndEvent`" (`Transfer` with `intent: Option<Intent>`), "Workspace layout" (the `transfer.rs` line names `GnomeCopiedFiles` and `Intent`, without the `transfer/` folder note); `docs/memory/coding-standards.md` "Toolchain": the `fileops` transfer formats name `GnomeCopiedFiles`, `Intent` and `Registry::clipboard`; in [desktop-plan.md](desktop-plan.md): the M4a row `done` with a link to this brief, the `Next:` line set to `M4b — paste from the clipboard`, and follow-up lines under M4 for this slice's limits. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: Ctrl+C and Ctrl+X put the selected icons on the Wayland selection as `x-special/gnome-copied-files` and `text/uri-list`; a data-control client reads both in headless Sway.

Evidence per checklist item:

1. Unit tests: `cargo test --workspace` exit 0; `dotdesktop` 70, `fileops` 84 (`gnome_encode`, `gnome_decode`, `gnome_decode_rejects`, `registry_clipboard_formats` new; `key_actions_map` extended with Ctrl+`c`/`C`/`x`/`X` and `c`, `x` without Ctrl).
2. No new crate: `git diff Cargo.lock` and `git diff crates/*/Cargo.toml` empty. `clip_client` uses `calloop` (already a dependency) and SCTK's `protocols_wlr::data_control::v1` reexport.
3. Layers: `rg -n 'gnome-copied-files' crates/desktop/src` finds nothing. `rg -n 'Registry::default\(\)' crates/desktop/src` finds `dnd.rs:94` (`Core::new`) and `dnd/machine.rs:172`, the test helper `core()` in `machine.rs`'s `#[cfg(test)]` module, unchanged since M3a. No clipboard code uses the default registry.
4. Earlier behaviour: `bin/smoke` exit 0; the 45 `… ok` lines that are not clipboard lines are exactly the 45 `echo "smoke: … ok"` lines of `HEAD:bin/smoke` (`diff` of the sorted lists empty).
5. Clipboard: the same run has `smoke: clipboard skip ok`, `copy ok`, `cut ok`, `cancel ok`, `smoke: ok`, 49 `… ok` lines. Lines from the run (`$tmp` = `/tmp/tmp.Isq6Mssoxa`):
   - skip: `clipboard skip selected=0`, `client clip none`.
   - copy: `client clip mimes=x-special/gnome-copied-files,text/uri-list`, `client clip mime=x-special/gnome-copied-files data=copy\nfile://$tmp/desktop/one.txt\nfile://$tmp/desktop/three.txt`, `client clip mime=text/uri-list data=file://$tmp/desktop/one.txt\r\nfile://$tmp/desktop/three.txt\r\n`, `clipboard set intent=copy uris=2`, `clipboard uri=file://$tmp/desktop/one.txt`, `clipboard uri=file://$tmp/desktop/three.txt`, `clipboard send mime=x-special/gnome-copied-files`, `clipboard send mime=text/uri-list`.
   - cut: `client clip mime=x-special/gnome-copied-files data=cut\nfile://$tmp/desktop/one.txt\nfile://$tmp/desktop/three.txt`, `clipboard set intent=cut uris=2`, the two `clipboard uri=` lines, `clipboard send mime=x-special/gnome-copied-files`; no `clipboard cancelled`; both files still exist.
   - cancel: `client clip set mime=text/plain`, `clipboard cancelled`, `client clip none`.
6. Parity with Nautilus: `src/nautilus-clipboard.c` at tag 51.2 fetched and compared. `nautilus_clipboard_to_string` writes `cut` or `copy`, then `'\n'` and the URI per file, no final line end: the same bytes as `GnomeCopiedFiles::encode`. `nautilus_clipboard_from_string` splits on `\n`, needs line 0 to be `cut` or `copy`, rejects empty lines and URIs that fail `g_uri_is_valid`; `decode` accepts every such string with at least one URI (GLib rejects non-UTF-8 URIs: `g_uri_is_valid("file:///a\xff")` = 0, `file:///%FF` gives "Non-UTF-8 characters in URI", so `decode`'s UTF-8 check rejects nothing that Nautilus accepts). One difference: GLib accepts a URI that ends in a raw CR (`g_uri_is_valid("file:///a\r")` = 1) and Nautilus keeps the CR; `decode` strips it (the brief's lenient-decode decision; a raw CR is no legal URI character and Nautilus' own encoder never writes one). `nautilus_clipboard_prepare_for_files` offers `NAUTILUS_TYPE_CLIPBOARD` (serialized as `x-special/gnome-copied-files`) and `GDK_TYPE_FILE_LIST` (`text/uri-list`; GTK adds the portal types only when a portal runs): the same two MIME types as `Registry::clipboard()`.
7. Stable and skip: 3 more consecutive `bin/smoke` runs exit 0, each with the 4 clipboard `ok` lines and 49 `… ok` lines; `SWAY_BIN=/nonexistent bin/smoke` exit 0 with `smoke: skip (sway not found)`.
8. User session: `pgrep -af …` after the runs shows only the user's session (`sway`, `swaybg`, `swayidle`, uwsm, tmux); `rg -n 'swaymsg|pkill|killall' bin tests crates` finds nothing; `rg -n 'Desktop' bin tests` finds only `bin/smoke:192:[Desktop Entry]`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke` = 3; every `clip_client`/`$clip` use (lines 1145 – 1220) is after `export WAYLAND_DISPLAY=$display` (line 209); `ls -la ~/Desktop` is the same before and after, `~/.local/state/dotdesktop` does not exist before or after.
9. Records: RUST.md ("Hooks: `DndEvent`" `Transfer` with `intent`, "Adapters: transfer formats" `Registry::clipboard()`, `GnomeCopiedFiles`, the Ctrl+C/Ctrl+X line and the GNOME row's "When", "Workspace layout" `transfer.rs` line), `coding-standards.md` "Toolchain", `desktop-plan.md` (M4a `done`, `Next: M4b — paste from the clipboard`, M4 follow-ups). Then `bin/check` exit 0 (fmt, clippy, 70 + 84 tests, smoke with 49 `… ok` lines, `rss_kb=14380`).

`rss_kb` (debug build, at the end of the first desktop run): 14340, 14296, 14408, 14220, 14380 (M3e: 14240 – 14424).

Differences from Scope:

- `send_request` now matches the drag source by identity too (`s.inner() == source`), so a request for neither source writes nothing, as Scope says; before, any request was served from the drag's data while a drag ran.
- `dnd_client`'s `KEY_A` constant is gone (`ctrl+<a-z>` takes the code from `char_code`).
- The smoke's `in_order` helper checks the run-log order; the cut block also checks the full `client clip` output (the `mimes=` line too).
- `clipboard error no data device` and the write errors go to stderr, as the other `… error` lines do.

Follow-ups (also in [desktop-plan.md](desktop-plan.md) under M4): no `text/plain` offer; no cut look on the icons; no primary selection; the clipboard ends with the desktop (no clipboard manager).

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
