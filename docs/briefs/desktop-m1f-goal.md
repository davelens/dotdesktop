# M1f goal: a double-click on a folder icon calls `org.freedesktop.FileManager1.ShowFolders` on the session bus without blocking the desktop, proven with a fake file manager on a private D-Bus in headless Sway

Sixth and last slice of milestone M1 (Icon grid) in [desktop-plan.md](desktop-plan.md). Predecessor: [M1e](desktop-m1e-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, a double-click on `icon file.txt` starts the fixture application, a double-click on `Folder` prints `open skip kind=folder …`, `rss_kb` 10000 – 10188). It builds on `crates/desktop/src/open.rs` (`State::open`, which today skips folders), `crates/desktop/src/dnd.rs` (the double-click detection that calls `State::open`), `crates/desktop/src/main.rs` (`Signals`, which block SIGINT, SIGTERM and SIGCHLD before any thread starts), `crates/desktop/examples/dnd_client.rs` (`--click` mode) and `bin/smoke` (the open steps of M1e). It implements the `ShowFolders` part of the "Open or reveal a folder" row of RUST.md "Freedesktop standards", the "Double-click opens … folders (`org.freedesktop.FileManager1`)" part of the M1 line in the plan, and closes M1.

## Slicing

- M1a (done): `fileops` crate, placeholder icon grid from the desktop folder, drag from any icon, fixture smoke test.
- M1b (done): MIME type per entry, Icon Theme spec lookup, SVG and PNG rasters, one shared raster per MIME type.
- M1c (done): labels in a 96 px wide label subsurface per icon.
- M1d (done): inotify watch: a create, delete or rename in the desktop folder updates the grid.
- M1e (done): double-click on a file opens it through `mimeapps.list` and its `.desktop` entry.
- **M1f**: double-click on a folder calls `org.freedesktop.FileManager1.ShowFolders`; private D-Bus smoke test. Last slice of M1.

Slicing approved by delegation (user AFK) in M1a. This slice keeps the order and the M1f row text. After M1f, `Next:` points to M2, which is cut into slices first (as M0c did for M1).

## Scope

### Dependency (`crates/desktop/Cargo.toml`)

- `[dependencies]` `zbus = { version = "6.9", default-features = false, features = ["default-rt"] }`. No `proxy`, `service`, `object-manager` or `tracing` in the desktop binary.
- `[dev-dependencies]` `zbus = { version = "6.9", default-features = false, features = ["default-rt", "service"] }`, for the fake file manager example only. `bin/smoke` builds the binary (`cargo build`) before the examples (`cargo build --examples`), so `target/debug/dotdesktop` is built without `service`.
- `fileops` does not get `zbus`: the future file manager serves `FileManager1`, it does not call it.
- Provenance check of `project-conventions` for `zbus` 6.9.x and each new package in `Cargo.lock`, recorded in the Outcome (see Facts for the expected list).

### Open a folder (`crates/desktop/src/open.rs`)

- `State::open` for `entry.kind == fileops::Kind::Folder` replaces the `open skip kind=folder` line with a call of `show_folder(uri)` (a free function in `open.rs`) and returns.
- `show_folder(uri: &str)`: `std::thread::Builder::new().name("open-folder".into()).spawn(move || …)` with an owned copy of the URI. In the thread: `zbus::block_on(async { let conn = zbus::Connection::session().await?; conn.call_method(Some("org.freedesktop.FileManager1"), "/org/freedesktop/FileManager1", Some("org.freedesktop.FileManager1"), "ShowFolders", &(vec![uri.as_str()], "")).await })`.
  - `Ok(_)` prints `open uri=<uri> kind=folder dbus=org.freedesktop.FileManager1.ShowFolders` (stdout), after the reply.
  - `Err(e)` prints `warning: open <uri>: org.freedesktop.FileManager1: <e>` (stderr).
  - A spawn error prints `warning: open <uri>: <error>` (stderr).
  - The thread is not joined and not stored; the connection is dropped when the thread ends, so nothing D-Bus related stays in memory between double-clicks.
