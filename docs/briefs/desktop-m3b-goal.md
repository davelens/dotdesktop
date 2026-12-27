# M3b goal: a drop of `file://` files and folders on the desktop copies them (or moves them, when the negotiated action is `move`) into the desktop folder without overwrite, and each new icon takes the cell under the drop, proven by unit tests on temporary folders and by drop copy, move and conflict blocks in headless Sway

Second slice of milestone M3 (Drag and drop) in [desktop-plan.md](desktop-plan.md). Predecessor: [M3a](desktop-m3a-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 63 and `fileops` 68 tests, the three `dnd … events ok` smoke lines, `rss_kb` 14132 – 14360 in the debug build). It builds on `crates/desktop/src/dnd.rs` (`State::dnd_event` and its `DndEvent::Drop` arm, `DataDeviceHandler::enter` and `drop_performed`), `crates/desktop/src/dnd/machine.rs` (`DndEvent::Drop { transfer, action, pos }`), `crates/desktop/src/main.rs` (`State::sync`, `State::saved`, `State::desktop`, `State::height`), `crates/desktop/src/positions.rs` (`Cell`, `place`), `crates/desktop/src/icon.rs` (`cell_position`, `grid_rows`, `LABEL_OFFSET`, `DesktopIcon::position`, `surface`, `label`), `crates/fileops/src/uri.rs` (`file_uri`), `crates/fileops/src/rename.rs` (`renameat_with` with `RenameFlags::NOREPLACE`), `crates/desktop/examples/dnd_client.rs` (send mode) and `bin/smoke` (the "Accepted drop" block, the "Positions" blocks and the restart block). It implements the "desktop handlers: drop on empty area" line of RUST.md "Layers" and the `fileops` "copy, move" line of RUST.md "Workspace layout".

## Slicing

- M3a (done): dnd core and transfer formats: `fileops::transfer`, the dnd core (`dnd/machine.rs`) that emits `DndEvent`s, the desktop handler that logs them.
- **M3b**: drop on the empty desktop: the handler copies the dropped `file://` files and folders into the desktop folder (move when the negotiated action is `move`), never overwriting; a dropped entry takes the cell under the drop position when it is free; `file://` URIs decode to paths (percent-decoding, empty host and `localhost`).
- M3c: drop on a folder icon: the icon under the pointer is highlighted while a drag moves over it (`DndEvent::Motion`), and a drop copies or moves into that folder.
- M3d: outgoing drag of real icons: the URIs of all selected icons, the icon raster as the drag icon, actions `copy` and `move`, the source write through a calloop source instead of a blocking write.
- M3e: move on the desktop: a drag of desktop icons dropped on the desktop itself moves them to the cells under the drop (saved positions, no file operation); the user's Nautilus hand check of both directions (the M3 gate). Last slice of M3.

