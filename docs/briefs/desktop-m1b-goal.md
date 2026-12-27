# M1b goal: each desktop icon shows the theme icon of its MIME type (shared-mime-info globs, Icon Theme spec lookup in Adwaita and hicolor, SVG and PNG drawn by resvg), with one shared raster per MIME type, proven on a fixture desktop folder and a fixture data folder in headless Sway

Second slice of milestone M1 (Icon grid) in [desktop-plan.md](desktop-plan.md). Predecessor: [M1a](desktop-m1a-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, three placeholder icons in a grid on a fixture folder, pixel checks with `grim`, drag from `icon file.txt`, `rss_kb=4128`). It builds on `crates/fileops/src/desktop.rs` (`Entry`, `Kind`, `desktop_dir` and its `env` closure style, the `TempDir` test helper), `crates/desktop/src/main.rs` (`State`, `LayerShellHandler::configure` where the icons are made, `solid_shm_buffer`, `file_buffer` and `folder_buffer`), `crates/desktop/src/icon.rs` (`DesktopIcon::new`, `SIZE`, `grid_position`, unchanged) and `bin/smoke`. It implements the "Icons" row of RUST.md "Freedesktop standards" (Icon Theme spec + shared-mime-info), the "MIME lookup, icon lookup" part of the `fileops` crate in RUST.md "Workspace layout", the `tiny-skia` and `resvg` rows of RUST.md "Language: Rust", and the RUST.md "Memory design" rule "Keep one rasterized icon per MIME type and size. Share it between files."

## Slicing

- M1a (done): `fileops` crate, placeholder icon grid from the desktop folder, drag from any icon, fixture smoke test.
- **M1b**: MIME type per entry (shared-mime-info `globs2`, `inode/directory` for folders), icon names (`icons`, `generic-icons`), Icon Theme spec lookup (Adwaita, its parents, hicolor), SVG and PNG drawn to 64×64, one shared raster per MIME type.
- M1c: labels: the file name under the icon, 96×110 icon buffers.
- M1d: inotify watch: a create, delete or rename in the desktop folder updates the grid.
- M1e: double-click on a file opens it through `mimeapps.list` and its `.desktop` entry; fixture smoke test.
- M1f: double-click on a folder calls `org.freedesktop.FileManager1.ShowFolders`; private D-Bus smoke test. Last slice of M1.

Slicing approved by delegation (user AFK) in M1a; this slice keeps it unchanged.

## Scope

### Data folders (`crates/fileops/src/xdg.rs`, new)

- `pub fn data_dirs(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf>`: `$XDG_DATA_HOME` (else `$HOME/.local/share`; left out without `HOME`), then each entry of `$XDG_DATA_DIRS` split on `:` (unset or empty: `/usr/local/share:/usr/share`). Relative values are ignored (XDG Base Directory spec), as `desktop_dir` does for `XDG_CONFIG_HOME`.
- `pub fn icon_dirs(env: …) -> Vec<PathBuf>`: the Icon Theme spec base folders in this order: `$HOME/.icons`, then `<data dir>/icons` for each of `data_dirs`, then `/usr/share/pixmaps`.
- Unit tests: defaults (only `HOME` set); set values with one relative entry ignored; no `HOME` (no `$HOME/.local/share`, no `$HOME/.icons`).

### MIME types (`crates/fileops/src/mime.rs`, new)

