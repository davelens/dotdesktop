# M0b goal: the desktop accepts a drop, logs its MIME types and actions and reads `text/uri-list`, proven by a test client drag in headless Sway

Second slice of milestone M0 (Spike) in [desktop-plan.md](desktop-plan.md). Predecessor: [M0a](desktop-m0a-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `background=SinglePixel`, `capability data_device=yes` on headless Sway 1.12, RSS 3636 kB). It builds on `crates/desktop/src/main.rs` (layer surface, calloop loop, `State`), `crates/desktop/src/platform.rs` (`Capabilities::data_device`) and `bin/smoke`. It implements the incoming half of RUST.md "Drag and drop design" ("What Wayland gives us") and the integration test of RUST.md "Testing" (virtual pointer test client). The dnd core state machine, `DndEvent` and `TransferFormat` are M3, not this slice.

## Slicing

- M0a (done): workspace, `bin/check`, platform detection, transparent layer surface, headless Sway smoke test.
- **M0b**: incoming drops. Data device logs MIME types and actions, reads `text/uri-list`. Test client drags onto the desktop.
- M0c: outgoing drag from one test icon subsurface, test client receives URIs, RSS recorded, user's Nautilus and niri hand check.

Slicing approved by the user with the plan.

## Scope

### Desktop: drop target (`crates/desktop/src/dnd.rs`, new)

- When `caps.data_device` is true: bind `DataDeviceManagerState` and `SeatState` (SCTK `data_device_manager`, `seat`), and get one `DataDevice` for each seat (`SeatHandler::new_seat` and the seats present at start). When it is false, bind neither; the M0a warning stays.
- `impl DataDeviceHandler for State`, `impl DataOfferHandler for State`, and the needed no-op `SeatHandler` methods (no keyboard: the `xkbcommon` feature stays off). Delegate macros in `main.rs` as M0a does. Get the offer with `data_device.data::<DataDeviceData>().drag_offer()`.
- `enter`: print `dnd enter mimes=<m1>,<m2>,... source_actions=<actions>` (MIME types in offer order; actions from `DragOffer::source_actions`). If the offer has `text/uri-list`: `accept_mime_type(serial, Some("text/uri-list"))` and `set_actions(COPY | MOVE, COPY)`. Else: `accept_mime_type(serial, None)`, `set_actions(empty, empty)` and print `dnd reject`.
- `selected_action`: print `dnd action=<action>` when the value changes.
- `leave` without a drop: print `dnd leave`.
- `drop_performed`: print `dnd drop x=<x> y=<y>` (surface coordinates rounded to integers). If the offer was accepted: `receive("text/uri-list")`, insert the `ReadPipe` into the calloop loop (it is a calloop `EventSource` with the `calloop` feature), append the bytes of one `read` per readiness, and at EOF: print `dnd uri=<uri>` for each URI, print `dnd finished`, then `finish()` and `destroy()` the offer, and remove the source. On a read error: print `dnd error <error>` to stderr and destroy the offer.
- `fn uri_list(text: &str) -> Vec<&str>`: split on `\n`, strip a trailing `\r`, skip empty lines and lines that start with `#` (RFC 2483). URIs stay raw: no percent-decoding, no file operations.
- `fn actions(DndAction) -> String`: `copy`, `move`, `ask` joined with `,` in that order; `none` when empty.

### Test client (`crates/desktop/examples/dnd_client.rs`, new)

