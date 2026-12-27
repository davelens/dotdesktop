# M1d goal: a file created, deleted or renamed in the desktop folder appears, disappears or changes on the desktop at once, through an inotify watch in `fileops` and a grid sync that keeps unchanged icons, proven on a fixture desktop folder in headless Sway

Fourth slice of milestone M1 (Icon grid) in [desktop-plan.md](desktop-plan.md). Predecessor: [M1c](desktop-m1c-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, five icons with labels on a fixture desktop folder, label pixel check through `grim`, drag from the icon and from its label, `rss_kb` 9096 – 9292). It builds on `crates/fileops/src/desktop.rs` (`Entry`, `Kind`, `list`), `crates/desktop/src/main.rs` (`State`, the first `configure` where the icons, rasters and labels are made, `shm_buffer`, the `icon …`, `label …` and `icons=` log lines), `crates/desktop/src/icon.rs` (`DesktopIcon::new`, `grid_position`, `LABEL_OFFSET`, `_label_parts` "kept for M1d"), `crates/desktop/src/dnd.rs` (`pointer_frame`, which finds the pressed icon in `State::icons`) and `bin/smoke`. It implements the "Folder changes: inotify" row of RUST.md "Freedesktop standards" (with a different crate, see Decisions) and the "inotify" part of the M1 line in the plan.

## Slicing

- M1a (done): `fileops` crate, placeholder icon grid from the desktop folder, drag from any icon, fixture smoke test.
- M1b (done): MIME type per entry, Icon Theme spec lookup, SVG and PNG rasters, one shared raster per MIME type.
- M1c (done): labels in a 96 px wide label subsurface per icon.
- **M1d**: inotify watch: a create, delete or rename in the desktop folder updates the grid.
- M1e: double-click on a file opens it through `mimeapps.list` and its `.desktop` entry; fixture smoke test.
- M1f: double-click on a folder calls `org.freedesktop.FileManager1.ShowFolders`; private D-Bus smoke test. Last slice of M1.

Slicing approved by delegation (user AFK) in M1a. This slice keeps the order and the M1d row text.

## Scope

### Watch (`crates/fileops/src/watch.rs`, new; `crates/fileops/src/lib.rs`, `crates/fileops/Cargo.toml`)

- Dependency: `rustix = { version = "1", default-features = false, features = ["fs", "std"] }` in `crates/fileops/Cargo.toml`. Do the provenance check of `project-conventions` first. Expected new `Cargo.lock` packages: none (`rustix` 1.1.7 with the `fs` feature is already in the tree through `calloop`, `polling` and `wayland-backend`; its dependencies `bitflags`, `errno`, `libc`, `linux-raw-sys` are locked).
- `pub struct Watch` holding the inotify `OwnedFd`, `impl AsFd for Watch`, re-exported as `fileops::Watch`.
- `pub fn new(dir: &Path) -> io::Result<Watch>`: `rustix::fs::inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)`, then `add_watch(&fd, dir, WatchFlags::CREATE | DELETE | MOVED_FROM | MOVED_TO | DELETE_SELF | MOVE_SELF | ONLYDIR)`. No `MODIFY`, `ATTRIB` or `CLOSE_WRITE`: content and metadata changes do not change an icon (the MIME type comes from the name).
- `pub fn drain(&self) -> io::Result<usize>`: reads all pending events with `inotify::Reader` over a 4096-byte `MaybeUninit<u8>` buffer until `Errno::WOULDBLOCK`, and gives their count (`0` when none are pending). Other errors are returned as `io::Error`. The event contents are not used: the caller lists the folder again (see Grid sync), which also covers `IN_Q_OVERFLOW`.
- Mark `new` with `shortcut: no watch when the folder is missing at start, and none again after it is deleted or moved; watch the parent folder when that matters`.
- Unit tests in `watch.rs` (with `crate::test_util::TempDir`; inotify events are queued in the syscall, so each `drain` right after a file operation is deterministic):
  - `new_on_missing_dir_is_err`: `Watch::new` on a missing path is `Err`;
  - `no_change_no_events`: `drain` right after `new` gives `0`;
  - `create_is_event`: `fs::write` of a new file, then `drain` ≥ 1, then `drain` = 0;
  - `rename_is_event`: `fs::rename` of a file in the folder gives `drain` = 2 (`MOVED_FROM`, `MOVED_TO`);
  - `delete_is_event`: `fs::remove_file` gives `drain` ≥ 1;
  - `content_write_is_no_event`: `fs::write` to an existing file gives `drain` = 0.

