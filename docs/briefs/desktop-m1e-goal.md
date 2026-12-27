# M1e goal: a double-click on a file icon opens the file with its default application from `mimeapps.list` and the application's `.desktop` entry, a single click or a drag opens nothing, proven with a fixture application in headless Sway

Fifth slice of milestone M1 (Icon grid) in [desktop-plan.md](desktop-plan.md). Predecessor: [M1d](desktop-m1d-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, create, rename and delete in the fixture desktop folder sync the grid, `rss_kb` 9940 – 10008). It builds on `crates/fileops/src/xdg.rs` (`data_dirs`), `crates/fileops/src/mime.rs` (`MimeDb::mime_type`), `crates/fileops/src/uri.rs` (`file_uri`), `crates/fileops/src/lib.rs` (`test_util::TempDir`), `crates/desktop/src/dnd.rs` (`PointerHandler::pointer_frame`, which starts a drag on each left press on an icon or its label), `crates/desktop/src/main.rs` (`State`, `Signals` for SIGINT and SIGTERM, `mime_db`), `crates/desktop/src/icon.rs` (`DesktopIcon::entry`, `surface`, `label`, `uri`), `crates/desktop/examples/dnd_client.rs` (virtual pointer) and `bin/smoke`. It implements the "Open a file" row of RUST.md "Freedesktop standards" and the "Double-click opens files (mimeapps)" part of the M1 line in the plan.

## Slicing

- M1a (done): `fileops` crate, placeholder icon grid from the desktop folder, drag from any icon, fixture smoke test.
- M1b (done): MIME type per entry, Icon Theme spec lookup, SVG and PNG rasters, one shared raster per MIME type.
- M1c (done): labels in a 96 px wide label subsurface per icon.
- M1d (done): inotify watch: a create, delete or rename in the desktop folder updates the grid.
- **M1e**: double-click on a file opens it through `mimeapps.list` and its `.desktop` entry; fixture smoke test.
- M1f: double-click on a folder calls `org.freedesktop.FileManager1.ShowFolders`; private D-Bus smoke test. Last slice of M1.

Slicing approved by delegation (user AFK) in M1a. This slice keeps the order and the M1e row text.

## Scope

### Default application (`crates/fileops/src/apps.rs`, new; `crates/fileops/src/xdg.rs`, `crates/fileops/src/lib.rs`)

- `xdg::config_dirs(env) -> Vec<PathBuf>`: `$XDG_CONFIG_HOME` (else `$HOME/.config`), then `$XDG_CONFIG_DIRS` split on `:` (else `/etc/xdg`); relative values are ignored, as in `data_dirs`. `xdg::current_desktops(env) -> Vec<String>`: `$XDG_CURRENT_DESKTOP` split on `:`, empty parts dropped, ASCII-lowercased. Re-export both from `lib.rs`.
- `pub struct App` with `pub id: String` (desktop file ID), `pub path: PathBuf` and the `[Desktop Entry]` values it needs: `Exec`, `Name`, `Icon`, `Path`. Re-exported as `fileops::App`.
- `pub fn default_app(mime: &str, config_dirs: &[PathBuf], data_dirs: &[PathBuf], desktops: &[String]) -> Option<App>`, re-exported as `fileops::default_app`. It follows the two "suggested algorithms" of the MIME apps spec 1.0.1 (Reference):
  - Levels, in order: each config dir (its `mimeapps.list`, no desktop files), then each data dir (`<dir>/applications/mimeapps.list` and the desktop files under `<dir>/applications/`). `data_dirs` is `fileops::data_dirs` output, so its first entry is the data home. A missing file is an empty file.
  - At each level, `<desktop>-mimeapps.list` for each name in `desktops` (in order) comes before `mimeapps.list`; desktop-specific files give only `[Default Applications]`.
  - Desktop file IDs: the path below `applications/`, `/` replaced by `-` (subfolders are read recursively). An ID resolves to the file of the first data dir that has it.
  - Associated applications (in order): the spec's list with the blacklist: per level, `[Added Associations]` values for `mime` that are not blacklisted, then `[Removed Associations]` values go into the blacklist, then the level's desktop files whose `MimeType=` lists `mime` and are not blacklisted, then all of the level's desktop file IDs go into the blacklist. Duplicates are dropped. Only IDs that resolve to a valid entry count.
  - Valid entry: the `[Desktop Entry]` group has `Type=Application` and an `Exec`, has no `Hidden=true` and no `Terminal=true`. A `Hidden=true` file hides the ID for all later data dirs (it resolves first).
  - Default: per level, per `[Default Applications]` value for `mime` (semicolon list, in order), the first ID that resolves to a valid entry and is in the associated list. Without one at any level: the first associated application. Else `None`.
  - Parsing: `[Group]` lines, `key=value` (keys compared exactly, so `Name[fr]` is not `Name`), `#` comments and blank lines skipped; semicolon lists drop empty items; string values unescape `\s`, `\n`, `\t`, `\r`, `\\`.
  - The desktop files are read on each call and nothing is kept.
  - Mark `default_app` with `shortcut: no MIME subclass walk (text/x-csrc does not fall back to text/plain); load shared-mime-info subclasses when files without their own handler must open` and `shortcut: Terminal=true entries are skipped; add a terminal lookup when terminal apps must open files`.
