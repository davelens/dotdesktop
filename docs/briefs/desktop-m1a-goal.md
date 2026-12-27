# M1a goal: the desktop lists its desktop folder through a new `fileops` crate and shows one placeholder icon subsurface per entry in a grid, each icon a drag source of its own `file://` URI, proven on a fixture folder in headless Sway

First slice of milestone M1 (Icon grid) in [desktop-plan.md](desktop-plan.md). Predecessor: [M0c](desktop-m0c-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, outgoing drag from one test icon in headless Sway, `rss_kb=4040`, the user's Nautilus check on Sway 1.12 and nested niri 26.04). It builds on `crates/desktop/src/main.rs` (`State`, `LayerShellHandler::configure`, `solid_shm_buffer`), `crates/desktop/src/icon.rs` (`TestIcon`, replaced here), `crates/desktop/src/dnd.rs` (`Dnd`, `PointerHandler`, `DataSourceHandler`), `crates/desktop/examples/dnd_client.rs` (`--receive` mode, unchanged) and `bin/smoke`. It implements the "Desktop folder" row of RUST.md "Freedesktop standards", item 3 of RUST.md "Memory design" for many icons (one `wl_subsurface` per icon, one raster per kind shared between icons), the `fileops` crate of RUST.md "Workspace layout", and the first part of RUST.md "Milestones" item 1 ("Read `XDG_DESKTOP_DIR`, show icons with subsurfaces"). MIME types, theme icons, labels, inotify and double-click are later M1 slices.

## Slicing

- **M1a**: `fileops` crate (desktop folder, listing, `file://` URIs); one solid placeholder subsurface per entry in a grid; drag from any icon; smoke test on a fixture folder.
- M1b: MIME type per entry (shared-mime-info globs, `inode/directory`) and theme icons (Icon Theme spec, hicolor and Adwaita, PNG and SVG through tiny-skia and resvg), one raster per MIME type and size, shared between icons.
- M1c: labels: the file name under the icon (text layout crate), 96×110 icon buffers.
- M1d: inotify watch: a create, delete or rename in the desktop folder updates the grid.
- M1e: double-click on a file opens it through `mimeapps.list` and its `.desktop` entry; smoke test with a fixture `mimeapps.list` and launcher.
- M1f: double-click on a folder calls `org.freedesktop.FileManager1.ShowFolders` (zbus); smoke test with a private D-Bus bus and a fake service. Last slice of M1.

Slicing approved by delegation (user AFK): the plan lets each milestone be cut when `/goal-loop` reaches it; one slice per M1 item of the plan, each with one user-visible flow.

## Scope

### `fileops` crate (`crates/fileops`, new)

- `crates/fileops/Cargo.toml`: `name = "fileops"`, `version = "0.1.0"`, `edition = "2024"`, no dependencies. Add `"crates/fileops"` to `members` in the root `Cargo.toml`, and `fileops = { path = "../fileops" }` to `crates/desktop/Cargo.toml`. `crates/fileops/src/lib.rs` declares the modules below.
- Desktop folder (`desktop.rs`):
  - `pub fn parse_user_dirs(text: &str, home: &Path) -> Option<PathBuf>`: the `XDG_DESKTOP_DIR` value of a `user-dirs.dirs` text, with the GLib `load_user_special_dirs` rules: leading spaces and tabs are skipped; lines that start with `#` are ignored; the value is in double quotes; `$HOME` at the start of the value is replaced by `home` (`"$HOME"` alone is `home`, `"$HOME/x"` is `home/x`); else the value must start with `/`, or the line is ignored; `\` keeps the next character; the last matching line wins.
  - `pub fn desktop_dir(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf>`: reads `$XDG_CONFIG_HOME/user-dirs.dirs` (else `$HOME/.config/user-dirs.dirs`) and returns its value; if the file or the key is missing, `$HOME/Desktop`; `None` without `HOME`. Same `env` closure style as `Compositor::detect`.
- Listing (`desktop.rs`):
  - `pub enum Kind { File, Folder }`; `pub struct Entry { pub name: String, pub path: PathBuf, pub kind: Kind }`. `name` is `to_string_lossy` of the file name; `path` is the raw path.
  - `pub fn list(dir: &Path) -> io::Result<Vec<Entry>>`: `read_dir`; skip names that start with `.`; `Kind::Folder` when `fs::metadata` (follows symlinks) says directory, else `Kind::File` (a broken symlink is a file); an error on one entry is skipped with `warning: desktop entry: <error>` on stderr. Order: `name.to_lowercase()`, then the raw file name bytes.
- URI (`uri.rs`): `pub fn file_uri(path: &Path) -> String`: `file://` plus the path bytes (`OsStrExt::as_bytes`), with each byte outside `A-Z a-z 0-9 - . _ ~ /` as `%XX` (uppercase hex). The path must be absolute (debug assert).
- Unit tests (std only; temporary directories under `std::env::temp_dir()` with a name from the process ID and the test name, removed at the end; never the real `~/.config` or `~/Desktop`):
  - `parse_user_dirs`: `"$HOME/Desktop"`, `"$HOME"`, an absolute path, a relative value (ignored), a comment line, an escaped `\"`, leading spaces, no key (`None`), two lines (last wins).
  - `desktop_dir`: `XDG_CONFIG_HOME` file used; no file gives `$HOME/Desktop`; no `HOME` gives `None`.
  - `list`: dotfiles skipped; case-insensitive order (`b.txt`, `Folder`, `icon file.txt`); folder, file, symlink to a folder (`Folder`), broken symlink (`File`); a missing directory gives `Err`.
  - `file_uri`: `/tmp/a b#?%é` gives `file:///tmp/a%20b%23%3F%25%C3%A9`; a non-UTF-8 byte (`0xFF`) gives `%FF`; `-._~` stay.

### Desktop: folder argument and icon grid (`crates/desktop/src/main.rs`, `crates/desktop/src/icon.rs`)

- Argument `--desktop <dir>` replaces `--icon <uri>` (removed with `TestIcon`). Without it, `fileops::desktop_dir(|k| std::env::var(k).ok())`; `None`: print `error: HOME is not set` and exit 2. The folder is made absolute with `std::path::absolute`.
- After the capability lines, print `desktop dir=<path> entries=<n>`. A `list` error: print `warning: desktop folder <path>: <error>` on stderr, and continue with 0 entries (drag and drop still works).
- `icon.rs` holds `DesktopIcon { surface: WlSurface, _subsurface: WlSubsurface, uri: String }` and `pub fn grid_position(index: usize, height: u32) -> (i32, i32)`: cells 96×110, margin 16, column-major (top to bottom, then the next column to the right), `rows = max(1, (height - 32) / 110)` (saturating), and the 64×64 icon square at the cell origin plus (16, 8). So with height 720: index 0 at (32, 24), index 1 at (32, 134), index 2 at (32, 244), index 6 at (128, 24). Unit tests: these four, and `height = 100` (one row: index 1 at (128, 24)).
- The icons are created in the first `configure` (it gives the height), before `self.layer.commit()`: bind `SubcompositorState` once in `main` (as `TestIcon::new` did) and keep it in `State`; per entry `create_subsurface(layer surface)`, `set_position(grid_position(i, h))`, attach the buffer of its kind, `damage_buffer`, commit the icon surface; print `icon x=<x> y=<y> size=64 kind=<file|folder> uri=<uri>`. Sync mode: the layer commit after it shows them.
- Two `wl_buffer`s, created once in `main` with `solid_shm_buffer(&shm, 64, 64, color, &qh)`: file `0xFF3584E4`, folder `0xFFE5A50A`. All icons of one kind attach the same buffer (RUST.md: one raster per kind, shared). `delegate_noop!(State: ignore WlBuffer)` already covers their `release`.
- Remove the `mod icon` spike text ("Spike: one solid test icon …") and the `TestIcon` mentions in comments.

### Desktop: drag source (`crates/desktop/src/dnd.rs`)

- `pointer_frame`: the press finds the icon in `self.icons` with `icon.surface == event.surface`; the rest is unchanged (one drag at a time, `text/uri-list`, `copy`, no drag image).
- `Dnd::source` keeps the URI of the drag: `source: Option<(DragSource, String)>`. `send_request` writes that URI (`<uri>\r\n`), not a fixed icon's. `cancelled` and `dnd_finished` clear it as now. The `shortcut:` comment on the blocking write stays.
- The module doc comment names the icon grid instead of "the test icon".

### Smoke test (`bin/smoke`)

- Fixture, before the desktop starts: `$tmp/desktop/` with the file `icon file.txt`, the file `b.txt`, the folder `Folder/` and the file `.hidden`.
- Every `"$bin"` start gets `--desktop "$tmp/desktop"` (the probe run too). `--icon` is removed.
- After `configured`, assert these exact lines in the run log, in this order: `desktop dir=$tmp/desktop entries=3`, then `icon x=32 y=24 size=64 kind=file uri=file://$tmp/desktop/b.txt`, `icon x=32 y=134 size=64 kind=folder uri=file://$tmp/desktop/Folder`, `icon x=32 y=244 size=64 kind=file uri=file://$tmp/desktop/icon%20file.txt`; and no line that contains `.hidden`.
- Pixel check, before the first client runs (the client's 64×64 surface at the top left covers part of `b.txt`): when `grim` is found, for (64, 56) `3584e4`, (64, 166) `e5a50a` and (64, 276) `3584e4`: retry up to 20 times, 0.1 s apart, `grim -g "<x>,<y> 1x1" -t ppm - | tail -c 3 | od -An -tx1 | tr -d ' \n'` until it equals the colour, else fail; print `smoke: pixel x=<x> y=<y> rgb=<rgb>`. `grim` uses the exported nested `WAYLAND_DISPLAY`. Without `grim`: print `smoke: skip pixel check (grim not found)`.
- Outgoing drag: `--receive 64 276` (the centre of `icon file.txt`), and `icon_uri="file://$tmp/desktop/icon%20file.txt"`. All M0c client and `dnd source` assertions stay, with this URI.
- The M0b accepted and rejected drops at (640, 360) stay: the three icons are in column 0 (x 32–96), so (640, 360) is empty desktop.

### Facts already settled

- `$tmp` comes from `mktemp -d` (`/tmp/tmp.XXXXXXXXXX`: letters, digits, `.`), so it needs no percent-encoding.
- Order of the fixture: `b.txt` < `folder` < `icon file.txt` (lowercase compare).
- PPM from `grim -t ppm` ends with the RGB bytes of the pixels; for a 1×1 region the last 3 bytes are the pixel. `grim` 1.5.0 is installed (`pacman -Q grim`); it needs `zwlr_screencopy_manager_v1` or `ext-image-copy-capture`, both in Sway 1.12.
- The client's `--receive` mode presses at an output position, drags to its own surface at (32, 32) on layer `top`, and releases; it needs no change.
- `std::path::absolute` is stable since Rust 1.79; `[T]::as_chunks_mut` is already used by `solid_shm_buffer`.

Find out by running: whether the first `grim` capture after `configured` already has the icon colours (record the tries); whether Sway 1.12 shows one shared `wl_buffer` on several subsurfaces (the pixel check proves it; if not, use one buffer per icon and record it).

## Decisions

- `fileops` holds the desktop folder, listing and `file_uri`, with no dependencies (approved by delegation (user AFK): RUST.md "Workspace layout" and the coding standards create `fileops` in M1 with its first code; `file_uri` is about ten lines, so no `url` crate).
- `user-dirs.dirs` is parsed with the GLib rules, with `$HOME/Desktop` as fallback (approved by delegation (user AFK): GLib is what Nautilus uses, so both see the same folder).
- Hidden entries are names that start with `.` (approved by delegation (user AFK): the freedesktop rule; `.hidden` files and backup `~` files are out of scope).
- Order is case-insensitive by name, folders not first (approved by delegation (user AFK): simplest stable order; M2 saved positions replace it for placed icons).
- Placeholder icons are solid 64×64 squares, one shared `wl_buffer` per kind (approved by delegation (user AFK): theme icons are M1b, labels and 96×110 buffers M1c; the sharing is the RUST.md memory rule).
- The grid uses the height of the first configure only. Mark it in the code with `shortcut: layout from the first configure, re-lay out on output changes in M5` (approved by delegation (user AFK): output changes are M5). Icons past the right screen edge are not shown; no scrolling.
- A missing or unreadable desktop folder gives a warning and an empty desktop, not an exit (approved by delegation (user AFK): drag and drop still works, and M1d can show the folder when it appears).
- Every icon is a drag source of its own URI with the M0c behaviour (approved by delegation (user AFK): keeps the M0c outgoing drag test alive without the `--icon` spike).
- The pixel check uses `grim` when it is found and skips with a message otherwise (approved by delegation (user AFK): `grim` is installed here; the coding standards forbid silent skips, and system package installs are reserved for the user).
- The M0c follow-ups (nested niri detected as `sway`; the `BrokenPipe` error on exit when the compositor quits) are not in this slice; they go to M5 in the plan (approved by delegation (user AFK): M5 is the compositor matrix).
- No new crates (approved by delegation (user AFK)). If the run needs one, do the provenance check of `project-conventions` and record it in the Outcome.
- Safety scope: as in `docs/memory/safety.md`. Unit tests and smoke runs never read or write the real `~/Desktop`, `~/.config/user-dirs.dirs` or `~/.local/state/dotdesktop`: unit tests use their own temporary directories and `env` closures, every smoke start of the desktop has `--desktop "$tmp/desktop"`. `grim` and the clients run only inside the smoke's headless Sway; no IPC to the user's session; only stored PIDs are killed; no file writes outside `$tmp` and the unit tests' temporary directories; no commits (reserved for the user).

## Reference

- [docs/plans/RUST.md](../plans/RUST.md): "Memory design", "Freedesktop standards", "Workspace layout", "Milestones" item 1.
- [xdg-user-dirs](https://www.freedesktop.org/wiki/Software/xdg-user-dirs/) and GLib `glib/gutils.c` `load_user_special_dirs` (GLib 2.86 source, [GNOME GitLab](https://gitlab.gnome.org/GNOME/glib/-/blob/main/glib/gutils.c)): the `user-dirs.dirs` parse rules.
- [RFC 8089](https://www.rfc-editor.org/rfc/rfc8089) (`file` URI scheme) and [RFC 3986 section 2](https://www.rfc-editor.org/rfc/rfc3986#section-2) (unreserved characters, percent-encoding).
- Core protocol [`wl_subsurface`, `wl_surface.attach`, `wl_buffer`](https://wayland.app/protocols/wayland#wl_subsurface).
- SCTK 0.21.1 source in `$CARGO_HOME/registry/src/*/smithay-client-toolkit-0.21.1/src/` (`subcompositor.rs`).
- `grim` 1.5.0 (`man grim`: `-g`, `-t ppm`).

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 21 tests of M0c plus the new `fileops` tests (`parse_user_dirs`, `desktop_dir`, `list`, `file_uri`) and the `grid_position` tests of Scope.
2. Grid on the fixture folder — Check: `bin/smoke`. Pass: exit 0; the run log has `desktop dir=$tmp/desktop entries=3` and the three exact `icon …` lines of Scope in order; no line contains `.hidden`.
3. Icons are shown — Check: the same `bin/smoke` run. Pass: `smoke: pixel x=64 y=56 rgb=3584e4`, `smoke: pixel x=64 y=166 rgb=e5a50a`, `smoke: pixel x=64 y=276 rgb=3584e4`.
4. Drag from a grid icon, and the M0b drops — Check: the same `bin/smoke` run. Pass: the client (`--receive 64 276`) exits 0 with `client enter mimes=text/uri-list source_actions=copy`, `client uri=file://$tmp/desktop/icon%20file.txt`, `client received`; the desktop log has `dnd source start uri=file://$tmp/desktop/icon%20file.txt`, `dnd source send mime=text/uri-list`, `dnd source action=copy`, `dnd source dropped`, `dnd source finished`, and no `dnd source cancelled`; all M0b accepted and rejected drop assertions pass.
5. Stable, and the skip path — Check: 5 more consecutive `bin/smoke` runs; then `SWAY_BIN=/nonexistent bin/smoke`. Pass: all 5 exit 0; the last exits 0 with `smoke: skip (sway not found)`.
6. User session and folders untouched — Check: `bin/smoke; pgrep -a 'sway|dotdesktop|dnd_client|grim'`; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `grep -n '"\$bin"' bin/smoke | grep -vc -- '--desktop'`. Pass: pgrep shows only the user's session processes (`sway`, `swaybg`, `swayidle`); both `rg` find nothing; the `grep -vc` prints `0`.
7. Records — this brief's Outcome (the smoke `desktop`, `icon`, `smoke: pixel`, client and `dnd source` lines, `rss_kb`, the "Find out by running" results); in [desktop-plan.md](desktop-plan.md): the M1 line `Slices: to be cut when M0 is done.` replaced by `Slices: M1a (done), M1b, M1c, M1d, M1e, M1f.`, a slice table row per M1 slice (M1a `done` with a link to this brief, M1b–M1f `open` with brief `—`), the `Next:` line set to `M1b — MIME types and theme icons`, and the two M0c follow-ups added to M5 as `Follow-ups:`; in `docs/memory/coding-standards.md` the workspace line says `crates/fileops` exists (desktop folder, listing, `file_uri`). Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: `bin/check` exit 0.

1. Unit tests: `cargo test --workspace` exit 0. `dotdesktop` 24 tests (the 21 of M0c plus 3 `grid_position` tests: indexes 0, 1, 2 at height 720; index 6; height 100). `fileops` 18 tests: 9 `parse_user_dirs`, 3 `desktop_dir`, 3 `list` (order and dotfiles; kinds with a symlink to a folder and a broken symlink; missing folder), 3 `file_uri`.
2. Grid (`bin/check` smoke run, `$tmp=/tmp/tmp.9zJeX1Gbbz`): `desktop dir=$tmp/desktop entries=3`, `icon x=32 y=24 size=64 kind=file uri=file://$tmp/desktop/b.txt`, `icon x=32 y=134 size=64 kind=folder uri=file://$tmp/desktop/Folder`, `icon x=32 y=244 size=64 kind=file uri=file://$tmp/desktop/icon%20file.txt`, in this order (the smoke compares the exact sequence); no `.hidden` line.
3. Pixels: `smoke: pixel x=64 y=56 rgb=3584e4`, `smoke: pixel x=64 y=166 rgb=e5a50a`, `smoke: pixel x=64 y=276 rgb=3584e4`.
4. Drag: client `client enter mimes=text/uri-list source_actions=copy`, `client uri=file://$tmp/desktop/icon%20file.txt`, `client received`, exit 0; desktop `dnd source start uri=file://$tmp/desktop/icon%20file.txt`, `dnd source action=copy`, `dnd source dropped`, `dnd source send mime=text/uri-list`, `dnd source finished`, no `dnd source cancelled`. M0b drops unchanged: `dnd drop x=640 y=360`, both `dnd uri=` lines, `dnd finished`; rejected drop `dnd reject`, client exit 1.
5. 5 more consecutive `bin/smoke` runs: all exit 0 (`rss_kb` 4112, 4096, 4120, 4104, 4132). `SWAY_BIN=/nonexistent bin/smoke`: `smoke: skip (sway not found)`, exit 0.
6. After `bin/smoke`, `pgrep -a 'sway|dotdesktop|dnd_client|grim'` shows only `sway`, `swaybg`, `swayidle` of the user's session. `rg -n 'swaymsg|pkill|killall' bin tests crates`: nothing. `rg -n 'Desktop' bin tests`: nothing (a fixture comment first said `~/Desktop`; reworded). `grep -n '"\$bin"' bin/smoke | grep -vc -- '--desktop'`: `0`.
7. Records: this Outcome; `desktop-plan.md` (M1 slices line, M1a–M1f rows, `Next:` M1b, M5 follow-ups); `coding-standards.md` workspace line.

- RSS: `smoke: rss_kb=4128` in the `bin/check` run (M0c: 4040), after three icons, two drops and one outgoing drag.
- Find out by running: the first `grim` capture after `configured` already has the icon colours (`smoke: pixel tries=1` for all three pixels in all 7 runs). Sway 1.12 shows one shared `wl_buffer` on several subsurfaces: `b.txt` and `icon file.txt` attach the same file buffer, and both pixels are `3584e4`.
- Also checked: `env -u HOME target/debug/dotdesktop` prints `error: HOME is not set`, exit 2.
- Differences from Scope: the smoke also prints `smoke: pixel tries=<n>` after each pixel line, to record the tries. `desktop_dir` treats an empty `HOME` as unset and ignores a relative `XDG_CONFIG_HOME` (XDG Base Directory spec). In `parse_user_dirs`, a value without a closing quote is ignored (as GLib does). The M1b–M1f rows depend each on the slice before it.
- No new crates.
- Follow-ups: none new.

<!-- Replace the line above with `Done <YYYY-MM-DD>: …` (evidence per checklist item, counts, differences from Scope, follow-ups) or, when the run stops short, `Blocked: …` (the cause and what unblocks it). -->