### Grid sync (`crates/desktop/src/main.rs`, `crates/desktop/src/icon.rs`)

- In `main`, after the `desktop dir=…` line: `fileops::Watch::new(&desktop)`. `Ok` prints `watch dir=<desktop>` and inserts a `calloop::generic::Generic::new(watch, Interest::READ, Mode::Level)` source; `Err` prints `warning: watch <dir>: <error>` on stderr and the desktop runs without a watch. In the callback: `drain` through `get_ref()`; an error prints `warning: watch: <error>` and gives `PostAction::Remove`; a count of `0` does nothing; else the desktop folder is listed again (`fileops::list`; an error prints `warning: desktop folder <dir>: <error>` and counts as an empty folder) and synced.
- Before the first configure, a watch event replaces `State::entries` and prints nothing. `State` gets `desktop: PathBuf` and the output height of the first configure (the grid height).
- One sync method on `State` makes the icons from a new entry list. The first configure calls it with `State::entries` (all entries are new); the watch callback calls it with the new list. Behaviour:
  - an old icon is kept when the new list has an equal `fileops::Entry` (name, path and kind; add `Hash` to its derives when a map is used). A rename is a removed entry plus a new entry; a file replaced by a folder of the same name is also remove plus new;
  - each removed icon prints `remove uri=<uri>` (in old grid order) and is destroyed: label subsurface, label surface and label buffer, then icon subsurface and icon surface. The shared raster and the placeholder buffers stay;
  - then, for each new entry in grid order (index `i`, `icon::grid_position(i, height)`): a kept icon at a new position gets `set_position` and prints `move x=<x> y=<y> uri=<uri>`; a kept icon at the same position prints nothing; a new entry is made exactly as in M1c and prints its `icon …` and `label …` lines;
  - the last line is `icons=<n> rasters=<m> labels=<k>`: `n` icons now, `m` raster buffers in the cache, `k` icons with a label now;
  - an update (not the first configure) prints `watch entries=<n>` first;
  - after the sync, the layer surface commits (sync mode: new icons, positions and removals of subsurfaces apply with it).
- The raster cache (`HashMap` of MIME type to icon path and buffer) moves from the first configure into `State`, so new entries share the rasters of M1b. Mark it with `shortcut: rasters stay cached after their last icon is removed; free them when many MIME types come and go`.
- The font file is read and parsed only when a sync has new entries, and dropped at the end of that sync (M1c decision: no font data between redraws).
- `DesktopIcon` keeps its `entry: fileops::Entry` and its position, renames `_subsurface` and `_label_parts` (now used), and gets `set_position(&mut self, (x, y))` and `destroy(self)`. `SIZE`, `grid_position`, `LABEL_OFFSET` and the three grid tests stay unchanged.
- The first-configure output stays exactly as in M1c (no `watch entries` and no `move` lines), so the M1c smoke assertions stay valid.
- Mark the callback with `shortcut: one full list per wakeup, no debounce; coalesce bursts when large copies into the desktop folder show lag`.

### Smoke test (`bin/smoke`)