- `pub struct MimeDb` and `MimeDb::load(data_dirs: &[PathBuf]) -> MimeDb`: reads `<dir>/mime/globs2`, `<dir>/mime/icons` and `<dir>/mime/generic-icons` of each data folder that has them. A missing or unreadable file is skipped with no message; with no database at all every file is `application/octet-stream`.
- `globs2` lines: `weight:mime:glob[:flags]`; `#` lines are comments; the flag `cs` makes the glob case-sensitive, else the glob (stored lowercase) is compared with the lowercased name. Lines whose glob is `__NOGLOBS__` are skipped (`shortcut: __NOGLOBS__ ignored, honour it when a user database must hide system globs`).
- `pub fn mime_type(&self, name: &str, kind: Kind) -> &str`: `Kind::Folder` is `inode/directory` (no glob lookup). Else the shared-mime-info rule for globs: of all globs that match the name, the highest weight wins; at equal weight, the longest glob wins; at equal length, the first loaded. No match: `application/octet-stream`. Content sniffing (`magic`) is out of scope.
- Glob matching: a small matcher in `mime.rs` for `*`, `?` and `[...]` classes (with `a-z` ranges and a leading `!` or `^` for negation), on `char`s. No crate.
- `pub fn icon_names(&self, mime: &str) -> Vec<String>`: the shared-mime-info icon order: the `icons` entry of the type if any, else the type with `/` replaced by `-`; then the `generic-icons` entry if any, else `<media>-x-generic` (the part before `/`). Duplicates removed. So `text/plain` gives `["text-plain", "text-x-generic"]`, and `inode/directory` with the line `inode/directory:folder` gives `["inode-directory", "folder"]`.
- Unit tests (strings parsed through a `MimeDb::from_texts(globs2, icons, generic_icons)` constructor that `load` uses too, plus one `load` test on a temporary data folder):
  - `b.txt` → `text/plain`; `B.TXT` → `text/plain`; a `:cs` glob (`*.gs:cs`) matches `a.gs` but not `a.GS`; weight wins (`80:text/html:*.html` against `50:text/plain:*`); longest glob wins at equal weight (`*.tar.gz` against `*.gz`); a class (`60:application/x-sharedlib:*.so.[0-9]*` matches `libx.so.1`, not `libx.so.x`); a literal name (`makefile` matches `Makefile`); no match → `application/octet-stream`; `Kind::Folder` → `inode/directory`; empty database → `application/octet-stream`.
  - `icon_names`: the two examples above; an `icons` entry (`application/x-foo:foo-icon`) comes first.
  - `load`: a temporary `<dir>/mime/globs2` is read; a folder without `mime/` gives an empty database.

### Icon theme lookup (`crates/fileops/src/icons.rs`, new)

- `pub struct IconTheme` and `IconTheme::load(name: &str, base_dirs: &[PathBuf]) -> IconTheme`: the theme chain is `name`, then its `Inherits=` parents depth-first, then `hicolor` when it is not in the chain yet. A theme's `index.theme` is the first `<base>/<theme>/index.theme` found; a theme with none is left out of the chain (so a missing `Adwaita` falls back to `hicolor`). Parse only the `[Icon Theme]` keys `Directories` and `Inherits`, and per directory section `Size`, `Scale` (default 1), `Type` (`Fixed`, `Scalable`, `Threshold`; default `Threshold`), `MinSize`, `MaxSize` (default `Size`) and `Threshold` (default 2). `ScaledDirectories` and directories with `Scale` other than 1 are skipped (`shortcut: scale 1 only, add scaled lookup with fractional scale in M5`).
- `pub fn lookup(&self, names: &[String], size: u32) -> Option<PathBuf>`: the spec's `FindBestIcon` with scale 1: for each theme of the chain, `LookupIcon` over all `names` (exact `DirectoryMatchesSize` first, then the smallest `DirectorySizeDistance`); a directory's files are `<base>/<theme>/<dir>/<name>.<ext>` in every base folder, extensions `png` then `svg` (`xpm` is not supported). After the chain, `LookupFallbackIcon`: `<base>/<name>.png|svg` in each base folder. `None` when nothing is found. Lookups use `Path::is_file`; the `icon-theme.cache` files are not read.
- Unit tests on temporary base folders with fixture `index.theme` files and empty icon files:
  - a `Scalable` directory (MinSize 8, MaxSize 512) matches size 64 exactly;
  - with only a `Fixed` 48 and a `Fixed` 16 directory, size 64 picks the 48 one;
  - a name missing in the theme is found in its `Inherits` parent;
  - a missing theme name falls back to `hicolor`;
  - themes come before names: when the theme has the second name and only its parent has the first, the theme's second name wins;
  - `<base>/<name>.png` (pixmaps fallback) is found when no theme has it;
  - nothing found → `None`.
- `lib.rs` declares `mime`, `icons`, `xdg` and re-exports `MimeDb`, `IconTheme`, `data_dirs`, `icon_dirs`.

### Desktop: rasters (`crates/desktop/src/raster.rs`, new; `crates/desktop/src/main.rs`)

