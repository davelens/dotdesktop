# M1c goal: each desktop icon shows its file name under it, white with a shadow, wrapped to at most two lines and elided with "…", drawn with ab_glyph from the fontconfig `sans-serif` font into a 96 px wide label subsurface per icon, proven on a fixture desktop folder in headless Sway

Third slice of milestone M1 (Icon grid) in [desktop-plan.md](desktop-plan.md). Predecessor: [M1b](desktop-m1b-goal.md) (done 2026-12-27, evidence in its Outcome: `bin/check` exit 0, four theme icons on a fixture desktop folder with pixel checks through `grim`, system Adwaita probe, drag from `icon file.txt`, `rss_kb` 8388 – 8660). It builds on `crates/desktop/src/icon.rs` (`DesktopIcon::new`, `SIZE`, `CELL_W`, `ICON_X`, `ICON_Y`, `grid_position`), `crates/desktop/src/main.rs` (`State`, the first `configure` where the icons are made, `shm_buffer`, the `icon …` and `icons=` log lines), `crates/desktop/src/dnd.rs` (`PointerHandler::pointer_frame`, which finds the pressed icon by `icon.surface == event.surface`), `crates/desktop/src/raster.rs` (premultiplied little-endian ARGB8888, unchanged) and `bin/smoke`. It implements the "Text layout" row of RUST.md "Language: Rust" (with a different crate, see Decisions) and the "icon subsurfaces with labels" part of the M1 line in the plan.

## Slicing

- M1a (done): `fileops` crate, placeholder icon grid from the desktop folder, drag from any icon, fixture smoke test.
- M1b (done): MIME type per entry, Icon Theme spec lookup, SVG and PNG rasters, one shared raster per MIME type.
- **M1c**: labels: the file name under each icon, in its own label subsurface (child of the icon subsurface), 96 px wide; a press on the label starts the same drag as a press on the icon.
- M1d: inotify watch: a create, delete or rename in the desktop folder updates the grid.
- M1e: double-click on a file opens it through `mimeapps.list` and its `.desktop` entry; fixture smoke test.
- M1f: double-click on a folder calls `org.freedesktop.FileManager1.ShowFolders`; private D-Bus smoke test. Last slice of M1.

Slicing approved by delegation (user AFK) in M1a. This slice keeps the order and changes the M1c row text from "96×110 icon buffers" to a label subsurface (see Decisions).

## Scope

### Font (`crates/desktop/src/label.rs`, new; `crates/desktop/Cargo.toml`)

