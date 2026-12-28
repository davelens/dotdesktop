# Plan: dotdesktop in Rust

Status: chosen implementation path. [BLOOD.md](BLOOD.md) stays as an alternative.

## Goal

A desktop icon layer for Wayland:

- Shows the files in `XDG_DESKTOP_DIR` as icons.
- Supports drag and drop with file managers in both directions. Nautilus is the first target.
- Uses as little memory as possible and stays functional.
- Runs on Arch Linux and Void Linux (glibc and musl).
- Runs on more than one compositor and finds out by itself what the compositor supports.
- Is ready for a custom file manager later, with no changes to the desktop.

## Language: Rust

| Need | Crate |
|---|---|
| Wayland, layer-shell, seat, data device | `wayland-client`, `smithay-client-toolkit` (SCTK) |
| D-Bus (pure Rust, no libdbus) | `zbus` |
| 2D drawing | `tiny-skia` |
| SVG icons | `resvg` |
| PNG and other images | `image` (only the needed format features) |
| Text layout | `ab_glyph` (glyph drawing; own line breaking) |
| Folder watching | `rustix` (`fs::inotify`, in the event loop) |

Rust builds for glibc and musl. Verify each crate before you add it (see `project-conventions`).

## Toolkit

| Option | Idle RAM (estimate, measure it) | Cost |
|---|---|---|
| SCTK + tiny-skia, custom widgets, software drawing | ~10–20 MB | Most work: rename text field and selection are custom |
| iced + `iced_layershell` (wgpu) | ~40–100 MB | Faster development |
| GTK4 + `gtk4-layer-shell` | ~50–90 MB | Easiest drag and drop, heavy |

**Decision:** SCTK + tiny-skia. A desktop redraws rarely, so CPU drawing is sufficient. It also prevents the GPU driver context cost (tens of MB).

## Drag and drop design

### What Wayland gives us

- All drag and drop goes through `wl_data_device`. This part is the same for each file manager and each compositor.
- A drag offer has a list of MIME types and a set of actions (`copy`, `move`, `ask`). **Wayland does not tell the receiver which application started the drag.** Thus the desktop cannot select an adapter by application. It selects one by the MIME types that the offer contains.
- Files are almost always sent as `text/uri-list`. Nautilus (GTK4), Dolphin, Thunar and Nemo all send and accept it.
- In GTK4, the drop target does the copy or move. Thus for a drop from Nautilus, the desktop does the file operation. For a drop on Nautilus, Nautilus does it.
- Verified in milestone 0 (Nautilus 51.2 on Sway 1.12 and niri 26.04): a drag from Nautilus offers `application/x-gtk-local-dnd`, `text/plain;charset=utf-8`, `text/uri-list`, and, when a portal runs, `application/vnd.portal.filetransfer` and `application/vnd.portal.files`, with the actions `copy,move,ask`. As a drop target, Nautilus asks for `text/uri-list` several times while the pointer hovers, closes some pipes before it reads them, and accepts a `copy`-only drag.

### Layers

```
Wayland (wl_data_device)            # SCTK, no file-manager knowledge
   │  raw offers: MIME list, actions, bytes from a pipe
   ▼
dnd core                            # state machine: enter, motion, leave, drop, source events
   │  uses the format registry to decode and encode
   ▼
DndEvent stream                     # the hooks
   │
   ├── desktop handlers             # drop on empty area, on folder, on .desktop launcher
   └── future consumers             # for example, a custom file manager
```

### Hooks: `DndEvent`

The dnd core emits typed events. Handlers subscribe to them. The core does no file operations itself.

```rust
// crates/desktop/src/dnd/machine.rs; DndAction is SCTK's wl_data_device_manager::DndAction.
pub enum DndEvent {
    // Incoming drag (another app is the source)
    Enter { formats: Vec<&'static str>, actions: DndAction, pos: (i32, i32) }, // formats empty: rejected
    Motion { pos: (i32, i32) },          // accepted offers only: the folder highlight
    Leave,                               // a leave without a drop
    Drop { transfer: Transfer, action: DndAction, pos: (i32, i32), own: bool }, // own: the desktop's own drag
    // Outgoing drag (the desktop is the source)
    SourceDropped { action: DndAction },
    SourceFinished { action: DndAction },   // move finished: refresh, do not delete
    SourceCancelled,
}

// crates/fileops/src/transfer.rs
pub enum Intent { Copy, Cut }
pub struct Transfer {
    pub uris: Vec<String>,               // raw URIs, no percent-decoding
    pub intent: Option<Intent>,          // copy or cut; None when the format carries no intent
}
```