- Dependency: `resvg = { version = "0.51", default-features = false }` in `crates/desktop/Cargo.toml` (no text, fonts, svgz or raster images inside SVGs). `tiny-skia` 0.12 comes through `resvg::tiny_skia`, with its default `png-format` feature, so no direct `tiny-skia` or `png` entry. Do the provenance check first.
- `pub fn load(path: &Path, size: u32) -> Option<Vec<u8>>`: by extension: `svg` → `usvg::Tree::from_data` with default options, rendered with `resvg::render`; `png` → `tiny_skia::Pixmap::decode_png`, drawn with `draw_pixmap` and a bilinear `PixmapPaint`. Both scaled with one factor to fit `size`×`size`, centred, on a transparent `Pixmap`. Returns the pixels as `wl_shm` ARGB8888 (premultiplied, little-endian: bytes B, G, R, A per pixel) through `pub fn rgba_to_argb8888(pixmap_bytes: &[u8]) -> Vec<u8>`. A read, parse or decode error prints `warning: icon <path>: <error>` on stderr and gives `None`. The `Pixmap` is dropped after the copy.
- `main.rs`: generalise `solid_shm_buffer` so that a filled byte slice can be copied in (for example `shm_buffer(shm, w, h, fill: impl FnOnce(&mut [u8]), qh)`, with `solid_shm_buffer` calling it); the zero-fill skip stays.
- In `main`, after the `desktop dir=` line: `let mime_db = fileops::MimeDb::load(&fileops::data_dirs(env))` and `let theme = fileops::IconTheme::load("Adwaita", &fileops::icon_dirs(env))` with `env = |k| std::env::var(k).ok()`. Mark the name with `shortcut: fixed Adwaita theme, read the user's icon theme setting when another theme is needed`. Both stay in `State` (M1d reuses them).
- First `configure`: for each entry, `mime = mime_db.mime_type(&entry.name, entry.kind)`; a `HashMap<String, (Option<PathBuf>, Option<WlBuffer>)>` keyed by MIME type (local to the first configure) holds the lookup `theme.lookup(&mime_db.icon_names(mime), icon::SIZE)` and the buffer from `raster::load` of that path, each done once per MIME type. The icon attaches the cached buffer, else the M1a placeholder of its kind (`file_buffer`, `folder_buffer`). Print `icon x=<x> y=<y> size=64 mime=<mime> icon=<path|none> uri=<uri>` per icon (the `kind=` field is replaced by `mime=` and `icon=`; `icon=none` when the lookup found nothing; the path also when the render failed), then once `icons=<n> rasters=<m>`, with `m` the number of buffers made from icon files.
- Unit tests in `raster.rs`: `rgba_to_argb8888` on one half-transparent pixel (`[0x80, 0x40, 0x20, 0x80]` → `[0x20, 0x40, 0x80, 0x80]`); `load` of the fixture SVG and the fixture PNG of the smoke data folder (path from `env!("CARGO_MANIFEST_DIR")`) gives 64×64×4 bytes with the centre pixel `[0x69, 0xA2, 0x26, 0xFF]` (SVG) and `[0x28, 0x1C, 0xC0, 0xFF]` (PNG, 48 px scaled to 64); `load` of `Cargo.toml` gives `None`.

### Smoke test (`bin/smoke`, `tests/smoke/share/`, new fixture)

- Fixture data folder in the repository, `tests/smoke/share/`:
  - `mime/globs2`: the header comment, `50:text/plain:*.txt`;
  - `mime/generic-icons`: `inode/directory:folder`;
  - `icons/hicolor/index.theme`: `[Icon Theme]`, `Name=Hicolor`, `Directories=48x48/places,scalable/mimetypes`; `[48x48/places]` `Size=48`, `Type=Fixed`; `[scalable/mimetypes]` `Size=64`, `MinSize=8`, `MaxSize=512`, `Type=Scalable`;
  - `icons/hicolor/scalable/mimetypes/text-x-generic.svg`: `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect width="16" height="16" fill="#26a269"/></svg>`;
  - `icons/hicolor/48x48/places/folder.png`: a solid `#c01c28` 48×48 RGBA PNG, made once with `magick -size 48x48 xc:'#c01c28' PNG32:<path>` (ImageMagick is installed) and committed; the smoke does not need `magick`.
  - No `Adwaita` theme, so the run also proves the `hicolor` fallback, the `generic-icons` fallback (`folder` for `inode/directory`) and the derived `text-x-generic`.