- The probe run is unchanged (it exits after the first configure).
- Main run: the log has `watch dir=$tmp/desktop` once. The `sed` that echoes grid lines also echoes `watch`, `move` and `remove` lines.
- Factor the pixel retry loop into a function (`pixel <x> <y> <want>`, same 20 tries, same `smoke: pixel x=… y=… rgb=…` and `smoke: pixel tries=…` lines) and keep the five M1c calls.
- Add a helper that waits up to 10 s for an extended regex in the run log after a given line count (`tail -n +$((n + 1))`), and compare exact lines only in that part of the log.
- After the label drag and before `rss_kb`, three steps. With `fc-match`, `L` below is `6` for steps 1 and 2 and `5` for step 3; without it, `0` and no label lines are expected:
  1. Create: `touch "$tmp/desktop/apple.txt"`. Expected after the mark, in order (the `label` line by the regex `^label x=16 y=92 w=96 h=[0-9]+ lines=1 elided=no name=apple\.txt$`):
     - `watch entries=6`
     - `icon x=32 y=24 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/apple.txt`
     - the `label` line
     - `move x=32 y=134 uri=file://$tmp/desktop/b.txt`
     - `move x=32 y=244 uri=file://$tmp/desktop/Folder`
     - `move x=32 y=354 uri=$icon_uri`
     - `move x=32 y=464 uri=file://$tmp/desktop/notes.qqq`
     - `move x=32 y=574 uri=$long_uri`
     - `icons=6 rasters=2 labels=L`

     Pixels: (64, 56) `26a269`, (64, 166) `26a269`, (64, 276) `c01c28`, (64, 386) `26a269`, (64, 496) `3584e4`, (64, 606) `26a269`.
  2. Rename: `mv "$tmp/desktop/apple.txt" "$tmp/desktop/zz.qqq"`. Expected after the mark, in order (the `label` line by `^label x=16 y=642 w=96 h=[0-9]+ lines=1 elided=no name=zz\.qqq$`):
     - `watch entries=6`
     - `remove uri=file://$tmp/desktop/apple.txt`
     - `move x=32 y=24 uri=file://$tmp/desktop/b.txt`
     - `move x=32 y=134 uri=file://$tmp/desktop/Folder`
     - `move x=32 y=244 uri=$icon_uri`
     - `move x=32 y=354 uri=file://$tmp/desktop/notes.qqq`
     - `move x=32 y=464 uri=$long_uri`
     - `icon x=32 y=574 size=64 mime=application/octet-stream icon=none uri=file://$tmp/desktop/zz.qqq`
     - the `label` line
     - `icons=6 rasters=2 labels=L`

     Pixels: (64, 56) `26a269`, (64, 166) `c01c28`, (64, 276) `26a269`, (64, 386) `3584e4`, (64, 496) `26a269`, (64, 606) `3584e4`.
  3. Delete: `rm "$tmp/desktop/zz.qqq"`. Expected after the mark, in order: `watch entries=5`, `remove uri=file://$tmp/desktop/zz.qqq`, `icons=5 rasters=2 labels=L`. Pixel: (64, 606) `000000`.
- Each step prints `smoke: watch create ok`, `smoke: watch rename ok`, `smoke: watch delete ok`. The pixel checks run only when `grim` is installed (as in M1c).
- After the three steps, the existing `rss_kb` line and the SIGTERM exit check are unchanged.

### Facts already settled

- `rustix` 1.1.7 (`Cargo.lock`, checksum `78fc2861…`) is built with the features `alloc`, `default`, `event`, `fs`, `net`, `pipe`, `process`, `shm`, `std`, `time` (`cargo tree -e features -i rustix`). `rustix::fs::inotify` exists with the `linux_raw` backend (Linux on x86_64 and aarch64, glibc and musl): `init(CreateFlags) -> io::Result<OwnedFd>`, `add_watch(fd, path, WatchFlags) -> io::Result<i32>`, `Reader::new(fd, &mut [MaybeUninit<u8>])`, `Reader::next() -> io::Result<Event>` (fails with `Errno::AGAIN` = `WOULDBLOCK` on a non-blocking fd with no events). `WatchFlags` has `CREATE`, `DELETE`, `MOVED_FROM`, `MOVED_TO`, `DELETE_SELF`, `MOVE_SELF`, `ONLYDIR`; `CreateFlags` has `CLOEXEC`, `NONBLOCK`. Source: `$CARGO_HOME/registry/src/*/rustix-1.1.7/src/fs/inotify.rs`, `src/backend/linux_raw/fs/inotify.rs` (`CARGO_HOME=/home/davelens/.local/share/cargo`).
- `calloop` 0.14.5 `sources::generic::Generic` gives the callback `&mut NoIoDrop<F>`; `NoIoDrop::get_ref()` is safe, and `NoIoDrop<F: AsFd>` is `AsFd`.
- `std::fs::rename` within one folder emits `IN_MOVED_FROM` and `IN_MOVED_TO` after the directory entry has changed, so a list after any event sees the final state.
- The headless output (`tests/smoke/sway.conf`) is black where no surface is: `grim` gives `000000` at (64, 606), (64, 56) and (600, 400) with no client (checked while writing this brief).
- Grid at height 720: 6 rows, so the sixth icon is (32, 574), its label at (16, 642). Fixture icon centre colours: `text/plain` (hicolor `text-x-generic.svg`) `26a269`, `inode/directory` (`folder.png`) `c01c28`, the `application/octet-stream` placeholder `3584e4`.
- Case-insensitive order after step 1: `apple.txt`, `b.txt`, `Folder`, `icon file.txt`, `notes.qqq`, the long name; after step 2: `b.txt`, `Folder`, `icon file.txt`, `notes.qqq`, the long name, `zz.qqq`.
- Baseline tests: `dotdesktop` 35, `fileops` 36.