- Usage: `dnd_client [--mime <type>] <x> <y> <uri>...`. It drags from its own surface to output position (`x`, `y`) and offers the URIs. Default MIME types, in this order: `text/uri-list`, `text/plain;charset=utf-8`. `--mime` offers only that one type.
- Setup: bind compositor, layer shell, seat, data device manager, single-pixel buffer, viewporter, and `zwlr_virtual_pointer_manager_v1` (`smithay_client_toolkit::reexports::protocols_wlr::virtual_pointer::v1::client`). A missing global: print `client: missing <global>` to stderr and exit 2. Create the virtual pointer on the client's seat first; get the `wl_pointer` when the seat reports the pointer capability.
- Source surface: layer `top`, anchors `top | left`, size 64×64, keyboard interactivity `none`, namespace `dnd_client`, an opaque single-pixel buffer scaled with the viewporter.
- Pointer extent for `motion_absolute`: the logical size of the first output (`OutputState`).
- Sequence, each step after the event that it needs, with `frame` after each virtual pointer request: after the first configure, `motion_absolute` to (32, 32) → on `wl_pointer.enter` on the source surface, `button` `BTN_LEFT` (0x110) pressed → on `wl_pointer.button` pressed, create the drag source with the MIME types, `set_actions(COPY | MOVE)`, `start_drag(origin = source surface, icon = None, serial)`, print `client drag started` → after a `wl_display.sync` done, `motion_absolute` to (`x`, `y`) → after the next `wl_display.sync` done, `button` released.
- Source events: `send_request`: write the URIs joined as `<uri>\r\n` to the pipe for every MIME type, print `client send mime=<type>`. `dnd_finished`: print `client finished`, exit 0. `cancelled`: print `client cancelled`, exit 1.

### Smoke test (`bin/smoke`)

- Build with `cargo build --quiet --examples` too; the client is `target/debug/examples/dnd_client`.
- In the run without `--probe`, after `configured` and before the RSS line:
  - Accepted drop: `timeout 10 "$client" 640 360 "file://$tmp/drop%20one.txt" "file://$tmp/two.txt"`. Assert client exit 0 and its stdout has `client finished`. Wait for `^dnd finished` in the desktop log, then assert these exact lines: `dnd enter mimes=text/uri-list,text/plain;charset=utf-8 source_actions=copy,move`, `dnd action=copy`, `dnd drop x=640 y=360`, `dnd uri=file://$tmp/drop%20one.txt`, `dnd uri=file://$tmp/two.txt`.
  - Rejected drop: `timeout 10 "$client" --mime text/plain 640 360 "file://$tmp/three.txt"`. Assert client exit 1 and `client cancelled`; the desktop log has `dnd enter mimes=text/plain source_actions=copy,move` and `dnd reject`, and no `dnd uri=file://$tmp/three.txt`.
  - Print the desktop's `dnd` lines with the prefix `smoke: run: `, as the probe lines are printed.
- No files are created: the URIs point into `$tmp` and the desktop only logs them.

### Facts already settled

- Sway 1.12 has `zwlr_virtual_pointer_manager_v1` (the binary contains `wlr_virtual_pointer_manager_v1_create`). `wayland-protocols-wlr` 0.3.12 is already in `Cargo.lock` through SCTK with its `client` feature, so the client needs no new crate.
- SCTK 0.21.1 (`src/data_device_manager/`): the `DragOffer` at `enter` already has `source_actions` (copied from the offer before it was a drag offer). `DataOfferHandler` callbacks only fire for drag offers, and they run with the offer's mutex held: do not call `with_mime_types` on that offer inside them (deadlock). `DragOffer::set_actions` and `DragSource::set_actions` only act on version ≥ 3; `DragSource::set_actions` must come before `start_drag`. Dropping a `DragSource` cancels the drag, so the client keeps it until `dnd_finished` or `cancelled`.
- The `seat` module needs `xkbcommon` only for the keyboard.

Find out by running: whether one `motion_absolute` jump from the source to the target gives the desktop `enter` (if not, add intermediate motions and record it), and whether Sway sends `cancelled` to the source after a release on a target that accepted no MIME type (expected from wlroots; if not, record the observed events and assert those).

## Decisions

