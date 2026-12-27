# M4c goal: the Delete key moves the selected icons to the home trash (`$XDG_DATA_HOME/Trash`) with a `.trashinfo` file each, by the FreeDesktop Trash spec 1.0 and as GLib 2.90.3 `g_file_trash` does for Nautilus 51.2, proven by `fileops` unit tests and a headless Sway smoke block

Third slice of milestone M4 (File operations) in [desktop-plan.md](desktop-plan.md). Predecessor: [M4b](desktop-m4b-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 70 and `fileops` 84 tests, 54 `… ok` smoke lines, `rss_kb` 14288 – 14436 in the debug build). It builds on `crates/fileops/src/xdg.rs` (`data_dirs`, `state_home`), `crates/fileops/src/uri.rs` (`file_uri`), `crates/fileops/src/lib.rs` (exports, `test_util::TempDir`), `crates/fileops/Cargo.toml` (`libc`, `rustix` `fs`), `crates/desktop/src/keys.rs` (`KeyAction`, `key_action`, `State::key`, `press_key`, `key_actions_map`), `crates/desktop/src/drop.rs` (`paste_files`, `transfer_one`), `crates/desktop/src/main.rs` (`State` fields, the `positions` and `env` setup, `sync` and its `remove uri=` line), `crates/desktop/examples/dnd_client.rs` (`--keys`, `key_step`, the `KEY_*` constants) and `bin/smoke` (`keys`, `logged`, `after`, `in_order`, `quiet_after`, `expect_positions`, `paste_grid`, `cleanup`, the "Paste" block that ends with `smoke: paste own ok`). It implements the "Trash" item of the plan's M4 line, RUST.md "Milestones" item 4 and the "Trash" row of RUST.md "Freedesktop standards".

## Slicing

- M4a (done): clipboard copy and cut: Ctrl+C and Ctrl+X set the Wayland selection to the selected icons' URIs.
- M4b (done): paste: Ctrl+V copies, or for `cut` moves, the clipboard's `file://` entries into the desktop folder without overwrite; a cut paste clears the clipboard.
- **M4c**: trash: the Delete key moves the selected icons to the home trash by the FreeDesktop Trash spec (`fileops::trash`: `$XDG_DATA_HOME/Trash/files` and a `.trashinfo` in `Trash/info`); the watch removes the icons.
- M4d: context menu: a right press on an icon or on the empty desktop opens an `xdg_popup` with the layer surface as parent (`zwlr_layer_surface_v1.get_popup`); icon items Open, Cut, Copy, Rename, Move to Trash; desktop item Paste; a click runs the same action as its key; Escape or a press outside closes it. Last slice of M4.