- `App::argv(&self, file: &Path) -> Option<Vec<String>>`, the Desktop Entry spec "The Exec key" rules (Reference):
  - Split the unescaped `Exec` into arguments on spaces; a double-quoted part is one argument, and inside it `\"`, `` \` ``, `\$` and `\\` give the second char. An unclosed quote gives `None`; an empty command gives `None`.
  - Field codes: `%f` and `%F` give the file path; `%u` and `%U` give `fileops::file_uri(file)`; `%c` gives `Name`; `%k` gives the desktop file path; `%%` gives `%`. These are replaced in place inside an argument. `%i` as a whole argument gives `--icon` and the `Icon` value as two arguments (nothing without `Icon`). Other `%x` codes (`%d`, `%D`, `%n`, `%N`, `%v`, `%m`, unknown) are removed. An argument that is empty after a removal is dropped.
  - Without `%f`, `%F`, `%u` or `%U`, the file path is appended (as `xdg-open` does).
- Unit tests in `apps.rs` (desktop files and lists in `crate::test_util::TempDir`) and `xdg.rs`:
  - `argv_field_codes`: `foo %f`, `foo %U`, `foo %i %c %k 100%%`, `foo %d %f` (removed code);
  - `argv_quoting`: `"/opt/my app/run" --title="a \"b\"" %f`, and the file text `Exec=sh -c "echo \\"hi\\"" %f` gives `["sh", "-c", "echo \"hi\"", <path>]`;
  - `argv_appends_path_without_field_code` and `argv_unclosed_quote_is_none`;
  - `default_from_user_list`: `text/plain=missing.desktop;b.desktop;` in the config home picks `b.desktop`;
  - `default_must_be_associated`: a default that does not list the type and is not added is passed over for the first associated app;
  - `desktop_specific_list_first`: `sway-mimeapps.list` beats `mimeapps.list` in the same dir with `desktops = ["sway"]`, and is ignored with `desktops = []`;
  - `added_and_removed_associations`: an `[Added Associations]` ID comes first; a `[Removed Associations]` ID is not associated;
  - `hidden_entry_hides_lower`: `Hidden=true` in the data home hides the same ID in a later data dir;
  - `terminal_and_non_application_entries_skipped`;
  - `subfolder_desktop_id`: `applications/kde/foo.desktop` is `kde-foo.desktop`;
  - `no_app_is_none`;
  - `config_dirs_and_desktops` in `xdg.rs`: defaults, set values, relative values ignored, `sway:wlroots` gives `["sway", "wlroots"]`.

### Click and drag (`crates/desktop/src/dnd.rs`)

- A left press on an icon or its label no longer starts the drag. It stores a pending press: the `wl_pointer`, the pressed surface, the icon's surface, the press serial and the surface-local position.
- A motion of the same pointer while the press is pending starts the drag (same `create_drag_and_drop_source`, `start_drag` with the pressed surface and the stored serial, same `dnd source start uri=…` line) when `|dx| > 8 || |dy| > 8`. A left release clears the pending press.
- Double-click: a left press on the same icon (icon surface, from the icon or its label) by the same `wl_pointer`, with `time.wrapping_sub(last_time) <= 400` ms to the last press, opens the icon's entry (see Open) on that second press, and clears the last press and the pending press. Every other press becomes the last press. A drag start clears the last press.
- Two pure helpers with unit tests in `dnd.rs`: `past_drag_threshold(start, pos) -> bool` (8 px exact: `8` no, `9` yes, both axes, negative deltas) and `is_double_click(last: Option<(K, u32)>, key: &K, time: u32) -> bool` (same key within 400 ms yes; 401 ms no; other key no; `None` no; time before the last press, through `wrapping_sub`, no).

### Open (`crates/desktop/src/open.rs`, new; `crates/desktop/src/main.rs`)

- `State::open(&mut self, entry, uri)`:
  - a folder prints `open skip kind=folder uri=<uri>` (M1f replaces it);
  - a file: `mime = self.mime_db.mime_type(..)`, then `fileops::default_app(mime, &config_dirs(env), &data_dirs(env), &current_desktops(env))` with the process environment read at that moment; `None` prints `open uri=<uri> mime=<mime> app=none`; an `App` whose `argv` is `None` prints `warning: open <uri>: <id>: bad Exec` on stderr;
  - else `std::process::Command::new(argv[0]).args(&argv[1..])` with `stdin(Stdio::null())`, stdout and stderr inherited, `process_group(0)` (a Ctrl-C to the desktop's terminal does not reach the app), and `current_dir(Path)` when the entry has `Path`. `Ok` prints `open uri=<uri> mime=<mime> app=<id> pid=<pid>` and keeps the `Child` in `State::children`; `Err` prints `warning: open <uri>: <id>: <error>` on stderr.
- `Signals` gets `Signal::SIGCHLD`. The callback sets `exit` only for SIGINT and SIGTERM; SIGCHLD calls `State::reap`: each child whose `try_wait` gives a status prints `child pid=<pid> exit=<code>` (or `child pid=<pid> signal=<n>`) and is dropped from `children`. Children still running when the desktop exits are not killed.
- ~~`std::process::Command` resets the signal mask in the child~~ (false: Rust 1.100.1 std keeps the caller's mask, see Outcome). `fileops::App::command` builds the `Command` (argv, stdin null, `process_group(0)`, `current_dir`) and empties the signal mask in a `pre_exec` closure (`libc::sigprocmask`), so the app does not inherit the blocked SIGINT, SIGTERM and SIGCHLD; the smoke checks it (`sigblk=`).
- Mark `open` with `shortcut: no startup notification or xdg-activation token; pass XDG_ACTIVATION_TOKEN when new windows must get focus`.

### Test client (`crates/desktop/examples/dnd_client.rs`)

- New mode `dnd_client --click <x> <y> <gap_ms>`: after setup, move to the position, sync, wait 50 ms (as before the receive press: the new virtual pointer must reach the desktop first), then press and release, wait `gap_ms`, press and release, sync, print `client clicked`, exit 0. Button times come from the existing `time()`. The usage text and module comment name the mode.

### Smoke test (`bin/smoke`)

- Fixture, written before the main run, inside `$tmp` only:
  - `$tmp/home/.config/mimeapps.list`: `[Default Applications]` with `text/plain=missing.desktop;smoke-open.desktop;`;
  - `$tmp/home/.local/share/applications/smoke-open.desktop`: `Type=Application`, `Name=Smoke Open`, `Exec="$PWD/tests/smoke/smoke-open" %f`, `MimeType=text/plain;`;
  - `tests/smoke/smoke-open` (new, executable, in the repository): `#!/bin/sh`, prints `smoke-open argc=$# arg=$1 sigblk=<SigBlk of /proc/$$/status>` and exits 0.
