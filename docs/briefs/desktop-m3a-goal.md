# M3a goal: drag and drop goes through a dnd core that emits typed `DndEvent`s and a `TransferFormat` registry with the URI list format, proven by unit tests on raw offer sequences and by `dnd event` log lines in headless Sway, with no change to what the desktop accepts or sends

First slice of milestone M3 (Drag and drop) in [desktop-plan.md](desktop-plan.md). Predecessor: [M2e](desktop-m2e-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 60 and `fileops` 60 tests, the four `positions … ok` smoke lines, `rss_kb` 14136 – 14368 in the debug build). It builds on `crates/desktop/src/dnd.rs` (`Dnd`, `DataDeviceHandler`, `DataOfferHandler`, `DataSourceHandler`, `uri_list`, `actions`, `has_uri_list`, `start_drag`, the `URI_LIST` constant and the `action` and `source_action` fields), `crates/fileops/src/lib.rs` (the module list and the `pub use` lines), `crates/desktop/examples/dnd_client.rs` (send mode `<x> <y> <uri>...`, `--mime`, `--receive`) and `bin/smoke` (the "Accepted drop", "Rejected drop" and "Outgoing drag" blocks). It implements RUST.md "Drag and drop design" ("Layers", "Hooks: `DndEvent`", "Adapters: transfer formats" with the URI list row) and the "dnd core" and "fileops and the transfer formats" lines of RUST.md "Testing". It is a refactor: the desktop accepts, rejects and sends the same data as in M2e.

## Slicing

- **M3a**: dnd core and transfer formats: `fileops::transfer` (`Transfer`, `TransferFormat`, `UriList`, `Registry`), the dnd core (`crates/desktop/src/dnd/machine.rs`) that turns data-device input into `DndEvent`s, and the desktop handler that logs them. No new behaviour except the `dnd event` log lines.
- M3b: drop on the empty desktop: the handler copies the dropped `file://` files and folders into the desktop folder (move when the negotiated action is `move`), never overwriting; a dropped entry takes the cell under the drop position when it is free; `file://` URIs decode to paths (percent-decoding, empty host and `localhost`).
- M3c: drop on a folder icon: the icon under the pointer is highlighted while a drag moves over it (`DndEvent::Motion`), and a drop copies or moves into that folder.
- M3d: outgoing drag of real icons: the URIs of all selected icons, the icon raster as the drag icon, actions `copy` and `move`, the source write through a calloop source instead of a blocking write.
- M3e: move on the desktop: a drag of desktop icons dropped on the desktop itself moves them to the cells under the drop (saved positions, no file operation); the user's Nautilus hand check of both directions (the M3 gate: the slice blocks until the user confirms). Last slice of M3.

Slicing approved by delegation (user AFK): the plan lets each milestone be cut when `/goal-loop` reaches it. One slice per M3 item of the plan, in dependency order, each with at most one user-visible flow: the core and the formats first (no flow, a refactor under the existing smoke tests), then each drop target, then the source, then the drag that is both. The Nautilus check goes into the last slice, because only then do both directions do file operations.

## Scope

### Transfer formats (`crates/fileops/src/transfer.rs`, new)

