# M2e goal: icons keep their grid cell across folder changes, renames and restarts, saved in `$XDG_STATE_HOME/dotdesktop/positions`; new entries take the first free cell, proven by log lines, the positions file and pixels in headless Sway

Fifth and last slice of milestone M2 (Interaction) in [desktop-plan.md](desktop-plan.md). Predecessor: [M2d](desktop-m2d-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 55 and `fileops` 59 tests, the five `rename … ok` smoke lines, `rss_kb` 13920 – 14796 in the debug build). It builds on `crates/desktop/src/icon.rs` (`DesktopIcon::new`, `position`, `set_position`, `grid_position`, `CELL_W`, `CELL_H`, `MARGIN`, `ICON_X`, `ICON_Y`), `crates/desktop/src/main.rs` (`State`, `State::sync` with its kept-icon and `move` logic, `State::update`, the `probe` flag, the startup `fileops::list`), `crates/desktop/src/rename.rs` (`State::rename_key`, which lists and syncs after `fileops::rename`), `crates/fileops/src/xdg.rs` (`data_dirs`, `config_dirs`, the env-closure test helper), `crates/desktop/examples/dnd_client.rs` (the `--keys` steps `click:`, `f2`, `home`, `type:`, `enter`) and `bin/smoke` (`expect_after`, `after`, `keys`, `expect_sel`, `pixels`, the "Folder changes" and "Rename" blocks). It implements the "saved positions" part of the M2 line in the plan and of RUST.md "Milestones" item 2, and the "Icon positions" line under RUST.md "Freedesktop standards". It closes M2.

## Slicing

- M2a (done): click selection and the highlight subsurface.
- M2b (done): rubber band selection.
- M2c (done): keyboard: arrows, Enter, Escape, Ctrl+A, Ctrl+click.
- M2d (done): rename in place with F2, no overwrite.
- **M2e**: saved positions: `$XDG_STATE_HOME/dotdesktop/positions`, keyed by file name; icons keep their cell across folder changes and renames, new entries take the first free cell. Last slice of M2.