Positions are layer-surface coordinates rounded to `i32`: `dnd.rs` adds the offset of the icon or label subsurface under the pointer (`State::layer_pos`). The core (`dnd::machine::Core`) returns the format to accept and the events; the Wayland glue in `dnd.rs` sends the requests and gives the events to the desktop handler (`State::dnd_event`). For a `Drop`, `drop.rs` copies (or, when the negotiated action contains `move`, moves) the `file://` entries without overwrite (`fileops::copy_into`, `move_into`), before `wl_data_offer.finish`: into the folder icon whose grid cell is under the drop, else into the desktop folder. During an accepted drag, `Enter` and `Motion` make `drop.rs` highlight the folder icon whose cell is under the pointer (a second highlight subsurface on the icon); each data-device `leave` removes it. The preferred action follows the filesystem (`fileops::same_filesystem`, `State::drop_prefer`): move when every source is a local file on the filesystem of the target folder (a rename), else copy (another drive, a network location, a non-`file` URI). The desktop's own drags know their URIs; for another client's drag the desktop reads `text/uri-list` at `enter` and prefers copy until it arrives. Shift and Ctrl still choose. For a drag onto Nautilus, Nautilus chooses: it picks `move` only for files in its own cache, so a drag from the desktop copies unless the user holds Shift.

An outgoing drag (a motion past the drag threshold after a press on an icon) carries the URIs of the selected icons in icon order when the pressed icon is selected, else only the pressed icon's URI, and offers the actions `copy` and `move`. The desktop deletes nothing after a `move`: the target moves the file, and the watch removes the icon. The source writes its data through a non-blocking calloop source (the `WritePipe` with `O_NONBLOCK`), so a slow or large read never blocks the event loop.

An offer that enters while the desktop's own drag runs is its own (`own`; Wayland does not name the source, and one seat runs one drag). An own offer prefers `move`. An own drop on a folder icon that is not dragged moves the dragged entries into it; an own drop elsewhere moves the dragged icons to the free cells from the one under the drop and saves the positions, with no file operation. A dragged folder is no drop target for its own drag (no highlight, no move into itself). The own drop's data still goes through the pipe from the desktop's own source.

The desktop handler decides what to do: copy or move into the desktop folder, into a folder icon, or start a `.desktop` launcher with the files.

### Adapters: transfer formats

An adapter is a transfer format: one MIME type and the code to decode and encode it.

```rust
pub trait TransferFormat {
    fn mime(&self) -> &'static str;
    fn decode(&self, bytes: &[u8]) -> Option<Transfer>;
    fn encode(&self, transfer: &Transfer) -> Vec<u8>;
}
```

- A registry (`fileops::Registry`) holds the formats in priority order (`Registry::default()`: `[UriList]`, for drag and drop). For an incoming offer, the core uses the first format that the offer contains. For an outgoing drag, the core offers all formats in the registry.
- The same formats also serve the clipboard (copy, cut, paste): `Registry::clipboard()` is `[GnomeCopiedFiles, UriList]`. Ctrl+C and Ctrl+X set the Wayland selection (`wl_data_device.set_selection` with the key press serial) to the selected icons' URIs in both formats, with `copy` or `cut` (M4a). The desktop deletes nothing after a cut: the paster moves the files. Ctrl+V reads the selection offer in the first known format (`x-special/gnome-copied-files`, else `text/uri-list` as a copy) and copies, or for `cut` moves, its `file://` entries into the desktop folder without overwrite; after a cut paste the desktop clears the selection (`wl_data_device.set_selection` with a null source and the key press serial), as Nautilus 51.2 does (M4b).
- `GnomeCopiedFiles` writes what Nautilus 51.2's `nautilus_clipboard_to_string` writes (`copy` or `cut`, then `\n` and one URI per line, no final line end) and reads leniently (one trailing CR per line and empty lines skipped).
- A "file manager adapter" is a named group of formats in the registry. It is not selected by application.