- Mark `show_folder` with `shortcut: no startup id (empty startup_id); pass an XDG activation token when the file manager window must get focus` (the M1e follow-up covers the same gap for files).
- Do not set `NO_AUTO_START`: a file manager with a D-Bus `.service` file (Nautilus) is started by the bus. `call_method` does not set it (zbus default flags).
- The module comment of `open.rs` names folders too.

### Fake file manager (`crates/desktop/examples/fm1_service.rs`, new)

- `struct Fm;` with `#[zbus::interface(name = "org.freedesktop.FileManager1")]` and one method `fn show_folders(&self, uris: Vec<String>, startup_id: String)` that prints `fm1 ShowFolders uris=<u1>,<u2>,… startup_id=<id>` and flushes stdout.
- `main` (returns `zbus::Result<()>`): `zbus::block_on(async { let _conn = zbus::connection::Builder::session().name("org.freedesktop.FileManager1").serve_at("/org/freedesktop/FileManager1", Fm).build().await?; println!("fm1 ready"); flush; std::future::pending::<()>().await; … })`. It reads the bus only from `DBUS_SESSION_BUS_ADDRESS`; the smoke always sets it to the private bus.
- The module comment says it is a smoke fixture and runs only on the smoke's private bus.

### Smoke test (`bin/smoke`)

- Private session bus, after the two `cargo build` lines and before Sway starts, when `dbus-daemon` is found:
  - write `$tmp/dbus.conf`: `<busconfig>` with `<type>session</type>`, `<listen>unix:dir=$tmp</listen>`, `<auth>EXTERNAL</auth>` and a default policy that allows `own="*"`, `send_destination="*"` and `receive_sender="*"`; no `<servicedir>`, no `<standard_session_servicedirs/>`, no `<include>`. Without service directories the bus starts no program, so no real file manager can start;
  - `dbus-daemon --config-file="$tmp/dbus.conf" --nofork --print-address=1 >"$tmp/bus.addr" 2>"$tmp/bus.log" &`, store `bus_pid=$!`, wait up to 10 s for a non-empty `$tmp/bus.addr`, then `export DBUS_SESSION_BUS_ADDRESS=$(head -n 1 "$tmp/bus.addr")`.
- Without `dbus-daemon`: print `smoke: skip open folder check (dbus-daemon not found)` and `export DBUS_SESSION_BUS_ADDRESS="unix:path=$tmp/no-bus"` (a path that does not exist), so no desktop start can reach the user's session bus.
- The export comes before Sway and the first `"$bin"` start, so Sway, the probe, the main run, the clients and `grim` all see only the private bus (or no bus).
- `cleanup` kills the stored `fm1_pid` and `bus_pid` too, in the order `desk_pid`, `fm1_pid`, `sway_pid`, `bus_pid`; nothing else.
- With the bus: before the main run, start `target/debug/examples/fm1_service >"$tmp/fm1.log" 2>&1 &`, store `fm1_pid=$!`, wait for `^fm1 ready$` in `$tmp/fm1.log`.
- The M1e open steps 1–3 (slow clicks, file, no application) are unchanged. Step 4 and later, with the bus:
  4. Folder: `"$client" --click 64 166 50`; wait for `open uri=file://$tmp/desktop/Folder kind=folder dbus=org.freedesktop.FileManager1.ShowFolders` after the mark. Pass: `$tmp/fm1.log` has exactly one `fm1 ShowFolders uris=file://$tmp/desktop/Folder startup_id=` line. Print `smoke: open folder ok`.
  5. No file manager: `kill -TERM "$fm1_pid"`, `wait "$fm1_pid"` (any status), `fm1_pid=`; `"$client" --click 64 166 50`; wait for a line that starts with `warning: open file://$tmp/desktop/Folder: org.freedesktop.FileManager1: org.freedesktop.DBus.Error.ServiceUnknown:` after the mark. Print `smoke: open folder no file manager ok`.
  6. The `open ` lines after the mark are exactly, in order: the `open … app=smoke-open.desktop pid=<n>` line, the `app=none` line and the folder line of step 4. Echo the `open`, `child`, `smoke-open` and `warning: open` lines after the mark with `smoke: run: `, and the `fm1 ` lines with `smoke: fm1: `.