Slicing approved by delegation (user AFK) in the [M2a brief](desktop-m2a-goal.md#slicing); unchanged here. After M2e, `Next:` points to M3, which is cut into slices first (as M1f did for M2).

## Scope

### State folder (`crates/fileops/src/xdg.rs`)

- `pub fn state_home(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf>`: `$XDG_STATE_HOME` when it starts with `/`, else `$HOME/.local/state`; `None` without both (an empty `HOME` counts as unset). Same rules as `data_dirs` (relative values are ignored, XDG Base Directory spec 0.8).
- `lib.rs`: add `state_home` to the `pub use xdg::{…}` line. Module comment of `xdg.rs` names the state folder.
- Unit test first: `state_home_dirs` (`HOME=/home/u` → `/home/u/.local/state`; plus `XDG_STATE_HOME=/st` → `/st`; plus `XDG_STATE_HOME=rel` → `/home/u/.local/state`; only `XDG_STATE_HOME=/st` → `/st`; nothing → `None`).

### Positions (`crates/desktop/src/positions.rs`, new)

- `pub type Cell = (u32, u32);` (column, row), column-major like today's grid.
- File format: one line per icon, `<column> <row> <name>\n`, sorted by `(column, row)`. In `<name>`, `\` is written as `\\` and a newline as `\n`; every other char (spaces, tabs, `\r`) is kept. Lines are split on `\n` only (not `str::lines`, which drops a trailing `\r` of a name).
- `pub fn parse(text: &str) -> HashMap<String, Cell>`: each line is split at the first two spaces; the column and the row parse as `u32`; the name unescapes to a non-empty string. A line that fails any of these (an empty line, `x 1 a`, `1 2`, `1 2 ` with an empty name, an unknown escape such as `\t` written as two chars `\` `t`, a trailing lone `\`) is skipped. A later line for the same name wins.
- `pub fn format(cells: &HashMap<String, Cell>) -> String`: the inverse, sorted by `(column, row)`, then by name.
- `pub fn place(names: &[&str], saved: &HashMap<String, Cell>, taken: &HashSet<Cell>, rows: u32) -> Vec<Cell>`: the cells of new entries, in `names` order. Pass 1: each name with a saved cell whose row is `< rows` and that is not in `taken` and not claimed by an earlier name in this pass gets it. Pass 2: each name still without a cell gets the first cell, in column-major order (`(0, 0), (0, 1), …, (0, rows - 1), (1, 0), …`), that is not taken and not given. Two passes, so that an unsaved name that sorts first cannot take the saved cell of a later name.
- `pub fn load(path: &Path) -> io::Result<HashMap<String, Cell>>`: `fs::read_to_string` and `parse`; `NotFound` gives an empty map (first start).
- `pub fn save(path: &Path, cells: &HashMap<String, Cell>) -> io::Result<()>`: `fs::create_dir_all(parent)`, write `format(cells)` to `<path>.tmp` in the same folder, then `fs::rename` it over `path` (a crash never leaves a half-written file).
- Module comment: saved grid cells keyed by file name (lossy UTF-8 `Entry::name`), the format, the two placement passes.
- Unit tests first: `place_fills_first_free` (no saved, `taken = {(0, 0), (0, 2)}`, rows 3, names `[a, b, c]` → `[(0, 1), (1, 0), (1, 1)]`); `place_saved_first` (saved `{b: (0, 0)}`, nothing taken, rows 3, names `[a, b]` → `[(0, 1), (0, 0)]`); `place_skips_bad_saved` (saved `{a: (0, 0), b: (0, 0), c: (0, 5)}`, `taken = {(0, 1)}`, rows 3, names `[a, b, c]` → `[(0, 0), (0, 2), (1, 0)]`: a duplicate saved cell and a row outside the grid fall back to the first free cell; and saved `{a: (0, 1)}` with `taken = {(0, 1)}`, rows 3, names `[a]` → `[(0, 0)]`); `positions_round_trip` (names `b.txt`, `icon file.txt`, `back\slash`, `two\nlines`, `cr\r`, `tab\there` at four cells → `parse(&format(&map)) == map`; `format` of `{b.txt: (0, 1), a: (0, 0)}` is exactly `"0 0 a\n0 1 b.txt\n"`); `positions_parse_skips_bad_lines` (`"0 0 a\n\nx 1 b\n1 2\n1 2 \n1 3 c\\t\n1 4 d\\\n2 0 a b\n0 1 a\n"` → `{a: (0, 1), "a b": (2, 0)}`).

### Grid by cell (`crates/desktop/src/icon.rs`)

- Replace `grid_position(index, height)` by `pub fn grid_rows(height: u32) -> u32` (the same row count: `(height - 2 * MARGIN) / CELL_H`, at least 1) and `pub fn cell_position((column, row): Cell) -> (i32, i32)` (`MARGIN + column * CELL_W + ICON_X`, `MARGIN + row * CELL_H + ICON_Y`).
- `DesktopIcon` gets `pub cell: Cell`; `DesktopIcon::new` takes the `Cell` instead of `(x, y)` and sets `position` from `cell_position`.
- `DesktopIcon::set_position` goes, and so does the `move` branch of `sync`: kept icons keep their cell (the grid height is fixed after the first configure). M3 (move on the desktop) and M5 (output changes) bring moves back.
- Rewrite the three grid tests with the same names: `grid_first_column` (`cell_position((0, 0))` → `(32, 24)`, `(0, 1)` → `(32, 134)`, `(0, 2)` → `(32, 244)`, `grid_rows(720)` → 6); `grid_wraps_to_next_column` (`cell_position((1, 0))` → `(128, 24)`); `grid_low_output_has_one_row` (`grid_rows(100)` → 1, `grid_rows(0)` → 1).
- Module comment of `icon.rs`: icons sit in grid cells (`positions.rs`).

### State, sync and save (`crates/desktop/src/main.rs`)

- `State` gets `positions: Option<PathBuf>` (`state_home(env)` joined with `dotdesktop/positions`; `None` without `HOME` and `XDG_STATE_HOME`) and `saved: HashMap<String, Cell>`.
- Start, after the `desktop dir=` line: with a path, `positions::load`; print `positions path=<path> loaded=<n>`; a read error other than `NotFound` gives `warning: positions <path>: <e>` (stderr) and an empty map. Without a path: `positions none`.
- `sync`: after the removals, `rows = grid_rows(self.height)`, `taken` = the cells of the kept icons, and `positions::place` for the names of the new entries (in list order). The loop gives each kept icon its old place and each new entry the next placed cell; the `icon x=… y=…` and `label x=… y=…` lines use `cell_position`.
- At the end of `sync` (after the `icons=` line): when `self.icons` is not empty, build the map name → cell of all icons; when it differs from `self.saved`, set `self.saved` to it and, unless `self.probe`, `positions::save` and print `positions saved=<n>`; a write error gives `warning: positions <path>: <e>` (stderr) and the desktop goes on. An empty icon list keeps `saved` and the file (a failed list or a missing folder gives no entries; it must not wipe the file). So the file holds only names that are on the desktop now.
- `--probe` never writes the file (it reads it and places icons, so its `icon` lines show the saved cells).
- Every sync path saves through this code: the first configure, the watch wakeup (`update`) and the rename sync.

### Rename keeps the cell (`crates/desktop/src/rename.rs`)

- In `rename_key`, `Ok(new_path)`, before the list and `sync`: when the old name has a cell in `self.saved`, move it to the new name (`new_path`'s file name, lossy, as `fileops::list` makes it). `sync` then removes the old icon (its cell is free) and places the new entry on the saved cell. A hidden new name gets no icon; the map built after `sync` drops it.
- External renames (`mv`, Nautilus) reach the desktop only as a watch wakeup without names (`Watch::drain` counts events), so the new name takes the first free cell. Not in this slice (see Decisions).

### Smoke test (`bin/smoke`)

- Safety: add `-u XDG_STATE_HOME` to both `env -u XDG_DATA_HOME -u XDG_CONFIG_HOME -u XDG_CACHE_HOME …` desktop starts (probe and main) and to the restart below. The positions file is then `$tmp/home/.local/state/dotdesktop/positions` (`pos_file`).
- `expect_positions <line>...`: the content of `pos_file` is exactly the given lines.
- Probe: after it, `$tmp/home/.local/state` does not exist; the probe log has `positions path=$pos_file loaded=0`.
- Main start: the run log has `positions path=$pos_file loaded=0` and `positions saved=5` (both before `configured`); `expect_positions "0 0 b.txt" "0 1 Folder" "0 2 icon file.txt" "0 3 notes.qqq" "0 4 $long_name"`.
- "Folder changes" block: new expectations, because no icon moves now.
  - Create (`touch apple.txt`): `watch entries=6`, `icon x=32 y=574 size=64 mime=text/plain icon=$text_icon uri=file://$tmp/desktop/apple.txt`, the label line `^label x=16 y=642 … name=apple\.txt$` (with labels), `icons=6 rasters=2 labels=$labels6`; no `move` line. Pixels `64 56 26a269 64 166 c01c28 64 276 26a269 64 386 3584e4 64 496 26a269 64 606 26a269`. After `positions saved=6` after the mark: the five start lines plus `0 5 apple.txt`.
  - Rename (`mv apple.txt zz.qqq`): `watch entries=6`, `remove uri=…/apple.txt`, `icon x=32 y=574 size=64 mime=application/octet-stream icon=none uri=…/zz.qqq`, the `zz.qqq` label line at y=642 (unchanged), `icons=6 …`; no `move` line. Pixels as before but `64 606 3584e4`. File: `0 5 zz.qqq` as the sixth line.
  - Delete: unchanged lines; after `positions saved=5` the file has the five start lines.
- New block "Positions", after the "Rename" block and before the `rss_kb` line. `zero_uri=file://$tmp/desktop/0notes.qqq`; `first` is `anotes.qqq` with labels (M2d step 8 renamed `b.txt`) and `b.txt` without. Each step marks the run log first.
  1. Gap: `rm "$tmp/desktop/icon file.txt"`. `expect_after`: `watch entries=4`, `remove uri=$icon_uri`, `icons=4 rasters=2 labels=$labels4` (`labels4` 4 or 0). After `positions saved=4`: `expect_positions "0 0 $first" "0 1 Folder" "0 3 notes.qqq" "0 4 $long_name"`. `pixels 64 276 000000 64 386 3584e4`. Print `smoke: positions gap ok`.
  2. Fill: `touch "$tmp/desktop/c.txt"` (it sorts before `Folder`; by list index it would take cell (0, 1) or (0, 2) and move the others). `expect_after`: `watch entries=5`, `icon x=32 y=244 size=64 mime=text/plain icon=$text_icon uri=file://$tmp/desktop/c.txt`, `^label x=16 y=312 w=96 h=[0-9]+ lines=1 elided=no name=c\.txt$` (with labels), `icons=5 rasters=2 labels=$labels5`. After `positions saved=5`: the file has `0 2 c.txt` as its third line. `pixels 64 276 26a269`. Print `smoke: positions fill ok`.
  3. Rename keeps the cell (only with labels, else `smoke: skip positions rename check (fc-match not found)`): `keys 10 9 click:64:386 f2 home type:0 enter` (nothing is selected after M2d step 9): `select uri=$notes_uri`, `selected=1`, `key action=rename`, `rename start uri=$notes_uri text=notes.qqq caret=9`, `rename edit text=notes.qqq caret=0`, `rename edit text=0notes.qqq caret=1`, `rename uri=$notes_uri to=$zero_uri`, `select uri=$zero_uri`, `selected=1`. `expect_after` from the same mark: `remove uri=$notes_uri`, `icon x=32 y=354 size=64 mime=application/octet-stream icon=none uri=$zero_uri`, `^label x=16 y=422 w=96 h=[0-9]+ lines=1 elided=no name=0notes\.qqq$`, `icons=5 rasters=2 labels=5` (`0notes.qqq` sorts first; by list index it would take cell (0, 0)). Then `after "$mark" '^watch entries=5$'` and exactly one `positions saved=5` line after the mark (the watch wakeup finds the same map and writes nothing). File: `0 3 0notes.qqq` as its fourth line. `pixels 64 386 3584e4 104 360 $highlight`. Print `smoke: positions rename ok`.
  4. Restart, after the `rss_kb` line and the SIGTERM of the main run: `touch "$tmp/desktop/d.txt"` while no desktop runs (`d.txt` sorts before `Folder`, which has the saved cell (0, 1)). Start the desktop again with the same `env` and arguments as the main run, log `run2.log`, PID in `desk_pid`; wait for `configured`. `run2.log` has `positions path=$pos_file loaded=5` and `positions saved=6`, and its `icon ` and `icons=` lines are exactly, in list order:
     - with labels: `0notes.qqq` y=354 (octet-stream, `icon=none`), `anotes.qqq` y=24 (octet-stream, `icon=none`), `c.txt` y=244, `d.txt` y=574, `Folder` y=134 (`inode/directory`, the fixture `folder.png`), the long name y=464, then `icons=6 rasters=2 labels=6`;
     - without labels: `b.txt` y=24, `c.txt` y=244, `d.txt` y=574, `Folder` y=134, `notes.qqq` y=354 (octet-stream, `icon=none`), the long name y=464, then `icons=6 rasters=2 labels=0`;
     - all at `x=32 size=64`; `.txt` names are `mime=text/plain icon=$text_icon`.
     File: `0 0 $first`, `0 1 Folder`, `0 2 c.txt`, `0 3 <0notes.qqq or notes.qqq>`, `0 4 $long_name`, `0 5 d.txt`. `pixels 64 386 3584e4 64 606 26a269`. SIGTERM: exit 0. Print `smoke: positions restart ok`.
- Each step echoes its lines with `smoke: run: ` (as the other blocks do) and the final file with `smoke: positions: `.

### Facts already settled

- Baseline tests: `dotdesktop` 55, `fileops` 59 (M2d Outcome). This slice adds `place_fills_first_free`, `place_saved_first`, `place_skips_bad_saved`, `positions_round_trip`, `positions_parse_skips_bad_lines` (→ 60) and `state_home_dirs` (→ 60); the three grid tests change their bodies, not their count.
- Grid on the 1280×720 headless output: `grid_rows(720)` = (720 − 32) / 110 = 6; cell (0, r) has its icon at (32, 24 + 110 r) and its label at (16, 92 + 110 r); (0, 5) is y=574, label y=642. The fixture fills (0, 0) – (0, 4) at the start, so the first free cell is (0, 5) until a gap opens.
- Fixture colours: text icon `26a269`, folder `c01c28`, placeholder file `3584e4` (`.qqq`, `icon=none`), highlight `1a4272`, background `000000`.
- `fileops::list` sorts case-insensitively by name: `0notes.qqq` < `anotes.qqq` < `b.txt` < `c.txt` < `d.txt` < `Folder` < `icon file.txt` < `notes.qqq` < `zebra …`.
- The keys client's `click:<x>:<y>` is one press and release without Control (M2d); a press on an icon selects only it (M2a). `type:` takes `0` (`KEY_0` 11).
- The removal of a selected icon in `sync` prints no `unselect` line (`DesktopIcon::destroy` calls `unselect` silently); see M2d step 8.
- The watch reports only an event count (`Watch::drain`), not names or move cookies.
- The safety rules name `~/.local/state/dotdesktop`; today no smoke start unsets `XDG_STATE_HOME`.
- No new crate: `std::collections`, `std::fs` only.

Find out by running:

- `rss_kb` after the "Positions" block (expected near the M2d range 13920 – 14796).

## Decisions

- Positions are grid cells `(column, row)`, not pixels (approved by delegation (user AFK): the grid has fixed cells today; a cell survives a change of margins or cell size and a shorter output gives a clear fallback; M3 can still add free moves).
- File `$XDG_STATE_HOME/dotdesktop/positions` (default `~/.local/state/dotdesktop/positions`), plain text `<column> <row> <name>` with `\\` and `\n` escapes, sorted, written to a temporary file and renamed (approved by delegation (user AFK): the plan's M2e row and RUST.md "Freedesktop standards" name the path and the key; text is readable and diffable; the rename makes the write atomic; no gvfs metadata, which needs gvfs).
- `state_home` goes into `fileops::xdg` next to `data_dirs` and `config_dirs`; the positions code stays in the `desktop` crate (approved by delegation (user AFK): the XDG lookup is shared code; icon positions belong to the desktop only).
- Key: the lossy UTF-8 `Entry::name` (approved by delegation (user AFK): the plan says "keyed by file name"; two non-UTF-8 names that become the same lossy string share one key, recorded as a follow-up).
- Placement: kept icons never move; new entries take their saved cell when it is free and inside the grid, else the first free cell in column-major order, in two passes (approved by delegation (user AFK): the plan's M2e row; the two passes stop an unsaved name from taking a saved cell at start).
- The file holds only the names on the desktop now (pruned at each save); an empty icon list writes nothing (approved by delegation (user AFK): the file stays bounded and a deleted file's cell becomes free; a failed list must not wipe the file).
- The desktop writes the file only when the map changes; `--probe` never writes (approved by delegation (user AFK): no write per watch wakeup; the probe is a read-only start).
- Rename through F2 moves the saved cell to the new name; an external rename (`mv`, Nautilus) is a remove and a create and takes the first free cell (approved by delegation (user AFK): the watch gives no names; matching inotify `MOVED_FROM` / `MOVED_TO` cookies needs a change to `Watch` and is a follow-up).
- No `move` branch and no `set_position` until M3 or M5 need them (approved by delegation (user AFK): with fixed cells and a fixed grid height, kept icons never move; unused code fails clippy `-D warnings`).
- One grid on the first configure's height; a saved row outside a shorter grid falls back to the first free cell (approved by delegation (user AFK): multi-output and output changes are M5, decided by the user).
- Log lines `positions path=… loaded=…`, `positions none`, `positions saved=…`, `warning: positions …` (approved by delegation (user AFK): the smoke tests depend on log lines, as in M1 and M2a – M2d).
- The M0c, M1 and M2a – M2d follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. The positions file is written only under `$tmp/home/.local/state` (smoke, with `HOME="$tmp/home"` and `XDG_STATE_HOME` unset on every desktop start); unit tests are pure (`parse`, `format`, `place`, `state_home`) and write no files. The `rm`, `touch` and renames act only in `$tmp/desktop`. The restart desktop is started by the script and its PID stored in `desk_pid`, so `cleanup` kills only it. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no new crate; no commits (reserved for the user).

## Reference

- [XDG Base Directory Specification 0.8](https://specifications.freedesktop.org/basedir-spec/latest/): `$XDG_STATE_HOME`, default `$HOME/.local/state`, relative paths are invalid and ignored.
- [docs/plans/RUST.md](../plans/RUST.md): "Freedesktop standards" (the "Icon positions" line), "Milestones" item 2.
- Real peer for the behaviour: Nautilus desktop-icons extensions (for example DING) keep icon positions per file and put new files on the first free grid place; not run by the smoke.
- Rust `std::fs::rename` (POSIX `rename(2)`: atomic replace of the target in one folder): [man7.org/linux/man-pages/man2/rename.2.html](https://man7.org/linux/man-pages/man2/rename.2.html).

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 55 `dotdesktop` and 59 `fileops` tests of M2d pass (the three grid tests with their new bodies), and the six new tests (`place_fills_first_free`, `place_saved_first`, `place_skips_bad_saved`, `positions_round_trip`, `positions_parse_skips_bad_lines`, `state_home_dirs`) pass.
2. No new crate — Check: `git diff Cargo.lock | grep '^+name = '`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; all M2d assertions pass (probe, grid, label, system theme, pixels, the four `select … ok`, the four `band … ok`, drops, outgoing and label drags, the four `open … ok`, the four `keys … ok`, the five `rename … ok`), and the three `watch … ok` with the new lines of Scope (no `move` line).
4. Saved at start and on folder changes — Check: the same `bin/smoke` run. Pass: no `$tmp/home/.local/state` after the probe; `positions path=… loaded=0` and `positions saved=5` in the main run with the five start lines in the file; the file after each watch step as in Scope.
5. Gap, fill and rename — Check: the same `bin/smoke` run. Pass: `smoke: positions gap ok`, `smoke: positions fill ok` and `smoke: positions rename ok` with exactly the lines, files and pixels of steps 1 – 3.
6. Restart — Check: the same `bin/smoke` run. Pass: `smoke: positions restart ok` with exactly the `positions`, `icon` and `icons=` lines, the file and the pixels of step 4; both desktop runs exit 0 after SIGTERM; `smoke: ok`.
7. Stable and skip paths — Check: 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 5 exit 0, each with the four `positions … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`.
8. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop` before and after the runs. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line; the third gives 3 (probe, main, restart); the `ls` result is the same before and after (absent or unchanged).
9. Records — this brief's Outcome (the `positions` lines, the files, the pixels, `rss_kb`, differences from Scope); RUST.md "Freedesktop standards": the "Icon positions" line names the cell format (`<column> <row> <name>`, first free cell for new entries); `docs/memory/safety.md`: every smoke start of the desktop unsets `XDG_STATE_HOME` and sets `HOME="$tmp/home"`, so the positions file stays in `$tmp`; in [desktop-plan.md](desktop-plan.md): the M2e row `done` with a link to this brief, M2 set to `(done)` with `M2e (done)` in its slice list, a link to this brief's evidence and its `rss_kb`, the `Next:` line set to `M3 — drag and drop (cut into slices first)`, and follow-up lines under M2 for this slice's limits (external renames take the first free cell, no inotify cookie match; lossy UTF-8 key; one grid from the first configure, a saved row outside a shorter grid falls back; no moves until M3). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: icons sit in grid cells saved in `$XDG_STATE_HOME/dotdesktop/positions`; kept icons never move, new entries take their saved cell or the first free one, F2 renames keep the cell, and a restart restores the cells.

1. Unit tests: `cargo test --workspace` exit 0; `dotdesktop` 60 (55 + `place_fills_first_free`, `place_saved_first`, `place_skips_bad_saved`, `positions_round_trip`, `positions_parse_skips_bad_lines`; the three grid tests with new bodies), `fileops` 60 (59 + `state_home_dirs`).
2. No new crate: `git diff Cargo.lock | grep '^+name = '` and `git diff crates/*/Cargo.toml` are empty.
3. Earlier behaviour: `bin/smoke` exit 0 with all M2d `… ok` lines; the three `watch … ok` steps with the new lines (`icon x=32 y=574 … apple.txt`, label y=642, no `move` line; pixels `64 56 26a269 64 166 c01c28 64 276 26a269 64 386 3584e4 64 496 26a269 64 606 26a269`, then `64 606 3584e4` after the `mv`).
4. Saved at start and on folder changes: no `$tmp/home/.local/state` after the probe; probe and main run print `positions path=$tmp/home/.local/state/dotdesktop/positions loaded=0`; main run `positions saved=5` before `configured`; the file is `0 0 b.txt`, `0 1 Folder`, `0 2 icon file.txt`, `0 3 notes.qqq`, `0 4 zebra …`, then `0 5 apple.txt` (create), `0 5 zz.qqq` (rename) and the five start lines (delete), each after a `positions saved=` line.
5. Gap, fill, rename: `smoke: positions gap ok` (file `0 0 anotes.qqq`, `0 1 Folder`, `0 3 notes.qqq`, `0 4 zebra …`; pixels `64 276 000000 64 386 3584e4`), `smoke: positions fill ok` (`c.txt` at y=244, label y=312, `0 2 c.txt`; pixel `64 276 26a269`), `smoke: positions rename ok` (`0notes.qqq` at y=354, label y=422, one `positions saved=5` after the mark although the watch synced again, `0 3 0notes.qqq`; pixels `64 386 3584e4 104 360 1a4272`).
6. Restart: `run2.log` has `positions path=… loaded=5`, `positions saved=6` and the `icon` lines `0notes.qqq` y=354, `anotes.qqq` y=24, `c.txt` y=244, `d.txt` y=574, `Folder` y=134, long name y=464, `icons=6 rasters=2 labels=6`; file ends with `0 5 d.txt`; pixels `64 386 3584e4 64 606 26a269`; both desktop runs exit 0 after SIGTERM; `smoke: positions restart ok`, `smoke: ok`.
7. Stable and skip paths: 5 more consecutive `bin/smoke` runs exit 0, each with the four `positions … ok` lines; `SWAY_BIN=/nonexistent bin/smoke` exit 0 with `smoke: skip (sway not found)`. Extra: one run with `fc-match` hidden from `PATH` (temporary symlink folder) exits 0 with `smoke: skip positions rename check (fc-match not found)` and the no-label restart lines.
8. User session: `pgrep` after the runs shows only the user's session (`sway`, `swaybg`, `swayidle`, uwsm, tmux); `rg 'swaymsg|pkill|killall' bin tests crates` finds nothing; `rg Desktop bin tests` finds only `[Desktop Entry]`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke` gives 3; `~/.local/state/dotdesktop` is absent before and after all runs.
9. Records: this Outcome; RUST.md "Icon positions" names the cell format and the first free cell; `docs/memory/safety.md` names the `XDG_STATE_HOME` unset and `HOME="$tmp/home"`; [desktop-plan.md](desktop-plan.md) M2e row `done`, M2 `(done)` with its evidence and `rss_kb`, `Next: M3 — drag and drop (cut into slices first)`, M2e follow-ups. `bin/check` exit 0.

`rss_kb` (debug build): 14136 – 14368 over 7 runs with labels (14188 in the `bin/check` run), in the M2d range 13920 – 14796; 13108 in the run without `fc-match` (no font reads).

Differences from Scope:

- Rename (approved by delegation (user AFK)): `rename_key` copies the old name's saved cell to the new name and keeps the old name in `self.saved` (Scope says "move"). With a move, the map that `sync` builds equals `saved`, so the file is not written and keeps the old name. With the copy, the maps differ, `sync` writes the file once and prunes the old name. The result is the same as Scope's (the new name on the old cell, one `positions saved=5`).
- The restart step echoes its `icon`, `icons=` and `positions` lines from `run2.log` with `smoke: run: `; its `env` line is a copy of the main start (not a shared function), so the `-u XDG_STATE_HOME` count stays 3 as in checklist item 8.
- A `before_configured` helper checks that the `positions` lines come before `configured` in both runs.

Follow-ups (in the plan): external renames take the first free cell (no inotify cookie match); lossy UTF-8 key; one grid from the first configure; no moves until M3 or M5.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