- Desktop fixture: add the file `notes.qqq` (no glob in any database: `application/octet-stream`, no icon in the fixture, so the blue placeholder). Order: `b.txt`, `Folder`, `icon file.txt`, `notes.qqq`.
- Every desktop start gets a controlled environment, `env -u XDG_DATA_HOME HOME="$tmp/home" XDG_DATA_DIRS=<dirs> "$bin" … --desktop "$tmp/desktop"`, so no icon or MIME data comes from the real home (`$tmp/home` is not created).
- Probe run: `XDG_DATA_DIRS=/usr/share`. When `/usr/share/icons/Adwaita/index.theme` and `/usr/share/mime/globs2` exist, assert in the probe log, in this order: `icon x=32 y=24 size=64 mime=text/plain icon=/usr/share/icons/Adwaita/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/b.txt`, `icon x=32 y=134 size=64 mime=inode/directory icon=/usr/share/icons/Adwaita/scalable/mimetypes/inode-directory.svg uri=file://$tmp/desktop/Folder`, `icon x=32 y=244 size=64 mime=text/plain icon=/usr/share/icons/Adwaita/scalable/mimetypes/text-x-generic.svg uri=$icon_uri`, `icon x=32 y=354 size=64 mime=application/octet-stream icon=/usr/share/icons/Adwaita/scalable/mimetypes/application-x-generic.svg uri=file://$tmp/desktop/notes.qqq`, `icons=4 rasters=3`; and print `smoke: system theme ok`. Else print `smoke: skip system theme check (Adwaita not found)`. The capability assertions stay. `$icon_uri` is set before the probe.
- Main run: `XDG_DATA_DIRS="$PWD/tests/smoke/share"` (the smoke runs from the repository root; `$share` names it). Assert in order: `desktop dir=$tmp/desktop entries=4`, `icon x=32 y=24 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/b.txt`, `icon x=32 y=134 size=64 mime=inode/directory icon=$share/icons/hicolor/48x48/places/folder.png uri=file://$tmp/desktop/Folder`, `icon x=32 y=244 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=$icon_uri`, `icon x=32 y=354 size=64 mime=application/octet-stream icon=none uri=file://$tmp/desktop/notes.qqq`, `icons=4 rasters=2`. No line contains `.hidden`. The `sed` that echoes the grid lines also echoes `icons=`.
- Pixel check (same `grim` loop and skip message): (64, 56) `26a269`, (64, 166) `c01c28`, (64, 276) `26a269`, (64, 386) `3584e4`.
- Drops and the outgoing drag stay as in M1a: (640, 360) is empty desktop; `--receive 64 276` drags `icon file.txt`.

### Facts already settled

- Installed: `shared-mime-info` 2.5.1 (`/usr/share/mime/globs2`, 1559 lines, no `__NOGLOBS__`, a few `:cs` lines, non-suffix globs such as `*.so.[0-9]*`, `makefile`, `*~`), `adwaita-icon-theme` 51.0, `adwaita-icon-theme-legacy` 46.2, `hicolor-icon-theme` 0.18. `generic-icons` has `inode/directory:folder` and no line for `text/plain` or `application/octet-stream`; `icons` has one line. No glob contains `qqq`; `*.txt` is only `50:text/plain`.
- Adwaita `index.theme`: `Inherits=AdwaitaLegacy,hicolor`; `Directories` start with the `16x16/*` (`Fixed` 16) folders, then `scalable/*` (`Scalable`, `Size=128`, `MinSize=8`, `MaxSize=512`). Adwaita has `16x16/mimetypes` and `scalable/mimetypes` files for `text-x-generic`, `inode-directory` and `application-x-generic`, and none for `text-plain` or `application-octet-stream`. So at size 64 the exact pass finds the `scalable/mimetypes` SVGs of the probe lines.
- resvg 0.51.0 (crates.io, `linebender/resvg`, Apache-2.0 OR MIT, Rust ≥ 1.89, already in the Cargo cache) depends on `tiny-skia` 0.12.0 (BSD-3-Clause, default features `std`, `simd`, `png-format`) and `usvg` 0.51.0 with default features off. resvg re-exports `tiny_skia` and `usvg`.
- `tiny_skia::Pixmap` stores premultiplied RGBA; `wl_shm` ARGB8888 is premultiplied and little-endian, so each pixel's bytes go from R, G, B, A to B, G, R, A.
- The headless output is 1280×720 at scale 1, so the fourth icon is at (32, 354), clear of the drop point (640, 360) and of the drag at (64, 276).
- The current environment has flatpak folders in `XDG_DATA_DIRS`; the smoke sets its own value, so they are not read.