- Without the bus: steps 4 and 5 are skipped and step 6 expects only the first two lines.
- After these steps, the existing `rss_kb` line and the SIGTERM exit check are unchanged. The desktop must still exit 0 on SIGTERM after the D-Bus threads ran.

### Facts already settled

- Baseline tests: `dotdesktop` 37, `fileops` 56 (`cargo test --workspace` while writing this brief).
- zbus 6.9.0 (crates.io, MIT, rust-version 1.89, repository `https://github.com/z-galaxy/zbus/`) has no `blocking` module. `zbus::block_on` runs the future on the calling thread with a per-thread runtime. `connection::Builder::session()`, `.name(..)` and `.serve_at(..)` return `Self` (no `?`); `.build().await` returns `Result<Connection>`. `Connection::call_method(destination, path, interface, method, &body)` returns `Result<Message>`; the error `Display` is `<error name>: <message>`, for example `org.freedesktop.DBus.Error.ServiceUnknown: The name org.freedesktop.FileManager1 was not provided by any .service files`. `Connection::session` reads `DBUS_SESSION_BUS_ADDRESS`, else `$XDG_RUNTIME_DIR/bus`.
- Checked in a scratch crate under `/tmp` (deleted) against a private `dbus-daemon` with the config above: a `ShowFolders(["file:///tmp/a%20b"], "")` call reaches a `#[zbus::interface]` fake and gives `Ok`; with the fake stopped the call gives the `ServiceUnknown` error above. Release build: `VmRSS` +880 KB after the first call on the main thread and no growth on two more calls; +1.1 MB when the call runs in a spawned thread; `Threads` is back to 1 after the thread ends. Debug build: +1.9 MB. The cost comes only after the first folder double-click.
- New packages in `Cargo.lock` for `default-rt` (from `cargo tree` of the scratch crate, compared with the workspace): `async-trait`, `endi`, `futures-core`, `futures-io`, `hex`, `ordered-stream`, `serde`, `serde_core`, `serde_derive`, `serde_repr`, `uuid`, `winnow`, `zbus`, `zbus_macros`, `zbus_utils`, `zcheapstr`, `zocket`, `zruntime`; `proc-macro2` and `syn` are already in the lock. `Cargo.lock` also lists packages for other targets (Windows, wasm); they are not built on Linux.
- A new thread inherits the signal mask of the thread that creates it (POSIX `pthread_create`). `Signals::new` in `main.rs` blocks SIGINT, SIGTERM and SIGCHLD on the main thread before the event loop runs, so the `open-folder` threads also have them blocked and the signals still reach the `signalfd`. A SIGTERM during a call does not kill the desktop through the default action.
- `fileops::file_uri` percent-encodes every byte outside `A–Z a–z 0–9 - . _ ~ /`, so the URI is ASCII and a valid D-Bus string.
- Installed: `dbus` 1.16.6 (`/usr/bin/dbus-daemon`), `dbus-broker` 37 (`pacman -Q`). The user's session bus is not used by any step.
- `org.freedesktop.FileManager1.ShowFolders(as URIs, s StartupId)` on `/org/freedesktop/FileManager1` (freedesktop.org "File Manager DBus Interface" page); Nautilus 51.2 ships `/usr/share/dbus-1/services/org.freedesktop.FileManager1.service`.

Find out by running: `rss_kb` after the open steps (expected about +2 MB over M1e in the debug build); how long the folder line takes after the double-click.

## Decisions

