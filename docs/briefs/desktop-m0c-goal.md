# M0c goal: the desktop drags `text/uri-list` out of one test icon subsurface, proven by a receiving test client in headless Sway, with RSS recorded and the user's Nautilus check on Sway and nested niri

Third and last slice of milestone M0 (Spike) in [desktop-plan.md](desktop-plan.md). Predecessor: [M0b](desktop-m0b-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, accepted and rejected drops in headless Sway 1.12, `rss_kb=3960` after two drops). It builds on `crates/desktop/src/main.rs` (`State`, layer surface, `transparent_shm_buffer`), `crates/desktop/src/dnd.rs` (`Dnd`, `SeatHandler`, `actions`), `crates/desktop/examples/dnd_client.rs` (virtual pointer drag source) and `bin/smoke`. It implements the outgoing half of RUST.md "Drag and drop design" ("What Wayland gives us"), item 3 of RUST.md "Memory design" (one icon is one `wl_subsurface` with its own small buffer) and the rest of RUST.md "Milestones" item 0 (drag one test icon into Nautilus, measure RSS, repeat on nested niri). The dnd core, `DndEvent` (`SourceDropped`, `SourceFinished`, `SourceCancelled`) and `TransferFormat` are M3, not this slice.

## Slicing

- M0a (done): workspace, `bin/check`, platform detection, transparent layer surface, headless Sway smoke test.
- M0b (done): incoming drops. Data device logs MIME types and actions, reads `text/uri-list`. Test client drags onto the desktop.
- **M0c**: outgoing drag from one test icon subsurface, test client receives URIs, RSS recorded, user's Nautilus and niri hand check.

Slicing approved by the user with the plan. M1 (icon grid) is cut into slices after this slice, by the next `/goal-next-slice`.

## Scope

### Desktop: test icon (`crates/desktop/src/icon.rs`, new)

- Argument `--icon <uri>`, next to `--probe`. Without it there is no icon and no outgoing drag; the M0b behaviour is unchanged.
- `TestIcon` holds the icon `wl_surface`, its `wl_subsurface`, its `wl_buffer` and the URI. It is created in `main` after the layer surface: `SubcompositorState::bind(compositor_state.wl_compositor().clone(), &globals, &qh)`, `create_subsurface(layer.wl_surface().clone(), &qh)`, `set_position(96, 96)`, attach a 64×64 opaque buffer, `damage_buffer`, commit the icon surface. The subsurface stays in sync mode, so the layer surface's first commit in `configure` shows it.
- Buffer: a 64×64 `wl_shm` ARGB8888 buffer filled with `0xFF3584E4` (16 KB). Change `transparent_shm_buffer` into `solid_shm_buffer(shm, w, h, argb, qh)` that fills the pool through `RawPool::mmap()`; the background calls it with `0`. The `wl_shm` path works on each compositor, and it is the buffer type that the M1 icons draw into with tiny-skia.
- Print `icon x=96 y=96 size=64 uri=<uri>` after the icon is created.
- `TestIcon` is spike code. The M1 icon grid replaces it.

### Desktop: drag source (`crates/desktop/src/dnd.rs`)

- Pointer: in `SeatHandler::new_capability` for `Capability::Pointer`, `seat_state.get_pointer(qh, &seat)` and keep it in `Dnd::pointers`. In `remove_capability` for the pointer, and in `remove_seat`, release and remove the pointers of that seat (`PointerData::seat()`). No cursor image is set.
- `impl PointerHandler for State`: on `PointerEventKind::Press { button: BTN_LEFT (0x110), serial, .. }` with `event.surface` equal to the test icon surface, and no drag source active: `create_drag_and_drop_source(qh, ["text/uri-list"], DndAction::Copy)`, `start_drag(device, icon surface, None, serial)` with the `DataDevice` of the pointer's seat, keep the `DragSource` in `Dnd::source`, print `dnd source start uri=<uri>`. Other events: no action.
- `impl DataSourceHandler for State`:
  - `send_request`: write `<uri>\r\n` to the pipe, then drop it; print `dnd source send mime=<mime>`. A write error: print `dnd source error <error>` to stderr.
  - `action`: print `dnd source action=<action>` (through `actions`) when the value changes.
  - `dnd_dropped`: print `dnd source dropped`.
  - `dnd_finished`: print `dnd source finished`, then drop the `DragSource`.
  - `cancelled`: when the event's `wl_data_source` is the active source (`source.inner() == wl_data_source`): print `dnd source cancelled` and drop it. Else ignore (Sway 1.12 sends `cancelled` after `dnd_finished`, see M0b Outcome).
  - `accept_mime`: no action.