- Module comment: transfer formats (RUST.md "Adapters: transfer formats"): one MIME type each, decode and encode; the same formats serve drag and drop now and the clipboard in M4.
- `#[derive(Debug, Clone, PartialEq, Eq)] pub struct Transfer { pub uris: Vec<String> }`: raw URIs, no percent-decoding (M3b decodes `file://` URIs to paths). No `intent` field until M4 brings a format that carries it.
- `pub trait TransferFormat { fn mime(&self) -> &'static str; fn decode(&self, bytes: &[u8]) -> Option<Transfer>; fn encode(&self, transfer: &Transfer) -> Vec<u8>; }`.
- `pub struct UriList;` with `mime` `"text/uri-list"` (RFC 2483):
  - `decode`: `str::from_utf8` (a non-UTF-8 body gives `None`: URIs are ASCII), lines split on `\n` with one trailing `\r` stripped, empty lines and lines that start with `#` skipped; `None` when no URI is left. This is today's `dnd::uri_list` plus the two `None` cases.
  - `encode`: each URI followed by `\r\n` (today's outgoing bytes, `format!("{uri}\r\n")`).
- `pub struct Registry(Vec<Box<dyn TransferFormat>>)` with `impl Default` (the formats in priority order: `[UriList]`) and:
  - `pub fn known(&self, offered: &[String]) -> Vec<&'static str>`: the MIME types of the registry formats that `offered` contains, in registry order (the first is the one to accept);
  - `pub fn get(&self, mime: &str) -> Option<&dyn TransferFormat>`;
  - `pub fn mimes(&self) -> Vec<&'static str>`: all MIME types in registry order (an outgoing drag offers them all).
- `lib.rs`: `pub mod transfer;` in the module list and `pub use transfer::{Registry, Transfer, TransferFormat, UriList};`.
- Unit tests first (the five `uri_list_*` tests move here from `dnd.rs` and call `UriList.decode`): `uri_list_crlf_lines` (`file:///a\r\nfile:///b%20c\r\n` → `[file:///a, file:///b%20c]`), `uri_list_lf_lines`, `uri_list_skips_comment_lines`, `uri_list_without_final_line_end`, `uri_list_empty_input` (now `""` → `None`; also `"# only\r\n"` → `None`); new: `uri_list_rejects_non_utf8` (`b"file:///a\xff\r\n"` → `None`), `uri_list_encode_crlf` (`[file:///a, file:///b%20c]` → `b"file:///a\r\nfile:///b%20c\r\n"`, and `decode(encode(t)) == Some(t)`), `registry_known_formats` (`known` of `[application/x-gtk-local-dnd, text/plain;charset=utf-8, text/uri-list]` → `[text/uri-list]`; of `[text/plain]` → `[]`; `get("text/uri-list")` is `Some` with that `mime`; `get("text/plain")` is `None`; `mimes()` → `[text/uri-list]`).

### dnd core (`crates/desktop/src/dnd/machine.rs`, new)

A submodule of `dnd.rs` (`mod machine;` in `dnd.rs`, file in `crates/desktop/src/dnd/`; `dnd.rs` is not moved). Module comment: the dnd core of RUST.md "Layers": raw data-device input in, `DndEvent`s out; it holds the format registry and the drag state, and touches no Wayland object and no file.

- Its only Wayland import is the value type `DndAction` (`smithay_client_toolkit::reexports::client::protocol::wl_data_device_manager::DndAction`), so the tests need no compositor.
- `#[derive(Debug, PartialEq)] pub enum DndEvent`:
  - `Enter { formats: Vec<&'static str>, actions: DndAction, pos: (i32, i32) }`: `formats` = `Registry::known` of the offer (empty for a rejected offer), `actions` = the source actions;
  - `Leave`: a leave without a drop;
  - `Drop { transfer: Transfer, action: DndAction, pos: (i32, i32) }`: after the read of the accepted format; `action` = the last selected action;
  - `SourceDropped { action: DndAction }`, `SourceFinished { action: DndAction }`, `SourceCancelled`: the outgoing drag; `action` = the last source action.
  - No `Motion` until M3c needs its position (an unread field fails clippy `-D warnings`).
- `pub struct Dropped { mime: &'static str, action: DndAction, pos: (i32, i32) }`: an accepted drop whose data is still being read; the glue moves it into the pipe reader, so a new drag that enters during a slow read cannot mix with it.
- `pub struct Core { registry: Registry, incoming: Option<Incoming>, source_action: DndAction }` with `struct Incoming { format: Option<&'static str>, action: DndAction, pos: (i32, i32) }` and:
  - `pub fn new(registry: Registry) -> Core`; `pub fn registry(&self) -> &Registry`;
  - `pub fn enter(&mut self, mimes: &[String], source_actions: DndAction, pos: (i32, i32)) -> (Option<&'static str>, DndEvent)`: replaces `incoming` (action empty); returns the format to accept (`None`: reject) and the `Enter` event;
  - `pub fn selected_action(&mut self, action: DndAction) -> bool`: sets the incoming action; `true` only when there is an incoming drag and the action changed (for the `dnd action=` line);
  - `pub fn leave(&mut self) -> Option<DndEvent>`: takes `incoming`; `Some(Leave)` when there was one (a leave after a drop finds none);
  - `pub fn drop(&mut self, pos: (i32, i32)) -> Option<Dropped>`: takes `incoming`; `Some` only when it had an accepted format;
  - `pub fn received(&self, dropped: Dropped, bytes: &[u8]) -> Option<DndEvent>`: `registry.get(mime)?.decode(bytes)` into `Drop` with the dropped action and position;
  - `pub fn source_action(&mut self, action: DndAction) -> bool`: `true` when it changed (for the `dnd source action=` line);
  - `pub fn source_dropped(&self) -> DndEvent`; `pub fn source_finished(&mut self) -> DndEvent` and `pub fn source_cancelled(&mut self) -> DndEvent`: both reset `source_action` to empty, so the next drag logs its first action again (today `start_drag` resets it).
- Unit tests first: `enter_accepts_known_format` (Nautilus' mimes `[application/x-gtk-local-dnd, text/plain;charset=utf-8, text/uri-list]`, `copy|move|ask`, `(10, 20)` → `(Some("text/uri-list"), Enter { formats: ["text/uri-list"], actions: copy|move|ask, pos: (10, 20) })`); `enter_rejects_unknown_formats` (`[text/plain]` → `(None, Enter { formats: [], … })`); `drop_decodes_accepted_format` (enter, `selected_action(Copy)`, `drop((640, 360))` → `Some`, then `leave()` → `None`, then `received(dropped, b"file:///a\r\nfile:///b\r\n")` → `Drop { transfer: Transfer { uris: [file:///a, file:///b] }, action: Copy, pos: (640, 360) }`); `leave_without_drop` (enter, `leave()` → `Some(Leave)`, `leave()` again → `None`); `drop_without_accepted_format` (`drop` with no enter → `None`; rejected enter then `drop` → `None`); `received_undecodable_body` (`b"# only\r\n"` and `b"\xff"` → `None`); `selected_action_changes_only` (no enter: `Copy` → `false`; enter: `Copy` → `true`, `Copy` → `false`, `Move` → `true`; a new enter: `Move` → `true`); `source_events` (`source_action(Copy)` → `true`, again → `false`; `source_dropped()` → `SourceDropped { action: Copy }`; `source_finished()` → `SourceFinished { action: Copy }`; `source_action(Copy)` → `true` again; `source_cancelled()` → `SourceCancelled`; then `source_action(Copy)` → `true`).

### Wayland glue (`crates/desktop/src/dnd.rs`)

- `Dnd` gets `core: machine::Core` (`Core::new(Registry::default())` in `bind`); the fields `action` and `source_action` go; `source` becomes `Option<(DragSource, Transfer)>`. `uri_list`, `has_uri_list` and `URI_LIST` go (the format lives only in `fileops`). The module comment names the three layers: this file is the Wayland side (seat, pointers, keyboards, data device), `machine.rs` the core, `State::dnd_event` the desktop handler.
- `enter`: print `dnd enter mimes=<all offered> source_actions=<…>` (unchanged); `core.enter(mimes, offer.source_actions, (x.round() as i32, y.round() as i32))`; with a format: `accept_mime_type(serial, Some(format))` and `set_actions(Copy | Move, Copy)` (unchanged); without: accept `None`, empty actions and print `dnd reject` (unchanged); then `self.dnd_event(event)`.
- `leave`: print `dnd leave` when SCTK has no offer (unchanged); then `core.leave()`, and its event to `dnd_event`.
- `selected_action`: print `dnd action=<…>` when `core.selected_action` returns `true`.
- `drop_performed`: print `dnd drop x=… y=…` (unchanged); `core.drop(pos)`; `None` → return (today's `!has_uri_list` return); `Some(dropped)` → `offer.receive(dropped.mime)` and the same calloop pipe reader, which keeps `Option<Dropped>` and at EOF calls `state.dnd().core.received(dropped, &bytes)`: `Some(event)` → `state.dnd_event(event)`, `reader.finish()`, print `dnd finished`, destroy; `None` → `dnd error undecodable mime=<mime>` (stderr) and destroy without `finish`. Read errors stay as today.
- `start_drag`: `create_drag_and_drop_source(qh, self.core.registry().mimes(), DndAction::Copy)`; the source keeps `Transfer { uris: vec![press.uri] }`; `dnd source start uri=<uri>` unchanged.
- `send_request`: `registry.get(&mime)` → `encode(transfer)` → the same blocking `write_all` (its `shortcut:` comment stays; M3d replaces it); an unknown MIME writes nothing and closes the pipe. `dnd source send mime=…` unchanged.
- `action`: print `dnd source action=<…>` when `core.source_action` returns `true`.
- `dnd_dropped`: print `dnd source dropped` (unchanged), then `dnd_event(core.source_dropped())`. `dnd_finished`: print `dnd source finished` (unchanged), clear `source`, then `dnd_event(core.source_finished())`. `cancelled` of the current source: print `dnd source cancelled` (unchanged), clear `source`, then `dnd_event(core.source_cancelled())` (the Sway 1.12 `cancelled` after `dnd_finished` still gives nothing).

### Desktop handler (`State::dnd_event` in `dnd.rs`)

- `fn dnd_event(&mut self, event: DndEvent)` prints one line per event, with `actions()` for actions:
  - `dnd event enter formats=<a,b|none> source_actions=<…> x=<x> y=<y>`;
  - `dnd event leave`;
  - `dnd event drop action=<…> x=<x> y=<y> uris=<n>`, then `dnd uri=<uri>` per URI (moved here from the pipe reader);
  - `dnd event source-dropped action=<…>`, `dnd event source-finished action=<…>`, `dnd event source-cancelled`.
- No file operation (M3b). M3b moves the handler into its own module when it grows.

### Smoke test (`bin/smoke`)

- `expect_dnd <n> <line>...`: the `^dnd ` lines of the run log after line `<n>` are exactly the given lines, in order.
- "Accepted drop": take `mark` before the client; after `after "$mark" '^dnd finished$'`, `expect_dnd "$mark"` with `dnd enter mimes=text/uri-list,text/plain;charset=utf-8 source_actions=copy,move`, `dnd event enter formats=text/uri-list source_actions=copy,move x=640 y=360`, `dnd action=copy`, `dnd drop x=640 y=360`, `dnd event drop action=copy x=640 y=360 uris=2`, `dnd uri=file://$tmp/drop%20one.txt`, `dnd uri=file://$tmp/two.txt`, `dnd finished`. Print `smoke: dnd drop events ok`.
- "Rejected drop": `mark` before the client; after `after "$mark" '^dnd event leave$'`, `expect_dnd "$mark"` with `dnd enter mimes=text/plain source_actions=copy,move`, `dnd reject`, `dnd event enter formats=none source_actions=copy,move x=640 y=360`, `dnd leave`, `dnd event leave`. Print `smoke: dnd reject events ok`.
- "Outgoing drag" (from `icon file.txt`): `mark` before the client; after `after "$mark" '^dnd event source-finished action=copy$'`, `expect_dnd "$mark"` with `dnd source start uri=$icon_uri`, `dnd source action=copy`, `dnd source dropped`, `dnd event source-dropped action=copy`, `dnd source send mime=text/uri-list`, `dnd source finished`, `dnd event source-finished action=copy`. Print `smoke: dnd source events ok`.
- All existing checks of these blocks, of the band drag and of the label drag stay as they are.

### Facts already settled

- Baseline (this brief's run of `bin/smoke` before any change): exit 0, every M2e `… ok` line, `rss_kb=14216`. Tests: `dotdesktop` 60, `fileops` 60. This slice moves 5 tests from `dotdesktop` to `fileops` and adds 8 to `dotdesktop` (→ 63) and 3 to `fileops` (→ 68).
- Order of the `dnd` lines in that run: accepted drop `dnd enter mimes=…`, `dnd action=copy`, `dnd drop x=640 y=360`, two `dnd uri=`, `dnd finished` (no `dnd leave` after the drop); rejected drop `dnd enter mimes=text/plain …`, `dnd reject`, `dnd leave`; each outgoing drag `dnd source start`, `dnd source action=copy`, `dnd source dropped`, `dnd source send mime=text/uri-list`, `dnd source finished`. The desktop gets no `enter` for its own outgoing drags in the smoke.
- The send client moves the pointer straight to the target (`move_to(target)` after the drag starts on its own surface), so `enter` arrives at `(640, 360)` on the full-output layer surface, the same as the drop position.
- Nautilus 51.2 as a drop target asks for `text/uri-list` 3 – 4 times while it hovers and closes some pipes early (M0c Outcome); `send_request` handles each request on its own, as today.
- SCTK 0.21: `DragOffer` has `serial`, `x`, `y`, `source_actions` and `with_mime_types(|&[String]| …)`; `selected_action` runs with the offer's mutex held (it must not touch the offer); `create_drag_and_drop_source` takes any `IntoIterator` of `ToString`.
- No new crate: no URL crate (URIs stay `String`).

Find out by running:

- `rss_kb` after the smoke (expected near 14216).

## Decisions

- M3 is cut into M3a – M3e as in Slicing (approved by delegation (user AFK): one slice per plan item in dependency order; the user's Nautilus gate in M3e, the first slice where both directions do file operations).
- The dnd core is a pure state machine in `crates/desktop/src/dnd/machine.rs` that returns the decisions (format to accept, events) and leaves the Wayland requests to the glue in `dnd.rs` (approved by delegation (user AFK): RUST.md "Testing" asks for core tests without a compositor; the submodule path avoids moving `dnd.rs`; the name `machine` avoids a module named `core`, which clashes with the `core` crate in paths).
- The transfer formats are one file, `crates/fileops/src/transfer.rs`, not the `transfer/` folder of RUST.md "Workspace layout" (approved by delegation (user AFK): one format so far; M4 splits it when the GNOME clipboard format comes).
- `DndEvent` differs from the RUST.md sketch: positions `(i32, i32)` rounded as the `dnd drop` line does today, actions as SCTK's `DndAction`, URIs as `String`, no `Motion` until M3c and no `Transfer::intent` until M4 (approved by delegation (user AFK): values in the form the platform gives; no unread fields or unused variants; RUST.md is updated to match).
- A rejected offer still gives an `Enter` event with empty `formats`, and a leave after a drop gives no `Leave` (approved by delegation (user AFK): a handler sees every drag; the drop already ended it).
- An undecodable body (non-UTF-8, or no URI) gives no `Drop`, a `dnd error undecodable` line and no `finish` (approved by delegation (user AFK): M2e printed `dnd finished` with no `dnd uri=` lines for an empty list; with file operations in M3b an empty or broken transfer must not count as a done drop; the source then sees `cancelled`).
- The existing `dnd …` lines stay unchanged; the handler adds `dnd event …` lines and prints the `dnd uri=` lines (approved by delegation (user AFK): the smoke and the M0c hand-check steps depend on the old lines; the new lines prove the flow through `DndEvent`).
- Accepted actions stay `copy|move` with `copy` preferred for drops, and `copy` only for outgoing drags; the blocking source write stays (approved by delegation (user AFK): behaviour changes belong to M3b and M3d).
- The M0c, M1 and M2 follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. The smoke runs only in its own headless Sway; every desktop start keeps `-u XDG_STATE_HOME` and `HOME="$tmp/home"`; the dropped URIs point into `$tmp` and are only logged, never opened or copied; the clients run in the foreground under `timeout`, so `cleanup` kills only stored PIDs. Unit tests are pure (no files, no compositor). No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no new crate; no commits (reserved for the user).

## Reference

- [RFC 2483](https://www.rfc-editor.org/rfc/rfc2483) section 5: `text/uri-list` (CRLF line ends, `#` comment lines).
- [wayland.app `wl_data_device`, `wl_data_offer`, `wl_data_source`](https://wayland.app/protocols/wayland#wl_data_device): enter, leave, drop, `accept`, `set_actions`, `finish`, `action`, `dnd_drop_performed`, `dnd_finished`, `cancelled`.
- [docs/plans/RUST.md](../plans/RUST.md): "Drag and drop design" ("Layers", "Hooks: `DndEvent`", "Adapters: transfer formats"), "Workspace layout", "Testing".
- The M2e behaviour of `bin/smoke` (the baseline run above) is the oracle for every unchanged `dnd` line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 63 (60 − the five moved `uri_list_*` tests + `enter_accepts_known_format`, `enter_rejects_unknown_formats`, `drop_decodes_accepted_format`, `leave_without_drop`, `drop_without_accepted_format`, `received_undecodable_body`, `selected_action_changes_only`, `source_events`); `fileops` 68 (60 + the five `uri_list_*` tests + `uri_list_rejects_non_utf8`, `uri_list_encode_crlf`, `registry_known_formats`).
2. No new crate — Check: `git diff Cargo.lock | grep '^+name = '`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Layers — Check: `rg -n 'fn uri_list|URI_LIST|has_uri_list' crates/desktop/src`; `rg -n 'smithay_client_toolkit|wayland|std::fs|std::process' crates/desktop/src/dnd/machine.rs`. Pass: the first finds nothing (the format code is only in `fileops`); the second finds exactly one line, the `DndAction` `use`.
4. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the baseline run (system theme, label pixel, the four `select … ok`, the four `band … ok`, the three `watch … ok`, the four `open … ok`, the four `keys … ok`, the five `rename … ok`, the four `positions … ok`) and all existing checks of the drop, reject, outgoing and label-drag blocks pass.
5. `DndEvent` lines — Check: the same `bin/smoke` run. Pass: `smoke: dnd drop events ok`, `smoke: dnd reject events ok` and `smoke: dnd source events ok`, each with exactly the `dnd` lines of Scope ("Smoke test") in that order; `smoke: ok`.
6. Stable and skip paths — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 3 exit 0, each with the three `dnd … events ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`.
7. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop` before and after the runs. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the third gives 3; the `ls` result is the same before and after.
8. Records — this brief's Outcome (the `dnd event` lines, `rss_kb`, differences from Scope); RUST.md: the "Hooks: `DndEvent`" and "Adapters: transfer formats" code blocks match the code (`(i32, i32)` positions, `DndAction`, `String` URIs, `Motion` from M3c, `intent` from M4), "Workspace layout" names `dnd/machine.rs` and `fileops/src/transfer.rs`; `docs/memory/coding-standards.md` "Toolchain": the `fileops` list names the transfer formats (`Transfer`, `TransferFormat`, `UriList`, `Registry`); in [desktop-plan.md](desktop-plan.md): the M3a row `done` with a link to this brief, the `Next:` line set to `M3b — drop files on the empty desktop`, and follow-up lines under M3 for this slice's limits (if any). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27.

1. Unit tests: `cargo test --workspace` exit 0; `dotdesktop` 63, `fileops` 68 (the five `uri_list_*` tests moved to `fileops::transfer`; the 8 core tests and the 3 new format tests pass).
2. No new crate: `git diff Cargo.lock | grep '^+name = '` and `git diff crates/*/Cargo.toml` are empty.
3. Layers: `rg -n 'fn uri_list|URI_LIST|has_uri_list' crates/desktop/src` finds nothing; the second `rg` finds one line, `machine.rs:5` (the `DndAction` `use`).
4. – 5. `bin/smoke` exit 0 with every baseline `… ok` line and all old drop, reject, outgoing and label-drag checks, plus `smoke: dnd drop events ok`, `smoke: dnd reject events ok`, `smoke: dnd source events ok` and `smoke: ok`. The `dnd event` lines are exactly as in Scope ("Smoke test"): `dnd event enter formats=text/uri-list source_actions=copy,move x=640 y=360`, `dnd event drop action=copy x=640 y=360 uris=2`, `dnd event enter formats=none source_actions=copy,move x=640 y=360`, `dnd event leave`, `dnd event source-dropped action=copy`, `dnd event source-finished action=copy`.
6. 3 more `bin/smoke` runs: exit 0 each, each with the three `dnd … events ok` lines. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`.
7. After the runs, `pgrep -af …` shows only the user's session (`sway`, `swaybg`, `swayidle`, uwsm, tmux) and the check's own shell; `rg -n 'swaymsg|pkill|killall' bin tests crates` finds nothing; `rg -n 'Desktop' bin tests` finds only `bin/smoke:168:[Desktop Entry]`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke` gives 3; `~/.local/state/dotdesktop` does not exist before or after.
8. RUST.md ("Hooks: `DndEvent`", "Adapters: transfer formats", "Workspace layout"), `coding-standards.md` "Toolchain" and `desktop-plan.md` (M3a `done`, `Next: M3b — drop files on the empty desktop`) updated. `bin/check` exit 0.

`rss_kb` (debug build): 14276, 14360, 14132, 14136, and 14252 in `bin/check` (baseline 14216).

Differences from Scope:

- `Incoming` has no `pos` field: nothing reads it until M3c's `Motion` (clippy `-D warnings` fails on an unread field); `drop` gets its own position. Approved by delegation (user AFK): the brief's own rule of no unread fields.
- `Dropped::mime` is `pub` (the glue calls `offer.receive(dropped.mime)` and prints it in `dnd error undecodable`); `action` and `pos` stay private.
- `enter` takes its position from the `enter` arguments `x`, `y` (the same values as `offer.x`, `offer.y`).

Follow-ups: none new; the blocking source write stays for M3d (its `shortcut:` comment is unchanged).

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