| Format | MIME type | Used by | When |
|---|---|---|---|
| URI list | `text/uri-list` | All file managers | Milestone 0 |
| GNOME clipboard | `x-special/gnome-copied-files` | Nautilus, Nemo, Caja (clipboard, cut and copy) | M4a (copy, cut), M4b (paste) |
| KDE cut marker | `application/x-kde-cutselection` | Dolphin (clipboard, cut) | When needed |
| Portal file transfer | `application/vnd.portal.filetransfer` | Flatpak apps; needs `org.freedesktop.portal.FileTransfer` | When needed |

The Nautilus adapter is the URI list format plus the GNOME clipboard format.

## Compositor support

### Detection

At start, the desktop detects two things by itself. No configuration is necessary.

1. **Capabilities**, from the `wl_registry` globals. This is the main source. The desktop uses the protocols that it finds, not the compositor name.
2. **Compositor identity**, from the environment. It is only used for quirks.

Required globals:

| Global | If missing |
|---|---|
| `zwlr_layer_shell_v1` | Stop with a clear error message (for example, on GNOME) |
| `wl_compositor`, `wl_subcompositor`, `wl_shm`, `wl_seat` | Stop with a clear error message |
| `wl_data_device_manager` | Continue without drag and drop and clipboard, and log a warning |

Optional globals, with fallbacks:

| Global | Use | Fallback |
|---|---|---|
| `wp_single_pixel_buffer_manager_v1` | 1×1 transparent background buffer | 1×1 `wl_shm` buffer (same memory) |
| `wp_viewporter` | Scale the 1×1 buffer to the output size | Full-size transparent buffer. High memory: log a warning |
| `wp_fractional_scale_manager_v1` | Sharp icons and text on fractional scales: rasters, labels, the edit, the menu and the drag icon are drawn at the preferred scale and shown at their logical size with `wp_viewporter`; a scale change makes the icons again | Integer `preferred_buffer_scale`; without `wp_viewporter`, scale 1 |
| `wp_cursor_shape_manager_v1` | Cursor shapes without a cursor theme | Load the cursor theme with `wayland-cursor` |
| `zwp_text_input_manager_v3` | IME during rename | Plain keyboard input |
| `xdg_wm_base` | Context menu (`xdg_popup` with the layer surface as parent) | No context menu, and log a warning |

Keyboard: `zwlr_layer_shell_v1` version 4 or more gives keyboard interactivity `on_demand` (a click on the desktop gives it the keyboard). Older versions run without a keyboard and log a warning: `on_demand` on them is the `invalid_keyboard_interactivity` protocol error (M2c).

Compositor identity (first match):

| Check | Compositor |
|---|---|
| `NIRI_SOCKET` and `WAYLAND_DISPLAY` are set, and the file name of `NIRI_SOCKET` contains `.<file name of WAYLAND_DISPLAY>.` (niri names its socket `niri.<display>.<pid>.sock`; a niri nested in Sway inherits `SWAYSOCK`) (M5d) | niri |
| `SWAYSOCK` is set | Sway |
| `HYPRLAND_INSTANCE_SIGNATURE` is set | Hyprland |
| `NIRI_SOCKET` is set | niri |
| `XDG_CURRENT_DESKTOP` contains `sway`, `Hyprland`, `niri`, `KDE`, `COSMIC`, `labwc`, `river` or `Wayfire` (split on `:`, case-insensitive) | That compositor |
| None of the above | Unknown (use defaults) |

### Quirks

```rust
pub struct Capabilities { /* one field per optional global */ }
pub enum Compositor { Sway, Hyprland, Niri, Kwin, Cosmic, Labwc, River, Wayfire, Unknown }
pub struct Quirks { /* starts empty */ }

impl Quirks {
    pub fn for_compositor(c: Compositor) -> Self { /* defaults, plus overrides */ }
}
```

- `Quirks` starts with no fields. Add a field only when a real difference appears in a test, with a comment that names the compositor and the version.
- Do not use compositor IPC (Sway IPC, Hyprland IPC) unless a feature needs it. No feature needs it now.
- To add a compositor: add it to `Compositor` and to the detection table, test the milestone 0 checklist on it, and add quirks if necessary.

### Development compositors