Find out by running: whether one `touch`, `mv` or `rm` gives one sync or more (record the number of `watch entries=` lines per step); `rss_kb` with the watch.

## Decisions

- `rustix::fs::inotify` instead of RUST.md's `notify` crate (approved by delegation (user AFK): memory is the primary requirement; `rustix` with `fs` is already compiled into the desktop, so it adds no package; `notify` adds a watcher thread, a channel and several crates for features that one folder does not need. The inotify fd goes straight into the calloop event loop, so no thread is needed. It changes the RUST.md "Language: Rust" "Folder watching" row, updated in the records).
- The watch lives in `fileops` (approved by delegation (user AFK): the plan's M1 line puts inotify in `fileops`, and the future file manager needs the same watch).
- Each wakeup lists the folder again and syncs by equal `Entry`, instead of applying each inotify event (approved by delegation (user AFK): a list of the desktop folder is cheap; it covers create, delete, rename, moves into and out of the folder, queue overflow and kind changes with one code path, and it always ends at the real folder state).
- A rename is shown as a removed icon plus a new icon at the new name's grid position (approved by delegation (user AFK): positions come from the sorted grid until M2 adds saved positions; M2 renames from the desktop itself update the saved key).
- Kept icons keep their subsurfaces and buffers; only their position changes (approved by delegation (user AFK): no redraw or new buffer for unchanged entries; RUST.md "Memory design").
- No debounce, no watch for a missing or deleted desktop folder, rasters stay cached (approved by delegation (user AFK): enough for a desktop folder; each recorded as a `shortcut:`).
- An icon removed during its own outgoing drag is destroyed like any other; the compositor ends the drag (approved by delegation (user AFK): rare; M3 owns drag behaviour).
- New direct dependency: `rustix` 1 in `fileops`, after the provenance check of `project-conventions`; record the crate, version and the (expected empty) new `Cargo.lock` packages in the Outcome (approved by delegation (user AFK): coding-standards rule).
- Double-click, the user's font and icon theme settings and the M0c follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. Unit tests watch only `TempDir` folders. Every smoke start of the desktop keeps `--desktop "$tmp/desktop"`, `HOME="$tmp/home"`, no `XDG_DATA_HOME`, `XDG_CONFIG_HOME` or `XDG_CACHE_HOME`, and its own `XDG_DATA_DIRS`; the smoke's `touch`, `mv` and `rm` act only in `$tmp/desktop`. `grim` and the clients run only inside the smoke's headless Sway; no IPC to the user's session; only stored PIDs are killed; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no commits (reserved for the user).

## Reference

- `inotify(7)` (`man 7 inotify`: event masks, `IN_MOVED_FROM`/`IN_MOVED_TO` cookies, `IN_Q_OVERFLOW`, `IN_IGNORED`, "Limitations and caveats").
- rustix 1.1.7 source in `$CARGO_HOME/registry/src/*/rustix-1.1.7/src/fs/inotify.rs` and [docs.rs/rustix/1.1.7/rustix/fs/inotify](https://docs.rs/rustix/1.1.7/rustix/fs/inotify/index.html).
- calloop 0.14.5 source `src/sources/generic.rs` and [docs.rs/calloop/0.14.5](https://docs.rs/calloop/0.14.5/calloop/generic/struct.Generic.html).
- [Wayland `wl_subsurface`](https://wayland.app/protocols/wayland#wl_subsurface) (`set_position` applied on the parent commit; `destroy` unmaps at once).
- [docs/plans/RUST.md](../plans/RUST.md): "Language: Rust" (Folder watching row), "Memory design", "Freedesktop standards".

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 35 `dotdesktop` and 36 `fileops` tests of M1c plus the six `watch` tests of Scope.
2. Provenance — Check: `cargo tree -p fileops -e normal --depth 1`; `cargo tree -p dotdesktop -e normal --depth 1`; `git diff --stat Cargo.lock`. Pass: `fileops` depends directly on `rustix` 1.x only; `dotdesktop` depends directly on `ab_glyph` 0.2.x, `calloop`, `fileops`, `resvg` 0.51.x and `smithay-client-toolkit` only; `Cargo.lock` gains no `[[package]]`; the Outcome records the provenance check.
3. Grid on the fixture folder unchanged — Check: `bin/smoke`. Pass: exit 0; all M1c grid, label, system theme, pixel and label pixel assertions pass; the run log has `watch dir=$tmp/desktop` once.
4. Create — Check: the same `bin/smoke` run. Pass: `smoke: watch create ok`: the step 1 lines of Scope in order after the mark, and its six pixels.
5. Rename — Check: the same `bin/smoke` run. Pass: `smoke: watch rename ok`: the step 2 lines of Scope in order after the mark, and its six pixels.
6. Delete — Check: the same `bin/smoke` run. Pass: `smoke: watch delete ok`: the step 3 lines of Scope in order after the mark, and `smoke: pixel x=64 y=606 rgb=000000`.
7. Drags, drops and exit — Check: the same `bin/smoke` run. Pass: all M1c drag and drop assertions pass; the desktop exits 0 after SIGTERM.
8. Stable, skip path, user session untouched — Check: 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; `pgrep -a 'sway|dotdesktop|dnd_client|grim|fc-match'`; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `grep -n '"\$bin"' bin/smoke | grep -vc -- '--desktop'`; `grep -n '"\$bin"' bin/smoke | grep -vc 'HOME="\$tmp/home"'`; `grep -nE '^\s*(touch|mv|rm) "' bin/smoke | grep -vc '"\$tmp/desktop/'` (the cleanup `rm -rf "$tmp"` does not match the first pattern). Pass: all 5 exit 0; the skip run exits 0 with `smoke: skip (sway not found)`; pgrep shows only the user's session processes (`sway`, `swaybg`, `swayidle`); both `rg` find nothing; the three `grep -vc` print `0`.
9. Records — this brief's Outcome (the smoke `watch dir`, the three steps' log lines and pixel lines with tries, the "Find out by running" results, `rss_kb`, the provenance check); in [desktop-plan.md](desktop-plan.md): the M1 line with `M1d (done)`, the M1d row `done` with a link to this brief, the `Next:` line set to `M1e — double-click opens files`, and follow-up lines under M1 for any `shortcut:` of this slice the user may want later (missing or deleted desktop folder, debounce); in [RUST.md](../plans/RUST.md): the "Folder watching" row says `rustix` (`fs::inotify`, in the event loop); in [coding-standards.md](../memory/coding-standards.md): the `fileops` crate list includes the inotify watch. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27.

1. Unit tests: `cargo test --workspace` exit 0: `dotdesktop` 35, `fileops` 42 (36 of M1c plus the six `watch` tests `new_on_missing_dir_is_err`, `no_change_no_events`, `create_is_event`, `rename_is_event`, `delete_is_event`, `content_write_is_no_event`).
2. Provenance: `cargo tree -p fileops -e normal --depth 1` gives `rustix v1.1.7` only; `cargo tree -p dotdesktop -e normal --depth 1` gives `ab_glyph v0.2.32`, `calloop v0.14.5`, `fileops`, `resvg v0.51.0`, `smithay-client-toolkit v0.21.1`. `git diff Cargo.lock` adds only `dependencies = ["rustix"]` to the `fileops` package: no new `[[package]]`. Provenance check of `rustix` 1.1.7: crates.io index; the cached `.crate` SHA-256 is `78fc28619c8989d5a51b5e9d2aa50debdfbb0ede0659b117f31a1bf800072f51`, equal to the `Cargo.lock` checksum; repository `github.com/bytecodealliance/rustix` (Bytecode Alliance; authors Dan Gohman, Jakub Konka; `.cargo_vcs_info.json` sha1 `643f13e`); `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`; already in the tree through `calloop`, `polling`, `wayland-backend` and `smithay-client-toolkit`; no similar names in the tree.
3. Grid unchanged: `bin/smoke` exit 0; all M1c grid, label, system theme, pixel (`tries=1` each) and label pixel (`tries=1 lit=55`) assertions pass; `smoke: run: watch dir=$tmp/desktop` once.
4. Create (`smoke: watch create ok`; `$share` = `tests/smoke/share`):
   - `watch entries=6`
   - `icon x=32 y=24 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/apple.txt`
   - `label x=16 y=92 w=96 h=14 lines=1 elided=no name=apple.txt`
   - `move x=32 y=134 uri=file://$tmp/desktop/b.txt`, `move x=32 y=244 uri=file://$tmp/desktop/Folder`, `move x=32 y=354 uri=file://$tmp/desktop/icon%20file.txt`, `move x=32 y=464 uri=file://$tmp/desktop/notes.qqq`, `move x=32 y=574 uri=file://$tmp/desktop/zebra%20notes%20with%20a%20file%20name%20far%20too%20long%20for%20two%20lines.txt`
   - `icons=6 rasters=2 labels=6`
   - Pixels: `x=64 y=56 rgb=26a269`, `x=64 y=166 rgb=26a269`, `x=64 y=276 rgb=c01c28`, `x=64 y=386 rgb=26a269`, `x=64 y=496 rgb=3584e4`, `x=64 y=606 rgb=26a269`, each `tries=1`.
5. Rename (`smoke: watch rename ok`):
   - `watch entries=6`, `remove uri=file://$tmp/desktop/apple.txt`
   - `move x=32 y=24 …/b.txt`, `move x=32 y=134 …/Folder`, `move x=32 y=244 …/icon%20file.txt`, `move x=32 y=354 …/notes.qqq`, `move x=32 y=464 …/zebra%20notes…lines.txt`
   - `icon x=32 y=574 size=64 mime=application/octet-stream icon=none uri=file://$tmp/desktop/zz.qqq`
   - `label x=16 y=642 w=96 h=14 lines=1 elided=no name=zz.qqq`
   - `icons=6 rasters=2 labels=6`
   - Pixels: `x=64 y=56 rgb=26a269`, `x=64 y=166 rgb=c01c28`, `x=64 y=276 rgb=26a269`, `x=64 y=386 rgb=3584e4`, `x=64 y=496 rgb=26a269`, `x=64 y=606 rgb=3584e4`, each `tries=1`.
6. Delete (`smoke: watch delete ok`): `watch entries=5`, `remove uri=file://$tmp/desktop/zz.qqq`, `icons=5 rasters=2 labels=5`; `smoke: pixel x=64 y=606 rgb=000000`, `tries=1`.
7. Drags, drops and exit: all M1c drop, outgoing drag and label drag assertions pass; the desktop exits 0 after SIGTERM.
8. Stable and safe: 5 more consecutive `bin/smoke` runs exit 0 (`rss_kb` 10008, 9968, 10008, 9952, 9996; every pixel `tries=1`); `SWAY_BIN=/nonexistent bin/smoke` exits 0 with `smoke: skip (sway not found)`; `pgrep -a 'sway|dotdesktop|dnd_client|grim|fc-match'` shows only the session's `sway`, `swaybg`, `swayidle`; both `rg` find nothing; the three `grep -vc` print `0`.
9. Records: this Outcome; [desktop-plan.md](desktop-plan.md) (M1 line `M1d (done)`, M1d row done with link, `Next: M1e — double-click opens files`, M1d follow-ups: missing or deleted desktop folder, debounce, raster cache, font re-read heap growth); [RUST.md](../plans/RUST.md) "Folder watching" row `rustix` (`fs::inotify`, in the event loop); [coding-standards.md](../memory/coding-standards.md) `fileops` list has the inotify watch. `bin/check` exit 0.

Find out by running:

- Syncs per step: one `watch entries=` line for each of `touch`, `mv` and `rm`, in all 7 runs (`smoke: watch <step> syncs=1`). The `mv` gives its `MOVED_FROM` and `MOVED_TO` in one wakeup.
- `rss_kb` with the watch: 9940 – 10008 at the end (M1c: 9096 – 9292). Before the first change it is 9248 – 9396; the first change adds about 700 KB, and later changes add nothing. Cause (measured with the `[heap]` `Rss` in `/proc/<pid>/smaps`: 144 KB → 852 KB): a sync with new entries reads the 760 KB DejaVu Sans file again. The first read (at configure) was above glibc's mmap threshold and went back to the kernel on free, which raised the dynamic threshold; the second read then comes from the heap and stays there after its free. Recorded as a follow-up (map the font file or keep the font); approved by delegation (user AFK): no RSS limit in this slice's checklist, the cost is bounded (one buffer, reused by later syncs), and a fix needs `mmap` (rustix `mm` feature, `unsafe`) outside this slice's Scope.

Differences from Scope:

- The watch callback calls `drain` through `NoIoDrop`'s `Deref` (`watch.drain()`): calloop 0.14.5 has `get_ref` on `Generic`, not on `NoIoDrop`.
- `Hash` is added to both `Entry` and `Kind` (the sync keeps icons in a `HashMap<Entry, DesktopIcon>`).
- `DesktopIcon::new` takes the entry as a new argument (8 arguments, `#[allow(clippy::too_many_arguments)]`).
- The smoke prints `smoke: watch <step> syncs=<n>` for the "Find out by running" count, and echoes the step log lines (`smoke: run: …`) after the delete step.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
