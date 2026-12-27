# M2d goal: F2 on one selected icon edits its label in place; Enter renames the file in the desktop folder without overwrite, Escape or a press cancels, proven by log lines, files and pixels in headless Sway with a virtual keyboard

Fourth slice of milestone M2 (Interaction) in [desktop-plan.md](desktop-plan.md). Predecessor: [M2c](desktop-m2c-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 52 and `fileops` 56 tests, the four `keys … ok` smoke lines, `rss_kb` 13244 – 13384 in the debug build). It builds on `crates/desktop/src/keys.rs` (`KeyAction`, `key_action`, `State::key`, `KeyboardHandler::press_key` with `KeyEvent::keysym` and `KeyEvent::utf8`), `crates/desktop/src/label.rs` (`WIDTH`, `MAX_TEXT`, `SCALE`, `render`, `Label`), `crates/desktop/src/icon.rs` (`DesktopIcon` with `label`, `label_parts`), `crates/desktop/src/main.rs` (`State`, `State::sync`, `shm_buffer`, the `font` path), `crates/desktop/src/select.rs` (`press_changes`, `State::apply_changes`, `State::selection`), `crates/desktop/src/dnd.rs` (`PointerHandler::pointer_frame`), `crates/fileops` (`Entry`, `list`, `file_uri`, the `test_util::TempDir`), `crates/desktop/examples/dnd_client.rs` (`KeyStep`, `key_step`, `Client::key_step`, `move_to`, `click`) and `bin/smoke` (the "Keyboard" block, `keys`, `expect_sel`, `expect_after`, `pixels`). It implements the "rename" part of the M2 line in the plan and of RUST.md "Milestones" item 2, and the `fileops` "rename" of RUST.md "Code layout".

## Slicing

- M2a (done): click selection: a left press on an icon selects only it, a press on the empty desktop clears; a highlight subsurface below each selected icon.
- M2b (done): rubber band: a left press and drag on the empty desktop shows one rectangle subsurface and selects the icons it touches.
- M2c (done): keyboard: layer keyboard interactivity `on_demand`; arrow keys, Enter, Escape, Ctrl+A, Ctrl+click; the test client's `--keys` mode.
- **M2d**: rename: F2 on one selected icon edits its label in place; Enter renames the file without overwrite (`renameat2` `RENAME_NOREPLACE`), Escape cancels; no IME.
- M2e: saved positions: `$XDG_STATE_HOME/dotdesktop/positions`, keyed by file name; icons keep their cell across folder changes and renames, new entries take the first free cell. Last slice of M2.