| Compositor | Priority | Notes |
|---|---|---|
| Sway | Primary | Development session now |
| Hyprland | Second | Popular. Has layer-shell |
| niri | Second | Has layer-shell. The smoke test runs niri nested in the private headless Sway (winit backend, `-c` with a test config) and skips it with a message when niri is not installed (M5d) |
| KWin (Plasma) | Later | Has layer-shell. `plasmashell` draws its own desktop icons, so only useful without the Plasma desktop |
| labwc, river, Wayfire | Later | wlroots-based like Sway. Expected to need few or no quirks |
| COSMIC | Later | Has layer-shell. `cosmic-files` can draw its own desktop icons |
| GNOME (Mutter) | Not supported | No layer-shell |

Sway, Hyprland and niri can run nested in a window, so you can test them from the Sway session.

## Memory design

The largest cost is screen buffers. One 3840×2160 ARGB buffer is 33 MB. Double buffering makes it 66 MB. Prevent this:

1. The layer surface (layer `bottom`, anchored on all edges) uses a 1×1 transparent buffer from `wp_single_pixel_buffer_v1`. `wp_viewporter` scales it to the output size.
2. The input region covers the full surface, so clicks on the empty desktop work.
3. Each icon is a `wl_subsurface`. All icons of one MIME type share one 64×64 raster `wl_buffer` (16 KB). Each icon has a label `wl_subsurface` (a child of the icon) with its own 96 px wide buffer, as high as its text: approximately 5 KB for one line and 10 KB for two.
   - The selection highlight is one `wl_subsurface` per selected icon, a child of the icon placed below it and covering its 96×110 cell, with an empty input region. All highlights share one 1×1 buffer (`wp_single_pixel_buffer_v1`, or a 1×1 shm buffer) that each highlight's `wp_viewport` scales; without `wp_viewporter` they share one 96×110 shm buffer (42 KB). Make it on select and destroy it on unselect (M2a).
4. The selection rectangle during a rubber-band drag is one more subsurface. Destroy it after the drag.
   - The band rectangle is a child of the layer surface, made at the drag threshold (a new subsurface is the top-most sibling, so it is above the icons and their highlights), with an empty input region. It uses the shared 1×1 highlight buffer, scaled by its own `wp_viewport` to the band (at least 1×1). It is destroyed at the release. Without `wp_viewporter` there is no rectangle; the band still selects (M2b).
5. The drag icon of an outgoing drag is one `wl_surface` with the pressed icon's shared raster buffer (no new buffer), made at the drag start and destroyed after the drag (M3d).
6. The wallpaper stays in `swaybg` (or the wallpaper tool of the compositor). The compositor composites the layers.

Result: memory grows with the number of icons, not with the screen size.

More rules:

- Keep one rasterized icon per MIME type and size. Share it between files.
- Load thumbnails from the shared cache. Do not keep the full source image.
- Release buffers for icons that the user does not see (for example, on a disabled output).

## Freedesktop standards

Use only standards. Do not use file-manager-specific APIs. A future file manager then implements the same interfaces.

| Function | Standard |
|---|---|
| Drag and drop, clipboard | Transfer formats (see "Adapters: transfer formats") |
| Open or reveal a folder | `org.freedesktop.FileManager1` D-Bus: `ShowFolders`, `ShowItems`, `ShowItemProperties`. `ShowFolders` is used on a folder double-click (M1f) |
| Open a file | `mimeapps.list` + `.desktop` entries |
| Trash | FreeDesktop Trash spec: the Delete key moves the selected icons to the home trash (`$XDG_DATA_HOME/Trash`, `files` and a `.trashinfo` in `info`), as GLib `g_file_trash`; no top-directory trash (M4c) |
| Thumbnails | Thumbnail Managing spec (`~/.cache/thumbnails`), shared with Nautilus |
| Icons | Icon Theme spec + shared-mime-info |
| Desktop folder | `XDG_DESKTOP_DIR` from `~/.config/user-dirs.dirs` |
| Folder changes | inotify |

Icon positions: Nautilus keeps them in gvfs metadata, which needs gvfs. Store them in `$XDG_STATE_HOME/dotdesktop/positions` (default `~/.local/state/dotdesktop/positions`), keyed by file name: one line per icon, `<column> <row> <name>` (grid cells, `\\` and `\n` escapes in the name). Kept icons stay in their cells; a new entry takes its saved cell when it is free, else the first free cell in column-major order. Pasted entries are new entries: their saved cell when it is free, else the first free cell; no cell under the pointer. A dropped entry takes the cell under the drop when it is free, else the next free cell in column-major order from there. Icons moved on the desktop take the free cells from the one under the drop in column-major order, in icon order (the cells of the moved icons count as free); the relative layout of a multi-selection is not kept.