- Delegate macros in `main.rs` as M0b does (`delegate_dispatch2!` already covers `wl_subsurface`, `wl_subcompositor` and `wl_pointer`).

### Test client: receive mode (`crates/desktop/examples/dnd_client.rs`)

- Usage adds `dnd_client --receive <x> <y>`: press at output position (`x`, `y`) (on the desktop's icon), drag to the client's own surface, release there, and read the URIs. The send mode of M0b is unchanged. Same globals, same 64×64 surface at the top left.
- Sequence, each step after the event that it needs, with `frame` after each virtual pointer request: when the first configure, the `wl_pointer` and the output size are known, `motion_absolute` to (`x`, `y`) → after a `wl_display.sync` done, `button` `BTN_LEFT` pressed → after the next sync done, `motion_absolute` to (32, 32) and a sync. On each sync done before a drag `enter` on the client surface: sleep 20 ms, send `motion_absolute` to (32, 32) and (33, 32) by turns, sync again. After 100 tries without `enter`: print `client: no drag enter` to stderr, exit 1. The retries are necessary because the desktop starts the drag after the press, and the client cannot see when.
- `DataDeviceHandler::enter` on the client surface with a drag offer: print `client enter mimes=<m1>,... source_actions=<actions>` (same format as the desktop's `actions`). If the offer has `text/uri-list`: `accept_mime_type(serial, Some("text/uri-list"))`, `set_actions(COPY, COPY)`, then `button` released. Else: print `client: no text/uri-list` to stderr, `button` released, exit 1. The accept is sent before the release on the same connection, so Sway has it first.
- `drop_performed`: `receive("text/uri-list")`, `conn.flush()`, read the pipe to EOF (blocking; a test client), print `client uri=<uri>` for each non-empty line that does not start with `#`, then `finish()` and `destroy()` the offer, print `client received`, exit 0. A read error: print `client: read error <error>` to stderr, exit 1.
- `leave` and `motion`: no action.

### Smoke test (`bin/smoke`)

- Start the desktop with `--icon "file://$tmp/icon%20file.txt"` and assert the line `icon x=96 y=96 size=64 uri=file://$tmp/icon%20file.txt`.
- After the rejected drop and before the `dnd` line print:
  - Outgoing drag: `timeout 10 "$client" --receive 128 128 >"$tmp/client3.log" 2>&1`. Assert exit 0 and these exact client lines: `client enter mimes=text/uri-list source_actions=copy`, `client uri=file://$tmp/icon%20file.txt`, `client received`. Wait for `^dnd source finished` in the desktop log, then assert these exact lines: `dnd source start uri=file://$tmp/icon%20file.txt`, `dnd source send mime=text/uri-list`, `dnd source action=copy`, `dnd source dropped`, `dnd source finished`; and no `dnd source cancelled`.
  - Print the client's lines with the prefix `smoke: client: `.
- The M0b assertions stay. The icon at (96, 96)–(160, 160) does not overlap the client surface (0–64) or the drop point (640, 360).
- No files are created: the icon URI points into `$tmp` and nobody opens it.

### Hand check (the user, at the M0 gate)

The run does not start the desktop, Nautilus or niri in the user's session. It writes these steps into the `Blocked:` line of the Outcome and stops; the user does them and reports the terminal lines.

1. Setup: `cargo build`, `mkdir -p /tmp/dotdesktop-check/target && echo check > /tmp/dotdesktop-check/icon.txt`.
2. Sway, on an empty workspace: `target/debug/dotdesktop --icon file:///tmp/dotdesktop-check/icon.txt`. Open `nautilus /tmp/dotdesktop-check` and float it (`floating toggle`) away from the blue square at the top left.
   - Nautilus → desktop: drag `icon.txt` from Nautilus to an empty desktop area. Expected in the terminal: `dnd enter mimes=… source_actions=…`, `dnd uri=file:///tmp/dotdesktop-check/icon.txt`, `dnd finished`.
   - Desktop → Nautilus: drag the blue square into the Nautilus window, into the `target` folder. Expected: `target/icon.txt` exists, and the terminal has `dnd source send mime=text/uri-list` and `dnd source finished`. No drag image is shown (`icon = None`).
3. Nested niri: `niri -- sh -c 'target/debug/dotdesktop --icon file:///tmp/dotdesktop-check/icon.txt & dbus-run-session -- nautilus /tmp/dotdesktop-check'` (no `--session`; `dbus-run-session` keeps the Sway session's Nautilus instance from opening the window). Repeat both drags of step 2 (remove `target/icon.txt` first).
4. Report the full `dnd …` terminal lines of each compositor, and whether `target/icon.txt` appeared.

### Facts already settled

- SCTK 0.21.1 `subcompositor.rs`: `SubcompositorState::bind(WlCompositor, &GlobalList, &QueueHandle)` and `create_subsurface(parent, qh) -> (WlSubsurface, WlSurface)`; its `Dispatch2` impls are covered by `delegate_dispatch2!`. `wl_subcompositor` is already a required global in `platform.rs`.
- SCTK 0.21.1 `seat/pointer/mod.rs`: `PointerEventKind::Press { time, button, serial }`; `PointerData::seat()` gives the seat of a `wl_pointer`. `get_pointer` does not need `xkbcommon`.
- SCTK 0.21.1 `data_source.rs`: dropping a `DragSource` destroys the `wl_data_source`. `DragSource::set_actions` sends `set_actions` twice, so the actions are set only through `create_drag_and_drop_source` (M0b Outcome).
- A pointer over a subsurface gets `wl_pointer.enter` with the subsurface's own `wl_surface` (core protocol).
- Rust's runtime ignores `SIGPIPE`: a write to a closed pipe returns `EPIPE`.
- Installed: Nautilus 51.2-1, niri 26.04-2, Sway 1.12-4 (`pacman -Q`). Hyprland is not installed (plan decision). `niri [-c <config>] [-- <command>...]` runs a command at startup; `--session` is only for a main session.

Find out by running: whether the first `motion_absolute` after the press sync already gives the client `enter` (record the retries seen), and whether the desktop's own data device logs a `dnd enter` for its own drag (allowed; record it).

## Decisions

- The outgoing drag offers only `text/uri-list` and only `copy` (approved by delegation (user AFK): RUST.md milestone 0 says "as `text/uri-list`"; without `move` the hand check cannot move or delete the user's test file, and the desktop has no refresh after a move until M3).
- The drag starts on the press, with no drag threshold and no drag image (approved by delegation (user AFK): spike code; the threshold is M2 interaction, the drag image M3).
- The test icon is a solid 64×64 `wl_shm` subsurface at (96, 96) from `--icon <uri>`, not a file from a desktop folder (approved by delegation (user AFK): the desktop folder, MIME types and icon theme are M1 `fileops`).
- The desktop writes the `text/uri-list` body directly in `send_request` (approved by delegation (user AFK): one URI is far below the pipe buffer). Mark it in the code with `shortcut: blocking write, move to a calloop source when M3 sends many URIs`.
- No cursor image is set on the desktop (approved by delegation (user AFK): cursor shape is M2).
- No new unit tests: the new code is protocol glue that only the smoke test can drive; `actions` is already tested (approved by delegation (user AFK)).
- No new crates (approved by delegation (user AFK)). If the run needs one, do the provenance check of `project-conventions` and record it in the Outcome.
- The Nautilus and niri check is done by the user, and the slice blocks until the user reports it (approved by the user with the plan).
- Safety scope: as in `docs/memory/safety.md`. The client runs only inside the smoke test's headless Sway; no IPC to the user's session; only the stored PIDs are killed (the clients run in the foreground under `timeout`); no access to `~/Desktop`; no file writes outside `$tmp`; the run does not start the desktop, Nautilus or niri in the user's session; no commits (reserved for the user).

## Reference

- [docs/plans/RUST.md](../plans/RUST.md): "Drag and drop design" ("What Wayland gives us"), "Memory design", "Testing" (Integration), "Milestones" item 0.
- Core protocol [`wl_data_source`, `wl_data_device.start_drag`, `wl_data_offer`](https://wayland.app/protocols/wayland#wl_data_device) (version 3 action negotiation) and [`wl_subsurface`](https://wayland.app/protocols/wayland#wl_subsurface).
- [wlr-virtual-pointer-unstable-v1](https://wayland.app/protocols/wlr-virtual-pointer-unstable-v1).
- [RFC 2483 section 5](https://www.rfc-editor.org/rfc/rfc2483#section-5): `text/uri-list`.
- SCTK 0.21.1 source in `$CARGO_HOME/registry/src/*/smithay-client-toolkit-0.21.1/src/` (`subcompositor.rs`, `seat/pointer/`, `data_device_manager/`).
- Real peers: Nautilus 51.2 and niri 26.04 (Arch packages `nautilus`, `niri`).

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0, at least the 21 tests of M0b.
2. Outgoing drag in headless Sway — Check: `bin/smoke`. Pass: exit 0; the `icon x=96 y=96 size=64 uri=…` line; the client exits 0 with the three exact client lines of Scope ("Outgoing drag"); the desktop log has the five exact `dnd source` lines and no `dnd source cancelled`.
3. M0b drops still pass — Check: the same `bin/smoke` run. Pass: the accepted and rejected drop assertions of M0b pass.
4. Stable — Check: 5 more consecutive `bin/smoke` runs. Pass: all exit 0.
5. Smoke skip path — Check: `SWAY_BIN=/nonexistent bin/smoke`. Pass: exit 0 and stdout has `smoke: skip (sway not found)`.
6. No leftover processes — Check: `bin/smoke; pgrep -a 'sway|dotdesktop|dnd_client'`. Pass: only the user's session processes (`sway`, `swaybg`, `swayidle`), none started by the smoke.
7. User session untouched — Check: `rg -n 'swaymsg|pkill|killall|Desktop' bin tests crates`. Pass: no `swaymsg` without `-s`, no `pkill`/`killall`, no `~/Desktop` path.
8. Hand check — Check: the user does the steps of Scope ("Hand check") and reports the terminal lines. Pass: on Sway and on nested niri, a Nautilus drop logs `dnd uri=file:///tmp/dotdesktop-check/icon.txt` and `dnd finished`, and the icon drag puts `icon.txt` into `target` with `dnd source finished`. Until the user reports it: write `Blocked: waiting for the user's hand check` with the steps and the evidence of items 1–7 in the Outcome, and stop.
9. Records — this brief's Outcome (smoke `dnd`/client lines, `rss_kb`, the user's Nautilus `dnd enter` line on each compositor); RUST.md "What Wayland gives us": replace the "Not verified" bullet with the observed Nautilus 51.2 MIME list and actions; in [desktop-plan.md](desktop-plan.md) the M0c row set to `done` with a link to this brief, M0 set to `(done)` with a link to this brief's evidence and its RSS, and the `Next:` line set to `M1 — icon grid (cut into slices first)`. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: all 9 checklist items pass. Items 1–7 by the checks below; item 8 by the user's hand check on Sway 1.12 and nested niri 26.04 (Nautilus 51.2 in both directions; the icon drag put `icon.txt` into `target` on both compositors); item 9: this Outcome, the RUST.md "What Wayland gives us" bullet, the plan (M0c `done`, M0 `(done)`, `Next: M1`), then `bin/check` exit 0.

Hand check on Sway (user report, 2026-12-27):

- Nautilus → desktop, 3 drops, each `dnd uri=file:///tmp/dotdesktop-check/icon.txt` and `dnd finished`. Nautilus 51.2 offers `dnd enter mimes=application/x-gtk-local-dnd,text/plain;charset=utf-8,text/uri-list,application/vnd.portal.filetransfer,application/vnd.portal.files source_actions=copy,move,ask`.
- Desktop → Nautilus, 2 drags: `dnd source action` alternates between `copy` and `none` while the pointer moves over Nautilus; Nautilus asks for `text/uri-list` 3–4 times while it hovers and closes one pipe early (`dnd source error Broken pipe (os error 32)`); then `dnd source dropped`, `dnd source finished`, no `dnd source cancelled`.
- 3 more drags from the icon were released on the desktop itself: the desktop accepts its own drag (`dnd drop`, `dnd uri=`, `dnd finished`, `dnd source finished`). Each drag gives a `dnd enter` on the desktop first, because the press is on the desktop's own surface. M3 must handle a drop of a desktop icon on the desktop.
- `target/icon.txt` appeared (user report).

Hand check on nested niri 26.04 (user report, 2026-12-27; log through `>/tmp/dotdesktop-niri.log`, because niri does not pass the output of the commands that it starts):

- `capability single_pixel_buffer=no`, `background=TinyShm`: the 1×1 `wl_shm` fallback works on a real compositor.
- Nautilus → desktop: `dnd enter mimes=application/x-gtk-local-dnd,text/plain;charset=utf-8,text/uri-list source_actions=copy,move,ask` (no portal types: `dbus-run-session` has no portal), `dnd uri=file:///tmp/dotdesktop-check/icon.txt`, `dnd finished`.
- Desktop → Nautilus: `dnd source send mime=text/uri-list`, `dnd source action=copy`, `dnd source dropped`, `dnd source finished`. `target/icon.txt` appeared (the user removed it after the check).
- Follow-up (bug): the log says `compositor=sway`. `Compositor::detect` checks `SWAYSOCK` first, and the nested niri inherits it from the outer Sway. Possible fix: trust `NIRI_SOCKET` first when its file name contains `.<WAYLAND_DISPLAY>.` (niri names it `niri.<display>.<pid>.sock`).
- Follow-up: when niri quits, the desktop exits with `Error: OtherError(IoError(… BrokenPipe …))`. The connection loss is expected; the message can be cleaner.

Evidence (items 1–7):

1. `cargo test --workspace`: exit 0, 21 passed (no new unit tests, as decided).
2. `bin/smoke`: exit 0. Desktop log has `icon x=96 y=96 size=64 uri=file://$tmp/icon%20file.txt`. Client (`--receive 128 128`), exit 0:
   ```
   client: drag enter after 2 motions
   client enter mimes=text/uri-list source_actions=copy
   client uri=file:///tmp/tmp.w6nXtxwAlf/icon%20file.txt
   client received
   ```
   Desktop `dnd source` lines, in this order, and no `dnd source cancelled`:
   ```
   dnd source start uri=file:///tmp/tmp.w6nXtxwAlf/icon%20file.txt
   dnd source action=copy
   dnd source dropped
   dnd source send mime=text/uri-list
   dnd source finished
   ```
   `smoke: rss_kb=4040` (M0b: 3960; +80 KB for the 16 KB icon buffer, the subsurface and the pointer).
3. Same run: all M0b accepted and rejected drop assertions pass (`dnd enter mimes=text/uri-list,text/plain;charset=utf-8 source_actions=copy,move`, `dnd action=copy`, `dnd drop x=640 y=360`, both `dnd uri=` lines, `dnd finished`; `dnd enter mimes=text/plain source_actions=copy,move`, `dnd reject`).
4. 5 more consecutive `bin/smoke` runs: all exit 0; each saw `drag enter after 2 motions`; `rss_kb` 4088, 4096, 3976, 4092, 3984.
5. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`.
6. `bin/smoke; pgrep -a 'sway|dotdesktop|dnd_client'`: only the user's `sway`, `swaybg`, `swayidle`.
7. `rg -n 'swaymsg|pkill|killall|Desktop' bin tests crates`: no matches (exit 1).

Found out by running:

- The first `motion_absolute` to (32, 32) after the press sync does not give `enter`; the second does (one retry; 2 motions in each of 6 runs).
- The desktop's own data device logs no `dnd enter` for its own drag in the smoke: the drag starts while the pointer is on the icon, and the next motion is already on the client surface.
- Sway 1.12 sends the source events in the order `action`, `dnd_drop_performed`, `send`, `dnd_finished`.

Differences from Scope:

- The client prints `client: drag enter after <n> motions` to stderr, to record the retries. The smoke assertions use exact lines, so the extra line has no effect.
- `solid_shm_buffer` does not write the pool when `argb` is `0`: new pool memory is already zero, and writing a full-size transparent buffer (`FullShm`) would only grow RSS.
- `wl_pointer.release` is sent only for `wl_pointer` version 3 or later (the seat is bound with versions 1..=10).

No new crates. No commits.

<!-- Replace the line above with `Done <YYYY-MM-DD>: …` (evidence per checklist item, counts, differences from Scope, follow-ups) or, when the run stops short, `Blocked: …` (the cause and what unblocks it). -->