Find out by running: the RSS with resvg linked and three rasters (record `rss_kb`); whether the first `grim` try already has the theme colours (record the tries).

## Decisions

- MIME lookup and icon theme lookup live in `fileops` with no dependencies; drawing (resvg, tiny-skia) lives in `desktop` (approved by delegation (user AFK): RUST.md "Workspace layout" puts "MIME lookup, icon lookup" in `fileops`, shared with a future file manager, and drawing in the desktop).
- MIME by file name only, from `globs2`; no `magic` content sniffing, no `aliases` or `subclasses`; a folder is `inode/directory` (approved by delegation (user AFK): reading file contents for every desktop entry costs I/O and code; GIO also starts from the name; the derived generic icon covers most types).
- Fixed theme `Adwaita` with the spec chain and `hicolor` last (approved by delegation (user AFK): the plan names hicolor and Adwaita; Adwaita is Nautilus's theme; reading the user's GTK setting is a follow-up).
- One raster per MIME type at size 64, held only as its `wl_buffer` (the `Pixmap` and the shm mapping are dropped after the copy) (approved by delegation (user AFK): the RUST.md memory rule; M1a proved that Sway shows one shared `wl_buffer` on several subsurfaces).
- An entry with no icon or a broken icon file keeps the M1a placeholder of its kind (approved by delegation (user AFK): the desktop still shows every entry; the smoke proves this path with `notes.qqq`).
- `resvg` with default features off (approved by delegation (user AFK): theme icons need no text, system fonts, compressed SVG or embedded raster images; fewer crates and less memory). PNG decoding through tiny-skia's `png-format` instead of the `image` crate (approved by delegation (user AFK): one decoder already comes with resvg).
- No `icon-theme.cache`, no `xpm`, scale 1 only (approved by delegation (user AFK): the spec allows uncached lookup; lookups happen once per MIME type; fractional scale belongs to M5).
- The smoke uses a committed fixture data folder for the pixel checks, and the real `/usr/share` data only in the probe run, with a skip message when Adwaita is missing (approved by delegation (user AFK): the theme colours of real Adwaita can change with updates; the probe still proves the real lookup).
- Labels, inotify, double-click and the M0c follow-ups are not in this slice (approved by delegation (user AFK): later slices and M5).
- New crate: `resvg` 0.51 only, after the provenance check of `project-conventions`; record the crate, version and the new `Cargo.lock` entries in the Outcome (approved by delegation (user AFK): the plan names resvg and tiny-skia).
- Safety scope: as in `docs/memory/safety.md`. Unit tests use their own temporary folders and `env` closures; they read the committed fixture `tests/smoke/share` and nothing under the real home. Every smoke start of the desktop has `--desktop "$tmp/desktop"`, `HOME="$tmp/home"`, no `XDG_DATA_HOME` and its own `XDG_DATA_DIRS`; the probe reads `/usr/share` only. `grim` and the clients run only inside the smoke's headless Sway; no IPC to the user's session; only stored PIDs are killed; no file writes outside the repository, `$tmp` and the unit tests' temporary folders; no system package installs; no commits (reserved for the user).

## Reference