- Dependency: `ab_glyph = "0.2"` (0.2.32, default features `std`, `variable-fonts`, `gvar-alloc`) in `crates/desktop/Cargo.toml`. Do the provenance check of `project-conventions` first. Expected new `Cargo.lock` packages: `ab_glyph`, `ab_glyph_rasterizer`, `owned_ttf_parser`, `ttf-parser` (none is in `Cargo.lock` now; all four are in the Cargo cache).
- `pub fn find_font() -> Option<PathBuf>`: runs `fc-match --format=%{file} sans-serif` (fontconfig, the freedesktop font standard; the process keeps the fontconfig library and its configuration out of the desktop's RSS). A spawn error, a non-zero exit, empty output or a relative path prints `warning: no font: <reason>` on stderr and gives `None`. Mark the pattern with `shortcut: fixed sans-serif pattern, read the user's GTK font setting when another font is needed`.
- In `main`, after the theme line: `let font = label::find_font();`, printed once as `font path=<path>` or `font none`. `State` gets `font: Option<PathBuf>` (M1d reuses it).
- First `configure`: read the font file with `fs::read` and parse it with `ab_glyph::FontRef::try_from_slice`. A read or parse error prints `warning: font <path>: <error>` and the icons get no labels. The bytes are dropped at the end of the first configure (no font data stays in memory between redraws).

### Label layout and drawing (`crates/desktop/src/label.rs`)

- Constants: `pub const WIDTH: u32 = 96` (the cell width), text width at most `90.0` px, size `13.0` px (`PxScale`), at most 2 lines, shadow opacity `0.6`, shadow offset (1, 1).
- `fn layout(text: &str, max: f32, width: impl Fn(&str) -> f32) -> (Vec<String>, bool)`, font-free so that tests use a fake `width`:
  - control characters (`char::is_control`) become spaces;
  - greedy lines: each line starts from the longest char prefix of the remaining text that fits `max` (at least one char). When that prefix is the whole remainder, or the next char is a space, the line is the prefix (and that one space is dropped); else, when the prefix contains a space, the line ends at its last space (that space is dropped); else the line is the prefix (char break);
  - after 2 lines with text remaining, the second line is replaced by the longest char prefix of the remaining text from the second line's start, with trailing whitespace trimmed, whose width with `…` appended fits `max`; then `…` is appended and the `bool` (elided) is `true`.
- `width` of a string with the real font: the sum of `h_advance` of each glyph plus `kern` between neighbours (`ScaleFont` of `FontRef` at 13 px).
- `pub struct Label { pub pixels: Vec<u8>, pub height: u32, pub lines: usize, pub elided: bool }` and `pub fn render(font: &FontRef, name: &str) -> Label`: line height `scaled.height() + scaled.line_gap()`; `height = ceil(lines × line height) + 1` (room for the shadow); each line centred in `WIDTH` (x rounded down), baseline at `ascent + i × line height`. Glyphs are drawn with `outline_glyph` and `draw` into one `f32` coverage buffer of `WIDTH × height` (coverage added and clamped to 1). Each pixel is `compose(coverage(x, y), coverage(x - 1, y - 1))`.
- `fn compose(text: f32, shadow: f32) -> [u8; 4]`: white text over a black shadow, premultiplied, bytes B, G, R, A: `a = text + 0.6 × shadow × (1 − text)`, colour `text`, each channel `(255 × v).round()`. So `compose(1, x) = [255, 255, 255, 255]`, `compose(0, 1) = [0, 0, 0, 153]`, `compose(0.5, 0) = [128, 128, 128, 128]`, `compose(0, 0) = [0, 0, 0, 0]`.
- No hinting, no shaping, no font fallback: a char without a glyph draws the font's `.notdef` glyph. Mark this in `layout` or `render` with `shortcut: no shaping or font fallback, use a shaping crate when names in complex scripts or missing glyphs matter`.
- Unit tests in `label.rs` with `width = |s| 10.0 × chars` and `max = 90.0`:
  - `b.txt` → `["b.txt"]`, not elided;
  - `icon file.txt` → `["icon", "file.txt"]`;
  - `abcdefghijklmno` → `["abcdefghi", "jklmno"]`;
  - `aaaa bbbb cccc dddd` → `["aaaa bbbb", "cccc dddd"]`, not elided;
  - `aaaa bbbb cccc dddd eeee` → `["aaaa bbbb", "cccc ddd…"]`, elided;
  - `a\nb` → `["a b"]`;
  - the four `compose` values above.

### Label subsurface (`crates/desktop/src/icon.rs`, `crates/desktop/src/main.rs`, `crates/desktop/src/dnd.rs`)

- `DesktopIcon::new` gets `label: Option<WlBuffer>`. With a buffer it makes a second subsurface, child of the icon surface, at (`-ICON_X`, `SIZE + 4`) = (−16, 68) relative to the icon, attaches the buffer, damages and commits it, and only then commits the icon surface (sync mode: the label state waits for the icon commit, the icon state for the layer commit). `DesktopIcon` keeps `pub label: Option<WlSurface>` plus the label's `WlSubsurface` and `WlBuffer` (M1d destroys them).
- First `configure`: after the `icon …` line of each entry, with a font, `label::render(&font, &entry.name)`, a `shm_buffer(&self.shm, label::WIDTH, label.height, copy, qh)`, and the line `label x=<x - 16> y=<y + 68> w=96 h=<height> lines=<lines> elided=<yes|no> name=<name>` (absolute output coordinates). The final line becomes `icons=<n> rasters=<m> labels=<k>`, with `k` the number of label buffers made.
- `dnd.rs` `pointer_frame`: the pressed icon is the one whose `surface` or `label` is `event.surface`. The drag still starts with the icon surface as origin and the same URI.
- `icon.rs` keeps `SIZE`, the grid and its three tests unchanged.

### Smoke test (`bin/smoke`)

- Desktop fixture: add the file `zebra notes with a file name far too long for two lines.txt` (59 chars: elided at 13 px in 90 px for any common font). Order: `b.txt`, `Folder`, `icon file.txt`, `notes.qqq`, the long name (case-insensitive sort; its icon is at (32, 464)). `$long_uri` is `file://$tmp/desktop/zebra%20notes%20with%20a%20file%20name%20far%20too%20long%20for%20two%20lines.txt`.
- Every desktop start also unsets `XDG_CONFIG_HOME` and `XDG_CACHE_HOME` (both are set in the user's session): `env -u XDG_DATA_HOME -u XDG_CONFIG_HOME -u XDG_CACHE_HOME HOME="$tmp/home" …`. So `fc-match` reads only `/etc/fonts` and writes its cache only under `$tmp/home/.cache/fontconfig`. The comment "`$tmp/home` is never created" changes to say that fontconfig can create its cache there.
- Probe run: the four M1b Adwaita lines, then `icon x=32 y=464 size=64 mime=text/plain icon=$adwaita/text-x-generic.svg uri=$long_uri`, then `icons=5 rasters=3 labels=5` (when `fc-match` is installed; else `labels=0`).
- Main run, in order: `desktop dir=$tmp/desktop entries=5`, the four M1b `icon …` lines, `icon x=32 y=464 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=$long_uri`, `icons=5 rasters=2 labels=5`.
- When `fc-match` is installed: the run log has one line matching `^font path=/`, and its `label ` lines are exactly these five, in order (extended regexes; the height and the line count of `icon file.txt` depend on the system font):
  - `^label x=16 y=92 w=96 h=[0-9]+ lines=1 elided=no name=b\.txt$`
  - `^label x=16 y=202 w=96 h=[0-9]+ lines=1 elided=no name=Folder$`
  - `^label x=16 y=312 w=96 h=[0-9]+ lines=[12] elided=no name=icon file\.txt$`
  - `^label x=16 y=422 w=96 h=[0-9]+ lines=1 elided=no name=notes\.qqq$`
  - `^label x=16 y=532 w=96 h=[0-9]+ lines=2 elided=yes name=zebra notes with a file name far too long for two lines\.txt$`

  Else print `smoke: skip label check (fc-match not found)`, expect `labels=0`, and skip the label pixel check and the label drag. The `sed` that echoes the grid lines also echoes `font` and `label` lines.
- Pixel check (same `grim` loop, before the first client): the M1b four, plus (64, 496) `26a269`. Label check: in the region `16,92 96x12` (first line of the `b.txt` label) at least one pixel has all three channels ≥ `0x80` (white text over the black headless background; any glyph stem gives one), with the same retry loop; print `smoke: label pixel x=16 y=92 ok` and its tries.
- Drags and drops: as in M1b. Then a second outgoing drag from the label: `--receive 64 320` (inside the `icon file.txt` label surface, 312 ≤ y). Assert the client log as for the first drag, two `dnd source start uri=$icon_uri` lines and two `dnd source finished` lines in the run log (wait until the second one), and no `dnd source cancelled`.

### Facts already settled

- `fc-match --format=%{file} sans-serif` gives `/usr/share/fonts/TTF/DejaVuSans.ttf` (DejaVu Sans Book, `ttf-dejavu`) on this machine, also with `HOME` on an empty temporary folder and `XDG_CONFIG_HOME`, `XDG_CACHE_HOME` unset; that run wrote fontconfig cache files under `$HOME/.cache/fontconfig` (the system cache in `/var/cache/fontconfig` is stale for some folders). Installed fonts also include `adwaita-fonts` 51.0 (Adwaita Sans), Noto, Liberation and Roboto; `fontconfig` 2.18.4 owns `/usr/bin/fc-match`.
- The user's session sets `XDG_CONFIG_HOME=/home/davelens/.config` and `XDG_CACHE_HOME=/home/davelens/.cache`; the smoke must unset both, or `fc-match` reads the user's font configuration and writes to the real cache.
- ab_glyph 0.2.32 (crates.io, `github.com/alexheretic/ab-glyph`, Apache-2.0) depends on `ab_glyph_rasterizer` 0.1.10 and `owned_ttf_parser` 0.25.1 → `ttf-parser` 0.25.1, all Apache-2.0 or `MIT OR Apache-2.0`, all in the Cargo cache. Glyphs are parsed lazily from the font bytes (fontdue builds all glyph outlines at load; cosmic-text and parley load a system font database). `ScaleFont` gives `ascent`, `descent`, `height`, `line_gap`, `h_advance`, `kern`, `scaled_glyph`; `Font::outline_glyph` gives `px_bounds` and `draw(|x, y, coverage|)`.
- The headless output (`tests/smoke/sway.conf`, `swaybg_command -`) has a black background, so white text pixels are grey levels and the black shadow is not visible there.
- Grid: 6 rows at height 720, so the fifth icon is (32, 464), its label at (16, 532). Label tops: 24 + 68 = 92, 134 + 68 = 202, 244 + 68 = 312, 354 + 68 = 422. A 13 px font gives a line height of about 15 px, so two lines end near y + 68 + 31, inside the 110 px cell (cell top y − 8).
- Baseline tests: `dotdesktop` 28, `fileops` 36.

Find out by running: the label heights and the `icon file.txt` line count with the system font (record them); `rss_kb` with labels; the `grim` tries for the label pixel.

## Decisions

- ab_glyph instead of RUST.md's `cosmic-text` or `parley` (approved by delegation (user AFK): memory is the primary requirement; ab_glyph parses glyphs lazily from one font file and adds four small crates; cosmic-text and parley load a database of all system fonts and add shaping crates. A desktop label is one short file name, so greedy line breaking in 30 lines of code is enough).
- Font from `fc-match` in a child process, not from `yeslogic-fontconfig-sys` or a font scan (approved by delegation (user AFK): fontconfig is the freedesktop standard and gives the user's configured `sans-serif`; a child process keeps libfontconfig and its caches out of the desktop's RSS; no C library link).
- The font bytes are read at the first configure and dropped after the labels are drawn (approved by delegation (user AFK): RUST.md "Memory design"; M1d reads them again for new entries).
- A label subsurface per icon, child of the icon subsurface, 96 px wide and as high as its lines, instead of one 96×110 buffer per icon (approved by delegation (user AFK): the M1b shared raster per MIME type stays a shared `wl_buffer`; a label buffer is about 96 × 32 × 4 = 12 KB against 42 KB for a cell buffer; as a child of the icon it moves with the icon in M2 and M3. It changes the M1c plan row text and RUST.md "Memory design" item 3, updated in the records).
- 13 px, at most 2 lines, end ellipsis, white text with a 60 % black shadow at (1, 1) (approved by delegation (user AFK): the desktop is transparent above any wallpaper, so the text needs a shadow; two 13 px lines fit the 110 px cell; the full name on selection is M2 work).
- A press on the label starts the drag of its icon (approved by delegation (user AFK): file managers treat the label as part of the item; without it the label surface takes the press and nothing happens).
- No hinting, no shaping, no font fallback, control characters drawn as spaces (approved by delegation (user AFK): enough for Latin file names; recorded as a `shortcut:` and a plan follow-up).
- New crate: `ab_glyph` 0.2 only, after the provenance check of `project-conventions`; record the crate, version and new `Cargo.lock` packages in the Outcome (approved by delegation (user AFK): coding-standards rule).
- inotify, double-click, the user's font and icon theme settings and the M0c follow-ups are not in this slice (approved by delegation (user AFK): later slices and follow-ups).
- Safety scope: as in `docs/memory/safety.md`. Unit tests use fake widths and no font file. Every smoke start of the desktop has `--desktop "$tmp/desktop"`, `HOME="$tmp/home"`, no `XDG_DATA_HOME`, `XDG_CONFIG_HOME` or `XDG_CACHE_HOME`, and its own `XDG_DATA_DIRS`; `fc-match` reads `/etc/fonts` and writes only under `$tmp/home`. `grim` and the clients run only inside the smoke's headless Sway; no IPC to the user's session; only stored PIDs are killed; no file writes outside the repository, `$tmp` and test temporary folders; no system package installs; no commits (reserved for the user).

## Reference

- ab_glyph 0.2.32 source in `$CARGO_HOME/registry/src/*/ab_glyph-0.2.32/` (`src/scale.rs` `ScaleFont`, `src/font.rs` `Font::outline_glyph`, `src/outlined.rs` `px_bounds`, `draw`) and [docs.rs/ab_glyph/0.2.32](https://docs.rs/ab_glyph/0.2.32/).
- `fc-match(1)` (`man fc-match`, `--format`) and the [fontconfig user documentation](https://www.freedesktop.org/software/fontconfig/fontconfig-user.html) (pattern `sans-serif`, `%{file}`, cache folders under `$XDG_CACHE_HOME`).
- [Wayland `wl_subsurface`](https://wayland.app/protocols/wayland#wl_subsurface) (nested subsurfaces, sync mode, cached state applied on the parent commit; default input region).
- [docs/plans/RUST.md](../plans/RUST.md): "Language: Rust" (Text layout row), "Memory design".

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; the 28 `dotdesktop` and 36 `fileops` tests of M1b plus the new `label` tests of Scope.
2. Provenance — Check: `cargo tree -p dotdesktop -e normal --depth 1`; `cargo tree -p fileops -e normal`. Pass: `dotdesktop` depends directly on `ab_glyph` 0.2.x, `calloop`, `fileops`, `resvg` 0.51.x and `smithay-client-toolkit` only; `fileops` has no dependencies; the Outcome records the provenance check and the new `Cargo.lock` packages.
3. Grid and labels on the fixture folder — Check: `bin/smoke`. Pass: exit 0; the run log has `desktop dir=$tmp/desktop entries=5`, the five exact `icon …` lines of Scope and `icons=5 rasters=2 labels=5`, in order; one `font path=/…` line; exactly the five `label …` lines of Scope, in order.
4. Real theme lookup — Check: the same `bin/smoke` run. Pass: `smoke: system theme ok` (the five Adwaita `icon …` lines and `icons=5 rasters=3 labels=5` in the probe log).
5. Icons and labels are shown — Check: the same `bin/smoke` run. Pass: `smoke: pixel x=64 y=56 rgb=26a269`, `smoke: pixel x=64 y=166 rgb=c01c28`, `smoke: pixel x=64 y=276 rgb=26a269`, `smoke: pixel x=64 y=386 rgb=3584e4`, `smoke: pixel x=64 y=496 rgb=26a269`, `smoke: label pixel x=16 y=92 ok`.
6. Drags and drops — Check: the same `bin/smoke` run. Pass: all M1b outgoing drag assertions for `--receive 64 276`; the label drag `--receive 64 320` exits 0 with `client uri=$icon_uri` and `client received`; the run log has two `dnd source start uri=$icon_uri` and two `dnd source finished` lines and no `dnd source cancelled`; all M0b accepted and rejected drop assertions pass.
7. Stable, skip path, user session untouched — Check: `touch /tmp/m1c-marker`; 5 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; `find "$XDG_CACHE_HOME/fontconfig" -newer /tmp/m1c-marker`; then `rm /tmp/m1c-marker`; `pgrep -a 'sway|dotdesktop|dnd_client|grim|fc-match'`; `rg -n 'swaymsg|pkill|killall' bin tests crates`; `rg -n 'Desktop' bin tests`; `grep -n '"\$bin"' bin/smoke | grep -vc -- '--desktop'`; `grep -n '"\$bin"' bin/smoke | grep -vc 'HOME="\$tmp/home"'`; `grep -n '"\$bin"' bin/smoke | grep -vc -- '-u XDG_CACHE_HOME'`. Pass: all 5 exit 0; the skip run exits 0 with `smoke: skip (sway not found)`; `find` prints nothing; pgrep shows only the user's session processes (`sway`, `swaybg`, `swayidle`); both `rg` find nothing; the three `grep -vc` print `0`.
8. Records — this brief's Outcome (the smoke `desktop`, `font`, `icon`, `label`, `icons=`, `smoke: system theme`, `smoke: pixel`, `smoke: label pixel` and tries lines, `rss_kb`, the "Find out by running" results, the provenance check); in [desktop-plan.md](desktop-plan.md): the M1 line with `M1c (done)`, the M1c row `done` with a link to this brief and its text changed to "Labels: the file name under the icon in a 96 px wide label subsurface (ab_glyph, fontconfig `sans-serif`)", the `Next:` line set to `M1d — inotify watch`, and follow-up lines under M1 for the user's font setting and for shaping and font fallback; in [RUST.md](../plans/RUST.md): the "Text layout" row says `ab_glyph` (glyph drawing; own line breaking), and "Memory design" item 3 describes the shared icon raster plus the per-icon label subsurface. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27.

1. Unit tests: `cargo test --workspace` exit 0: `dotdesktop` 35 (28 of M1b plus 7 `label` tests: `short_name_one_line`, `breaks_at_space`, `breaks_inside_word_without_space`, `two_full_lines_not_elided`, `third_line_is_elided`, `control_chars_become_spaces`, `compose_values`), `fileops` 36.
2. Provenance: `cargo tree -p dotdesktop -e normal --depth 1` gives `ab_glyph v0.2.32`, `calloop v0.14.5`, `fileops`, `resvg v0.51.0`, `smithay-client-toolkit v0.21.1`; `cargo tree -p fileops -e normal` gives no dependencies. Provenance check of `ab_glyph` 0.2.32: crates.io index (checksum in `Cargo.lock`, verified by Cargo against the index); repository `github.com/alexheretic/ab-glyph` (owner and only author Alex Butler, maintainer of `ab_glyph` since 2020 and of `rusttype` before it; `.cargo_vcs_info.json` sha1 `ffde4c6`, path `glyph`); Apache-2.0; no similar names in the dependency tree. Its dependencies: `ab_glyph_rasterizer` 0.1.10 (same repository, path `rasterizer`, Apache-2.0), `owned_ttf_parser` 0.25.1 (`github.com/alexheretic/owned-ttf-parser`, Apache-2.0), `ttf-parser` 0.25.1 (`github.com/harfbuzz/ttf-parser`, `MIT OR Apache-2.0`). New `Cargo.lock` packages: `ab_glyph` 0.2.32, `ab_glyph_rasterizer` 0.1.10, `owned_ttf_parser` 0.25.1, `ttf-parser` 0.25.1 (all four only).
3. Grid and labels (`bin/smoke` exit 0; `$tmp` shown as `$tmp`, `$share` = `tests/smoke/share`):
   - `smoke: run: desktop dir=$tmp/desktop entries=5`
   - `smoke: run: font path=/usr/share/fonts/TTF/DejaVuSans.ttf`
   - `smoke: run: icon x=32 y=24 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/b.txt`
   - `smoke: run: label x=16 y=92 w=96 h=14 lines=1 elided=no name=b.txt`
   - `smoke: run: icon x=32 y=134 size=64 mime=inode/directory icon=$share/icons/hicolor/48x48/places/folder.png uri=file://$tmp/desktop/Folder`
   - `smoke: run: label x=16 y=202 w=96 h=14 lines=1 elided=no name=Folder`
   - `smoke: run: icon x=32 y=244 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/icon%20file.txt`
   - `smoke: run: label x=16 y=312 w=96 h=14 lines=1 elided=no name=icon file.txt`
   - `smoke: run: icon x=32 y=354 size=64 mime=application/octet-stream icon=none uri=file://$tmp/desktop/notes.qqq`
   - `smoke: run: label x=16 y=422 w=96 h=14 lines=1 elided=no name=notes.qqq`
   - `smoke: run: icon x=32 y=464 size=64 mime=text/plain icon=$share/icons/hicolor/scalable/mimetypes/text-x-generic.svg uri=file://$tmp/desktop/zebra%20notes%20with%20a%20file%20name%20far%20too%20long%20for%20two%20lines.txt`
   - `smoke: run: label x=16 y=532 w=96 h=27 lines=2 elided=yes name=zebra notes with a file name far too long for two lines.txt`
   - `smoke: run: icons=5 rasters=2 labels=5`
4. Real theme lookup: `smoke: system theme ok`; probe log has the five Adwaita `icon …` lines, the same five `label …` lines and `icons=5 rasters=3 labels=5`.
5. Shown: `smoke: pixel x=64 y=56 rgb=26a269`, `x=64 y=166 rgb=c01c28`, `x=64 y=276 rgb=26a269`, `x=64 y=386 rgb=3584e4`, `x=64 y=496 rgb=26a269` (each `tries=1`), `smoke: label pixel x=16 y=92 ok`, `smoke: label pixel tries=1 lit=55` (55 of the 1152 pixels in `16,92 96x12` have all channels ≥ `0x80`; same in all 6 runs). A `grim` shot (2× scale, inside the smoke's Sway, deleted after) showed the five names centred under the icons, the last one as "zebra notes" / "with a file na…".
6. Drags and drops: all M0b drop assertions and all M1b outgoing drag assertions for `--receive 64 276` pass; the label drag `--receive 64 320` exits 0 with `client enter mimes=text/uri-list source_actions=copy`, `client uri=$icon_uri`, `client received` (`drag enter after 2 motions`); the run log has two `dnd source start uri=$icon_uri`, two `dnd source finished` and no `dnd source cancelled`.
7. Stable and safe: 5 more consecutive `bin/smoke` runs exit 0 (`rss_kb` 9096, 9116, 9104, 9176, 9128; first run 9288); `SWAY_BIN=/nonexistent bin/smoke` exits 0 with `smoke: skip (sway not found)`; `find "$XDG_CACHE_HOME/fontconfig" -newer /tmp/m1c-marker` prints nothing; `pgrep -a 'sway|dotdesktop|dnd_client|grim|fc-match'` shows only the session's `sway`, `swaybg`, `swayidle`; both `rg` find nothing; the three `grep -vc` print `0`.
8. Records: this Outcome; [desktop-plan.md](desktop-plan.md) (M1 line `M1c (done)`, M1c row done with link and new text, `Next: M1d — inotify watch`, M1c follow-ups for the user's font setting and for shaping and font fallback); [RUST.md](../plans/RUST.md) ("Text layout" row `ab_glyph`, "Memory design" item 3). `bin/check` exit 0.

Find out by running (DejaVu Sans Book from `fc-match`):

- Label heights: 14 px for one line, 27 px for two lines. `PxScale` 13 is the font's ascent-to-descent height (not the em size), so the line height is 13 px with DejaVu Sans (line gap 0): `ceil(1 × 13) + 1 = 14`, `ceil(2 × 13) + 1 = 27`. Label buffers: 96 × 14 × 4 = 5376 B, 96 × 27 × 4 = 10368 B.
- `icon file.txt` fits on one line (`lines=1`).
- `rss_kb` with labels: 9096 – 9288 (M1b: 8388 – 8660, so about +500 KB, not split by cause: the `ab_glyph` code is a likely part; the label pools are unmapped after the fill and the font bytes are dropped after the first configure). `bin/check` run: `rss_kb=9292`.
- `grim` tries for the label pixel: 1 in all 6 runs.

Differences from Scope:

- The drag origin is the pressed surface (`event.surface`: the icon or its label), not always the icon surface. With the icon surface as origin after a press on the label, Sway 1.12 (wlroots) sent `cancelled` at once and the client saw no drag enter: `wl_data_device.start_drag` needs the origin to hold the implicit grab of the serial, and wlroots checks that the pointer focus is the origin. The URI is the icon's, as in Scope (approved by delegation (user AFK): protocol requirement).
- `bin/smoke` prints `smoke: label pixel tries=<n> lit=<count>` (the count of lit pixels added to the tries line), so the strength of the check is visible.
- `DesktopIcon` keeps the label `WlSubsurface` and `WlBuffer` as `_label_parts: Option<(WlSubsurface, WlBuffer)>` (unused until M1d; the `_` keeps clippy quiet); `icon::LABEL_OFFSET` = (−16, 68) is the label position constant.

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