Slicing approved by delegation (user AFK) in the [M3a brief](desktop-m3a-goal.md#slicing); this slice keeps it.

## Scope

### `file://` URI to path (`crates/fileops/src/uri.rs`)

- `pub fn file_path(uri: &str) -> Option<PathBuf>`: the inverse of `file_uri`, with the rules of GLib `g_filename_from_uri`, for local files only:
  - the scheme `file:` (ASCII case-insensitive); else `None`;
  - when the rest starts with `//`: the authority up to the next `/` is empty or `localhost` (ASCII case-insensitive); another host gives `None`; `file:/path` (no authority) is accepted, as GLib does;
  - the path starts with `/`; else `None`;
  - a `#` anywhere in the URI gives `None` (GLib rejects fragments);
  - `%XX` with two hex digits decodes to one byte; a bad or short escape gives `None`; a decoded `\0` or `/` (`%00`, `%2F`) gives `None`; other bytes stay as they are (`?` is a literal char);
  - the bytes become the path through `OsStr::from_bytes` (non-UTF-8 names work).
- Module comment: `file://` URIs (RFC 8089), both directions.
- `lib.rs`: `pub use uri::{file_path, file_uri};`.
- Unit tests first: `file_path_decodes` (`file:///tmp/a%20b%23%3F%25%C3%A9` → `/tmp/a b#?%é`; `file:///tmp/x%FF` → the bytes `/tmp/x\xFF`; `file:///tmp/a?b` → `/tmp/a?b`); `file_path_hosts_and_case` (`file://localhost/tmp/a`, `FILE://LOCALHOST/tmp/a` and `file:/tmp/a` → `/tmp/a`); `file_path_round_trip` (`file_path(&file_uri(p)) == Some(p)` for `/tmp/a b#?%é`, `/a-._~b` and the non-UTF-8 `/tmp/x\xFF`); `file_path_rejects` (`""`, `http://localhost/a`, `file://host/a`, `file://localhost`, `file:a`, `file:///a%2Fb`, `file:///a%00`, `file:///a%zz`, `file:///a%2`, `file:///a#b` → `None`).

### Copy and move into a folder (`crates/fileops/src/copy.rs`, new)

- Module comment: copy and move into a folder, never over an existing name.
- `pub fn copy_into(src: &Path, dir: &Path) -> io::Result<PathBuf>`: the target is `dir.join(src.file_name())` (no file name, for example `/`: `InvalidInput`); when `src` is a real folder (`symlink_metadata`, not a symlink to a folder) and `dir.canonicalize()?` starts with `src.canonicalize()?`: `InvalidInput` "cannot copy a folder into itself", before anything is made; then the recursive copy; returns the target.
- The recursive copy, by `fs::symlink_metadata(src)` file type:
  - symlink: `std::os::unix::fs::symlink(fs::read_link(src)?, target)` (the link itself, not its target; fails with `AlreadyExists` on a present name);
  - folder: `fs::create_dir(target)` (fails with `AlreadyExists`), each `read_dir` entry copied into it, then `fs::set_permissions(target, meta.permissions())` (after the children, so that a read-only source folder does not block them); the first error stops the copy and is returned;
  - regular file: `File::open(src)`, then `OpenOptions::new().write(true).create_new(true).open(target)` (fails with `AlreadyExists`), `io::copy`, `set_permissions(meta.permissions())`; when the copy or the permissions fail, the target file that this call made is removed and the error returned;
  - other types (socket, FIFO, device): `Unsupported` "not a file, folder or symlink".
- `pub fn move_into(src: &Path, dir: &Path) -> io::Result<PathBuf>`: the same target; `renameat_with(CWD, src, CWD, &target, RenameFlags::NOREPLACE)` (as `rename.rs`); `Errno::XDEV` (another filesystem) → `move_by_copy(src, dir)`; other errors are returned (`EEXIST` → `AlreadyExists`, a folder into itself → `EINVAL` from the kernel).
- `fn move_by_copy(src: &Path, dir: &Path) -> io::Result<PathBuf>`: `copy_into(src, dir)?`, then remove the source only after the full copy succeeded: `fs::remove_dir_all` for a real folder, `fs::remove_file` for a file or a symlink.
- `lib.rs`: `pub mod copy;` in the module list and `pub use copy::{copy_into, move_into};`.
- Unit tests first (`TempDir`, as `rename.rs`): `copy_file_into` (content and the `0o640` mode copied; the source stays); `copy_folder_into` (a folder with a file, a subfolder with a file, and a symlink `link -> file.txt` gives the same tree; the link is a symlink with the same target); `copy_keeps_existing_target` (a present `dir/a` gives `AlreadyExists`, its content is unchanged); `copy_into_itself_rejected` (`copy_into(d, &d.join("sub"))` gives `InvalidInput`; `d/sub/d` is not made); `copy_rejects_special_file` (a socket made with `std::os::unix::net::UnixListener::bind` gives `Unsupported`; no target is left); `move_into_renames` (the source is gone; the target has the content); `move_keeps_existing_target` (`AlreadyExists`; source and target unchanged); `move_by_copy_removes_source` (a folder tree: the target has the tree, the source folder is gone).

### Grid cells for a drop (`icon.rs`, `positions.rs`)

- `icon::cell_at((x, y): (i32, i32), rows: u32) -> Cell`: `column = (x - MARGIN).max(0) / CELL_W`, `row = ((y - MARGIN).max(0) / CELL_H).min(rows - 1)`. Unit test `cell_at_grid` (`rows` 6: `(640, 360)` → `(6, 3)`; `(640, 386)` → `(6, 3)`; `(0, 0)` and `(-5, -5)` → `(0, 0)`; `(15, 15)` → `(0, 0)`; `(16, 16)` → `(0, 0)`; `(112, 126)` → `(1, 1)`; `(40, 5000)` → `(0, 5)`), so `cell_position(cell_at(cell_position(c), rows)) == cell_position(c)` for `c` in a 3 × 6 grid.
- `positions::cells_from(start: Cell, rows: u32) -> impl Iterator<Item = Cell>`: column-major from `start` (the rest of its column, then the next columns from row 0). Unit test `cells_from_column_major` (`(6, 4)` with `rows` 6 → `(6, 4), (6, 5), (7, 0), (7, 1)`).

### Desktop handler (`crates/desktop/src/drop.rs`, new; `dnd.rs`; `main.rs`)

- `mod drop;` in `main.rs`. Module comment: the desktop handler for drops on the desktop (RUST.md "Layers").
- `State` gets `dropped: HashMap<String, positions::Cell>` (empty at start): the cells that dropped entries take at the next `sync`.
- `impl State { pub fn drop_files(&mut self, uris: &[String], action: DndAction, pos: (i32, i32)) }`, called from the `DndEvent::Drop` arm of `dnd_event` after its `dnd uri=` lines:
  - `rows = icon::grid_rows(self.height)`; free cells = `positions::cells_from(icon::cell_at(pos, rows), rows)` without the cells of `self.icons`;
  - per URI, in order: `fileops::file_path(uri)`; `None` → `warning: drop <uri>: not a local file` (stderr); `Some(path)` → `move_into(&path, &self.desktop)` when `action.contains(DndAction::Move)`, else `copy_into`; `Ok(target)` → `drop copy uri=<uri> to=<file_uri(target)>` (or `drop move …`), and the next free cell goes into `dropped` under the lossy UTF-8 file name of `target`; `Err(e)` → `warning: drop <uri>: <e>` (stderr) and no cell;
  - `// shortcut: synchronous copy in the event loop, move it to a worker thread when large drops freeze the desktop`.
- `sync` places new entries with `self.saved` plus the drained `self.dropped` (`let mut wish = self.saved.clone(); wish.extend(std::mem::take(&mut self.dropped));`, `place(&new, &wish, …)`). `saved` stays the content of the positions file, so `save_positions` still writes the new cells. Entries in `dropped` that no sync found (for example a failed copy after a partial folder) are dropped at that sync.
- The watch makes the icons (no direct `update` call): the copy ends before the event loop reads the inotify fd, so one sync sees all dropped entries.
- `dnd.rs` module comment and the `dnd_event` doc comment name `drop.rs` as the handler of `Drop` events.

### Drop position in layer coordinates (`dnd.rs`)

- Data-device `enter`, `motion` and `drop` positions are local to the surface under the pointer: the layer surface, or an icon or label subsurface (highlights and the band have empty input regions).
- `State::layer_pos(&self, surface: &WlSurface, x: f64, y: f64) -> (i32, i32)`: the rounded position plus the offset of `surface`: the layer surface `(0, 0)`, an icon surface `icon.position`, a label surface `icon.position + icon::LABEL_OFFSET`, another surface `(0, 0)`.
- `enter` uses `layer_pos(surface, x, y)` for `core.enter`; `drop_performed` uses `layer_pos(&offer.surface, offer.x, offer.y)` for the `dnd drop x=… y=…` line and `core.drop`. For drops on the layer surface the lines are unchanged.

### Test client (`crates/desktop/examples/dnd_client.rs`)

- Send mode gets `--move` (before `--mime` and the position): the source offers only `DndAction::Move` instead of `Copy | Move`. Usage line and module comment: `dnd_client [--move] [--mime <type>] <x> <y> <uri>...`.

### Smoke test (`bin/smoke`)

- "Accepted drop" (its URIs `file://$tmp/drop%20one.txt` and `file://$tmp/two.txt` do not exist): its checks stay; add: the run log after `mark` has `warning: drop file://$tmp/drop%20one.txt: No such file or directory (os error 2)` and `warning: drop file://$tmp/two.txt: No such file or directory (os error 2)`, and, 0.3 s after `dnd finished`, no `watch entries=` line and no `drop copy` line after `mark`. Print `smoke: drop missing ok`.
- Fixture sources (before the desktop starts): `$tmp/src/one.txt` (content `one`), `$tmp/src/dir/inner.txt` (content `inner`), `$tmp/src/three.txt` (content `three`). Each drop acts only in `$tmp/src` and `$tmp/desktop`.
- New blocks after "positions rename" (or its skip line) and before the `rss_kb` line, on the grid `0 0 $first`, `0 1 Folder`, `0 2 c.txt`, `0 3 $fourth`, `0 4 $long_name` (rows 6). With labels (`labels` > 0) each icon line below is followed by its label line, as in the watch blocks; without labels there are none and `labels=0`.
- "Drop copy": `mark`; `"$client" 640 360 "file://$tmp/src/one.txt" "file://$tmp/src/dir"` exits 0 with `client finished`; `expect_dnd "$mark"` with `dnd enter mimes=text/uri-list,text/plain;charset=utf-8 source_actions=copy,move`, `dnd event enter formats=text/uri-list source_actions=copy,move x=640 y=360`, `dnd action=copy`, `dnd drop x=640 y=360`, `dnd event drop action=copy x=640 y=360 uris=2`, `dnd uri=file://$tmp/src/one.txt`, `dnd uri=file://$tmp/src/dir`, `dnd finished`; the log has `drop copy uri=file://$tmp/src/one.txt to=file://$tmp/desktop/one.txt` and `drop copy uri=file://$tmp/src/dir to=file://$tmp/desktop/dir`; `expect_after "$mark"` with `watch entries=7`, `icon x=608 y=464 size=64 mime=inode/directory icon=$share/icons/hicolor/48x48/places/folder.png uri=file://$tmp/desktop/dir`, `^label x=592 y=532 w=96 h=[0-9]+ lines=1 elided=no name=dir$`, `icon x=608 y=354 size=64 mime=text/plain icon=$text_icon uri=file://$tmp/desktop/one.txt`, `^label x=592 y=422 w=96 h=[0-9]+ lines=1 elided=no name=one\.txt$`, `icons=7 rasters=2 labels=<7 or 0>`; after `positions saved=7`, `expect_positions` with the five grid lines, `6 3 one.txt`, `6 4 dir`; `$tmp/desktop/one.txt` is `one`, `$tmp/desktop/dir/inner.txt` is `inner`, and both sources still exist; `pixels 640 386 26a269 640 496 c01c28`. Print `smoke: drop copy ok`.
- "Drop move" onto the `one.txt` icon: `mark`; `"$client" --move 640 386 "file://$tmp/src/three.txt"` exits 0 with `client finished`; `expect_dnd "$mark"` with `dnd enter mimes=text/uri-list,text/plain;charset=utf-8 source_actions=move`, `dnd event enter formats=text/uri-list source_actions=move x=640 y=386`, `dnd action=move`, `dnd drop x=640 y=386`, `dnd event drop action=move x=640 y=386 uris=1`, `dnd uri=file://$tmp/src/three.txt`, `dnd finished`; the log has `drop move uri=file://$tmp/src/three.txt to=file://$tmp/desktop/three.txt`; `expect_after "$mark"` with `watch entries=8`, `icon x=608 y=574 size=64 mime=text/plain icon=$text_icon uri=file://$tmp/desktop/three.txt`, `^label x=592 y=642 w=96 h=[0-9]+ lines=1 elided=no name=three\.txt$`, `icons=8 rasters=2 labels=<8 or 0>` (cell `(6, 3)` under the drop is taken, so `(6, 5)`: the next free cell); after `positions saved=8`, `expect_positions` with the lines of "Drop copy" and `6 5 three.txt`; `$tmp/src/three.txt` is gone and `$tmp/desktop/three.txt` is `three`. Print `smoke: drop move ok`.
- "Drop conflict": `printf new >"$tmp/src/one.txt"`; `mark`; `"$client" 200 600 "file://$tmp/src/one.txt" "http://localhost/x.txt"` exits 0 with `client finished`; the log after `mark` has `dnd event drop action=copy x=200 y=600 uris=2`, `warning: drop file://$tmp/src/one.txt: File exists (os error 17)` and `warning: drop http://localhost/x.txt: not a local file`; 0.3 s after `dnd finished`, no `drop copy`, `drop move` or `watch entries=` line after `mark`; `$tmp/desktop/one.txt` is still `one`; the positions file is unchanged. Print `smoke: drop conflict ok`.
- Restart block: the dropped entries keep their cells. `before_configured` with `positions path=$pos_file loaded=8` and `positions saved=9`; the expected icon lines get `icon x=608 y=464 size=64 mime=inode/directory icon=$share/icons/hicolor/48x48/places/folder.png uri=file://$tmp/desktop/dir` right before the `Folder` line, and `icon x=608 y=354 $txt uri=file://$tmp/desktop/one.txt` and `icon x=608 y=574 $txt uri=file://$tmp/desktop/three.txt` right before the `$long_uri` line (entries order); `icons=9 rasters=2 labels=<9 or 0>`; `expect_positions` with `0 0 $first`, `0 1 Folder`, `0 2 c.txt`, `0 3 $fourth`, `0 4 $long_name`, `0 5 d.txt`, `6 3 one.txt`, `6 4 dir`, `6 5 three.txt`; `pixels` also checks `640 386 26a269`.
- All other existing checks stay as they are.

### Facts already settled

- Baseline (this brief's run of `bin/check` before any change): exit 0, every M3a `… ok` line, `rss_kb=14340`. Tests: `dotdesktop` 63, `fileops` 68. This slice adds 2 to `dotdesktop` (→ 65: `cell_at_grid`, `cells_from_column_major`) and 12 to `fileops` (→ 80: the 4 `file_path_*` tests and the 8 copy and move tests).
- Grid on the 1280×720 headless output: `grid_rows(720)` = 6; `cell_position((6, 3))` = `(608, 354)`, `(6, 4)` = `(608, 464)`, `(6, 5)` = `(608, 574)`; labels at `x - 16`, `y + 68`. `cell_at((640, 360), 6)` = `cell_at((640, 386), 6)` = `(6, 3)`. Column 6 is empty in every earlier block; `d.txt` (restart) takes `(0, 5)`.
- Entries order (`fileops::list`, case-insensitive): `dir` before `Folder`; `one.txt` and `three.txt` after `Folder` (and after `notes.qqq` without labels) and before `zebra …`.
- The send client moves the pointer straight to the target after the drag starts, so `enter` comes at the target. At `(640, 386)` the pointer is on the `one.txt` icon subsurface; without `layer_pos` the position would be `(32, 32)` and the move would place `three.txt` at `(0, 5)` instead of `(6, 5)`.
- wlroots picks the preferred action `copy` when the source offers it, else the first common action: a `move`-only source gives `dnd action=move`.
- `wl_data_offer.finish` is sent after `dnd_event` returns, so the source sees `dnd_finished` after the copy or move. An undecodable body still gives no `finish` (M3a).
- `$tmp/src` and `$tmp/desktop` are on the same filesystem, so the smoke move is a `renameat2`; `move_by_copy` (the `EXDEV` path) is covered by its unit test.
- In GTK4 the drop target does the copy or move (RUST.md "What Wayland gives us"); the desktop does it for drops from Nautilus. The user confirms it at the M3e gate.
- No new crate: `rustix` (`renameat_with`) and `std` cover the file operations.

Find out by running:

- `rss_kb` after the smoke (expected near 14340).

## Decisions

- The desktop does the copy or move itself, synchronously in the event loop, before `finish` (approved by delegation (user AFK): the GTK4 drop target does the operation (RUST.md); a worker thread is not needed for the fixture sizes; the `shortcut:` comment names the upgrade).
- Never overwrite: files with `create_new`, folders with `create_dir`, symlinks with `symlink`, moves with `renameat2` `RENAME_NOREPLACE`; a present name gives `AlreadyExists`, a warning, and no change (approved by delegation (user AFK): no check-then-act race; a conflict dialog or a unique name such as `name (2).txt` needs UI or a naming rule the user did not ask for, and is a follow-up).
- A folder copy into itself or its own subfolder is refused before anything is made (approved by delegation (user AFK): the copy would not end and would fill the disk).
- A cross-filesystem move copies, then removes the source only after the full copy succeeded (approved by delegation (user AFK): `renameat2` cannot cross filesystems; the source is never removed after a failed or partial copy).
- The copy keeps content, permission bits (as `std::fs::copy`) and symlinks as links; no times, owner, xattrs or ACLs; the first error stops a folder copy and leaves the partial target (approved by delegation (user AFK): the smallest copy that loses no source data; the rest are follow-ups).
- Sockets, FIFOs and devices give `Unsupported` (approved by delegation (user AFK): reading a FIFO can block the desktop).
- The action: `move` only when the negotiated action contains `Move`, else `copy`; the accepted actions stay `copy|move` with `copy` preferred (approved by delegation (user AFK): the plan's M3b item; the preferred action is M3a's and the compositor's protocol choice).
- URIs decode with the rules of GLib `g_filename_from_uri`, local hosts only (empty and `localhost`); other URIs give `warning: drop <uri>: not a local file` (approved by delegation (user AFK): GTK sources build their URIs with GLib; remote files need GIO or a portal, which RUST.md leaves for later).
- Placement: the first dropped entry takes the cell under the drop when it is free, each next one the next free cell in column-major order from there; a failed entry takes no cell; the cells pass to `sync` through `dropped`, not `saved` (approved by delegation (user AFK): the plan's M3b row; `saved` must stay the file content, or `save_positions` would not write the new cells).
- Drop positions are layer-surface coordinates (`layer_pos`) in the `DndEvent`s and the `dnd drop` line (approved by delegation (user AFK): RUST.md "Hooks" says surface coordinates without a surface; a drop on an icon or a label must give the cell under the pointer; layer-surface lines stay as in M3a).
- A drop of an entry of the desktop folder on the desktop gives `AlreadyExists` (copy and move) and no change until M3e (approved by delegation (user AFK): M3e moves icons on the desktop).
- The "Accepted drop" smoke block keeps its two missing URIs and becomes the missing-source check (approved by delegation (user AFK): its `dnd` lines are M3a's oracle; real files there would shift every later grid and positions check).
- The handler is a new module `crates/desktop/src/drop.rs`; the file operations go to `fileops` (`copy.rs`, `uri.rs`) (approved by delegation (user AFK): the M3a brief moves the handler out of `dnd.rs` when it grows; RUST.md "Workspace layout" puts copy and move in `fileops`, shared with a future file manager).
- Log lines `drop copy uri=… to=…`, `drop move uri=… to=…`, `warning: drop <uri>: <error>` (approved by delegation (user AFK): the smoke depends on log lines, as `rename uri=… to=…` in M2d).
- The M0c, M1, M2 and M3a follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. The smoke runs only in its own headless Sway; every desktop start keeps `-u XDG_STATE_HOME` and `HOME="$tmp/home"`; the dropped URIs point into `$tmp/src` (or do not exist, or are not `file://`), and the copies and the move write only in `$tmp/desktop` and remove only `$tmp/src/three.txt`; the clients run in the foreground under `timeout`, so `cleanup` kills only stored PIDs. Unit tests use `TempDir` only (`fileops`) or are pure (`cell_at`, `cells_from`). No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no new crate; no commits (reserved for the user).

## Reference

- [RFC 8089](https://www.rfc-editor.org/rfc/rfc8089): the `file` URI scheme (empty host, `localhost`, `file:/path`).
- [GLib `g_filename_from_uri`](https://docs.gtk.org/glib/func.filename_from_uri.html) and its source (`glib/gconvert.c` in [GNOME/glib](https://gitlab.gnome.org/GNOME/glib)): the decode rules (`#` rejected, `%2F` and `%00` rejected).
- [renameat2(2)](https://man7.org/linux/man-pages/man2/renameat2.2.html): `RENAME_NOREPLACE`, `EEXIST`, `EXDEV`, `EINVAL`.
- [wayland.app `wl_data_offer`](https://wayland.app/protocols/wayland#wl_data_offer): `set_actions`, `action`, `finish`; `wl_data_device.enter` (surface-local coordinates).
- [docs/plans/RUST.md](../plans/RUST.md): "Drag and drop design" ("What Wayland gives us", "Layers", "Hooks: `DndEvent`"), "Workspace layout", "Freedesktop standards" (icon positions).
- The M3a behaviour of `bin/smoke` (the baseline run above) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 65 (63 + `cell_at_grid`, `cells_from_column_major`); `fileops` 80 (68 + `file_path_decodes`, `file_path_hosts_and_case`, `file_path_round_trip`, `file_path_rejects`, `copy_file_into`, `copy_folder_into`, `copy_keeps_existing_target`, `copy_into_itself_rejected`, `copy_rejects_special_file`, `move_into_renames`, `move_keeps_existing_target`, `move_by_copy_removes_source`).
2. No new crate — Check: `git diff Cargo.lock | grep '^+name = '`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. No overwrite path — Check: `rg -n 'fs::copy|File::create|fs::rename|truncate' crates/fileops/src/copy.rs crates/desktop/src/drop.rs`; `rg -c 'create_new\(true\)|RenameFlags::NOREPLACE' crates/fileops/src/copy.rs`; `rg -n 'std::fs|fileops::(copy_into|move_into)' crates/desktop/src/dnd.rs crates/desktop/src/dnd/machine.rs`. Pass: the first finds nothing; the second gives 2 or more; the third finds nothing (the file operations are only in `fileops`, called from `drop.rs`).
4. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the baseline run (system theme, label pixel, the four `select … ok`, the four `band … ok`, the three `dnd … events ok`, the three `watch … ok`, the four `open … ok`, the four `keys … ok`, the five `rename … ok`, the four `positions … ok`) with all their existing checks, `smoke: drop missing ok`, and the restart block with the three dropped entries in their cells (Scope, "Smoke test").
5. Drops on the desktop — Check: the same `bin/smoke` run. Pass: `smoke: drop copy ok`, `smoke: drop move ok` and `smoke: drop conflict ok`, each with exactly the lines, files, positions and pixels of Scope ("Smoke test"); `smoke: ok`.
6. Stable and skip paths — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 3 exit 0, each with the three `drop … ok` lines and `smoke: drop missing ok`; the skip run exits 0 with `smoke: skip (sway not found)`.
7. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop` and `ls ~/Desktop` before and after the runs. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the third gives 3; both `ls` results are the same before and after.
8. Records — this brief's Outcome (the `drop` lines, `rss_kb`, differences from Scope, follow-ups: at least name conflicts without a dialog or a unique name, no times or owner in copies, the partial target after a failed folder copy, the synchronous copy); RUST.md: "Hooks: `DndEvent`" says that positions are layer-surface coordinates and that `drop.rs` copies or moves into the desktop folder, "Workspace layout" names `fileops/src/copy.rs`, "Freedesktop standards" (icon positions) says that a dropped entry takes the cell under the drop; `docs/memory/coding-standards.md` "Toolchain": the `fileops` list names `file_path` and copy and move into a folder without overwrite (`copy_into`, `move_into`); in [desktop-plan.md](desktop-plan.md): the M3b row `done` with a link to this brief, the `Next:` line set to `M3c — drop on a folder icon`, and the follow-up lines under M3 for this slice's limits. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: drops of `file://` files and folders on the desktop copy (or move) them into the desktop folder without overwrite, and each new icon takes the free cell under the drop.

Evidence per checklist item:

1. `cargo test --workspace`: exit 0; `dotdesktop` 65 passed, `fileops` 80 passed (the 2 and 12 new tests of Scope).
2. `git diff Cargo.lock | grep '^+name = '` and `git diff crates/*/Cargo.toml`: both empty. No new crate (`rustix` and `std` only).
3. The first `rg` finds nothing; `rg -c 'create_new\(true\)|RenameFlags::NOREPLACE' crates/fileops/src/copy.rs` gives 2; the third `rg` finds nothing.
4. `bin/smoke` exit 0 with every baseline `… ok` line (system theme, label pixel, 4 select, 4 band, 3 dnd events, 3 watch, 4 open, 4 keys, 5 rename, 4 positions), `smoke: drop missing ok`, and `smoke: positions restart ok` with `loaded=8`, `saved=9`, the three dropped entries in `6 3 one.txt`, `6 4 dir`, `6 5 three.txt`.
5. The same run: `smoke: drop copy ok`, `smoke: drop move ok`, `smoke: drop conflict ok`, `smoke: ok`. Log lines: `drop copy uri=file://$tmp/src/one.txt to=file://$tmp/desktop/one.txt`, `drop copy uri=file://$tmp/src/dir to=file://$tmp/desktop/dir`, `drop move uri=file://$tmp/src/three.txt to=file://$tmp/desktop/three.txt`, `warning: drop file://$tmp/src/one.txt: File exists (os error 17)`, `warning: drop http://localhost/x.txt: not a local file`. The move onto the `one.txt` icon gives `dnd drop x=640 y=386` (`layer_pos`).
6. 3 more consecutive `bin/smoke` runs: all exit 0, each with the four `drop … ok` lines. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`.
7. `pgrep` after the runs: only the user's session (`sway`, `swaybg`, `swayidle`, uwsm, tmux) and the check shell. `rg 'swaymsg|pkill|killall'`: nothing. `rg Desktop bin tests`: only `bin/smoke:188:[Desktop Entry]`. `-u XDG_STATE_HOME` count: 3. `ls ~/.local/state/dotdesktop` (does not exist) and `ls ~/Desktop` (empty): the same before and after.
8. Records below and in RUST.md, `coding-standards.md` and `desktop-plan.md`; final `bin/check`: exit 0.

`rss_kb` (debug build): 14252, 14280, 14360, 14140, 14288 (baseline 14340).

Differences from Scope (approved by delegation (user AFK)):

- `cell_at_grid` checks `cell_at(cell_position(c), 6) == c` for the 3 × 6 grid: stronger than the position equality, same result.
- `bin/smoke` gets the helpers `logged` (fixed lines after a mark), `quiet_after` (0.3 s, then no matching line) and `drop_client` (the send client, `client finished`, `dnd finished`). `logged` and `quiet_after` read through `< <(tail …)`, not a pipe: with `pipefail`, `tail | grep -q` can fail on SIGPIPE (shellcheck SC2337). The conflict block checks the unchanged positions file with `expect_positions` and the lines of "Drop move".
- `dnd_client`: `Mode::Send` carries the source actions (`Mode::Send(DndAction)`).
- `State::layer_pos` is in its own `impl State` block in `dnd.rs`.

Follow-ups (in [desktop-plan.md](desktop-plan.md) under M3): a name conflict gives only a warning (no dialog, no unique name such as `name (2).txt`); copies keep no times, owner, xattrs or ACLs; a failed folder copy leaves the partial target; the copy or move is synchronous in the event loop; only local `file://` URIs. The Nautilus hand check of drops is at the M3e gate.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