- [Icon Theme Specification](https://specifications.freedesktop.org/icon-theme-spec/latest/): "Directory Layout", "File Formats" (`index.theme` keys and defaults), "Icon Lookup" (`FindIcon`, `FindBestIcon`, `LookupIcon`, `LookupFallbackIcon`, `DirectoryMatchesSize`, `DirectorySizeDistance`).
- [Shared MIME-info Database](https://specifications.freedesktop.org/shared-mime-info-spec/latest/): "The glob files" (`globs2` format, weights, `cs` flag, `__NOGLOBS__`), "Recommended checking order" (longest glob, weights), "Generic icons" and "Icons".
- [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir-spec/latest/): `XDG_DATA_HOME`, `XDG_DATA_DIRS`, defaults, relative values.
- Installed data: `/usr/share/mime/globs2`, `/usr/share/mime/generic-icons`, `/usr/share/icons/Adwaita/index.theme`, `/usr/share/icons/hicolor/index.theme`.
- resvg 0.51.0 and tiny-skia 0.12.0 source in `$CARGO_HOME/registry/src/*/` (`resvg-0.51.0/src/lib.rs` `render` and the `tiny_skia`, `usvg` re-exports; `tiny-skia-0.12.0/src/pixmap.rs` `decode_png`, `src/painter.rs` `draw_pixmap`; `usvg-0.51.0` `Tree::from_data`, `Options` after `cargo fetch`).
- [docs/plans/RUST.md](../plans/RUST.md): "Memory design", "Freedesktop standards", "Workspace layout".

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 24 `dotdesktop` and 18 `fileops` tests of M1a plus the new `xdg`, `mime`, `icons` and `raster` tests of Scope.
2. Provenance — Check: `cargo tree -p dotdesktop -e normal --depth 1`; `cargo tree -p fileops -e normal`. Pass: `dotdesktop` depends directly on `calloop`, `fileops`, `resvg` 0.51.x and `smithay-client-toolkit` only; `fileops` has no dependencies; the Outcome records the provenance check and the new `Cargo.lock` packages.
3. Grid on the fixture folder — Check: `bin/smoke`. Pass: exit 0; the run log has `desktop dir=$tmp/desktop entries=4`, the four exact `icon …` lines of Scope and `icons=4 rasters=2`, in order; no line contains `.hidden`.
4. Real theme lookup — Check: the same `bin/smoke` run. Pass: `smoke: system theme ok` (the four Adwaita `icon …` lines and `icons=4 rasters=3` in the probe log).
5. Icons are shown — Check: the same `bin/smoke` run. Pass: `smoke: pixel x=64 y=56 rgb=26a269`, `smoke: pixel x=64 y=166 rgb=c01c28`, `smoke: pixel x=64 y=276 rgb=26a269`, `smoke: pixel x=64 y=386 rgb=3584e4`.
6. Drag and drops unchanged — Check: the same `bin/smoke` run. Pass: all M1a outgoing drag assertions (client `--receive 64 276` exit 0 with `client uri=file://$tmp/desktop/icon%20file.txt`, `client received`; desktop `dnd source start`, `send`, `action=copy`, `dropped`, `finished`, no `cancelled`) and all M0b accepted and rejected drop assertions pass.
7. Stable, skip path, user session untouched — Check: 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; then `pgrep -a 'sway|dotdesktop|dnd_client|grim'`; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `grep -n '"\$bin"' bin/smoke | grep -vc -- '--desktop'`; `grep -n '"\$bin"' bin/smoke | grep -vc 'HOME="\$tmp/home"'`. Pass: all 5 exit 0; the skip run exits 0 with `smoke: skip (sway not found)`; pgrep shows only the user's session processes (`sway`, `swaybg`, `swayidle`); both `rg` find nothing; both `grep -vc` print `0`.
8. Records — this brief's Outcome (the smoke `desktop`, `icon`, `icons=`, `smoke: system theme`, `smoke: pixel` and tries lines, `rss_kb`, the "Find out by running" results, the provenance check); in [desktop-plan.md](desktop-plan.md): the M1 line `Slices: M1a (done), M1b, …` with `M1b (done)`, the M1b row `done` with a link to this brief, and the `Next:` line set to `M1c — Labels`; a follow-up line under M1 for the user's icon theme setting; in `docs/memory/coding-standards.md` the workspace line says `crates/fileops` holds the desktop folder, listing, `file_uri`, MIME lookup and icon theme lookup. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: all eight checklist items pass. No commits (reserved for the user).

Evidence per checklist item:

1. `cargo test --workspace` exit 0: `dotdesktop` 28 tests (24 of M1a + 4 `raster`), `fileops` 36 tests (18 of M1a + 3 `xdg` + 9 `mime` + 6 `icons`).
2. `cargo tree -p dotdesktop -e normal --depth 1`: `calloop v0.14.5`, `fileops v0.1.0`, `resvg v0.51.0`, `smithay-client-toolkit v0.21.1`. `cargo tree -p fileops -e normal`: `fileops v0.1.0` only. Provenance check (below) done before the dependency was added.
3. – 6. `bin/smoke` exit 0 (log lines, `$tmp` and `$share` substituted):
   ```
   smoke: probe: icon x=32 y=24 size=64 mime=text/plain icon=/usr/share/icons/Adwaita/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/b.txt
   smoke: probe: icon x=32 y=134 size=64 mime=inode/directory icon=/usr/share/icons/Adwaita/scalable/mimetypes/inode-directory.svg uri=file://$tmp/desktop/Folder
   smoke: probe: icon x=32 y=244 size=64 mime=text/plain icon=/usr/share/icons/Adwaita/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/icon%20file.txt
   smoke: probe: icon x=32 y=354 size=64 mime=application/octet-stream icon=/usr/share/icons/Adwaita/scalable/mimetypes/application-x-generic.svg uri=file://$tmp/desktop/notes.qqq
   smoke: probe: icons=4 rasters=3
   smoke: system theme ok
   smoke: run: desktop dir=$tmp/desktop entries=4
   smoke: run: icon x=32 y=24 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/b.txt
   smoke: run: icon x=32 y=134 size=64 mime=inode/directory icon=$share/icons/hicolor/48x48/places/folder.png uri=file://$tmp/desktop/Folder
   smoke: run: icon x=32 y=244 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/icon%20file.txt
   smoke: run: icon x=32 y=354 size=64 mime=application/octet-stream icon=none uri=file://$tmp/desktop/notes.qqq
   smoke: run: icons=4 rasters=2
   smoke: pixel x=64 y=56 rgb=26a269
   smoke: pixel tries=1
   smoke: pixel x=64 y=166 rgb=c01c28
   smoke: pixel tries=1
   smoke: pixel x=64 y=276 rgb=26a269
   smoke: pixel tries=1
   smoke: pixel x=64 y=386 rgb=3584e4
   smoke: pixel tries=1
   ```
   No line contains `.hidden`. All M1a outgoing drag assertions and all M0b accepted and rejected drop assertions pass (`client uri=file://$tmp/desktop/icon%20file.txt`, `client received`, `dnd source start`, `send`, `action=copy`, `dropped`, `finished`, no `cancelled`).
7. 5 more consecutive `bin/smoke` runs: all exit 0, each with `smoke: system theme ok`, pixel tries `1,1,1,1` and `drag enter after 2 motions`; `rss_kb` 8592, 8476, 8524, 8568, 8616. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`. `pgrep -a 'sway|dotdesktop|dnd_client|grim'`: only the user's `sway`, `swaybg`, `swayidle`. Both `rg` find nothing. Both `grep -vc` print `0`.
8. This Outcome; `desktop-plan.md` (M1 line `M1b (done)`, M1b row `done` with brief link, `Next: M1c — Labels`, follow-up for the icon theme setting); `coding-standards.md` workspace line. Then `bin/check` exit 0 (`rss_kb=8516`).

Find out by running:

- RSS: `rss_kb` 8388 – 8660 in the main run (debug build, resvg linked, 2 rasters made from icon files plus the 2 placeholders; the probe run with 3 rasters exits before a measurement). M1a: 4128. `smaps_rollup` of one run: `Rss 8576 kB`, `Anonymous 692 kB`, `[heap]` Rss 140 kB, `Pss_File 5528 kB`; the debug binary is 60.5 MB. So the increase is mostly file-backed pages of the larger debug binary (resvg, usvg, tiny-skia code), not heap. A release-build RSS is not measured (M5 or a later memory check).
- `grim` tries: the first try already has the theme colours (`tries=1` for all four pixels in every run).

Provenance check (`project-conventions`): `resvg` 0.51.0 on crates.io (`cargo info`, crates.io API): repository `github.com/linebender/resvg`, `Apache-2.0 OR MIT`, Rust ≥ 1.89, 57 M downloads, created 2017; owners `waywardmonkeys`, `RazrFalcon`, `xStrom`, `nicoburns`, `LaurenzV`; 0.51.0 published 2026-12-07 by `LaurenzV`, not yanked, previous releases at a regular rate by the same maintainers; `.cargo_vcs_info.json` sha `b923c756`, path `crates/resvg`. No typosquatting risk (exact name, linebender org). New transitive crates also checked: `filtra` 0.1.1 (`github.com/LaurenzV/filtra`, owners `nicoburns`, `LaurenzV`), `fearless_simd` 1.4.0 (`linebender/fearless_simd`), `polycool` 0.4.0 (`linebender/kurbo`), `zlib-rs` 0.6.10 (`trifectatechfoundation/zlib-rs`; in `Cargo.lock` only, not in the Linux normal tree). Cargo verifies the registry checksums in `Cargo.lock`. New `Cargo.lock` packages (36): adler2 2.0.1, arrayref 0.3.9, arrayvec 0.7.9, autocfg 1.5.2, bytemuck 1.25.2, crc32fast 1.5.6, data-url 0.3.2, euclid 0.22.14, fdeflate 0.3.7, fearless_simd 1.4.0, filtra 0.1.1, filtra_core 0.1.1, filtra_kernels 0.1.1, filtra_types 0.1.1, flate2 1.1.11, float-cmp 0.9.0, imagesize 0.15.0, kurbo 0.13.2, miniz_oxide 0.8.9, miniz_oxide 0.9.1, num-traits 0.2.19, pico-args 0.5.0, png 0.18.1, polycool 0.4.0, resvg 0.51.0, rgb 0.8.53, roxmltree 0.21.3, simd-adler32 0.3.10, simplecss 0.2.2, siphasher 1.0.6, strict-num 0.1.1, svgtypes 0.16.2, tiny-skia 0.12.0, tiny-skia-path 0.12.0, usvg 0.51.0, zlib-rs 0.6.10.

Differences from Scope (approved by delegation (user AFK)):

- `usvg::Tree::from_data` in 0.51 takes a third argument, `&usvg::Resolvers`; `raster::load` passes `Resolvers::default()`.
- `DirectorySizeDistance` for `Threshold` directories uses the threshold bounds (`Size ± Threshold`) instead of the spec text's `MinSize`/`MaxSize` (the spec pseudo-code has known typos there; it also prevents a `u32` underflow when `MinSize` < `Size`).
- The `TempDir` test helper moved from `desktop.rs` to a shared `#[cfg(test)] mod test_util` in `fileops/src/lib.rs`, so `mime` and `icons` tests use it too.
- The probe start is `timeout 10 env -u XDG_DATA_HOME HOME="$tmp/home" … "$bin" --probe …` on one line (`env` under `timeout`), so the `grep -vc` checks see `HOME` on each `"$bin"` line.
- Smoke flakes in the outgoing drag (test client `dnd_client`, not in M1b code; seen in 6 of 68 runs before the fixes, 0 of 20 runs of M1a code, so the new timing made them visible). Two causes, both fixed in `crates/desktop/examples/dnd_client.rs`:
  - `client: no drag enter`: each client's new virtual pointer adds the seat's pointer capability, and the desktop then makes a new `wl_pointer` (`WAYLAND_DEBUG` trace: the desktop's `get_pointer` came 0.13 ms before the client's motion in a good run; in the bad run the press came first, so the desktop got only the release). Fix: the receive mode waits 50 ms after the motion to the source before the press.
  - `dnd source cancelled` instead of `finished`: the client exited right after `flush`; libwayland-server destroys a client on hang-up without reading its pending requests, so `wl_data_offer.finish` could be lost and the offer's destruction cancelled the source. Fix: `conn.roundtrip()` instead of `conn.flush()` before exit.
  - After the fixes: 0 failures in 100 runs, then the 5 runs of item 7.
- `cargo fetch` downloaded some crates (`zlib-rs`, `kurbo` 0.13.2, `fearless_simd`) that were not in the Cargo cache yet.

Follow-ups:

- The user's icon theme setting (added under M1 in `desktop-plan.md`).
- `shortcut:` comments added: `__NOGLOBS__` ignored (`mime.rs`), scale 1 only (`icons.rs`), fixed Adwaita theme (`main.rs`).
- Measure release-build RSS at a later memory check; the debug-build RSS doubled through file-backed code pages.