- The main run start adds `XDG_CONFIG_DIRS="$tmp/xdg"` (a missing folder: no system `mimeapps.list`). With `HOME="$tmp/home"`, no `XDG_DATA_HOME` and `XDG_DATA_DIRS="$share"`, only the fixture files are read, so no real application can start. Fix the comment that says `$tmp/home` holds only the fontconfig cache.
- Before the open steps: no `open ` line in the run log (the earlier drags opened nothing).
- After the watch delete step and before `rss_kb` (the grid is the M1c grid again: `icon file.txt` at (32, 244), `notes.qqq` at (32, 354), `Folder` at (32, 134)), with a mark:
  1. Slow clicks: `"$client" --click 64 276 600`, exit 0, `client clicked`.
  2. Double-click: `"$client" --click 64 276 50`, exit 0. Wait for a `child pid=` line after the mark. Pass: the log after the mark has exactly one `open uri=$icon_uri mime=text/plain app=smoke-open.desktop pid=<n>` line, one `smoke-open argc=1 arg=$tmp/desktop/icon file.txt sigblk=0000000000000000` line (in any order with the `open` line: they come from two processes) and `child pid=<n> exit=0` with the same `<n>`; then `pgrep -P "$desk_pid"` finds no process within 10 s. Print `smoke: open file ok`.
  3. No application: `"$client" --click 64 386 50`; wait for `open uri=file://$tmp/desktop/notes.qqq mime=application/octet-stream app=none`. Print `smoke: open none ok`.
  4. Folder: `"$client" --click 64 166 50`; wait for `open skip kind=folder uri=file://$tmp/desktop/Folder`. Print `smoke: open folder ok`.
  5. The `open ` lines after the mark are exactly the three lines of steps 2–4 in that order (so step 1 opened nothing). Echo the `open`, `child` and `smoke-open` lines with `smoke: run: `.