Slicing approved by delegation (user AFK) in the [M4a brief](desktop-m4a-goal.md#slicing); unchanged here.

## Scope

### Home trash location (`crates/fileops/src/xdg.rs`)

- `pub fn data_home(env) -> Option<PathBuf>`: `$XDG_DATA_HOME` when absolute, else `$HOME/.local/share` (non-empty `HOME`), else `None` — the same rule as `state_home`. `data_dirs` uses it for its first entry; its output stays the same (existing tests unchanged).
- `lib.rs`: export `data_home` with the other `xdg` functions.
- Unit test first: `data_home_dirs`: `HOME=/home/u` → `/home/u/.local/share`; plus `XDG_DATA_HOME=/d` → `/d`; plus `XDG_DATA_HOME=rel` → `/home/u/.local/share`; only `XDG_DATA_HOME=/d` → `/d`; empty env and `HOME=""` → `None`.

### Trash (`crates/fileops/src/trash.rs`, new)

Module comment: move into the home trash by the FreeDesktop Trash spec 1.0; no top-directory trash (`$topdir/.Trash`), no `directorysizes` cache.

- `pub fn home_trash(env) -> Option<PathBuf>`: `data_home(env)` + `Trash` (spec section "Trash directories": `$XDG_DATA_HOME/Trash`).
- `pub fn trash(path: &Path, trash_dir: &Path) -> io::Result<PathBuf>`: the path of the entry in `trash_dir/files` on success. Steps, as GLib 2.90.3 `g_local_file_trash` (`gio/glocalfile.c`) for the home trash:
  1. `trash_dir` with its missing parents (`DirBuilder` `recursive`, mode `0o700`), then `files` and `info` (mode `0o700`); `AlreadyExists` is no error.
  2. For `n` = 1, 2, …: `name = trash_name(file_name, n)`; create `info/<name>.trashinfo` with `create_new` (`O_EXCL`), mode `0o600`; `AlreadyExists` → next `n`; another error → return it.
  3. Write `info_text(path, &deletion_date())` into that file; a write error removes the info file and is returned.
  4. `renameat2(path, files/<name>, RENAME_NOREPLACE)` (`rustix` `renameat_with`, as `copy.rs`). `EEXIST` (a `files` entry without an info file) → remove the info file and go on with the next `n`. Another error (for example `EXDEV`, `ENOENT`, `EACCES`) → remove the info file and return the error; the entry stays where it was.
  - `path` without a file name → `InvalidInput` (as `copy.rs` `target`).
- `fn trash_name(name: &OsStr, n: u32) -> OsString`: GLib `get_unique_filename`: `n == 1` → `name`; else, with the first `.` at byte `i`, `name[..i]` + `.` + `n` + `name[i..]`; without a `.`, `name` + `.` + `n`. Bytes, not UTF-8.
- `fn info_text(path: &Path, date: &str) -> String`: `"[Trash Info]\nPath=<p>\nDeletionDate=<date>\n"`; `<p>` is the absolute path, percent-encoded as `file_uri` does without its `file://` prefix (GLib `g_uri_escape_string (path, "/", FALSE)`: unreserved chars and `/` stay; spec: "characters escaped as in URLs (RFC 2396)").
- `fn deletion_date() -> String`: local time now as `YYYY-MM-DDThh:mm:ss` through `libc::time` and `libc::localtime_r` (spec: "the user's local time"; GLib `g_date_time_format (now, "%Y-%m-%dT%H:%M:%S")`). No new crate.
- `lib.rs`: `pub mod trash;` and `pub use trash::{home_trash, trash};`.
- Unit tests first (all on `TempDir` paths; none calls `home_trash` with the real environment):
  - `trash_names`: `a.txt` 1 → `a.txt`; `a.txt` 2 → `a.2.txt`; `a.tar.gz` 3 → `a.3.tar.gz`; `noext` 2 → `noext.2`; the non-UTF-8 name `b"x\xff.txt"` 2 → `b"x\xff.2.txt"`.
  - `trash_info_text`: `info_text("/tmp/a b%é.txt", "2026-12-27T10:00:00")` → `"[Trash Info]\nPath=/tmp/a%20b%25%C3%A9.txt\nDeletionDate=2026-12-27T10:00:00\n"`.
  - `deletion_date_format`: 19 bytes; `-` at 4 and 7, `T` at 10, `:` at 13 and 16; the other bytes ASCII digits.
  - `home_trash_dir`: env closure `HOME=/home/u` → `/home/u/.local/share/Trash`; `XDG_DATA_HOME=/d` → `/d/Trash`; empty env → `None`.
  - `trash_file`: `a.txt` (`one`) into a missing `trash_dir` → returns `trash_dir/files/a.txt` with `one`; the source is gone; `info/a.txt.trashinfo` starts with `[Trash Info]\nPath=<escaped a.txt path>\nDeletionDate=` and ends with `\n`; modes `0o700` for `trash_dir`, `files` and `info`, `0o600` for the info file.
  - `trash_folder`: a folder with `sub/inner.txt` → `files/<folder>` with `sub/inner.txt`; the source is gone; one info file.
  - `trash_same_name`: `a.txt` trashed, a new `a.txt` trashed → `files/a.txt` and `files/a.2.txt`, `info/a.txt.trashinfo` and `info/a.2.txt.trashinfo`, each with its own content.
  - `trash_taken_file_name`: `files/a.txt` exists without an info file → the trash goes to `files/a.2.txt`; `files/a.txt` keeps its content; `info` has only `a.2.txt.trashinfo`.
  - `trash_missing_source`: a missing path → `NotFound`; `info` is empty afterwards.

### Keys (`crates/desktop/src/keys.rs`)

- `KeyAction::Trash`: `Keysym::Delete` without Ctrl (Nautilus 51.2 binds `GDK_KEY_Delete` with `GDK_NO_MODIFIER_MASK` to `view.move-to-trash`). Log name `trash` (`key action=trash`). `State::key` calls `State::trash_selected()`. While a rename edit is open, Delete still goes to the edit only (unchanged).
- `key_actions_map` gets: `Delete` without Ctrl → `Trash`; `Delete` with Ctrl → `None`.
- Module comment: Delete moves the selected icons to the trash.

### Desktop trash (`crates/desktop/src/drop.rs`, `crates/desktop/src/main.rs`)

- `State` gets `trash: Option<PathBuf>` = `fileops::home_trash(env)` at start (the `env` closure of `main.rs`). No startup line.
- `pub fn trash_selected(&mut self)` in `drop.rs` (next to `paste_files`):
  - No selected icon: `trash skip selected=0`, nothing else (no trash folder is made).
  - `self.trash` is `None`: `warning: trash: no home trash` (stderr), nothing else.
  - Else `trash uris=<n>`, then for each selected icon in icon order (`self.icons`, as `clipboard_set`): `fileops::trash(&icon.entry.path, trash)`; `trash uri=<icon uri> to=<file_uri of the returned path>` or `warning: trash <icon uri>: <io error>` (stderr).
  - The watch removes the icons (`remove uri=…`) and saves the positions; no icon or positions change in `trash_selected`.
  - The rename is synchronous in the event loop (one `renameat2` per entry on the same filesystem; no copy).
- Module comment of `drop.rs`: Delete moves the selected entries to the home trash.

### Test client (`crates/desktop/examples/dnd_client.rs`)

- Key step `delete`: evdev `KEY_DELETE` (111). Module comment and usage line list it.

### Smoke test (`bin/smoke`)

A "Trash" block after `smoke: paste own ok` and before the `rss_kb` line. Grid at that point: `paste_grid` (7 icons); one.txt is selected; the desktop has keyboard focus; the first free cells in column-major order are (0, 2) (icon (32, 244), centre (64, 276)) and (1, 0) (icon (128, 24), centre (160, 56)). `trash=$tmp/home/.local/share/Trash` (the desktop starts with `-u XDG_DATA_HOME` and `HOME="$tmp/home"`). `$tmp` (from `mktemp -d`) has only unreserved chars, so its `Path=` and URI forms are the same. `cleanup` runs `chmod -R u+rwx "$tmp"` before `rm -rf "$tmp"` (step 4 makes `$trash/info` read-only). Trash lines after the mark (`trash `, `warning: trash `, `remove `) are echoed as `smoke: run: …` lines.

1. Skip: `keys` with `click:1200:700 delete`. The run log has, in this order, `key action=trash` and `trash skip selected=0`; no `trash uris=` line (`quiet_after`); `$trash` does not exist. `smoke: trash skip ok`.
2. Trash: `$tmp/src/t dir/inner.txt` (`inner`) and `$tmp/src/t1.txt` (`t1`); `mv "$tmp/src/t dir" "$tmp/desktop/"`, wait for `icons=8` and `positions saved=8`; `mv "$tmp/src/t1.txt" "$tmp/desktop/"`, wait for `icons=9` and `positions saved=9` (so `t dir` takes (0, 2) and `t1.txt` takes (1, 0)). `keys` with `click:64:276 ctrl+click:160:56 delete`. The run log has, in this order: `select uri=file://$tmp/desktop/t%20dir`, `selected=1`, `select uri=file://$tmp/desktop/t1.txt`, `selected=2`, `key action=trash`, `trash uris=2`; it has `trash uri=file://$tmp/desktop/t%20dir to=file://$trash/files/t%20dir` and `trash uri=file://$tmp/desktop/t1.txt to=file://$trash/files/t1.txt`, `remove uri=file://$tmp/desktop/t%20dir` and `remove uri=file://$tmp/desktop/t1.txt`; then `icons=7 …` and `positions saved=7`; `expect_positions "${paste_grid[@]}"`. Files: `$tmp/desktop/t1.txt` and `$tmp/desktop/t dir` are gone; `$trash/files/t1.txt` has `t1`; `$trash/files/t dir/inner.txt` has `inner`; `$trash/info/t1.txt.trashinfo` is exactly three lines: `[Trash Info]`, `Path=$tmp/desktop/t1.txt`, and a line that matches `^DeletionDate=[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}$`; `$trash/info/t dir.trashinfo` has `Path=$tmp/desktop/t%20dir` as its second line; `stat -c %a` gives `700` for `$trash`, `$trash/files` and `$trash/info`, and `600` for `$trash/info/t1.txt.trashinfo`. `smoke: trash ok`.
3. Same name: `printf 't1 again' >"$tmp/src/t1.txt"`, `mv` it into `$tmp/desktop`, wait for `icons=8` (cell (0, 2)). `keys` with `click:64:276 delete`. The run log has `trash uris=1` and `trash uri=file://$tmp/desktop/t1.txt to=file://$trash/files/t1.2.txt`, then `icons=7 …` and `positions saved=7`; `$trash/files/t1.txt` still has `t1`; `$trash/files/t1.2.txt` has `t1 again`; `$trash/info/t1.2.txt.trashinfo` has `Path=$tmp/desktop/t1.txt`; `expect_positions "${paste_grid[@]}"`. `smoke: trash same name ok`.
4. Error: `chmod 500 "$trash/info"`; `printf t2 >"$tmp/src/t2.txt"`, `mv` it into `$tmp/desktop`, wait for `icons=8`. `keys` with `click:64:276 delete`. The run log has `trash uris=1` and `warning: trash file://$tmp/desktop/t2.txt: Permission denied (os error 13)`; no `trash uri=` and no `remove uri=` line after the mark (`quiet_after`); `$tmp/desktop/t2.txt` still has `t2`; `$trash/files/t2.txt` does not exist. Then `chmod 700 "$trash/info"`, `rm "$tmp/desktop/t2.txt"`, wait for `icons=7` and `positions saved=7`; `expect_positions "${paste_grid[@]}"`, so the restart block stays unchanged. `smoke: trash error ok`.

## Decisions

- The slicing of the [M4a brief](desktop-m4a-goal.md#slicing) is kept (approved by delegation (user AFK)).
- Home trash only: no `$topdir/.Trash/$uid` or `$topdir/.Trash-$uid`. An entry on another filesystem than the home trash gives the `EXDEV` error (`Invalid cross-device link (os error 18)`) as a warning and stays (approved by delegation (user AFK): the desktop folder is in the home folder; the spec lets an implementation refuse with a clear warning and "MUST NOT erase the file without user confirmation"; GLib also refuses on `EXDEV` after its device check).
- The trash rename uses `RENAME_NOREPLACE` and takes the next name on `EEXIST`, where GLib calls plain `rename` (approved by delegation (user AFK): the spec says a trashing "must not overwrite a previous copy"; the project's no-overwrite rule).
- Trash names follow GLib `get_unique_filename` (`a.txt`, `a.2.txt`, …) (approved by delegation (user AFK): the files then match what Nautilus makes in the same trash).
- No `directorysizes` cache update (approved by delegation (user AFK): the spec says SHOULD; GLib 2.90.3 `g_local_file_trash` does not write it, and readers recompute a missing entry).
- No NAME_MAX truncation: a name too long for its `.trashinfo` gives `File name too long (os error 36)` as a warning and the entry stays (approved by delegation (user AFK): rare; GLib truncates the front of the name).
- No check of the right to remove a folder tree before the rename (GLib `check_removing_recursively`) (approved by delegation (user AFK): a rename moves the tree whole; a failed rename removes the info file and keeps the entry).
- Delete without Ctrl trashes, also with Shift held: the desktop tracks only Ctrl (approved by delegation (user AFK): Nautilus 51.2 deletes permanently on Shift+Delete; trashing is the safe side, and no permanent delete is in the plan).
- No confirmation dialog and no undo (approved by delegation (user AFK): Nautilus trashes without a question; its undo toast and its "delete immediately?" dialog after a failed trash need UI the plan does not have).
- `KP_Delete` is not bound (approved by delegation (user AFK): Nautilus 51.2 binds `GDK_KEY_Delete` only).
- `State::trash_selected` lives in `drop.rs` with the other file operations of the desktop handler (approved by delegation (user AFK): no new module for one method).
- `fileops` gets `data_home`, `home_trash` and `trash`; no new crate (approved by delegation (user AFK): `libc`, `rustix` and `std` cover it).
- Safety scope: as in `docs/memory/safety.md`, plus a new rule written there in this slice: tests and smoke runs never read or write the real home trash (`~/.local/share/Trash`). `fileops` trash tests use `TempDir` paths only; `home_trash` is tested with env closures. The smoke's desktop starts keep `-u XDG_DATA_HOME` and `HOME="$tmp/home"`, so every trash goes to `$tmp/home/.local/share/Trash`; every trashed entry is in `$tmp/desktop`; the `chmod` calls touch only `$tmp`. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no commits (reserved for the user).

## Reference

- [FreeDesktop Trash specification 1.0](https://specifications.freedesktop.org/trash/latest/): "Trash directories" (home trash `$XDG_DATA_HOME/Trash`, created when needed), "Contents of a trash directory" (`files`, `info`, `.trashinfo` format, `Path` escaping, `DeletionDate` local time, info file first with `O_EXCL`), "Directory size cache", "Implementation notes".
- GLib 2.90.3 (Arch `glib2` 2.90.3-1) [`gio/glocalfile.c`](https://gitlab.gnome.org/GNOME/glib/-/raw/2.90.3/gio/glocalfile.c): `get_unique_filename`, `g_local_file_trash` (home trash `0700` folders, `O_CREAT | O_EXCL` info file `0600`, `g_uri_escape_string (path, "/", FALSE)`, `%Y-%m-%dT%H:%M:%S`, info removal after a failed rename, `EXDEV`).
- Nautilus 51.2 [`src/nautilus-files-view.c`](https://gitlab.gnome.org/GNOME/nautilus/-/raw/51.2/src/nautilus-files-view.c) (the `GDK_KEY_Delete` bindings: no modifier → `view.move-to-trash`, Shift → delete permanently) and [`src/nautilus-file-operations.c`](https://gitlab.gnome.org/GNOME/nautilus/-/raw/51.2/src/nautilus-file-operations.c) `trash_file` (`g_file_trash`, a dialog after a failure).
- [docs/plans/RUST.md](../plans/RUST.md): "Freedesktop standards" (the Trash row), "Milestones" item 4, "Workspace layout".
- The M4b behaviour of `bin/smoke` (54 `… ok` lines) is the oracle for every unchanged line.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 70 (`key_actions_map` extended, no new test); `fileops` 94 (84 + `data_home_dirs`, `trash_names`, `trash_info_text`, `deletion_date_format`, `home_trash_dir`, `trash_file`, `trash_folder`, `trash_same_name`, `trash_taken_file_name`, `trash_missing_source`).
2. No new crate — Check: `git diff Cargo.lock`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Layers — Check: `rg -n 'trashinfo|Trash' crates/desktop/src`; `rg -n 'renameat|create_new' crates/fileops/src/trash.rs`. Pass: the first finds nothing (the desktop calls only `fileops::home_trash` and `fileops::trash`); the second finds the info file's `create_new` and one `renameat_with` with `RenameFlags::NOREPLACE`.
4. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the M4b baseline (54) with all their existing checks.
5. Trash — Check: the same `bin/smoke` run. Pass: `smoke: trash skip ok`, `smoke: trash ok`, `smoke: trash same name ok` and `smoke: trash error ok`, each with exactly the lines, files and modes of Scope ("Smoke test"); `smoke: ok`; 58 `… ok` lines.
6. Parity with the spec and GLib — Check: fetch the Reference Trash spec and GLib 2.90.3 `gio/glocalfile.c`; compare `g_local_file_trash` and `get_unique_filename` with `fileops::trash`, `trash_name` and `info_text`, and the spec's MUST items with the code. Pass: info file first with `O_EXCL`; the three `.trashinfo` lines in GLib's format; the same unique names; the info file removed after a failed rename; `0700` folders and a `0600` info file; every difference is one of Decisions or is listed in the Outcome with its reason.
7. Stable and skip paths — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 3 exit 0, each with the four `smoke: trash … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`.
8. User session and home untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|clip_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `rg -c -- '-u XDG_DATA_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop`, `ls -A ~/Desktop` and `find ~/.local/share/Trash -maxdepth 2 2>/dev/null | sha256sum` before and after the runs. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the third and the fourth give 3 each (the probe, the desktop start and the restart); all three before/after results are the same.
9. Records — this brief's Outcome (the `trash` lines, a `.trashinfo` example, `rss_kb`, differences from Scope, follow-ups: at least home trash only (no top-directory trash, `EXDEV` refused), no `directorysizes`, no NAME_MAX truncation, Shift+Delete trashes, no undo and no dialog after a failure); RUST.md "Freedesktop standards" Trash row (home trash, Delete key, M4c) and "Workspace layout" (`trash.rs`); `docs/memory/coding-standards.md` `fileops` list (`data_home`, `home_trash`, `trash`); `docs/memory/safety.md` (the home trash rule); in [desktop-plan.md](desktop-plan.md): the M4c row `done` with a link to this brief, the `Next:` line set to `M4d — context menu`, and follow-up lines under M4 for this slice's limits. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-28. Evidence per checklist item:

1. Unit tests: `cargo test --workspace` exit 0; `dotdesktop` 70 (`key_actions_map` has `Delete` → `Trash` and Ctrl+`Delete` → `None`), `fileops` 94 (84 + `data_home_dirs`, `trash_names`, `trash_info_text`, `deletion_date_format`, `home_trash_dir`, `trash_file`, `trash_folder`, `trash_same_name`, `trash_taken_file_name`, `trash_missing_source`).
2. No new crate: `git diff Cargo.lock` and `git diff crates/*/Cargo.toml` are empty.
3. Layers: `rg -n 'renameat|create_new' crates/fileops/src/trash.rs` finds the `use` line, the info file's `.create_new(true)` and one `renameat_with(…, RenameFlags::NOREPLACE)`. `rg -n 'trashinfo|Trash' crates/desktop/src` finds only the `KeyAction::Trash` variant that Scope names (`keys.rs` lines 38, 54, 93, 158, 220); `rg -n 'trashinfo|"Trash"|Trash/|"files"|"info"' crates/desktop/src` finds nothing. The desktop calls only `fileops::home_trash` (`main.rs`) and `fileops::trash` (`drop.rs`). See Differences.
4. Earlier behaviour: `bin/smoke` exit 0 with all 54 `… ok` lines of the M4b baseline.
5. Trash: the same run has `smoke: trash skip ok`, `smoke: trash ok`, `smoke: trash same name ok`, `smoke: trash error ok`, `smoke: ok`, 58 `… ok` lines (`grep -c '^smoke: .* ok$'`). Lines from the `bin/check` run (`$tmp` = `/tmp/tmp.VHopNvg4yf`, `$trash` = `$tmp/home/.local/share/Trash`):
   - skip: `key action=trash`, `trash skip selected=0`; no `trash uris=`; `$trash` missing.
   - trash: `trash uris=2`, `trash uri=file://$tmp/desktop/t%20dir to=file://$trash/files/t%20dir`, `trash uri=file://$tmp/desktop/t1.txt to=file://$trash/files/t1.txt`, `remove uri=file://$tmp/desktop/t%20dir`, `remove uri=file://$tmp/desktop/t1.txt`, `icons=7 …`, `positions saved=7`; modes `700 700 700 600`. `.trashinfo` example (`$trash/info/t1.txt.trashinfo`):
     ```
     [Trash Info]
     Path=/tmp/tmp.VHopNvg4yf/desktop/t1.txt
     DeletionDate=2026-12-28T00:04:50
     ```
   - same name: `trash uris=1`, `trash uri=file://$tmp/desktop/t1.txt to=file://$trash/files/t1.2.txt`, `remove uri=file://$tmp/desktop/t1.txt`.
   - error: `trash uris=1`, `warning: trash file://$tmp/desktop/t2.txt: Permission denied (os error 13)`; no `trash uri=` or `remove uri=`; `t2.txt` stays.
   - `rss_kb`: 14588, 14548, 14560, 14560, 14548 (debug build, five runs).
6. Parity: fetched GLib 2.90.3 `gio/glocalfile.c` and the Trash spec (latest). `get_unique_filename` (`%.*s.%d%s` at the first `.`, else `%s.%d`, `id == 1` → the name) = `trash_name`. `g_local_file_trash` home trash: `g_mkdir_with_parents (trashdir, 0700)`, `info` and `files` `0700` with `EEXIST` ignored = `DirBuilder` `0o700`; `O_CREAT | O_EXCL` info file, `EEXIST` → next id = `create_new`, `AlreadyExists` → next `n`; content `[Trash Info]\nPath=%s\nDeletionDate=%s\n` with `g_uri_escape_string (path, "/", FALSE)` and `%Y-%m-%dT%H:%M:%S` local = `info_text` and `deletion_date` (also GLib's `9999-12-31T23:59:59` fallback when the local time is unknown); `0600`; `g_unlink (infofile)` after a failed write or rename = the same. Spec MUST items: home trash at `$XDG_DATA_HOME/Trash`, created without a question; info file first with `O_EXCL`; the info file named `<files name>.trashinfo`; first line `[Trash Info]`; absolute `Path` for the home trash; no overwrite in `files`; a refused trash warns and does not erase. Differences not in Decisions:
   - GLib `lstat`s the source before it makes the trash folders; `trash` makes `Trash`, `files` and `info` first, so a missing source leaves empty trash folders (no info file). Reason: harmless; the spec creates the home trash when needed.
   - GLib writes the info file through `g_file_set_contents_full` (`CONSISTENT`: a temporary file and a rename over the `O_EXCL` file); `trash` writes into the `O_EXCL` file itself, mode `0600` at create. Reason: the rename follows only after the write, so no trashed entry has a partial info file; a reader of `info` can see a partial file for the duration of one small write.
   - GLib's `EXDEV` message is `Unable to trash file … across filesystem boundaries` (`ENOTSUP`); here the raw `Invalid cross-device link (os error 18)` (Decisions).
7. Stable and skip: 3 more consecutive `bin/smoke` runs exit 0, each with 58 `… ok` lines and the four `smoke: trash … ok` lines; `SWAY_BIN=/nonexistent bin/smoke` exit 0 with `smoke: skip (sway not found)`.
8. User session and home untouched: after the runs, `pgrep -af …` shows only the user's session processes (`sway` 3569, `swaybg`, `swayidle`, uwsm, tmux); `rg -n 'swaymsg|pkill|killall' bin tests crates` finds nothing; `rg -n 'Desktop' bin tests` finds only `bin/smoke:195:[Desktop Entry]`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke` and `rg -c -- '-u XDG_DATA_HOME' bin/smoke` give 3 each; `ls ~/.local/state/dotdesktop` (missing), `ls -A ~/Desktop` (empty) and `find ~/.local/share/Trash -maxdepth 2 | sha256sum` (`352fc789…`) are the same before the first run and after `bin/check`.
9. Records: RUST.md "Freedesktop standards" Trash row and "Workspace layout" (`trash.rs`); `docs/memory/coding-standards.md` (`data_home`, `home_trash`, `trash`); `docs/memory/safety.md` (home trash rule; `XDG_DATA_HOME` unset on smoke starts); `desktop-plan.md` (M4c `done`, `Next: M4d — context menu`, M4c follow-ups under M4). `bin/check` exit 0 (fmt, clippy, 70 + 94 tests, smoke with 58 `… ok` lines, `rss_kb=14548`).

Differences from Scope (approved by delegation (user AFK)):

- Check 3's pattern `trashinfo|Trash` also matches the `KeyAction::Trash` variant that Scope requires. The variant name is kept (Scope); the intent of the check holds: no trash folder, `files`, `info` or `.trashinfo` logic in `crates/desktop`.
- The `bin/smoke` trash steps also wait for `positions saved=<n>` after each `mv` into the desktop (helper `desktop_add`), not only for `icons=<n>`. Reason: the next click must not race the watch's save.
- `cleanup` runs `chmod -R u+rwx "$tmp" 2>/dev/null || true`: a failed `chmod` must not stop the `rm -rf`.

Follow-ups (also in `desktop-plan.md` under M4): home trash only (no top-directory trash, `EXDEV` refused with a warning); no `directorysizes` cache; no NAME_MAX truncation; Shift+Delete trashes; no undo and no dialog after a failure; the synchronous trash rename.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