- The test client is a Cargo example in `crates/desktop` (approved by delegation (user AFK): not installed with the binary, no new crate, and `cargo clippy --all-targets` covers it). M0c extends the same client to receive.
- No new crates: SCTK 0.21.1 and its re-exports cover the data device, the seat and the virtual pointer (approved by delegation (user AFK)). If the run needs one, do the provenance check of `project-conventions` and record it in the Outcome.
- The desktop accepts `copy` and `move` and prefers `copy`, and does no file operation on a drop (approved by delegation (user AFK): RUST.md says the dnd core does no file operations; the drop handlers and their copy or move choice are M3).
- URIs are logged raw. The `uri_list` parser in `dnd.rs` is spike code that `TransferFormat` in `fileops` replaces in M3 (approved by delegation (user AFK): `fileops` and URI decoding start in M1/M3).
- The `text/uri-list` bytes are read through a calloop source, not a blocking read (approved by delegation (user AFK): a slow or stuck source must not freeze the desktop).
- The rejected-drop case is in the smoke test, so that acceptance is proven to depend on `text/uri-list` (approved by delegation (user AFK)).
- Nautilus is not in this slice: the user's hand check of both directions is at the M0 gate in M0c (approved by the user with the plan).
- Safety scope: as in `docs/memory/safety.md`. The test client runs only inside the smoke test's headless Sway; no IPC to the user's session; only the stored PIDs are killed (the client runs in the foreground under `timeout`); no access to `~/Desktop`; no file writes outside `$tmp`; no commits (reserved for the user).

## Reference

