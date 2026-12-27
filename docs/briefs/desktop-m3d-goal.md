# M3d goal: a drag of a desktop icon carries the URIs of all selected icons, shows the pressed icon's raster as the drag icon, offers `copy` and `move`, and writes its data through a non-blocking calloop source, proven by unit tests and by the band keep, outgoing, label and new source move blocks in headless Sway

Fourth slice of milestone M3 (Drag and drop) in [desktop-plan.md](desktop-plan.md). Predecessor: [M3c](desktop-m3c-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 66 and `fileops` 80 tests, `smoke: drop folder hover ok`, `smoke: drop folder move ok`, `smoke: drop folder self ok`, `rss_kb` 14064 – 14316 in the debug build). It builds on `crates/desktop/src/dnd.rs` (`Dnd`, `Press`, `Dnd::start_drag`, `PointerHandler::pointer_frame`, `State::layer_pos`, the `DataSourceHandler` impl: `send_request`, `cancelled`, `dnd_dropped`, `dnd_finished`, `action`; the `insert_source` pipe reader of `drop_performed` as the calloop pattern), `crates/desktop/src/dnd/machine.rs` (`Core::registry`, `source_*`, `DndEvent::Source*`), `crates/desktop/src/icon.rs` (`DesktopIcon`, `selected`, `position`, `LABEL_OFFSET`), `crates/desktop/src/main.rs` (`State::sync`, which picks each icon's raster buffer, `compositor_state`, `rasters`, `file_buffer`, `folder_buffer`), `fileops::Transfer`, `fileops::Registry`, SCTK's `WritePipe` (a calloop `EventSource` with `Interest::WRITE`, `Mode::Level`) and `DragSource::start_drag(device, origin, icon, serial)`, `crates/desktop/examples/dnd_client.rs` (receive mode: `Mode::Receive`, `Step::DragEnter`, `DataDeviceHandler::enter`) and `bin/smoke` (the "Rubber band" drag block, "Outgoing drag", "Label drag", `expect_dnd`, `after`, `quiet_after`, `pixels`). It implements the "outgoing drag of real icons" item of the plan's M3 and the `Source*` lines of RUST.md "Hooks: `DndEvent`".

## Slicing

- M3a (done): dnd core and transfer formats: `fileops::transfer`, the dnd core (`dnd/machine.rs`) that emits `DndEvent`s, the desktop handler that logs them.
- M3b (done): drop on the empty desktop: copy or move into the desktop folder without overwrite; the new icon takes the cell under the drop.
- M3c (done): drop on a folder icon: the folder icon under the pointer is highlighted while an accepted drag moves over it (`DndEvent::Motion`), and a drop copies or moves into that folder.
- **M3d**: outgoing drag of real icons: the URIs of all selected icons, the icon raster as the drag icon, actions `copy` and `move`, the source write through a calloop source instead of a blocking write.
- M3e: move on the desktop: a drag of desktop icons dropped on the desktop itself moves them to the cells under the drop (saved positions, no file operation); the user's Nautilus hand check of both directions (the M3 gate). Last slice of M3.

Slicing approved by delegation (user AFK) in the [M3a brief](desktop-m3a-goal.md#slicing); this slice keeps it.

## Scope

### Icons (`crates/desktop/src/icon.rs`, `crates/desktop/src/main.rs`)

- `DesktopIcon` gets `pub buffer: WlBuffer`: a clone of the raster buffer that `new` attaches (the shared theme raster or the `file_buffer` / `folder_buffer` placeholder). No new buffer: the proxy is a handle, and rasters stay cached for the life of the process (`State::rasters`), so the buffer outlives every drag.
- `State::sync` passes nothing new (`new` already gets `buffer`).

### Drag start (`crates/desktop/src/dnd.rs`)

- `pub fn drag_uris<'a>(icons: impl IntoIterator<Item = (&'a str, bool)>, pressed: &str) -> Vec<String>`: `icons` is `(uri, selected)` in icon order; the URIs of the selected icons when `pressed` is one of them, else `vec![pressed]` (the pressed icon was removed by a watch sync, or is not selected).
- Unit test first: `drag_uris_selection_or_pressed`: `[("a", true), ("b", false), ("c", true)]` with `"c"` gives `["a", "c"]`; with `"b"` gives `["b"]`; `[]` with `"x"` gives `["x"]`; `[("a", true)]` with `"a"` gives `["a"]`.
- `PointerEventKind::Motion` arm: after it takes the `press` past the threshold, the `State` computes, before the `Dnd` call: `uris = drag_uris(self.icons.iter().map(|i| (i.uri.as_str(), i.selected())), &press.uri)`; the pressed icon (the icon whose `surface` or `label` is `press.surface`, as in the release arm) gives the drag icon: its `buffer` and the hotspot `layer_pos(&press.surface, press.position.0, press.position.1) - icon.position` (component-wise). No pressed icon: no drag icon.
- `Dnd::start_drag(&mut self, qh, pointer, press, uris, icon)` with `icon: Option<(WlSurface, WlBuffer, (i32, i32))>`: the icon surface is made from `State::compositor_state` (`create_surface`) only when the drag starts (after the `source.is_some()` and device checks; a surface made before an early return is destroyed). The source is made with `DndAction::Copy | DndAction::Move` (still only at creation: `DragSource::set_actions` sends the request twice). `source.start_drag(device, &press.surface, icon_surface, press.serial)`, then on the icon surface, after the role exists: with `wl_surface` version ≥ 5 `offset(-hx, -hy)` and `attach(Some(buffer), 0, 0)`; below 5 `attach(Some(buffer), -hx, -hy)` (a non-zero attach offset is a protocol error from version 5); `damage_buffer(0, 0, i32::MAX, i32::MAX)`; `commit()`. The protocol places the icon's top-left corner at the pointer hotspot; the offset keeps the grab point of the icon under the pointer.
- Log lines (replace `dnd source start uri=<uri>`): `dnd source start uris=<n> icon=<hx>,<hy>` (`icon=none` without a drag icon), then one `dnd source uri=<uri>` per URI, in order.
- `Dnd::source` becomes `Option<(DragSource, Transfer, Option<WlSurface>)>`. `cancelled` (the guarded branch) and `dnd_finished` take the source and destroy the icon surface. `Press` keeps `uri` (the fallback).

### Source write (`crates/desktop/src/dnd.rs`, `crates/desktop/Cargo.toml`)

- `fn write_some(mut out: impl Write, bytes: &[u8], written: &mut usize) -> std::io::Result<bool>`: writes `bytes[*written..]` until all are written (`Ok(true)`) or the write gives `WouldBlock` (`Ok(false)`); `Interrupted` retries; other errors return `Err`.
- Unit test first: `write_some_nonblocking_pipe`: `std::io::pipe()`, the writer set to `O_NONBLOCK` (`rustix::fs::fcntl_setfl`); 1 MiB of a repeated byte pattern; the first call (no reader yet) gives `Ok(false)` with `0 < written < 1 MiB`; then a thread reads the reader to its end while the test calls `write_some` until `Ok(true)` (sleep 1 ms between calls), drops the writer and checks that the read bytes equal the input; a second writer whose reader is dropped gives `Err` with kind `BrokenPipe` (Rust programs ignore `SIGPIPE`).
- `send_request`: with no `source`, return (the pipe closes). Print `dnd source send mime=<mime>` when the request arrives (the line moves before the write; the order of the `dnd` lines stays as in the baseline). An unknown MIME writes nothing and closes the pipe. Else `bytes = format.encode(transfer)`, `fcntl_setfl(&fd, OFlags::NONBLOCK)` (on error: `dnd source error <e>`, the pipe closes), and the `WritePipe` goes into `self.dnd().loop_handle.insert_source`: the callback calls `write_some(&**file, &bytes, &mut written)` (`&File` implements `Write`); `Ok(true)` → `PostAction::Remove` (the pipe closes); `Ok(false)` → `PostAction::Continue`; `Err(e)` → `dnd source error <e>` and `PostAction::Remove`. An `insert_source` error prints `dnd source error <e.error>`. The closure owns `bytes`, so the source may end (`dnd_finished`) while the write goes on.
- The `shortcut: blocking write …` comment goes.
- `crates/desktop/Cargo.toml`: `rustix = { version = "1", default-features = false, features = ["fs", "std"] }` moves from `[dev-dependencies]` to `[dependencies]` (the example keeps it). `Cargo.lock` gets no new package: rustix 1.1.7 is already in it, through `fileops` and the dev-dependency.
- Module comment: a motion past the drag threshold drags the URIs of the selected icons (else the pressed one) out, with the pressed icon's raster as the drag icon and the actions `copy` and `move`; the data goes out through a non-blocking calloop source.

### Test client (`crates/desktop/examples/dnd_client.rs`)

- Receive mode: `dnd_client --receive [--move] [--hold <ms>] <x> <y>`, flags in any order between `--receive` and `<x> <y>`. `Mode::Receive(DndAction, u64)`: the action the client sets (`Copy`, or `Move` with `--move`) and the hold.
- `DataDeviceHandler::enter` (receive): `offer.set_actions(action, action)`; when the hold is above 0, flush and sleep the hold before the release (the `client enter …` line is printed before the sleep; Rust's stdout is line-buffered, so the log has it during the hold).
- Usage line and module comment: `dnd_client --receive [--move] [--hold <ms>] <x> <y>`.

### Smoke test (`bin/smoke`)

- `drag_pid=` with the other PIDs and in the `cleanup` list.
- "Rubber band" drag block (drag from `Folder` at `(64, 166)` while `b.txt` and `Folder` are selected), now the multi-selection proof: the client log has `client uri=$b_uri` then `client uri=$folder_sel_uri` (icon order) and `client received`; `after "$mark" '^dnd event source-finished action=copy$'`; `expect_dnd "$mark"` with `dnd source start uris=2 icon=32,32`, `dnd source uri=$b_uri`, `dnd source uri=$folder_sel_uri`, `dnd source action=copy`, `dnd source dropped`, `dnd event source-dropped action=copy`, `dnd source send mime=text/uri-list`, `dnd source finished`, `dnd event source-finished action=copy`; the selection checks and pixels stay. The `echo` line stays `smoke: band keep on drag ok`.
- "Outgoing drag" (`file.txt` at `(64, 276)`): the client line becomes `client enter mimes=text/uri-list source_actions=copy,move`; the log list and the `expect_dnd` list replace `dnd source start uri=$icon_uri` with `dnd source start uris=1 icon=32,32` and `dnd source uri=$icon_uri`; all else stays.
- "Label drag" (`(64, 320)`: label-local `(48, 8)`, layer `(64, 320)`, icon `(32, 244)`): the client line becomes `… source_actions=copy,move`; the count check becomes `grep -cxF "dnd source uri=$icon_uri"` = 2 and `grep -qxF "dnd source start uris=1 icon=32,76"`; the `dnd source finished` count (3) and the rest stay.
- New block "Source move" after "Label drag" (outside its `labels` guard) and before "Folder changes": `mark`; `timeout 10 "$client" --receive --move --hold 3000 64 276 >"$tmp/client-move.log" 2>&1 &`, `drag_pid=$!`; `wait_for "$tmp/client-move.log" '^client enter mimes=text/uri-list source_actions=copy,move$'`; `pixels 8 8 26a269` (the drag icon: the solid `text-x-generic.svg` fixture raster at `(0, 0)` – `(64, 64)`, hotspot `(32, 32)` on the pointer at `(32, 32)`, above the white client surface; the software cursor is drawn from `(32, 32)` down and right); `wait "$drag_pid"` exits 0 (then `drag_pid=`), the client log has `client uri=$icon_uri` and `client received`; `after "$mark" '^dnd event source-finished action=move$'`; `expect_dnd "$mark"` with `dnd source start uris=1 icon=32,32`, `dnd source uri=$icon_uri`, `dnd source action=move`, `dnd source dropped`, `dnd event source-dropped action=move`, `dnd source send mime=text/uri-list`, `dnd source finished`, `dnd event source-finished action=move`; `quiet_after "$mark" '^(remove |watch entries=|drop )'`; `"$tmp/desktop/icon file.txt"` still exists (the target moves; the desktop deletes nothing); `pixels 8 8 000000` (outside every cell, after the client exits). Print `smoke: dnd source move ok`.
- The "Keys ctrl" check `'^dnd source start'` stays (it still matches the new line).
- All other existing checks stay as they are.

### Facts already settled

- Baseline (this brief's run of `bin/check` before any change): exit 0, 40 `… ok` lines, `labels=9` after the restart, `rss_kb=14024`. Tests: `dotdesktop` 66, `fileops` 80. This slice adds 2 to `dotdesktop` (→ 68: `drag_uris_selection_or_pressed`, `write_some_nonblocking_pipe`) and none to `fileops`.
- `fileops::list` sorts the entries (`desktop.rs` line 87) and `sync` keeps that order in `State::icons`: `b.txt` comes before `Folder`.
- At the "Rubber band" drag block, `b.txt` and `Folder` are selected (the "band select" step); the press on `Folder` keeps the multi-selection (`press_keeps`), so the drag carries both. At "Outgoing drag", the press on `file.txt` selects only it; "Label drag" and "Source move" press on the same, already selected icon.
- Hotspots: `Folder` icon `(32, 134)`, press `(64, 166)` → `32,32`; `file.txt` icon `(32, 244)`, press `(64, 276)` → `32,32`; label press → `32,76`.
- The smoke fixture rasters are solid: `text-x-generic.svg` is one `#26a269` rect (64×64 after `raster::load`), `folder.png` is `#c01c28` at its centre.
- Sway 1.12 advertises `wl_compositor` version 6 and SCTK 0.21.1 binds up to 6 (`CompositorState::API_VERSION_MAX`), so the smoke uses the `offset` path.
- SCTK gives `send_request` a `WritePipe` made from the compositor's fd, blocking by default; `WritePipe` is a calloop `EventSource` (`Generic<File>`, `Interest::WRITE`, `Mode::Level`), and the callback gets `&mut NoIoDrop<File>`.
- The receive client sets `Copy` (or `Move`) as both its actions and its preferred action; with a `copy,move` source the negotiated action is that one, so `dnd source action=copy` in the existing blocks stays.
- The desktop gets no data-device `enter` for its own drags in the receive blocks (the M3c Outcome): the `expect_dnd` lists above are exact.
- No new crate; `rustix` 1.1.7 moves from dev-dependency to dependency of `dotdesktop`.

Find out by running:

- That Sway draws the drag icon above the client layer surface in the screencopy (`pixels 8 8 26a269`). When it does not, record the pixel and the cause in the Outcome and keep the log line `icon=32,32` as the drag icon check.
- `rss_kb` after the smoke (expected near 14024: no new buffer).

## Decisions

- The drag carries the selected icons' URIs when the pressed icon is selected, else only the pressed icon's URI (approved by delegation (user AFK): the plan's M3d row; after `press_select` the pressed icon is always selected, so the fallback covers only an icon removed by a watch sync).
- The drag icon is the pressed icon's shared raster on one new `wl_surface`, with the grab offset as hotspot; a multi-selection shows only that raster, no stack and no count (approved by delegation (user AFK): no new buffer and no drawing, so no memory cost; GTK keeps the grab offset in the same way).
- The source offers `copy` and `move`; the desktop deletes nothing after a `move` (approved by delegation (user AFK): in GTK4 the drop target does the file operation (RUST.md "What Wayland gives us"); the watch removes the icon when the target moves the file).
- No `ask` action (approved by delegation (user AFK): not in the plan's M3d row; the desktop has no menu until M4).
- The data goes out through a non-blocking calloop source; `dnd source send` is logged when the request arrives, and write errors (such as `EPIPE` from a target that closes the pipe, as Nautilus does) give `dnd source error <e>` (approved by delegation (user AFK): the plan's M3d row; the existing log line order stays).
- `rustix` moves from dev-dependency to dependency for `fcntl_setfl` (approved by delegation (user AFK): already in the lock file and in `fileops`; std has no non-blocking setter for a pipe `File`). Provenance: the same crate and version the project already uses, no new package.
- The log line `dnd source start uri=<uri>` becomes `dnd source start uris=<n> icon=<hx>,<hy>` plus `dnd source uri=<uri>` lines (approved by delegation (user AFK): the same shape as `dnd event drop … uris=<n>` plus `dnd uri=`; the existing smoke oracles change with it).
- An own drag over the desktop itself still copies into the desktop folder (`File exists` warning) and highlights a dragged folder over its own cell (approved by delegation (user AFK): M3e changes own drops on the desktop).
- The M3c and earlier follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. The smoke runs only in its own headless Sway; every desktop start keeps `-u XDG_STATE_HOME` and `HOME="$tmp/home"`; the dragged URIs point into `$tmp/desktop`, and the receive client only reads and prints them (it moves no file); the background move client runs under `timeout` with its PID stored in `drag_pid`, so `cleanup` kills only stored PIDs. The new unit tests use an anonymous pipe and write no files. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no new crate; no commits (reserved for the user).

## Reference

- [wayland.app `wl_data_device`](https://wayland.app/protocols/wayland#wl_data_device): `start_drag` (origin, icon surface, the icon's top-left corner at the hotspot); [`wl_data_source`](https://wayland.app/protocols/wayland#wl_data_source): `set_actions` (once), `send` (write, then close the fd), `action`, `dnd_drop_performed`, `dnd_finished`, `cancelled`; [`wl_surface`](https://wayland.app/protocols/wayland#wl_surface): `offset` (version 5) and the `invalid_offset` error of `attach` from version 5.
- [docs/plans/RUST.md](../plans/RUST.md): "Drag and drop design" ("What Wayland gives us": the target does the move; "Hooks: `DndEvent`": `SourceDropped`, `SourceFinished` (refresh, do not delete), `SourceCancelled`), "Memory design".
- The M3c behaviour of `bin/smoke` (the baseline run above) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 68 (66 + `drag_uris_selection_or_pressed` + `write_some_nonblocking_pipe`); `fileops` 80.
2. No new crate — Check: `git diff Cargo.lock | grep '^+name = '`; `git diff crates/*/Cargo.toml`. Pass: the first is empty; the second shows only the `rustix` line moved from `[dev-dependencies]` to `[dependencies]` in `crates/desktop/Cargo.toml`.
3. Non-blocking write in place — Check: `rg -n 'shortcut: blocking write|write_all' crates/desktop/src/dnd.rs`; `rg -n 'fcntl_setfl|insert_source|fn write_some|DndAction::Copy \| DndAction::Move' crates/desktop/src/dnd.rs`. Pass: the first finds nothing; the second finds `fcntl_setfl`, two `insert_source` calls (the drop reader and the source writer), `write_some` and the source actions.
4. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the baseline run (40), with all their existing checks except the lines that Scope ("Smoke test") changes.
5. Outgoing drags of real icons — Check: the same `bin/smoke` run. Pass: `smoke: band keep on drag ok` (two URIs, `uris=2 icon=32,32`), `smoke: dnd source events ok` (`copy,move`, `uris=1 icon=32,32`), the label drag checks (`icon=32,76`) and `smoke: dnd source move ok`, each with exactly the lines, files and pixels of Scope ("Smoke test"); `smoke: ok`.
6. Stable and skip paths — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 3 exit 0, each with `smoke: band keep on drag ok` and `smoke: dnd source move ok`; the skip run exits 0 with `smoke: skip (sway not found)`.
7. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop` and `ls ~/Desktop` before and after the runs. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the third gives 3; both `ls` results are the same before and after.
8. Records — this brief's Outcome (the `dnd source start` lines, the drag icon pixel, `rss_kb`, differences from Scope, follow-ups: at least the single-raster drag icon of a multi-selection, no `ask` action, the own drag over the desktop (M3e)); RUST.md: "Hooks: `DndEvent`" says that an outgoing drag carries the selected icons' URIs with `copy` and `move` and that the source writes through a non-blocking calloop source; "Memory design" names the drag icon (one `wl_surface` with the pressed icon's shared raster, destroyed after the drag); in [desktop-plan.md](desktop-plan.md): the M3d row `done` with a link to this brief, the `Next:` line set to `M3e — move on the desktop`, and the follow-up lines under M3 for this slice's limits; `docs/memory/coding-standards.md` unchanged unless the crate list changes (it does not). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27:

1. Unit tests: `cargo test --workspace` exit 0; `dotdesktop` 68 (with `drag_uris_selection_or_pressed` and `write_some_nonblocking_pipe`), `fileops` 80.
2. No new crate: `git diff Cargo.lock | grep '^+name = '` is empty; `git diff crates/*/Cargo.toml` shows only the `rustix` line moved from `[dev-dependencies]` to `[dependencies]` of `crates/desktop/Cargo.toml` (placed in alphabetical order). Provenance: rustix 1.1.7, already in the lock file through `fileops` and the dev-dependency.
3. Non-blocking write: the first `rg` finds nothing; the second finds `fcntl_setfl` (the import, `send_request` and the test), two `insert_source` calls (the drop reader and the source writer), `fn write_some` and `DndAction::Copy | DndAction::Move` at the source creation (and the existing offer `set_actions` and `actions` test).
4. Earlier behaviour unchanged: `bin/smoke` exit 0 with all 40 baseline `… ok` lines plus `smoke: dnd source move ok` (41).
5. Outgoing drags: `smoke: band keep on drag ok`, `smoke: dnd source events ok`, the label drag checks and `smoke: dnd source move ok`, `smoke: ok`. Run log lines: `dnd source start uris=2 icon=32,32`, `dnd source uri=file://$tmp/desktop/b.txt`, `dnd source uri=file://$tmp/desktop/Folder` (band block); `dnd source start uris=1 icon=32,32` and `dnd source uri=file://$tmp/desktop/icon%20file.txt` (outgoing drag and source move); `dnd source start uris=1 icon=32,76` (label drag). The client lines are `client enter mimes=text/uri-list source_actions=copy,move`. Source move: `dnd source action=move`, `dnd event source-finished action=move`, `icon file.txt` still in `$tmp/desktop`, no `remove`, `watch entries=` or `drop` line.
6. Stable and skip paths: `bin/check` (with one smoke run) exit 0, then 3 more `bin/smoke` runs exit 0, each with `smoke: band keep on drag ok` and `smoke: dnd source move ok`; `SWAY_BIN=/nonexistent bin/smoke` exit 0 with `smoke: skip (sway not found)`.
7. User session untouched: `pgrep` shows only the user's session (`sway` 3418, `swaybg`, `swayidle`, uwsm, tmux); `rg 'swaymsg|pkill|killall'` finds nothing; `rg Desktop bin tests` finds only `bin/smoke:192:[Desktop Entry]`; `-u XDG_STATE_HOME` count 3; `ls ~/.local/state/dotdesktop` (missing) and `ls ~/Desktop` are the same before and after the runs.
8. Records: this Outcome; RUST.md "Hooks: `DndEvent`" (the outgoing drag carries the selected icons' URIs, else the pressed one, with `copy` and `move`; no delete after `move`; the non-blocking calloop source write) and "Memory design" item 5 (the drag icon: one `wl_surface` with the pressed icon's shared raster, destroyed after the drag); desktop-plan.md (M3d `done`, `Next: M3e — move on the desktop`, M3d follow-ups, the M2b multi-selection follow-up marked done in M3d). `coding-standards.md` unchanged (no new crate). `bin/check` exit 0 after the records.

Drag icon pixel: `(8, 8)` is `26a269` during the hold (Sway 1.12 draws the drag icon above the client surface in the screencopy) and `000000` after the client exits.

`rss_kb` (debug build): 14180, 14112, 14240, 14320 (baseline 14024; within the run-to-run spread of earlier slices, 14064 – 14372; no new buffer).

Differences from Scope:

- `write_some` treats `Ok(0)` from `write` as an error (`WriteZero`), so a writer that accepts nothing cannot loop forever (approved by delegation (user AFK): `std::io::Write` says `Ok(0)` means no more bytes are accepted).
- `Dnd::end_source` takes the source and destroys the drag icon surface, for `cancelled` and `dnd_finished` (one helper instead of two copies).
- `Dnd::start_drag` makes the `source.is_some()` and device checks one early return; the surface made by `State` is destroyed there.
- The band block checks the two client URI lines as one ordered string (`client uri=$b_uri` then `client uri=$folder_sel_uri`, and no other `client uri=` line).

Follow-ups (also in desktop-plan.md under M3): the drag icon of a multi-selection shows only the pressed icon's raster (no stack, no count); no `ask` action; an own drag dropped on the desktop still copies into the desktop folder (`File exists` warning) and a dragged folder highlights over its own cell (M3e).

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