## Workspace layout

Start with two crates. Split more only when the file manager work starts.

```
crates/
  desktop/          layer-shell app
    platform/       registry scan, Capabilities, Compositor detection, Quirks
    dnd.rs          Wayland glue (seat, pointers, data device) and the desktop handler
    dnd/machine.rs  dnd core state machine, DndEvent
    drop.rs         desktop handler: drops copy or move into the folder icon under the drop or the desktop folder; drop target highlight
    menu.rs         context menu: xdg_popup from the layer surface on a right press; a click runs the item's key action
    ...             surfaces, drawing, input, handlers
  fileops/          shared with the future file manager
    transfer.rs     Transfer, Intent, TransferFormat trait, Registry, UriList, GnomeCopiedFiles
    copy.rs         copy_into, move_into: copy and move into a folder, never over an existing name
    trash.rs        home_trash, trash: move into the home trash by the FreeDesktop Trash spec
    uri.rs          file_uri, file_path: file:// URIs, both directions
    ...             copy, move, trash, rename, MIME lookup, app launch, icon lookup
```

The transfer formats are in `fileops` because the future file manager needs the same formats for its own drag and drop and clipboard.

## Void Linux

- Do not use systemd or logind crates. Void uses runit.
- Start the desktop from the compositor config (for example, `exec` in the Sway config).
- `zbus` works with the Void dbus package.
- Build and test glibc and musl targets.

## Testing

- `fileops` and the transfer formats: unit tests with temporary directories. Include `text/uri-list` edge cases: CRLF line ends, `#` comment lines, percent-encoding, `file://host/` URIs.
- dnd core: unit tests that feed raw offer sequences into the state machine and check the `DndEvent` output. No compositor necessary.
- Detection: unit tests for the environment table, and for `Capabilities` from a fake list of globals.
- Integration: headless Sway (`WLR_BACKENDS=headless`) runs the desktop. A small test client drives the pointer with `zwlr_virtual_pointer_v1` and starts drags.

## Milestones

0. **Drag and drop and detection spike.** Open an SCTK layer-shell surface on Sway. Print the detected `Capabilities` and `Compositor`. Accept a drop from Nautilus and log the offered MIME types and actions. Drag one test icon into Nautilus as `text/uri-list`. Measure RSS. Repeat the checklist on nested Hyprland and niri.
1. **Icon grid.** Read `XDG_DESKTOP_DIR`, show icons with subsurfaces, watch with inotify. Double-click opens the file or folder.
2. **Interaction.** Selection, rubber band, keyboard navigation, rename (layer-shell keyboard interactivity `on_demand`), saved positions.
3. **Drag and drop.** dnd core, `DndEvent` hooks, URI list format, desktop handlers. Both directions with Nautilus, move on the desktop, copy and move actions.
4. **File operations.** Clipboard copy, cut and paste with the GNOME clipboard format. Trash. Context menu as an `xdg_popup` with the layer surface as parent.
5. **Multi-output.** Icons on one output; the other outputs show only the wallpaper (open question 2). A layer configure with a new output size re-lays out the grid (M5a): icons below the last row take the first free cells. A closed layer surface (its output goes) is made again on the compositor's choice of output with the icons in their saved cells; with no output left the desktop waits for the next `wl_output` (M5b). `--output <name>` puts the desktop on the `wl_output` with that name; when that output goes, the desktop goes to the compositor's choice, and it moves back when that output comes back (M5c). Compositor matrix: Sway 1.12 and nested niri 26.04; a lost compositor connection ends the desktop with one line `compositor connection lost: <error>` and exit 0, a Wayland protocol error with exit 1 (M5d).

## Risks

- The Nautilus MIME list and action negotiation are not verified (milestone 0).
- The behavior of layer-shell surfaces as drag sources and drop targets can differ between compositors. Milestone 0 tests each development compositor.
- The RAM numbers are estimates. Measure RSS at each milestone.
- Custom text input (rename) without a toolkit: IME support needs `zwp_text_input_v3`.

## Open questions

1. Does the desktop draw the wallpaper, or stay transparent above the wallpaper tool? Transparent uses much less memory.
2. With more than one output: icons on one output or on all outputs? Answered at M5 (approved by delegation (user AFK), see the M5a brief): icons on one output. The grid re-lays out on a new output size. The user can change this at the M5 gate.