Slicing approved by delegation (user AFK) in the [M2a brief](desktop-m2a-goal.md#slicing); unchanged here.

## Scope

### Rename (`crates/fileops/src/rename.rs`, new)

- `pub fn rename(path: &Path, new_name: &str) -> io::Result<PathBuf>`: the new path is `path.parent()` joined with `new_name`. `new_name` empty, `.`, `..`, or with `/` or NUL gives `io::Error::new(io::ErrorKind::InvalidInput, "invalid file name")` and no syscall. Else `rustix::fs::renameat_with(CWD, path, CWD, &new_path, RenameFlags::NOREPLACE)` (`renameat2`); a present target gives `AlreadyExists` (EEXIST) and changes nothing. Returns the new path.
- No fallback when the filesystem rejects `RENAME_NOREPLACE` (EINVAL): the error goes to the caller. A non-atomic check-then-rename could overwrite a file.
- `lib.rs`: `pub mod rename;` and `pub use rename::rename;`. Module comment: rename in one folder, never over an existing name.
- Unit tests first, in `TempDir`s: `rename_moves_file` (`a` → `b`: `a` gone, `b` has `a`'s content, the returned path is `<dir>/b`); `rename_keeps_existing_target` (`a` with `old`, `b` with `keep`; `rename(a, "b")` gives `AlreadyExists`; `a` and `b` keep their content); `rename_rejects_bad_names` (`""`, `"."`, `".."`, `"x/y"` each give `InvalidInput`; `a` stays).

### Edit text and label (`crates/desktop/src/rename.rs`, new; `crates/desktop/src/label.rs`)

- `pub struct Text { pub chars: Vec<char>, pub caret: usize }` (caret: a char index, `0..=chars.len()`). `Text::new(name)`: the caret at the end.
- `#[derive(Clone, Debug, PartialEq, Eq)] pub enum EditAction { Commit, Cancel, Left, Right, Home, End, Backspace, Delete, Insert(String) }`.
- `pub fn edit_action(keysym: Keysym, utf8: Option<&str>, ctrl: bool) -> Option<EditAction>`: `Return` / `KP_Enter` → `Commit`; `Escape` → `Cancel`; `Left`, `Right`, `Home`, `End`, `BackSpace`, `Delete` → the same; else `utf8` that is not empty and has no control char, without `ctrl` → `Insert`; else `None` (Ctrl combinations, Tab, a dead key that SCTK's compose state holds back with `utf8 = None`).
- `Text::apply(&mut self, action: &EditAction)` for the editing actions: `Left` / `Right` move one char inside `0..=len`; `Home` / `End`; `Backspace` removes the char before the caret; `Delete` the char after it; `Insert` puts the chars at the caret and moves the caret after them. `Commit` and `Cancel` change nothing.
- `label.rs`: `pub fn render_edit(font: &FontRef, chars: &[char], caret: usize) -> Label`: the edit look of a label, `WIDTH` wide: opaque white background (premultiplied `0xFFFFFFFF`), black text, `EDIT_PAD = 3` px on each side, so the text width limit is `WIDTH - 2 * EDIT_PAD` = 90 (`MAX_TEXT`). Lines from `wrap(chars, MAX_TEXT, width)`; the text is left-aligned; a black caret, 1 px wide and one line high, at the caret. Height: `EDIT_PAD * 2 + ceil(lines * line_height)`. `lines` is the line count, `elided` is `false`.
- `fn wrap(chars: &[char], max: f32, width: impl Fn(&[char]) -> f32) -> Vec<Range<usize>>`: each line is the longest prefix of the rest that fits `max`, at least one char; no break at spaces, no char dropped (so each caret index has one place); empty text gives `[0..0]`. The caret at index `c` is on the last line whose start is `<= c`, at x = `EDIT_PAD + width(&chars[line.start..c])`.
- Unit tests first: `edit_actions_map` (`(Return, Some("\r"), false)` → `Commit`; `(KP_Enter, …)` → `Commit`; `(Escape, Some("\u{1b}"), false)` → `Cancel`; `(BackSpace, Some("\u{8}"), false)` → `Backspace`; `(a, Some("a"), false)` → `Insert("a")`; `(a, Some("a"), true)` → `None`; `(Tab, Some("\t"), false)` → `None`; `(dead_acute, None, false)` → `None`); `text_edits` (`Text::new("b.txt")` caret 5; `Backspace` → `b.tx` 4; `Home` → 0; `Backspace` at 0 → no change; `Delete` → `.tx` 0; `Insert("é")` → `é.tx` 1; `End` → 4; `Right` at the end → no change; `Left` → 3; `Insert("ab")` → `é.tabx` 5); `wrap_edit_lines` (width 10 per char, max 90: 20 chars → `[0..9, 9..18, 18..20]`; no chars → `[0..0]`; `"ab cd"` → one line `0..5`).

### Edit state (`crates/desktop/src/rename.rs`, `crates/desktop/src/icon.rs`, `crates/desktop/src/main.rs`)

- `pub struct Edit { pub uri: String, text: Text, font: Vec<u8>, buffer: Option<WlBuffer> }` and `State::edit: Option<Edit>`. The font bytes live only while the edit is open (one `fs::read` of `State::font` at F2, freed at the end; no read per key).
- `DesktopIcon::show_label(&self, buffer: Option<&WlBuffer>)`: attaches `buffer`, or the icon's own label buffer for `None`, to the label surface, damages it, commits the label surface and then the icon surface (sync mode: the layer commit applies it). No label surface: nothing.
- `State::rename_start(qh)` (F2): exactly one selected icon, else print `rename skip selected=<n>` and stop. No label surface on that icon or no font path: `warning: rename: no font` (stderr) and stop; a font read error: `warning: font <path>: <e>` and stop. Else make the `Edit` with `Text::new(&entry.name)`, print `rename start uri=<uri> text=<text> caret=<n>` and draw.
- Draw: `FontRef::try_from_slice(&edit.font)`, `label::render_edit`, `shm_buffer`, `show_label(Some(&new))`, `layer.commit()`, then destroy the old edit buffer.
- `State::rename_key(action, qh)`: `Cancel` → end the edit, print `rename cancel uri=<uri>`. `Commit` with the text equal to `entry.name` → the same as `Cancel`. `Commit` else → `fileops::rename(&entry.path, &text)`:
  - `Err(e)`: `warning: rename <uri> to <text>: <e>` (stderr); the edit stays open.
  - `Ok(new_path)`: print `rename uri=<uri> to=<file_uri(new_path)>`, end the edit, `fileops::list(&self.desktop)` and `self.sync(entries, qh)`, `self.layer.commit()` (the grid changes at once, also without a watch; the later watch wakeup finds all icons kept), then select the icon whose `entry.path == new_path` with `press_changes` through `apply_changes` and set `cursor` to its URI. No such icon (a name that starts with `.` is hidden): no selection.
  - Editing actions: `Text::apply`, print `rename edit text=<text> caret=<n>` (also when nothing changed), draw.
- End of an edit: `show_label(None)`, `layer.commit()`, destroy the edit buffer, `edit = None`.
- `State::sync`: when it removes the icon whose URI is `edit.uri`, it drops the edit (destroys its buffer after the icon) and prints `rename cancel uri=<uri>`. A later draw would attach to a destroyed surface.
- Module comment of `rename.rs`: in-place label edit, plain keyboard input (no IME, no text selection, chars not grapheme clusters), cancel on Escape or a press, no overwrite.

### Keys and pointer (`crates/desktop/src/keys.rs`, `crates/desktop/src/dnd.rs`)

- `KeyAction::Rename`; `key_action`: `Keysym::F2` → `Rename`; its name `rename` (`key action=rename`); `State::key`: `Rename` → `rename_start`. Update `key_actions_map`: `(Keysym::F2, false)` → `Some(KeyAction::Rename)`.
- `press_key`: when `self.edit` is set, the key goes only to `edit_action(event.keysym, event.utf8.as_deref(), self.ctrl)` and `rename_key`; no `key action=` line and no selection action. Keyboard `leave` keeps the edit (Sway gives `leave` and `enter` for clicks on the desktop's own subsurfaces, see the M2c Outcome).
- `pointer_frame`: a left press first cancels an open edit (`rename cancel uri=<uri>`), then runs as before. A press on the edited label does not move the caret.
- Module comment of `keys.rs` names F2 and the edit routing.

### Test client (`crates/desktop/examples/dnd_client.rs`)

- New `--keys` steps: `f2` (`KEY_F2` 60), `home` (`KEY_HOME` 102), `backspace` (`KEY_BACKSPACE` 14), `type:<text>` and `click:<x>:<y>`. An unknown step or char gives the usage text and exit 2.
- `type:<text>`: chars `a`–`z`, `0`–`9` and `.`; each one key press and release with its `us` evdev code (`KEY_Q` 16 … `KEY_P` 25 for `qwertyuiop`, `KEY_A` 30 … `KEY_L` 38 for `asdfghjkl`, `KEY_Z` 44 … `KEY_M` 50 for `zxcvbnm`, `KEY_1` 2 … `KEY_9` 10, `KEY_0` 11, `KEY_DOT` 52); one flush and the usual 50 ms sleep after the whole text.
- `click:<x>:<y>`: `move_to((x, y))`, `click()`, as `ctrl+click` without Control.
- Module comment and usage text name the new steps.

### Smoke test (`bin/smoke`)

- `keys`: its line filter also takes lines that start with `rename ` or `warning: rename `.
- New block "Rename", after the "Keyboard" block and before the `rss_kb` line. Without labels (`labels=0`) it prints `smoke: skip rename check (fc-match not found)`. State before it: b.txt and notes.qqq selected (M2c step 4). `$a_uri` is `file://$tmp/desktop/anotes.qqq`. Each step checks the lines exactly with `expect_sel`, as in M2c.

5. `keys 5 13 f2 escape down f2 home type:x`: `key action=rename`, `rename skip selected=2`, `key action=clear`, `unselect uri=$b_uri`, `unselect uri=$notes_uri`, `selected=0`, `key action=down`, `select uri=$b_uri`, `selected=1`, `key action=rename`, `rename start uri=$b_uri text=b.txt caret=5`, `rename edit text=b.txt caret=0`, `rename edit text=xb.txt caret=1`. `pixels 109 94 ffffff` (the edit label's right pad). Print `smoke: rename edit ok`.
6. `keys 6 1 escape`: `rename cancel uri=$b_uri`. `b.txt` exists, `xb.txt` does not. `pixels 109 94 $highlight`. Print `smoke: rename cancel ok`.
7. `keys 7 17 f2 backspace backspace backspace backspace backspace type:notes.qqq enter`: `key action=rename`, `rename start uri=$b_uri text=b.txt caret=5`, `rename edit` for `b.tx` 4, `b.t` 3, `b.` 2, `b` 1, `` 0 (`rename edit text= caret=0`), then for `n` 1 … `notes.qqq` 9 (built in a loop), `warning: rename $b_uri to notes.qqq: File exists (os error 17)`. `b.txt` and `notes.qqq` exist; `notes.qqq` is still empty. Print `smoke: rename exists ok`.
8. `keys 8 5 home type:a enter` (the edit of step 7 is still open): `rename edit text=notes.qqq caret=0`, `rename edit text=anotes.qqq caret=1`, `rename uri=$b_uri to=$a_uri`, `select uri=$a_uri`, `selected=1`. `expect_after` from the same mark: `remove uri=$b_uri`, `icon x=32 y=24 size=64 mime=application/octet-stream icon=none uri=$a_uri`, `^label x=16 y=92 w=96 h=[0-9]+ lines=1 elided=no name=anotes\.qqq$`, `icons=5 rasters=2 labels=5`. `anotes.qqq` exists, `b.txt` does not. Then `after "$mark" '^watch entries=5$'` and exactly one `remove ` line after the mark. `pixels 64 56 3584e4 109 94 $highlight` (the placeholder file icon, selected). Print `smoke: rename ok`.
9. `keys 9 6 f2 type:z click:600:400`: `key action=rename`, `rename start uri=$a_uri text=anotes.qqq caret=10`, `rename edit text=anotes.qqqz caret=11`, `rename cancel uri=$a_uri`, `unselect uri=$a_uri`, `selected=0`. `anotes.qqq` exists, `anotes.qqqz` does not. `pixels 109 94 000000`. Print `smoke: rename press cancel ok`.

- Geometry: the b.txt label is at (16, 92), 96 wide; (109, 94) is its local (93, 2): the edit label's right and top pad, and transparent in the normal label (centred text of 5 to 11 chars does not reach it), inside the cell highlight (16, 16, 96, 110). (600, 400) is the empty desktop; none of these points is under the client's 64×64 surface at (0, 0).

### Facts already settled

- Baseline tests: `dotdesktop` 52, `fileops` 56 (M2c Outcome). This slice adds `edit_actions_map`, `text_edits`, `wrap_edit_lines` (→ 55) and `rename_moves_file`, `rename_keeps_existing_target`, `rename_rejects_bad_names` (→ 59); `key_actions_map` changes its F2 line.
- `rustix` 1.1.7 (in `Cargo.lock`; `fileops` has features `fs`, `std`) has `fs::renameat_with(old_dirfd, old_path, new_dirfd, new_path, RenameFlags)` (`renameat2`) and `RenameFlags::NOREPLACE` on Linux. No new crate.
- SCTK 0.21.1 `KeyEvent { time, raw_code, keysym, utf8: Option<String> }`; `utf8` goes through the xkb compose state that `KeyboardData` loads (M2c), so dead keys give `None` and then the composed char.
- `icon.label` is the label `WlSurface`; `label_parts` holds its subsurface and its own buffer. A watch sync keeps an icon whose `Entry` is equal, and removes and makes a new one when the name changes; the new icon is not selected.
- The fixture file placeholder buffer is `0xFF3584E4` (rgb `3584e4`); `.qqq` has no glob, so `anotes.qqq` is `application/octet-stream` with `icon=none` and its raster key is already in `rasters` (`rasters=2`). `anotes.qqq` sorts before `Folder` (case-insensitive), so the grid keeps its order and no `move` line comes.
- The edit keys reach the desktop: in M2c each new virtual keyboard got `keyboard enter` on the focused desktop before its first key.
- Rust's `io::Error` display for EEXIST on Linux: `File exists (os error 17)`.

Find out by running:

- `rss_kb` after the smoke (the font bytes are freed at the edit's end; expected near the M2c range 13244 – 13384).

## Decisions

- Rename in `fileops` with `renameat2` `RENAME_NOREPLACE` and no fallback (approved by delegation (user AFK): the plan's M2d row; RUST.md puts rename in `fileops`; atomic no-overwrite needs no check-then-rename race; an unsupported filesystem gives an error, not data loss).
- Name validation at the trust boundary: empty, `.`, `..`, `/` and NUL are refused before the syscall; a name that starts with `.` is allowed (the icon then hides, as `list` skips dot files); length is left to the kernel (`ENAMETOOLONG`) (approved by delegation (user AFK): these are the names that `rename` would take into another folder or fail on; Nautilus also allows hidden names).
- F2 starts an edit only with exactly one selected icon; else a `rename skip` line (approved by delegation (user AFK): the plan's M2d row; Nautilus renames a multi-selection with a batch dialog, which is out of scope).
- The editor: caret at the end, Left, Right, Home, End, Backspace, Delete, typed text from the xkb `utf8` (compose included); no text selection, no mouse caret, no clipboard, chars not grapheme clusters (approved by delegation (user AFK): the smallest editor that can fix a typo in the middle of a name; Nautilus selects the stem first, which is a follow-up).
- Edit look: the label surface gets an opaque white buffer with black left-aligned text and a caret, wrapped by chars without a line limit (approved by delegation (user AFK): an entry look that differs from the normal label; char wrap gives each caret index one place).
- Enter with an error (name taken, invalid, I/O) keeps the edit open with a `warning: rename` line (approved by delegation (user AFK): the user can correct the name; Nautilus also keeps the rename field open on an error).
- Escape, Enter with an unchanged name, and a left press anywhere cancel; keyboard `leave` keeps the edit (approved by delegation (user AFK): a cancel never renames by accident; Sway sends `leave` for clicks on the desktop's own subsurfaces).
- After a rename the desktop lists and syncs at once and selects the new icon (approved by delegation (user AFK): no wait for the watch, it works without a watch, and Nautilus keeps the renamed item selected).
- The font bytes are kept only while an edit is open (approved by delegation (user AFK): one read per edit, not per key; freed after, as for labels).
- No IME (`zwp_text_input_v3`) (approved by delegation (user AFK): RUST.md lists it as optional with plain keyboard input as the fallback; the plan's M2d row says no IME).
- The M2c follow-up "load the compose table only at the first rename" is not in this slice (approved by delegation (user AFK): it is a memory tuning, not needed for rename; the follow-up stays).
- Log lines `rename start`, `rename edit`, `rename cancel`, `rename skip`, `rename uri=… to=…`, `warning: rename …` (approved by delegation (user AFK): the smoke tests depend on log lines, as in M1 and M2a – M2c).
- The M0c, M1 and M2a – M2c follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. Renames happen only in `$tmp/desktop` (smoke) and in `TempDir`s (unit tests). The keys client acts only on the headless Sway that the smoke starts and runs in the foreground under `timeout 10`, so no new PID is stored or killed. Every smoke start of the desktop keeps `--desktop "$tmp/desktop"`, `HOME="$tmp/home"`, no `XDG_DATA_HOME`, `XDG_CONFIG_HOME` or `XDG_CACHE_HOME`, and the private D-Bus (or the missing-socket address). No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no new crate; no commits (reserved for the user).

## Reference

- Linux `rename(2)` man page (`renameat2`, `RENAME_NOREPLACE`, `EEXIST`, `EINVAL` for filesystems without support): [man7.org/linux/man-pages/man2/rename.2.html](https://man7.org/linux/man-pages/man2/rename.2.html); `rustix` 1.1.7 `src/fs/at.rs` `renameat_with` in `$CARGO_HOME/registry/src/*/rustix-1.1.7/`.
- SCTK 0.21.1 `src/seat/keyboard/mod.rs` (`KeyEvent`, the compose state) in `$CARGO_HOME/registry/src/*/smithay-client-toolkit-0.21.1/`.
- Linux `input-event-codes.h` (`/usr/include/linux/input-event-codes.h`) for the evdev key codes.
- Real peer for the behaviour: Nautilus 51.2 rename (F2 on one item, Enter accepts, Escape cancels, a taken name gives an error and keeps the field); not run by the smoke.
- [docs/plans/RUST.md](../plans/RUST.md): "Milestones" item 2, "Code layout" (`fileops` rename), "Risks" (custom text input without IME).

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 52 `dotdesktop` and 56 `fileops` tests of M2c pass (`key_actions_map` with F2 → `Rename`), and the six new tests (`edit_actions_map`, `text_edits`, `wrap_edit_lines`, `rename_moves_file`, `rename_keeps_existing_target`, `rename_rejects_bad_names`) pass.
2. No new crate — Check: `git diff Cargo.lock | grep '^+name = '`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; all M2c assertions pass: probe, grid, label, system theme, pixels, the four `select … ok`, the four `band … ok`, drops, outgoing and label drags, the three `watch … ok`, the four `open … ok`, the four `keys … ok`.
4. Edit and cancel — Check: the same `bin/smoke` run. Pass: `smoke: rename edit ok` and `smoke: rename cancel ok` with exactly the lines, files and pixels of steps 5 and 6.
5. No overwrite — Check: the same `bin/smoke` run. Pass: `smoke: rename exists ok` with exactly the lines and files of step 7.
6. Rename — Check: the same `bin/smoke` run. Pass: `smoke: rename ok` with exactly the lines, grid lines, files and pixels of step 8; `smoke: rename press cancel ok` with step 9; the desktop exits 0 after SIGTERM; `smoke: ok`.
7. Stable and skip paths — Check: 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 5 exit 0, each with the five `rename … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`.
8. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line.
9. Records — this brief's Outcome (the rename log lines, the files, the pixels, `rss_kb`, differences from Scope); `docs/memory/coding-standards.md` "Toolchain": `fileops` also has rename without overwrite; in [desktop-plan.md](desktop-plan.md): the M2d row `done` with a link to this brief, the `Next:` line set to `M2e — saved positions`, and follow-up lines under M2 for this slice's limits (no text selection or stem preselect; no mouse caret or clipboard in the edit; chars, not grapheme clusters; no IME; no `RENAME_NOREPLACE` fallback; no batch rename). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: F2 edits the label of the one selected icon in place; Enter renames with `renameat2` `RENAME_NOREPLACE`, Escape, an unchanged name or a left press cancels.

1. Unit tests: `cargo test --workspace` exit 0: `dotdesktop` 55 (52 + `edit_actions_map`, `text_edits`, `wrap_edit_lines`; `key_actions_map` with F2 → `Rename`), `fileops` 59 (56 + `rename_moves_file`, `rename_keeps_existing_target`, `rename_rejects_bad_names`).
2. No new crate: `git diff Cargo.lock | grep '^+name = '` and `git diff crates/*/Cargo.toml` are empty. `rustix` 1.1.7 `renameat_with` and `RenameFlags::NOREPLACE` (already a `fileops` dependency).
3. Earlier behaviour: `bin/smoke` exit 0 with all M2c lines (probe, grid, label, system theme, pixels, the four `select … ok`, the four `band … ok`, drops, drags, the three `watch … ok`, the four `open … ok`, the four `keys … ok`).
4. Edit and cancel: `smoke: rename edit ok` (step 5 lines exactly, from `key action=rename` / `rename skip selected=2` to `rename edit text=xb.txt caret=1`; pixel (109, 94) `ffffff`), `smoke: rename cancel ok` (`rename cancel uri=…/b.txt`; `b.txt` present, `xb.txt` absent; pixel `1a4272`).
5. No overwrite: `smoke: rename exists ok`: the five Backspace lines down to `rename edit text= caret=0`, nine typed lines up to `notes.qqq caret=9`, `warning: rename …/b.txt to notes.qqq: File exists (os error 17)`; `b.txt` present, `notes.qqq` still empty.
6. Rename: `smoke: rename ok`: `rename uri=…/b.txt to=…/anotes.qqq`, `select uri=…/anotes.qqq`, `selected=1`; grid lines `remove uri=…/b.txt`, `icon x=32 y=24 size=64 mime=application/octet-stream icon=none uri=…/anotes.qqq`, `label x=16 y=92 w=96 h=… lines=1 elided=no name=anotes.qqq`, `icons=5 rasters=2 labels=5`; then `watch entries=5` and one `remove` line only; pixels (64, 56) `3584e4`, (109, 94) `1a4272`. `smoke: rename press cancel ok` (step 9 lines; `anotes.qqqz` absent; pixel `000000`). The desktop exits 0 after SIGTERM; `smoke: ok`.
7. Stable and skip: 5 more consecutive `bin/smoke` runs exit 0, each with the five `rename … ok` lines; `SWAY_BIN=/nonexistent bin/smoke` exit 0 with `smoke: skip (sway not found)`.
8. User session: `pgrep -af …` after the runs shows only the user's session (`sway` 3418, `swaybg`, `swayidle`, uwsm, tmux); `rg -n 'swaymsg|pkill|killall' bin tests crates` finds nothing; `rg -n 'Desktop' bin tests` finds only `bin/smoke:146:[Desktop Entry]`.
9. Records: this Outcome; `docs/memory/coding-standards.md` "Toolchain" names `fileops` rename; [desktop-plan.md](desktop-plan.md) M2d row `done`, `Next: M2e — saved positions`, M2d follow-ups. `bin/check` exit 0.

`rss_kb` (debug build): 13920 – 14796 over 6 runs, against 13244 – 13384 in M2c (approximately +700 KB, the size of DejaVuSans.ttf, 742 KB). Not a leak: it does not grow with more edits (steps 7 – 9 add 0 – 120 KB). Cause, measured with `smaps` per step: glibc's dynamic mmap threshold rises to the font size after the first font free in `sync`, so the edit's font read comes from the brk heap and stays resident after the free ([heap] Rss 852 → 1648 KB). With `MALLOC_MMAP_THRESHOLD_=131072` (experiment only, not committed) RSS falls back after each edit (14008 open → 13264 after cancel; 13444 at the end). Follow-up in the plan: map the font file instead of a heap read.

Differences from Scope:

- `Text::string()` added (the text as a `String` for log lines and the rename call); `Edit::destroy()` added (destroys the edit buffer; used by the edit end and by `sync`).
- `rename_start` also checks `FontRef::try_from_slice` once and gives `warning: font <path>: <e>` for a font that does not parse, so a draw cannot fail later with an open edit.
- `label.rs`: the kerning advance and the glyph drawing of `render` moved into `advance` and `draw_line`, shared with `render_edit`. `wrap_edit_lines` has `#[allow(clippy::single_range_in_vec_init)]` (one-range arrays are the expected values).
- `rename_rejects_bad_names` also checks a NUL name.
- `dnd_client`: the `type:` step takes the codes in a `KeyStep::Type(Vec<u32>)`, so `KeyStep` is `Clone` and no longer `Copy`.
- The smoke's "Rename" block runs only with labels (`fc-match` present), else `smoke: skip rename check (fc-match not found)`.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