- [docs/plans/RUST.md](../plans/RUST.md): "Drag and drop design" ("What Wayland gives us"), "Testing" (Integration).
- Core protocol [`wl_data_device`, `wl_data_offer`, `wl_data_source`, `wl_data_device_manager`](https://wayland.app/protocols/wayland#wl_data_device) (version 3 action negotiation).
- [wlr-virtual-pointer-unstable-v1](https://wayland.app/protocols/wlr-virtual-pointer-unstable-v1).
- [RFC 2483 section 5](https://www.rfc-editor.org/rfc/rfc2483#section-5): `text/uri-list` (CRLF line ends, `#` comment lines).
- SCTK 0.21.1 source in `$CARGO_HOME/registry/src/*/smithay-client-toolkit-0.21.1/src/data_device_manager/` and `src/seat/`.

## Acceptance checklist

1. Parser unit tests — Check: `cargo test -p dotdesktop dnd`. Pass: exit 0, with tests for `uri_list` on CRLF lines, LF lines, a `#` comment line, a missing final line end and empty input, and for `actions` on `copy,move` and `none`.
2. Accepted drop in headless Sway — Check: `bin/smoke`. Pass: exit 0; the client prints `client finished` and exits 0; the desktop log has the five exact lines of Scope ("Accepted drop") and `dnd finished`.
3. Rejected drop in headless Sway — Check: the same `bin/smoke` run. Pass: the client prints `client cancelled` and exits 1; the desktop log has `dnd enter mimes=text/plain source_actions=copy,move` and `dnd reject`, and no `dnd uri=` line for `three.txt`.
4. Smoke skip path — Check: `SWAY_BIN=/nonexistent bin/smoke`. Pass: exit 0 and stdout has `smoke: skip (sway not found)`.
5. No leftover processes — Check: `bin/smoke; pgrep -af 'tests/smoke/sway.conf|target/debug/dotdesktop|examples/dnd_client'`. Pass: `pgrep` finds nothing.
6. User session untouched — Check: `rg -n 'swaymsg|pkill|killall|Desktop' bin tests crates`. Pass: no `swaymsg` without `-s`, no `pkill`/`killall`, no `~/Desktop` path.
7. Records — this brief's Outcome (with the smoke's `dnd` lines and `rss_kb` value), the M0b row in [desktop-plan.md](desktop-plan.md) set to `done` with a link to this brief, and its `Next:` line set to `M0c — outgoing drag from one test icon subsurface, test client receives URIs, RSS recorded, user's Nautilus and niri hand check`. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: headless Sway 1.12, incoming drop accepted and rejected as specified.

Evidence per checklist item:

1. `cargo test -p dotdesktop dnd`: exit 0, 7 tests (`uri_list_crlf_lines`, `uri_list_lf_lines`, `uri_list_skips_comment_lines`, `uri_list_without_final_line_end`, `uri_list_empty_input`, `actions_copy_move`, `actions_none`).
2. `bin/smoke`: exit 0. The client printed `client send mime=text/uri-list`, `client finished` and exited 0. The desktop log has the five exact lines and `dnd finished` (asserted by the smoke). 8 more consecutive `bin/smoke` runs: all exit 0.
3. Same run: the client printed `client cancelled` and exited 1; the log has `dnd enter mimes=text/plain source_actions=copy,move` and `dnd reject`, and no `dnd uri=` line for `three.txt` (asserted by the smoke).
4. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`.
5. After `bin/smoke`, `pgrep -af 'tests/smoke/sway.conf|target/debug/dotdesktop|examples/dnd_client'` matched only the shell that ran it (its own command line has the pattern); `pgrep -a sway|dotdesktop|dnd_client` shows only the user's session `sway`, `swaybg`, `swayidle`. No leftovers.
6. `rg -n 'swaymsg|pkill|killall|Desktop' bin tests crates`: no matches (exit 1).
7. This Outcome, the plan row and `Next:` line, then `bin/check`: exit 0 (fmt, clippy `-D warnings`, 21 tests, smoke).

The smoke's `dnd` lines (`$tmp` was `/tmp/tmp.KfRSS3EZc5`):

```
smoke: run: dnd enter mimes=text/uri-list,text/plain;charset=utf-8 source_actions=copy,move
smoke: run: dnd action=copy
smoke: run: dnd drop x=640 y=360
smoke: run: dnd uri=file:///tmp/tmp.KfRSS3EZc5/drop%20one.txt
smoke: run: dnd uri=file:///tmp/tmp.KfRSS3EZc5/two.txt
smoke: run: dnd finished
smoke: run: dnd enter mimes=text/plain source_actions=copy,move
smoke: run: dnd reject
smoke: run: dnd leave
```

RSS: `smoke: rss_kb=3960` after two drops (M0a: 3636 kB with no seat or data device bound). Values seen across runs: 3860–3960 kB.

Found by running:

- One `motion_absolute` jump from the source to (640, 360) gives the desktop `enter`. No intermediate motions.
- Sway sends `cancelled` to the source after a release on a target that accepted no MIME type, as expected.
- Sway 1.12 also sends `cancelled` after `dnd_finished` (when the desktop destroys the finished offer). The client ignores `cancelled` after it has an exit status.

Differences from Scope (approved by delegation (user AFK)):

- The client releases the button after the source's first `wl_data_source.target` event that follows the motion to the target, then a `wl_display.sync` done, not after a sync done alone. Reason: a sync only proves that Sway processed the client's requests, not that the desktop answered `enter`; with a sync alone the release came before the desktop's `accept`, and the accepted drop was cancelled (observed: `dnd enter` then `dnd leave`, `client cancelled`).
- The client sends the first `motion_absolute` when it has the first configure, the `wl_pointer` and the first output's logical size (the size was not known at the first configure in the first run: `client: no output size`).
- The client sets the source actions only through `create_drag_and_drop_source(…, COPY | MOVE)`. SCTK 0.21.1 `DragSource::set_actions` sends `set_actions` a second time without a version check, and the protocol allows it only once.
- `main.rs` replaces `registry_handlers![OutputState]` with a hand-written `runtime_add_global`/`runtime_remove_global` that forwards to `SeatState` only when the data device is bound, so that a late `wl_seat` does not need a `SeatState` that does not exist.
- `remove_seat` drops that seat's `DataDevice` (the brief listed no-op `SeatHandler` methods; dropping the device releases it).

No new crates. No files created outside `$tmp`; no commits.

Follow-ups: M0c extends `dnd_client` to receive. The hand check with Nautilus and niri is at the M0 gate in M0c.