- D-Bus through `zbus` 6.9 with only `default-rt` (approved by delegation (user AFK): RUST.md names `zbus` for D-Bus, pure Rust and no libdbus; the follow-ups that read the user's icon theme and font through the `org.freedesktop.appearance` portal need D-Bus again). Rejected: spawning `dbus-send` or `gdbus` (no RSS in the desktop, but a runtime dependency on libdbus or GLib tools that a minimal Void install may not have, and errors only as an exit code); a hand-written D-Bus client (SASL and wire marshalling to maintain); zbus 5.x (older major, only for its `blocking` module).
- One short thread per folder double-click, with its own connection, waiting for the reply (approved by delegation (user AFK): a bus-activated Nautilus can take seconds to reply and must not freeze the desktop; with the reply the desktop can log the error; a new connection per call keeps nothing in memory between clicks, as the M1e app lookup does). Rejected: a call on the main thread (blocks up to the D-Bus timeout), `NO_REPLY_EXPECTED` (no error), a resident connection (memory while idle).
- Empty `startup_id` (approved by delegation (user AFK): same gap as the M1e follow-up on startup notification and activation tokens).
- No fallback to the `inode/directory` default application when `FileManager1` fails; the desktop prints the warning (approved by delegation (user AFK): the plan names `FileManager1`; Nautilus, Dolphin, Nemo, Caja and Thunar implement it; a follow-up line in the plan).
- `ShowItems` and `ShowItemProperties` are not in this slice (approved by delegation (user AFK): no entry point uses them before the M4 context menu).
- No new unit tests: the new code is D-Bus glue that only the smoke can drive (approved by delegation (user AFK), as in M0c).
- The smoke uses its own `dbus-daemon` with no service directories and a fake file manager that it starts and stops itself; it does not test D-Bus activation (approved by delegation (user AFK): activation is bus behaviour, the desktop does not set `NO_AUTO_START`, and an activated fake would be a process the script did not start and cannot kill by a stored PID).
- The smoke skips the folder steps with a message when `dbus-daemon` is not found (approved by delegation (user AFK): the existing pattern for `fc-match` and Adwaita; Void with only another bus implementation must still pass `bin/check`).
- The M0c follow-ups, the M1b–M1e follow-ups and saved positions are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. The smoke exports `DBUS_SESSION_BUS_ADDRESS` to its private bus (or a missing path) before it starts Sway or the desktop, so no step reaches the user's session bus; the private bus has no service directories, so it starts no program; the only D-Bus peer is `fm1_service`, which prints one line per call. Only the stored PIDs (`desk_pid`, `fm1_pid`, `sway_pid`, `bus_pid`) are killed. The bus socket and config are written only below `$tmp`. Every smoke start of the desktop keeps `--desktop "$tmp/desktop"`, `HOME="$tmp/home"`, no `XDG_DATA_HOME`, `XDG_CONFIG_HOME` or `XDG_CACHE_HOME`, and its own `XDG_DATA_DIRS`; the main run keeps `XDG_CONFIG_DIRS="$tmp/xdg"`. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no commits (reserved for the user).

## Reference

- [File Manager DBus Interface](https://www.freedesktop.org/wiki/Specifications/file-manager-interface/) (freedesktop.org): `org.freedesktop.FileManager1`, `ShowFolders(as, s)`, object path `/org/freedesktop/FileManager1`.
- [D-Bus specification](https://dbus.freedesktop.org/doc/dbus-specification.html): "Message Bus Starting Services (Activation)" and the `NO_AUTO_START` flag; `man dbus-daemon` "CONFIGURATION FILE" (`listen`, `servicedir`, `policy`).
- zbus 6.9.0 source in `$CARGO_HOME/registry/src/*/zbus-6.9.0/` (`src/utils.rs` `block_on`, `src/connection/mod.rs` `call_method`, `src/connection/builder.rs`) and [docs.rs/zbus/6.9.0](https://docs.rs/zbus/6.9.0).
- Real peer: Nautilus 51.2, `/usr/share/dbus-1/services/org.freedesktop.FileManager1.service` (not run by the smoke).
- [docs/plans/RUST.md](../plans/RUST.md): "Language: Rust" (D-Bus row), "Freedesktop standards" (FileManager1 row), "Void Linux" (`zbus` with the Void dbus package), "Milestones" item 1.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 37 `dotdesktop` and 56 `fileops` tests of M1e pass.
2. Crate — Check: `cargo tree -p dotdesktop -e normal --depth 1`; `cargo tree -p dotdesktop -e normal -i zbus -f '{p} {f}'` (without `--all-targets`); `cargo tree -p fileops -e normal --depth 1`; `git diff Cargo.lock | grep '^+name = '`. Pass: `dotdesktop` depends on `ab_glyph`, `calloop`, `fileops`, `resvg`, `smithay-client-toolkit` and `zbus` 6.9.x only; the normal `zbus` features are `default-rt` (and the features it implies) without `service`, `proxy` or `tracing`; `fileops` depends on `libc` and `rustix` only; each new `[[package]]` name has a provenance line in the Outcome.
3. Grid, watch, drags and file open unchanged — Check: `bin/smoke`. Pass: exit 0; all M1e grid, label, system theme, pixel, watch, drop, outgoing drag, label drag, `open file ok` and `open none ok` assertions pass.
4. Folder opens through FileManager1 — Check: the same `bin/smoke` run. Pass: `smoke: open folder ok`: the desktop's `open uri=file://$tmp/desktop/Folder kind=folder dbus=org.freedesktop.FileManager1.ShowFolders` line and exactly one `fm1 ShowFolders uris=file://$tmp/desktop/Folder startup_id=` line.
5. No file manager — Check: the same `bin/smoke` run. Pass: `smoke: open folder no file manager ok` with the `warning: open … org.freedesktop.DBus.Error.ServiceUnknown:` line; exactly the three `open ` lines of step 6 after the mark, in order; the desktop exits 0 after SIGTERM; `smoke: ok`.
6. Stable and skip paths — Check: 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; one `bin/smoke` run with `dbus-daemon` hidden from `PATH` (for example a `PATH` built from symlinks in a temporary folder, without `dbus-daemon`). Pass: all 5 exit 0; the skip run exits 0 with `smoke: skip (sway not found)`; the no-bus run exits 0 with `smoke: skip open folder check (dbus-daemon not found)` and `smoke: ok`.
7. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `rg -n 'servicedir|session\.conf|dbus-daemon --session|include' bin/smoke`; `grep -n 'DBUS_SESSION_BUS_ADDRESS' bin/smoke`; the line number of the first `export DBUS_SESSION_BUS_ADDRESS` compared with the lines of the Sway start and the first `"$bin"`; the four `grep -vc` checks of M1e item 7. Pass: pgrep shows only the user's session processes (`sway`, `swaybg`, `swayidle`), no `fm1_service` and no `dbus-daemon` with a `/tmp` config; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the third finds nothing; every `DBUS_SESSION_BUS_ADDRESS` value is the private address or `unix:path=$tmp/no-bus`, and the exports come before the Sway start; the four `grep -vc` print `0`.
8. Records — this brief's Outcome (the folder log lines, the `fm1` line, the warning line, `rss_kb`, the "Find out by running" results, the provenance of `zbus` and each new package); RUST.md "Freedesktop standards": the FileManager1 row notes that `ShowFolders` is used on a folder double-click; in [desktop-plan.md](desktop-plan.md): the M1f row `done` with a link to this brief, M1 set to `(done)` with `M1f (done)` in its slice list, a link to this brief's evidence and its `rss_kb`, the `Next:` line set to `M2 — interaction (cut into slices first)`, and follow-up lines under M1 for this slice's limits (no fallback to the `inode/directory` default application, empty `startup_id`, the zbus RSS cost after the first folder double-click with `dbus-send` or a minimal client as the cheaper option). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27. Evidence per checklist item:

1. Unit tests: `cargo test --workspace` exit 0: `dotdesktop` 37, `fileops` 56 (no new tests, as decided).
2. Crates: `cargo tree -p dotdesktop -e normal --depth 1`: `ab_glyph v0.2.32`, `calloop v0.14.5`, `fileops`, `resvg v0.51.0`, `smithay-client-toolkit v0.21.1`, `zbus v6.9.0`. `cargo tree -p dotdesktop -e normal -i zbus -f '{p} {f}'`: `zbus v6.9.0 comms,core,default-rt` (no `service`, `proxy` or `tracing`). `cargo tree -p fileops -e normal --depth 1`: `libc v0.2.192`, `rustix v1.1.7`. `cargo build -v --examples` after `cargo build` reports `Fresh dotdesktop` and leaves `target/debug/dotdesktop` unchanged, so the smoke binary has no `service`. Provenance (crates.io; cached `.crate` sha256 equals the `Cargo.lock` checksum for each package; first 8 hex digits given; names checked against typosquats of well-known crates):
   - Built on Linux (the 18 of Facts): `zbus` 6.9.0 (MIT, `github.com/z-galaxy/zbus`, `e4adc72f`), `zbus_macros` 6.9.0 (same repository, `20a1d947`), `zbus_utils` 6.2.0 (same repository, `7b180774`), `zcheapstr` 1.4.0 (MIT, `github.com/z-galaxy/zcheapstr`, `2da34e71`), `zocket` 0.2.2 (MIT, `github.com/z-galaxy/zocket`, `17f93525`), `zruntime` 0.2.5 (MIT, `github.com/z-galaxy/zruntime`, `48c0667d`), `endi` 1.1.1 (MIT, `github.com/zeenix/endi`, zbus maintainer, `66b7e243`), `ordered-stream` 0.2.1 (MIT/Apache-2.0, `github.com/z-galaxy/ordered-stream`, `7e27344b`), `async-trait` 0.1.95 (`github.com/dtolnay/async-trait`, `1e479a42`), `serde` 1.0.230 (`8437a8b4`), `serde_core` 1.0.230 (`10d1b8f4`), `serde_derive` 1.0.230 (`b0ae7ca7`, all three `github.com/serde-rs/serde`), `serde_repr` 0.1.21 (`github.com/dtolnay/serde-repr`, `8d3b1629`), `futures-core` 0.3.34 (`92d699e5`), `futures-io` 0.3.34 (`53c0fa81`, both `github.com/rust-lang/futures-rs`), `hex` 0.4.3 (`github.com/KokaKiwi/rust-hex`, `7f24254a`), `uuid` 1.30.0 (`github.com/uuid-rs/uuid`, `22fba122`), `winnow` 1.0.5 (MIT, `github.com/winnow-rs/winnow`, `8c3b9319`).
   - In `Cargo.lock` only for other targets (Windows, wasm, UEFI; not built on Linux per `cargo tree --target x86_64-unknown-linux-gnu -e normal,dev,build`): `bumpalo` 3.20.4, `fastrand` 2.5.0, `futures-task` 0.3.34, `futures-util` 0.3.34, `getrandom` 0.4.4, `js-sys` 0.3.108, `memoffset` 0.9.1, `once_cell` 1.21.4, `r-efi` 7.2.0, `rustversion` 1.0.23, `slab` 0.4.12, `tempfile` 3.27.0, `tokio` 1.55.1, `uds_windows` 1.2.1, `wasm-bindgen` 0.2.131, `wasm-bindgen-macro` 0.2.131, `wasm-bindgen-macro-support` 0.2.131, `wasm-bindgen-shared` 0.2.131. Each from crates.io with its well-known repository (rust-random, tokio-rs, smol-rs, wasm-bindgen, dtolnay, matklad, Stebalien, Gilnaa, fitzgen, r-efi, haraldh) and a matching sha256. Difference from Facts: Facts listed only the Linux packages.
3. `bin/smoke` exit 0: all M1e grid, label, system theme, pixel, watch, drop, outgoing drag, label drag, `smoke: open file ok` and `smoke: open none ok` assertions pass.
4. `smoke: open folder ok`. Log lines (run 1, `$tmp` = `/tmp/tmp.pbVtzhXCm8`):
   - desktop: `open uri=file://$tmp/desktop/Folder kind=folder dbus=org.freedesktop.FileManager1.ShowFolders`
   - fake: `fm1 ShowFolders uris=file://$tmp/desktop/Folder startup_id=` (exactly one)
5. `smoke: open folder no file manager ok`: `warning: open file://$tmp/desktop/Folder: org.freedesktop.FileManager1: org.freedesktop.DBus.Error.ServiceUnknown: The name org.freedesktop.FileManager1 was not provided by any .service files`. The `open ` lines after the mark are exactly the `app=smoke-open.desktop pid=172745` line, the `app=none` line and the folder line, in order. The desktop exits 0 after SIGTERM; `smoke: ok`.
6. 5 more `bin/smoke` runs: all exit 0. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`. Run with `PATH` = a temporary folder of symlinks to every `PATH` program except `dbus-daemon` (`command -v dbus-daemon` finds nothing): exit 0, `smoke: skip open folder check (dbus-daemon not found)`, only the two file `open ` lines, `smoke: ok`.
7. `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'`: only the user's session (`sway`, `swaybg`, `swayidle`, the uwsm `sway.desktop` target processes and the user's tmux session named after the repository) and the pgrep shell itself; no `fm1_service`, no `dbus-daemon` with a `/tmp` config. `rg -n 'swaymsg|pkill|killall' bin tests crates`: nothing. `rg -n 'Desktop' bin tests`: only `bin/smoke:145:[Desktop Entry]`. `rg -n 'servicedir|session\.conf|dbus-daemon --session|include' bin/smoke`: nothing. `DBUS_SESSION_BUS_ADDRESS` in `bin/smoke`: line 124 (`$(head -n 1 "$tmp/bus.addr")`, the private bus), 125 (export), 129 (`unix:path=$tmp/no-bus`); the first export (125) comes before the Sway start (155) and the first `"$bin"` (179). The four `grep -vc` of M1e item 7 print `0`.
8. Records: this Outcome; RUST.md "Freedesktop standards" FileManager1 row; `desktop-plan.md`: M1f row `done`, M1 `(done)` with `M1f (done)`, evidence link and `rss_kb`, `Next: M2 — interaction (cut into slices first)`, three M1f follow-ups. `bin/check` exit 0 (37 + 56 tests, `smoke: ok`, `rss_kb=12576`).

Find out by running:

- `rss_kb` after the open steps: 12656 (run 1), 12524, 12656, 12620, 12512, 12708 (runs 2–6), 12576 (`bin/check`); M1e: 10000–10188. The run without a bus (no D-Bus call) gives 12360, so the call itself costs about 150–350 KB here; the other ~2.2 MB comes with zbus linked into the debug binary, before any call (not measured further).
- Folder line delay: the smoke prints `smoke: open folder ms=<n>` from before the client start to the `open … kind=folder` line in the log (client start, two clicks 50 ms apart, D-Bus connect, call and reply): 212 ms (run 1, first build), 108–110 ms in the later runs.

Differences from Scope:

- `bin/smoke` prints the extra `smoke: open folder ms=<n> (click and reply)` line for the delay measurement.
- `dbus.conf` starts with the standard `busconfig` DOCTYPE line (no `include`).

Follow-ups (in `desktop-plan.md` under M1): no `inode/directory` fallback, empty `startup_id`, the zbus RSS cost with `dbus-send` or a minimal client as the cheaper option.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