- After these steps, the existing `rss_kb` line and the SIGTERM exit check are unchanged.

### Facts already settled

- Baseline tests: `dotdesktop` 35, `fileops` 42 (`cargo test --workspace` while writing this brief).
- No new crate: `std::process::Command` (`CommandExt::process_group`, stable since Rust 1.64) and calloop 0.14.5 `signals` (already enabled; `calloop::signals::Signal::SIGCHLD` exists, `Event::signal()` gives the signal) cover the launch and the reap. Amended during the run: the signal mask reset needs `libc` (already in `Cargo.lock`), see Decisions.
- `xdg-open` (`/usr/bin/xdg-open`, xdg-utils, `search_desktop_file`) replaces `%f`/`%F` with the path, `%u`/`%U` with the URI, `%c` with `Name`, `%i` with `--icon <Icon>`, and appends the target when no field code was replaced.
- Sway's `seatop_down` keeps sending `wl_pointer.motion` to the pressed surface while the button is down (implicit grab), so the press serial is still valid for `start_drag` at the first motion past the threshold. The receive mode of `dnd_client` moves the pointer to its own surface after the press and repeats the motion until the drag `enter` arrives, so the existing drag assertions hold with the threshold.
- Virtual pointer button times reach `wl_pointer.button` as the client sent them; times from two `dnd_client` runs are not comparable, which is why the last press is keyed by the `wl_pointer` (each client run makes a new virtual pointer, and the desktop a new `wl_pointer`).
- Fixture grid after the watch steps: `b.txt` (32, 24), `Folder` (32, 134), `icon file.txt` (32, 244), `notes.qqq` (32, 354), the long name (32, 464). The `dnd_client` surface covers (0, 0)–(64, 64) only.
- The headless Sway smoke shell has `SigBlk: 0000000000000000` for a plain `sh`/`bash` (checked while writing this brief).

Find out by running: `rss_kb` after the open steps; whether the `smoke-open` line comes before or after the desktop's `open` line.

## Decisions

