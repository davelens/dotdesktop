# M2c goal: the desktop takes keyboard focus on demand; arrow keys move the selection, Enter opens the selected icons, Escape clears, Ctrl+A selects all and Ctrl+click toggles one icon, proven by log lines and pixels in headless Sway with a virtual keyboard

Third slice of milestone M2 (Interaction) in [desktop-plan.md](desktop-plan.md). Predecessor: [M2b](desktop-m2b-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 48 and `fileops` 56 tests, the band rectangle rgb `1a4272` in grim, `rss_kb` 12652 – 12820 in the debug build). It builds on `crates/desktop/src/select.rs` (`press_changes`, `band_changes`, `State::press_select`, `State::apply_changes`, `State::selection`), `crates/desktop/src/dnd.rs` (`Dnd` with its `SeatState`, `SeatHandler::new_capability` / `remove_capability` / `remove_seat`, `release_pointers`, `PointerHandler::pointer_frame`), `crates/desktop/src/open.rs` (`State::open`), `crates/desktop/src/main.rs` (`State`, the `layer.set_keyboard_interactivity(KeyboardInteractivity::None)` call, the start log lines), `crates/desktop/src/icon.rs` (`DesktopIcon::position`, `grid_position`), `crates/desktop/examples/dnd_client.rs` (`Mode`, `parse_args`, `Step`, `move_to`, `click`, the `--click` and `--band` steps) and `bin/smoke` (the probe block, `click_select`, `expect_sel`, `band_sel`, `pixels`, the open block). It implements the "keyboard navigation" part of the M2 line in the plan and of RUST.md "Milestones" item 2 ("layer-shell keyboard interactivity `on_demand`"), with Ctrl+click from the [M2a slicing](desktop-m2a-goal.md#slicing).

## Slicing

- M2a (done): click selection: a left press on an icon selects only it, a press on the empty desktop clears; a highlight subsurface below each selected icon.
- M2b (done): rubber band: a left press and drag on the empty desktop shows one rectangle subsurface (destroyed after the drag) and selects the icons it touches; a press on an icon of a multi-selection keeps the selection, and a release without a drag selects only that icon.
- **M2c**: keyboard: layer keyboard interactivity `on_demand`; arrow keys move the selection, Enter opens the selected icons, Escape clears, Ctrl+A selects all, Ctrl+click toggles one icon; the test client gets a `zwp_virtual_keyboard_v1` mode.
- M2d: rename: F2 on one selected icon edits its label in place; Enter renames the file without overwrite (`renameat2` `RENAME_NOREPLACE`), Escape cancels; no IME.
- M2e: saved positions: `$XDG_STATE_HOME/dotdesktop/positions`, keyed by file name; icons keep their cell across folder changes and renames, new entries take the first free cell. Last slice of M2.

Slicing approved by delegation (user AFK) in the [M2a brief](desktop-m2a-goal.md#slicing); unchanged here.

## Scope

### Dependency (`crates/desktop/Cargo.toml`)

- `smithay-client-toolkit`: features `["calloop", "xkbcommon"]` (today `["calloop"]`). The `xkbcommon` feature gives `seat::keyboard` (`KeyboardHandler`, `KeyEvent`, `Keysym`, `Modifiers`, `SeatState::get_keyboard`) and builds the keymap and the xkb state from the compositor's keymap fd.
- `[dev-dependencies]` for the test client: `xkbcommon = { version = "0.8", default-features = false }` (the client compiles its own keymap) and `rustix = { version = "1", default-features = false, features = ["fs", "std"] }` (`memfd_create` for the keymap fd; the same version and features as `fileops`).
- Provenance check of `project-conventions` for each new `[[package]]` in `Cargo.lock`, recorded in the Outcome (expected: `xkbcommon` 0.8.0 only; see Facts).

### Keyboard focus (`crates/desktop/src/main.rs`)

- `layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand)` when the bound `zwlr_layer_shell_v1` version is 4 or more (`ProvidesBoundGlobal::<ZwlrLayerShellV1, 4>::bound_global(&layer_shell)`, then `Proxy::version`; SCTK binds `1..=4`). Else keep `KeyboardInteractivity::None` and print `warning: zwlr_layer_shell_v1 version <v> lacks on_demand keyboard interactivity; the keyboard is off` (stderr): `on_demand` (value 2) on an older version is the `invalid_keyboard_interactivity` protocol error.
- Print `keyboard=on_demand` or `keyboard=none` (stdout) after the `background=` line.
- `State` gets `ctrl: bool` (the Control modifier of the focused keyboard) and `cursor: Option<String>` (the URI of the cursor icon: where arrow keys start).

### Keyboard objects (`crates/desktop/src/dnd.rs`)

- `Dnd` gets `keyboards: Vec<WlKeyboard>`. `new_capability` with `Capability::Keyboard`: `seat_state.get_keyboard(qh, &seat, None)` (no repeat, compositor keymap), pushed to `keyboards`; an error prints `warning: keyboard: <e>`. `remove_capability` with `Capability::Keyboard` and `remove_seat` release the keyboards of that seat (`wl_keyboard.release` since version 3, as `release_pointers`; the seat from `KeyboardData::<State, ()>::seat`) and set `State::ctrl` to `false`.
- Keyboards exist only with the data device, as pointers do (the seat is bound only with `Dnd`): the same gap as the M1e pointer follow-up.
- Ctrl+click in `pointer_frame`, before `press_select`: a left press with `self.ctrl` set and a hit `i` applies `[(i, !selected[i])]` through `apply_changes`, sets `cursor` to that icon's URI, clears `last_press` and `press`, and `continue`s: no drag, no double-click, no release selection. A Ctrl press on the empty desktop is unchanged (clear and band; an additive band stays a follow-up).
- A plain left press with a hit (both the M2a path and the M2b keep path) sets `cursor` to the hit icon's URI.
- Module comment of `dnd.rs` names the keyboard objects and Ctrl+click.

### Keys (`crates/desktop/src/keys.rs`, new)

- `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum KeyAction { Up, Down, Left, Right, Open, Clear, SelectAll }`.
- `pub fn key_action(keysym: Keysym, ctrl: bool) -> Option<KeyAction>`: `Keysym::Up` / `Down` / `Left` / `Right` → the arrow (with or without Ctrl); `Keysym::Return` and `Keysym::KP_Enter` → `Open`; `Keysym::Escape` → `Clear`; `Keysym::a` or `Keysym::A` with `ctrl` → `SelectAll`; else `None`. Keysyms, not keycodes: Ctrl+A follows the layout (on AZERTY the `a` key is evdev `KEY_Q`).
- `impl KeyboardHandler for State`:
  - `enter`: print `keyboard enter`. `leave`: print `keyboard leave`, set `ctrl` to `false`.
  - `update_modifiers`: `self.ctrl = modifiers.ctrl`.
  - `press_key`: `key_action(event.keysym, self.ctrl)`; `None` does nothing. Else print `key action=<up|down|left|right|open|clear|select-all>` first, then:
    - arrows: `select::arrow_target(...)`; with a target `t`, apply `press_changes(selected, Some(t))` through `apply_changes` and set `cursor` to icon `t`'s URI;
    - `Open`: `State::open(&entry, &uri)` for each selected icon in index order (clone the pairs first: `open` takes `&mut self`); nothing selected opens nothing;
    - `Clear`: `press_changes(selected, None)` through `apply_changes`;
    - `SelectAll`: `band_changes(selected, &[true; n])` through `apply_changes`.
  - `release_key`, `repeat_key`: nothing.
- Module comment: keyboard focus on demand, the actions, no repeat (SCTK repeats only with `get_keyboard_with_repeat` or a `wl_keyboard` version 10 compositor).
- Unit test `key_actions_map`: `(Keysym::Up, false)` → `Up`; `(Keysym::KP_Enter, false)` → `Open`; `(Keysym::Escape, true)` → `Clear`; `(Keysym::a, true)` and `(Keysym::A, true)` → `SelectAll`; `(Keysym::a, false)` → `None`; `(Keysym::F2, false)` → `None` (F2 is M2d).

### Arrow rules (`crates/desktop/src/select.rs`)

- `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Dir { Up, Down, Left, Right }`.
- `pub fn neighbour(positions: &[(i32, i32)], from: usize, dir: Dir) -> Option<usize>`: among the icons on the same column (same x, for `Up` / `Down`) or the same row (same y, for `Left` / `Right`), the nearest one strictly in `dir` from `positions[from]`; `None` when there is none. Geometry, not index arithmetic: it stays correct when M2e leaves gaps in the grid.
- `pub fn arrow_target(selected: &[bool], cursor: Option<usize>, positions: &[(i32, i32)], dir: Dir) -> Option<usize>`: no icons → `None`; nothing selected → `Some(0)` (the first icon); else `from` is `cursor` when it is selected, else the first selected index; the result is `neighbour(positions, from, dir)`, or `from` itself at an edge (then `press_changes` collapses a multi-selection to `from`, and a single selection does not change).
- `State` helper: the cursor index is the index of the icon whose `uri` equals `cursor` (`None` when a watch sync removed it).
- Module comment of `select.rs` names the keyboard and Ctrl+click.
- Unit tests, first: `neighbour_in_column_and_row` (positions `[(32, 24), (32, 134), (32, 244), (128, 24)]`: `Down` from 0 → `Some(1)`; `Up` from 0 → `None`; `Right` from 0 → `Some(3)`; `Left` from 3 → `Some(0)`; `Right` from 1 → `None`; `Down` from 2 → `None`); `neighbour_skips_gap` (`[(32, 24), (32, 354), (32, 134)]`: `Down` from 0 → `Some(2)`; `Down` from 2 → `Some(1)`); `arrow_target_rules` (`[]` → `None`; `[false, false]`, `None`, `Down` → `Some(0)`; `[false, true, false]`, cursor `Some(1)`, `Down` → `Some(2)`; `[true, false, false]`, cursor `Some(2)` (not selected), `Down` → `Some(1)`; `[false, false, true]`, cursor `Some(2)`, `Down` → `Some(2)` (edge); positions of the first test's first three icons).

### Test client (`crates/desktop/examples/dnd_client.rs`)

- New mode `--keys <step>...` (at least one step; an unknown step gives the usage text and exit 2). Steps: `up`, `down`, `left`, `right`, `enter`, `escape` (one key press and release each), `ctrl+a`, `ctrl+click:<x>:<y>`.
- Setup as the other modes (configure, pointer, extent). Then, only in this mode: bind `zwp_virtual_keyboard_manager_v1` version 1 (`smithay_client_toolkit::reexports::protocols_misc::zwp_virtual_keyboard_v1::client`; missing → `client: missing zwp_virtual_keyboard_manager_v1` and exit 2), `create_virtual_keyboard(&seat)`, compile the keymap with `xkbcommon` (`Context::new(CONTEXT_NO_DEFAULT_INCLUDES | CONTEXT_NO_ENVIRONMENT_NAMES)`, `include_path_append("/usr/share/X11/xkb")`, `Keymap::new_from_names(&ctx, "evdev", "pc105", "us", "", None, KEYMAP_COMPILE_NO_FLAGS)`, `get_as_string(KEYMAP_FORMAT_TEXT_V1)` plus a NUL byte), write it to a `rustix::fs::memfd_create("dnd_client-keymap", MemfdFlags::CLOEXEC)` file, send `keymap(1 /* xkb_v1 */, fd, size)`, and sync.
- After the sync: sleep 50 ms (the new keyboard and pointer reach the desktop first, as in `--click`), then per step, each followed by a flush and a sleep of 50 ms:
  - a key: `key(time, code, 1)`, `key(time, code, 0)`; evdev codes `KEY_UP` 103, `KEY_DOWN` 108, `KEY_LEFT` 105, `KEY_RIGHT` 106, `KEY_ENTER` 28, `KEY_ESC` 1;
  - `ctrl+a`: `KEY_LEFTCTRL` (29) down, `modifiers(ctrl, 0, 0, 0)`, `KEY_A` (30) down and up, `KEY_LEFTCTRL` up, `modifiers(0, 0, 0, 0)`;
  - `ctrl+click:<x>:<y>`: `KEY_LEFTCTRL` down, `modifiers(ctrl, 0, 0, 0)`, flush, sleep 50 ms, `move_to((x, y))`, `click()`, flush, sleep 50 ms, `KEY_LEFTCTRL` up, `modifiers(0, 0, 0, 0)`.
  - `ctrl` is `1 << keymap.mod_get_index(MOD_NAME_CTRL)`. wlroots does not update the modifiers from a virtual keyboard's keys (its key events have `update_state = false`), so the client sends `modifiers` itself, as `wtype` does.
- Then print `client keys sent`, sync, and on that sync exit 0.
- Module comment and usage text name the mode. The other modes are unchanged and bind no virtual keyboard.

### Smoke test (`bin/smoke`)

- Probe block: add `keyboard=on_demand` to the required probe lines.
- New block "Keyboard", after the open lines check (`actual=… grep '^open '`) and before the `rss_kb` line, so the earlier open assertions are unchanged and `rss_kb` includes the keyboard. Each step runs `timeout 10 "$client" --keys <steps> >"$tmp/client-keys<n>.log"` in the foreground (exit 0, `client keys sent`; no new background PID), then waits up to 10 s for the expected number of lines after a mark and compares them exactly. The lines are those after the mark that start with `key `, `select `, `unselect `, `selected=` or `open ` (a regex for the `pid=` value). Echo them with `smoke: run: `.
- State before the block: the M1c grid (b.txt (32, 24), Folder (32, 134), icon file.txt (32, 244), notes.qqq (32, 354), the long name (32, 464); one column). Selected: Folder when `bus=yes` (the last double-click's first press), notes.qqq when `bus=no`; call it `$prior`.

1. `--keys escape down down`: `key action=clear`, `unselect uri=$prior`, `selected=0`, `key action=down`, `select uri=…/b.txt`, `selected=1`, `key action=down`, `unselect uri=…/b.txt`, `select uri=…/Folder`, `selected=1`. `pixels 104 30 000000 104 140 <highlight>`. Print `smoke: keys arrows ok`.
2. `--keys up up right`: `key action=up`, `unselect uri=…/Folder`, `select uri=…/b.txt`, `selected=1`, `key action=up`, `key action=right` (top edge and a one-column grid: no change). `pixels 104 30 <highlight> 104 140 000000`. Print `smoke: keys edge ok`.
3. `--keys ctrl+click:64:166 ctrl+a ctrl+click:64:166`: `select uri=…/Folder`, `selected=2`, `key action=select-all`, `select uri=$icon_uri`, `select uri=…/notes.qqq`, `select uri=$long_uri`, `selected=5`, `unselect uri=…/Folder`, `selected=4`. No `dnd source start` line after the mark. `pixels 104 30 <highlight> 104 140 000000 104 250 <highlight>`. Print `smoke: keys ctrl ok`.
4. `--keys escape down ctrl+click:64:386 enter`: `key action=clear`, `unselect uri=…/b.txt`, `unselect uri=$icon_uri`, `unselect uri=…/notes.qqq`, `unselect uri=$long_uri`, `selected=0`, `key action=down`, `select uri=…/b.txt`, `selected=1`, `select uri=…/notes.qqq`, `selected=2`, `key action=open`, `open uri=…/b.txt mime=text/plain app=smoke-open.desktop pid=<pid>`, `open uri=…/notes.qqq mime=application/octet-stream app=none`. Then wait for `smoke-open argc=1 arg=$tmp/desktop/b.txt sigblk=0000000000000000` and `child pid=<pid> exit=0` after the mark, and for the desktop to have no child (as in "open file"). Print `smoke: keys open ok`.

- After step 4: at least one `keyboard enter` line in the run log.
- `<highlight>` is `1a4272` (M2a).
- Geometry: (104, 250) is in icon file.txt's cell (16, 236, 96, 110) right of its icon square; (64, 166) is Folder's icon, (64, 386) notes.qqq's icon; none is under the client's 64×64 surface at (0, 0).

### Facts already settled

- Baseline tests: `dotdesktop` 48, `fileops` 56 (M2b Outcome). This slice adds four: `key_actions_map`, `neighbour_in_column_and_row`, `neighbour_skips_gap`, `arrow_target_rules` → 52.
- SCTK 0.21.1 feature `xkbcommon` = `dep:xkbcommon` (0.8, feature `wayland`), `bytemuck`, `pkg-config` (build script `pkg_config::Config::new().find("xkbcommon")`), `xkeysym/bytemuck`. `bytemuck` 1.25.2, `pkg-config` 0.3.34, `memmap2` 0.9.12, `xkeysym` 0.2.1 and `libc` are already in `Cargo.lock`; `xkbcommon` is not. `xkbcommon` 0.8.0: crates.io, MIT, repository `https://github.com/rust-x-bindings/xkbcommon-rs`, features `default = ["wayland"]`, `wayland = ["memmap2"]`. It links the system `libxkbcommon` (Arch `libxkbcommon` 1.13.3 installed, `pkg-config --modversion xkbcommon` = 1.13.3; Void needs `libxkbcommon-devel` to build).
- `smithay_client_toolkit::seat::keyboard` re-exports `xkeysym::{KeyCode, Keysym}`; `Keysym::Up`, `Down`, `Left`, `Right`, `Return`, `KP_Enter`, `Escape`, `a`, `A`, `F2` exist. `KeyboardHandler` methods: `enter`, `leave`, `press_key`, `repeat_key`, `release_key`, `update_modifiers` (`Modifiers { ctrl, alt, shift, caps_lock, logo, num_lock }`), with default `update_repeat_info` and `update_keymap`. `KeyboardData::new` loads the xkb compose table of `LC_ALL` / `LC_CTYPE` / `LANG` for each new `wl_keyboard`. `delegate_dispatch2!(State)` already covers `WlKeyboard` with `KeyboardData<State, ()>`.
- SCTK `LayerShell::bind` binds `zwlr_layer_shell_v1` `1..=4`; `LayerShell` implements `ProvidesBoundGlobal<ZwlrLayerShellV1, 4>`.
- `wayland-protocols-misc` 0.3.12 (already in `Cargo.lock`, re-exported as `reexports::protocols_misc`) has `zwp_virtual_keyboard_v1` (`keymap(format, fd, size)`, `key(time, key, state)`, `modifiers(depressed, latched, locked, group)`; `key` before `keymap` is the `no_keymap` error).
- Headless Sway with `WLR_LIBINPUT_NO_DEVICES=1` has no keyboard device, so the seat has no keyboard capability until a client makes a virtual keyboard; it goes away when that client exits. Each `--keys` client makes the desktop create and later release one `wl_keyboard` (as each virtual pointer does for `wl_pointer`).
- `/usr/share/X11/xkb` (xkeyboard-config) exists on Arch; Void uses the same path.

Find out by running:

- Whether Sway 1.12 gives keyboard focus to the `on_demand` layer surface on a click on its icon subsurfaces and on the layer surface, and whether a new `wl_keyboard` of the focused desktop gets `enter` (the `keyboard enter` line and its position in the run log). When keys do not arrive, the run decides the repair (for example a plain click step in the client after the keyboard exists) and records it in the Outcome.
- `rss_kb` after the smoke (the keymap, the xkb state and the compose table; expected above the M2b range 12652 – 12820).

## Decisions

- Keyboard focus by `on_demand` interactivity, only on `zwlr_layer_shell_v1` version 4 or more; older versions keep `none` with a warning (approved by delegation (user AFK): RUST.md "Milestones" item 2 names `on_demand`; `exclusive` would take the keyboard from every window; capability detection, not compositor name, per the coding standards).
- SCTK's `xkbcommon` feature (libxkbcommon) for keymaps and keysyms (approved by delegation (user AFK): the compositor sends an xkb keymap, keysyms make Ctrl+A follow the layout, and M2d needs text from keys; one new crate, the provenance check is in the checklist). Rejected: raw evdev keycodes (Ctrl+A wrong on AZERTY, no text for M2d); an own xkb keymap parser.
- SCTK's compose table load stays (approved by delegation (user AFK): dead keys are needed for M2d rename text; its RSS is measured and recorded).
- No key repeat (approved by delegation (user AFK): `get_keyboard` without repeat; a repeated Enter would open files again; a follow-up).
- Arrow rules: nothing selected selects the first icon; otherwise from the cursor icon (when selected, else the first selected) to the nearest icon on the same column or row; at an edge the selection collapses to that icon (approved by delegation (user AFK): Nautilus icon view behaviour; geometry, so M2e gaps work).
- Enter opens every selected icon in index order (approved by delegation (user AFK): the plan's M2c row; Nautilus opens each selected item).
- Ctrl+click toggles the pressed icon and starts no drag and no double-click; a Ctrl press on the empty desktop stays a plain press (approved by delegation (user AFK): the plan's M2c row; the additive band stays an M2b follow-up). Shift range selection and Ctrl+arrow focus moves are out of scope.
- Log lines `keyboard=<on_demand|none>`, `keyboard enter`, `keyboard leave`, `key action=<…>` (approved by delegation (user AFK): the smoke tests depend on log lines, as in M1, M2a and M2b).
- The test client compiles a fixed `us` keymap without the user's include paths or `XKB_DEFAULT_*` variables (approved by delegation (user AFK): deterministic keysyms, and it reads no user configuration).
- `bytemuck_derive` 1.12.1 is accepted as a second new crate (approved by delegation (user AFK): SCTK's `xkbcommon` feature enables `xkeysym/bytemuck`, which enables `bytemuck/derive`; it is a build-time proc macro of the `bytemuck` author, whose `bytemuck` 1.25.2 is already in `Cargo.lock`; avoiding it means dropping SCTK's `xkbcommon` feature, which the decision above rejects. The Facts expected `xkbcommon` only.)
- The M0c, M1, M2a and M2b follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. The keys client acts only on the headless Sway that the smoke starts (its virtual keyboard joins that Sway's seat only); it runs in the foreground under `timeout 10`, so no new PID is stored or killed. Its keymap lives in a memfd: no file writes. Every smoke start of the desktop keeps `--desktop "$tmp/desktop"`, `HOME="$tmp/home"`, no `XDG_DATA_HOME`, `XDG_CONFIG_HOME` or `XDG_CACHE_HOME`, and the private D-Bus (or the missing-socket address). Enter starts only the fixture application on files in `$tmp/desktop`. No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no commits (reserved for the user). `cargo` downloads `xkbcommon` 0.8.0 from crates.io into the cargo cache after the provenance check.

## Reference

- [wlr-layer-shell-unstable-v1](https://wayland.app/protocols/wlr-layer-shell-unstable-v1): `set_keyboard_interactivity`, `on_demand` (since version 4), `invalid_keyboard_interactivity`.
- [Wayland core protocol](https://wayland.app/protocols/wayland): `wl_seat` capabilities, `wl_keyboard` (`keymap`, `enter`, `leave`, `key`, `modifiers`, `release`); local copy `wayland.xml` in `$CARGO_HOME/registry/src/*/wayland-client-0.31.15/`.
- [virtual-keyboard-unstable-v1](https://wayland.app/protocols/virtual-keyboard-unstable-v1); local copy `virtual-keyboard-unstable-v1.xml` in `$CARGO_HOME/registry/src/*/wayland-protocols-misc-0.3.12/protocols/`.
- SCTK 0.21.1 `src/seat/keyboard/mod.rs` and `src/shell/wlr_layer/` in `$CARGO_HOME/registry/src/*/smithay-client-toolkit-0.21.1/`; [xkbcommon 0.8.0 docs](https://docs.rs/xkbcommon/0.8.0).
- Linux `input-event-codes.h` (`/usr/include/linux/input-event-codes.h`) for the evdev key codes.
- Real peer for the behaviour: Nautilus 51.2 icon view (arrows move the selection, Enter opens the selection, Escape clears, Ctrl+A selects all, Ctrl+click toggles); not run by the smoke.
- [docs/plans/RUST.md](../plans/RUST.md): "Milestones" item 2, "Detection" (capabilities by `wl_registry`).

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 48 `dotdesktop` and 56 `fileops` tests of M2b pass, and the four new tests (`key_actions_map`, `neighbour_in_column_and_row`, `neighbour_skips_gap`, `arrow_target_rules`) pass.
2. Crates — Check: `git diff Cargo.lock | grep '^+name = '`; `cargo tree -p dotdesktop -e normal --depth 1`; `cargo tree -p dotdesktop -e normal -i xkbcommon`. Pass: the only new package is `xkbcommon` 0.8.x, with a provenance line in the Outcome (crates.io, repository owner, cached `.crate` sha256 equal to the `Cargo.lock` checksum, typosquat check); the normal direct dependencies are unchanged (`ab_glyph`, `calloop`, `fileops`, `resvg`, `smithay-client-toolkit`, `zbus`); `xkbcommon` comes only through `smithay-client-toolkit`.
3. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; the probe has `keyboard=on_demand`; all M2b assertions pass: grid, label, system theme, pixel, the four `select … ok`, the four `band … ok`, drop, outgoing drag, label drag, watch, `open file ok`, `open none ok`, `open folder ok`, `open folder no file manager ok`.
4. Arrow keys — Check: the same `bin/smoke` run. Pass: `smoke: keys arrows ok` and `smoke: keys edge ok` with exactly the lines and pixels of steps 1 and 2.
5. Ctrl+A and Ctrl+click — Check: the same `bin/smoke` run. Pass: `smoke: keys ctrl ok` with exactly the lines and pixels of step 3 and no `dnd source start` line after its mark.
6. Enter opens the selection — Check: the same `bin/smoke` run. Pass: `smoke: keys open ok` with exactly the lines of step 4, the `smoke-open` and `child … exit=0` lines; at least one `keyboard enter` line; the desktop exits 0 after SIGTERM; `smoke: ok`.
7. Stable and skip paths — Check: 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 5 exit 0, each with the four `keys … ok` lines; the skip run exits 0 with `smoke: skip (sway not found)`.
8. User session untouched — Check: `pgrep -af 'sway|dotdesktop|dnd_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a `bin/smoke` run; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`. Pass: pgrep shows only the user's session processes; the first `rg` finds nothing; the second finds only the fixture's `[Desktop Entry]` line.
9. Records — this brief's Outcome (the key log lines, the pixels, `rss_kb`, the "Find out by running" results, the provenance of `xkbcommon`, differences from Scope); RUST.md "Detection": `zwlr_layer_shell_v1` version 4 or more gives keyboard interactivity `on_demand`, older versions run without a keyboard and log a warning (M2c); `docs/memory/coding-standards.md` "Toolchain": the build needs `libxkbcommon` with its pkg-config file (Arch `libxkbcommon`, Void `libxkbcommon-devel`); in [desktop-plan.md](desktop-plan.md): the M2c row `done` with a link to this brief, the `Next:` line set to `M2d — rename`, and follow-up lines under M2 for this slice's limits (no key repeat; arrows look only on the same column or row; no Shift range selection or Ctrl+arrow focus move; no additive band; keyboards only with `wl_data_device_manager`; the compose table and keymap RSS cost). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: the desktop takes keyboard focus on demand; arrow keys move the selection, Enter opens the selected icons, Escape clears, Ctrl+A selects all and Ctrl+click toggles one icon, proven in headless Sway with a virtual keyboard.

Evidence per checklist item:

1. `cargo test --workspace`: exit 0; `dotdesktop` 52 (48 + `key_actions_map`, `neighbour_in_column_and_row`, `neighbour_skips_gap`, `arrow_target_rules`), `fileops` 56.
2. `git diff Cargo.lock | grep '^+name = '`: `xkbcommon` and `bytemuck_derive` (see Differences). `cargo tree -p dotdesktop -e normal --depth 1`: `ab_glyph`, `calloop`, `fileops`, `resvg`, `smithay-client-toolkit`, `zbus` (unchanged). `cargo tree -p dotdesktop -e normal -i xkbcommon`: only through `smithay-client-toolkit` v0.21.1. Provenance:
   - `xkbcommon` 0.8.0: crates.io, MIT, repository `github.com/rust-x-bindings/xkbcommon-rs`, owner `rtbo` (sole owner and publisher of every release since 2016), published 2024-07-30, not yanked, 16.4 M downloads; cached `.crate` sha256 `8d66ca9352cbd4eecbbc40871d8a11b4ac8107cfc528a6e14d7c19c69d0e1ac9` = `Cargo.lock` checksum; the name is the upstream library's name, no close look-alike (`xkbcommon-dl` is a separate known crate).
   - `bytemuck_derive` 1.12.1: crates.io, `Zlib OR Apache-2.0 OR MIT`, repository `github.com/Lokathor/bytemuck`, owner `Lokathor` (also owner of `bytemuck`), published 2026-09-11, not yanked, 238 M downloads; cached `.crate` sha256 `6a1f896587b6f2c069c73d2f0913e2d590c3990285cd2f0b6aa02b786b4c679c` = `Cargo.lock` checksum; dependencies `proc-macro2`, `quote`, `syn` (already in `Cargo.lock`).
   - Dev-dependencies `xkbcommon` 0.8 (no default features) and `rustix` 1 (`fs`, `std`, as `fileops`) add no package.
3. `bin/smoke`: exit 0; the probe has `keyboard=on_demand`; grid, label, system theme, pixels, `select icon ok`, `select other ok`, `select margin ok`, `select clear ok`, `band grow shrink ok`, `band select ok`, `band keep on drag ok`, `band click ok`, the drops, the outgoing and label drags, `watch create ok`, `watch rename ok`, `watch delete ok`, `open file ok`, `open none ok`, `open folder ok`, `open folder no file manager ok`.
4. Same run (`bus=yes`, `$prior` = Folder). Step 1: `key action=clear`, `unselect uri=…/Folder`, `selected=0`, `key action=down`, `select uri=…/b.txt`, `selected=1`, `key action=down`, `unselect uri=…/b.txt`, `select uri=…/Folder`, `selected=1`; pixels (104, 30) `000000`, (104, 140) `1a4272`; `smoke: keys arrows ok`. Step 2: `key action=up`, `unselect uri=…/Folder`, `select uri=…/b.txt`, `selected=1`, `key action=up`, `key action=right`; pixels (104, 30) `1a4272`, (104, 140) `000000`; `smoke: keys edge ok`.
5. Step 3: `select uri=…/Folder`, `selected=2`, `key action=select-all`, `select uri=…/icon%20file.txt`, `select uri=…/notes.qqq`, `select uri=…/zebra…lines.txt`, `selected=5`, `unselect uri=…/Folder`, `selected=4`; no `dnd source start` after the mark; pixels (104, 30) `1a4272`, (104, 140) `000000`, (104, 250) `1a4272`; `smoke: keys ctrl ok`.
6. Step 4: `key action=clear`, four `unselect` lines (b.txt, icon file.txt, notes.qqq, the long name), `selected=0`, `key action=down`, `select uri=…/b.txt`, `selected=1`, `select uri=…/notes.qqq`, `selected=2`, `key action=open`, `open uri=…/b.txt mime=text/plain app=smoke-open.desktop pid=206525`, `open uri=…/notes.qqq mime=application/octet-stream app=none`; then `smoke-open argc=1 arg=$tmp/desktop/b.txt sigblk=0000000000000000`, `child pid=206525 exit=0`, no child left; `smoke: keys open ok`. Six `keyboard enter` lines. The desktop exits 0 after SIGTERM; `smoke: ok`.
7. 5 more consecutive `bin/smoke` runs: all exit 0, each with the four `keys … ok` lines. `SWAY_BIN=/nonexistent bin/smoke`: `smoke: skip (sway not found)`, exit 0.
8. `pgrep -af …` after the runs: only the user's session (`sway`, `swaybg`, `swayidle`, uwsm, tmux) and the checking shell itself. `rg -n 'swaymsg|pkill|killall' bin tests crates`: nothing. `rg -n 'Desktop' bin tests`: only `bin/smoke:146:[Desktop Entry]`.
9. Records: this Outcome; RUST.md "Detection" keyboard paragraph; `docs/memory/coding-standards.md` "Toolchain" `libxkbcommon` line; desktop-plan.md M2c row `done`, `Next: M2d — rename`, M2c follow-ups under M2. `bin/check`: exit 0.

Find out by running:

- Focus: Sway 1.12 gave the `on_demand` desktop keyboard focus from the earlier clicks, before any keyboard existed. Each new `wl_keyboard` of the focused desktop got `keyboard enter` before the first key (run log: line 113 `keyboard enter`, line 114 `key action=clear`). A Ctrl+click on an icon subsurface gives `keyboard leave` then `keyboard enter` (Sway re-focuses the layer surface for a click on its subsurfaces). At each keys client exit the run log has two `keyboard leave` lines (not investigated: the device removal and the `wl_keyboard` release). No repair was needed: the client has no extra click step.
- `rss_kb` after the smoke (debug build): 13384, 13356, 13380, 13252, 13244, 13288, 13304 over seven runs; M2b was 12652 – 12820. Approximately +550 KB: libxkbcommon, the compositor keymap, the xkb state and the compose table, and the new code. Not split further.

Differences from Scope:

- A second new crate, `bytemuck_derive` 1.12.1 (see Decisions and item 2): the Facts missed that `xkeysym/bytemuck` enables `bytemuck/derive`.
- `LayerShell::bind` moved before the start log lines, so that `keyboard=` prints directly after `background=` and the version warning comes with it.
- `State::selection` and `State::apply_changes` are now `pub` (crate-visible) for `keys.rs`; the actions run in a private `State::key` helper.
- The test client makes the virtual keyboard and sends the keymap in `main`, before the event loop (it needs the `GlobalList`); the setup sync then follows the keymap, as Scope asks.
- `bin/smoke` keys client logs include stderr (`2>&1`, as `click_select`); after step 4 the smoke echoes the `keyboard enter`, `keyboard leave` and `key action=` lines with their run log line numbers (the focus evidence above).

Follow-ups: no key repeat; arrows look only on the same column or row; no Shift range selection or Ctrl+arrow focus move; no additive band; keyboards only with `wl_data_device_manager`; the keymap and compose table RSS cost. All are in desktop-plan.md under M2.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