- A drag starts at the first motion past 8 px after the press, not at the press (approved by delegation (user AFK): with a drag on press, the compositor's drag grab takes the release, so a click drops the icon on the desktop itself and a double-click cannot be seen; 8 px is GTK's `gtk-dnd-drag-threshold` default).
- Double-click: two presses on the same icon by the same `wl_pointer` within 400 ms, fired on the second press, with no distance check (approved by delegation (user AFK): 400 ms is GTK's `gtk-double-click-time` default; the same icon is a tighter check than a 5 px distance for 64 px targets).
- Default application per the MIME apps spec 1.0.1 suggested algorithms, with the desktop files read at each double-click and nothing cached, and no `mimeinfo.cache` (approved by delegation (user AFK): memory is the primary requirement; a few hundred small files per double-click is cheap; the spec defines the algorithm on `MimeType=`, and the cache can be stale).
- The lookup lives in `fileops` (approved by delegation (user AFK): the plan puts app launch in `fileops`, and the future file manager needs it).
- Without a field code the path is appended; `%u`/`%U` give a `file://` URI from `fileops::file_uri` (approved by delegation (user AFK): the `xdg-open` behaviour; the spec does not say what to do).
- No MIME subclass walk, `Terminal=true` entries skipped, `TryExec` and `DBusActivatable` ignored (`Exec` is used, which the spec keeps for compatibility), no startup notification (approved by delegation (user AFK): each needs more than this slice; each with a `shortcut:` or a follow-up line in the plan).
- Spawned apps get their own process group, are reaped on SIGCHLD and are not killed when the desktop exits (approved by delegation (user AFK): no zombies, and a desktop restart or Ctrl-C does not close the user's apps).
- A double-click on a folder only prints `open skip kind=folder …` (approved by delegation (user AFK): M1f opens folders through `org.freedesktop.FileManager1`).
- Double-clicks need the pointer that the data device binds; without `wl_data_device_manager` there is no pointer and no double-click (approved by delegation (user AFK): every compositor in RUST.md has it; a follow-up line in the plan).
- No new crate (approved by delegation (user AFK): std and calloop cover it). Amended during the run (approved by delegation (user AFK)): `fileops` gets a direct dependency on `libc` 0.2 (0.2.192, already in `Cargo.lock` through rustix, nix, calloop and others; no new package), because std does not reset the signal mask and `rustix` exposes `sigprocmask` only in its hidden libc-internal `runtime` module. Rejected: a spawn thread made before the mask is set (process signals would go to it and kill the desktop or lose SIGCHLD), unblocking around the spawn (pending signals would kill the desktop or be lost), a hand-written `extern "C"` `sigprocmask` (per-architecture `sigset_t` and `SIG_SETMASK`).
- The M0c follow-ups, the user's icon theme and font settings, and saved positions are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. Unit tests read and write only `TempDir` folders and start no process. Every smoke start of the desktop keeps `--desktop "$tmp/desktop"`, `HOME="$tmp/home"`, no `XDG_DATA_HOME`, `XDG_CONFIG_HOME` or `XDG_CACHE_HOME`, and its own `XDG_DATA_DIRS`; the main run also has `XDG_CONFIG_DIRS="$tmp/xdg"`, so the only application it can start is `tests/smoke/smoke-open`, which writes one line to stdout and exits. The fixture files are written only below `$tmp`. `grim` and the clients run only inside the smoke's headless Sway; no IPC to the user's session; only stored PIDs are killed; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no commits (reserved for the user).

## Reference

- [MIME apps spec 1.0.1](https://specifications.freedesktop.org/mime-apps-spec/latest-single/): "File name and location", "Adding/removing associations" (suggested algorithm), "Default Application" (suggested algorithm).
- [Desktop Entry spec](https://specifications.freedesktop.org/desktop-entry-spec/latest-single/): "Basic format of the file", "Possible value types" (escapes), "Recognized desktop entry keys" (`Type`, `Exec`, `Hidden`, `Terminal`, `Path`, `MimeType`), "The Exec key" (quoting and field codes), "Desktop File ID".
- `/usr/bin/xdg-open` (xdg-utils on Arch): `search_desktop_file`, the field-code replacement and append behaviour.
- `gtk-launch` / `gio open` (GLib, installed) as a manual comparison of which app a type opens with on the user's system; not run by the smoke.
- calloop 0.14.5 source `src/sources/signals.rs`; Rust std `std::process::Command`, `std::os::unix::process::CommandExt::process_group`.
- [Wayland `wl_pointer`](https://wayland.app/protocols/wayland#wl_pointer) (button `time`, implicit grab) and [`wl_data_device.start_drag`](https://wayland.app/protocols/wayland#wl_data_device:request:start_drag) (serial of the implicit grab).
- [docs/plans/RUST.md](../plans/RUST.md): "Freedesktop standards" ("Open a file" row), "Memory design".

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 35 `dotdesktop` and 42 `fileops` tests of M1d plus the new `apps.rs`, `xdg.rs` and `dnd.rs` tests of Scope.
2. No new crate — Check: `git diff --stat Cargo.lock`; `cargo tree -p fileops -e normal --depth 1`; `cargo tree -p dotdesktop -e normal --depth 1`. Pass (amended by delegation (user AFK), see Decisions): the only `Cargo.lock` change is `"libc"` in the `fileops` dependency list (no new `[[package]]`); `fileops` depends directly on `libc` 0.2 and `rustix` 1.x only; `dotdesktop` on `ab_glyph`, `calloop`, `fileops`, `resvg` and `smithay-client-toolkit` only.
3. Grid, watch and drags unchanged — Check: `bin/smoke`. Pass: exit 0; all M1d grid, label, system theme, pixel, watch, drop, outgoing drag and label drag assertions pass; no `open ` line before the open steps.
4. Double-click opens a file — Check: the same `bin/smoke` run. Pass: `smoke: open file ok`: the `open … app=smoke-open.desktop pid=<n>`, `smoke-open argc=1 arg=$tmp/desktop/icon file.txt sigblk=0000000000000000` and `child pid=<n> exit=0` lines of step 2, and no child of the desktop left.
5. Single clicks, no application, folder — Check: the same `bin/smoke` run. Pass: `smoke: open none ok`, `smoke: open folder ok`, and exactly the three `open ` lines of steps 2–4 after the mark, in order.
6. Exit — Check: the same `bin/smoke` run. Pass: the desktop exits 0 after SIGTERM; `smoke: ok`.
7. Stable, skip path, user session untouched — Check: 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; `pgrep -a 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open'`; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests` (the `[Desktop Entry]` group header of the fixture is the only allowed match); `grep -n '"\$bin"' bin/smoke | grep -vc -- '--desktop'`; `grep -n '"\$bin"' bin/smoke | grep -vc 'HOME="\$tmp/home"'`; `grep -n '"\$bin"' bin/smoke | grep -v -- '--probe' | grep -vc 'XDG_CONFIG_DIRS="\$tmp/xdg"'`; `grep -nE '^\s*(touch|mv|rm) "' bin/smoke | grep -vc '"\$tmp/desktop/'`. Pass: all 5 exit 0; the skip run exits 0 with `smoke: skip (sway not found)`; pgrep shows only the user's session processes (`sway`, `swaybg`, `swayidle`); the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the four `grep -vc` print `0`.
8. Records — this brief's Outcome (the open step log lines, the "Find out by running" results, `rss_kb`, the new test names); in [desktop-plan.md](desktop-plan.md): the M1 line with `M1e (done)`, the M1e row `done` with a link to this brief, the `Next:` line set to `M1f — double-click opens folders`, and follow-up lines under M1 for the shortcuts of this slice (MIME subclasses, terminal apps, startup notification or activation token, `TryExec`, `DBusActivatable`, pointer only with the data device); in [coding-standards.md](../memory/coding-standards.md): the `fileops` crate list includes the default application lookup and `Exec` expansion. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27. Evidence per checklist item:

1. Unit tests: `cargo test --workspace` exit 0: `dotdesktop` 37 (35 + `dnd::tests::drag_threshold_is_8_px_exact`, `dnd::tests::double_click_same_key_within_400_ms`), `fileops` 56 (42 + `xdg::tests::config_dirs_and_desktops` and 13 in `apps.rs`: `argv_field_codes`, `argv_quoting`, `argv_appends_path_without_field_code`, `argv_unclosed_quote_is_none`, `command_from_argv_and_path`, `default_from_user_list`, `default_must_be_associated`, `desktop_specific_list_first`, `added_and_removed_associations`, `hidden_entry_hides_lower`, `terminal_and_non_application_entries_skipped`, `subfolder_desktop_id`, `no_app_is_none`).
2. Crates (amended criterion): `git diff --stat Cargo.lock` is `1 insertion(+)`, the `"libc"` line in the `fileops` dependencies; no new `[[package]]`. `cargo tree -p fileops -e normal --depth 1`: `libc v0.2.192`, `rustix v1.1.7`. `cargo tree -p dotdesktop -e normal --depth 1`: `ab_glyph v0.2.32`, `calloop v0.14.5`, `fileops`, `resvg v0.51.0`, `smithay-client-toolkit v0.21.1`. Provenance of `libc` 0.2.192: crates.io, repository `https://github.com/rust-lang/libc` (Rust project), VCS sha1 `898887761a5c…`, cached `.crate` sha256 `8cccbe50…924308` equals the `Cargo.lock` checksum; it was already compiled into the binary through rustix, nix and calloop.
3. `bin/smoke` exit 0: all M1d grid, label, system theme, pixel, watch, drop, outgoing drag and label drag assertions pass with the 8 px drag threshold; no `open ` line before the open steps.
4. `smoke: open file ok`. Log lines (run 1, `$tmp` = `/tmp/tmp.cpNPEIN7us`):
   - `open uri=file://$tmp/desktop/icon%20file.txt mime=text/plain app=smoke-open.desktop pid=161440`
   - `smoke-open argc=1 arg=$tmp/desktop/icon file.txt sigblk=0000000000000000`
   - `child pid=161440 exit=0`
   - `pgrep -P` finds no child of the desktop after that.
5. `smoke: open none ok` (`open uri=file://$tmp/desktop/notes.qqq mime=application/octet-stream app=none`), `smoke: open folder ok` (`open skip kind=folder uri=file://$tmp/desktop/Folder`); the `open ` lines after the mark are exactly these three, in order, so the slow clicks (600 ms gap) opened nothing.
6. The desktop exits 0 after SIGTERM; `smoke: ok`.
7. 5 more `bin/smoke` runs: all exit 0. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`. `pgrep -a 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open'`: only the user's `sway`, `swaybg` and `swayidle`. `rg -n 'swaymsg|pkill|killall' bin tests crates`: nothing. `rg -n 'Desktop' bin tests`: only `bin/smoke:113:[Desktop Entry]`. The four `grep -vc` print `0`.
8. Records: this Outcome; [desktop-plan.md](desktop-plan.md) (M1 line, M1e row, `Next:` line, six M1e follow-ups); [coding-standards.md](../memory/coding-standards.md) (`fileops` list). `bin/check` exit 0.

Find out by running:

- `rss_kb` after the open steps: 10164, 10048, 10076, 10076, 10072, 10000, and 10188 in the final `bin/check` (M1d: 9940 – 10008); about +100 KB.
- The `smoke-open` line comes after the desktop's `open` line in all 6 runs: `spawn` returns when the `exec` succeeds, and the shell then still has to start.

Differences from Scope:

- The "settled fact" that `std::process::Command` resets the signal mask was false. First smoke run: `sigblk=0000000000004002` (SIGINT and SIGTERM; bash unblocks SIGCHLD itself). Proof outside the desktop: a std-only program started with SIGINT, SIGTERM and SIGCHLD blocked spawned `grep SigBlk /proc/self/status`, which printed `0000000000014002`, with and without `process_group(0)`. Fix: `fileops::App::command(file) -> Option<Command>` builds the command (argv, stdin null, `process_group(0)`, `current_dir(Path)`) and empties the mask in `pre_exec` with `libc::sigemptyset` and `libc::sigprocmask(SIG_SETMASK)` (both async-signal-safe); `State::open` only spawns it. This needs `libc` (see Decisions and criterion 2, both amended by delegation (user AFK)). `pre_exec` makes std use `fork`/`exec` instead of `posix_spawn`.
- `tests/smoke/smoke-open` reads `/proc/$$/status` with the `read` builtin, not `awk` in `$(...)`: bash blocks SIGINT (and SIGCHLD in a child wait) while it waits for a command substitution, so the first version printed `0000000000000002` even when started from an unblocked shell.
- The pending press keeps the icon's URI instead of the icon surface: the drag needs only the URI.
- `App` field names: `exec`, `name`, `icon`, `work_dir` (the `Path` key; `path` is the desktop file path).
- An `Exec` with only removed field codes (`%d`) gives `None` (bad Exec), not the bare file path as the command.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
