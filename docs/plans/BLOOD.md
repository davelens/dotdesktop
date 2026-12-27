# Plan: dotdesktop in Blood

## Goal

The same goal as [RUST.md](RUST.md):

- Shows the files in `XDG_DESKTOP_DIR` as icons.
- Supports drag and drop with Nautilus in both directions.
- Uses as little memory as possible and stays functional.
- Runs on Arch Linux and Void Linux.
- Is ready for a custom file manager later, with no changes to the desktop.

Development compositor: Sway (wlroots). GNOME (Mutter) does not support layer-shell and is out of scope.

## Blood: current state

Facts from the Blood repository ([anomalyco/blood](https://github.com/anomalyco/blood), commit `d221ef6`, 2026-12-27):

- Blood is from Anomaly (the OpenCode team). It is memory-safe, has no garbage collector and compiles to native code through LLVM.
- **Early pre-alpha.** No backward compatibility before 1.0. The first public release (0.0.19) was on 2026-12-22. The newest release is 0.0.25 (2026-12-27).
- The ownership checker has known gaps. The project does not accept outside pull requests.
- Linux x86-64 host: glibc 2.27+, Clang 16+, Intel Haswell or AMD Zen CPU or newer.
- musl: cross-compile only (`x86_64-unknown-linux-musl`, `exe` and `staticlib`). It needs `musl-dev` or `BLOOD_MUSL_SYSROOT`.
- C FFI: `extern service` with `ffi: Ffi { symbols: [...] }`. A package can compile its own `c_sources` and link `libs`. See `docs/guide/ffi.md`.
- Effects: functions list the services they use (`needs { std.sys.Fs }`). Tests replace them with `provide` (for example `std.sys.MemFs`).

### What exists

| Need | Blood source |
|---|---|
| File operations (rename, copy, symlink, list) | `std.sys.Fs` |
| In-memory file system for tests | `std.sys.MemFs` |
| Start processes | `std.sys.Process` (`posix_spawnp`) |
| Unix sockets, epoll | `std.os`, `std.sys.poll` |
| Folder watching (inotify) | `pkg/watch` (pure Blood) |
| SVG to RGBA8 on the CPU | `pkg/svg` (pure Blood, no FFI) |
| PNG decode and resize | `pkg/image` |
| XML (shared-mime-info) | `pkg/xml` |
| Config | `pkg/toml` |
| Layer-shell windows | `pkg/ui` (`ui.Window.open_layer`, `WaylandLayer.Background`/`Bottom`) |

### What is missing

| Gap | Effect on this project |
|---|---|
| `pkg/ui` refuses drops (`wl_data_offer_accept(id, ser, NULL)`) and has no drag source | Drag and drop needs our own Wayland code |
| `pkg/ui` draws with wgpu-native v29 + Vulkan | Too much memory for this goal, and wgpu-native must be in `/usr/local` |
| No D-Bus library | Use `dbus-send` first. Write a small D-Bus client later if necessary |
| No `SCM_RIGHTS` fd passing in `std` | A pure-Blood Wayland client is not practical now (`wl_shm` and drag and drop pass file descriptors) |
| No real text shaping in pure Blood | FFI to FreeType + Fontconfig (HarfBuzz optional) |
| Prebuilt compiler for glibc only | Void musl: build on a glibc host and cross-compile |

## Architecture options

| Option | Memory | Work | Risk |
|---|---|---|---|
| A. Use `pkg/ui` and patch drag and drop into its C host | High (wgpu/Vulkan, full-screen GPU surface) | Low at first | We maintain a fork of `pkg/ui`, and upstream changes fast |
| B. Own thin C host on `libwayland-client`, all logic in Blood | Low (same design as RUST.md) | Medium | Small C surface to maintain |
| C. Pure-Blood Wayland client | Low | High | Needs `sendmsg` with `SCM_RIGHTS` through `std.os.Libc` FFI |

**Decision:** option B. Option C can replace the C host later because both use the same interface.

## Design (option B)

### C host (`host/`)

- Uses `libwayland-client` and `wayland-scanner` output for: `wlr-layer-shell-unstable-v1`, `viewporter`, `single-pixel-buffer-v1`, `xdg-shell` (for popups).
- `pkg/ui/linux/` (MIT) is a reference for the layer-shell and data-device code. Keep its license notice if code is copied.
- **No policy in C.** The host only translates between Wayland and a flat C ABI:
  - open and close the connection
  - create, resize, position and destroy icon surfaces (subsurfaces with `wl_shm` buffers)
  - give Blood a pointer to a buffer, then commit
  - poll events into a flat array: pointer, keyboard, output changes, drag enter/motion/leave/drop with MIME list
  - read drop data from a file descriptor
  - start a drag with a URI list, and set the clipboard selection
- Blood polls events. No C-to-Blood callbacks, so no `allow_callbacks`.

### Blood packages

```
host/       C: Wayland shim + its Blood extern service
desktop/    Blood: event loop, layout, icon drawing, input, drag and drop logic
fileops/    Blood: copy, move, trash, rename, MIME lookup, app launch, icon lookup
```

Check the exact workspace layout with `blood new` and `docs/guide/packages.md` before you start.

- Put the C host behind a Blood `service DesktopHost`, with a `Live` layer (FFI) and a `Fake` layer for tests.
- `fileops` uses only `std.sys.Fs`. Test it with `std.sys.MemFs`.
- The future file manager reuses `fileops`.

### Memory design

The same as RUST.md:

1. The layer surface (layer `bottom`, anchored on all edges) uses a 1×1 transparent buffer from `wp_single_pixel_buffer_v1`, scaled with `wp_viewporter`.
2. The input region covers the full surface.
3. Each icon is a `wl_subsurface` with a small `wl_shm` buffer (96×110 px ≈ 42 KB).
4. The selection rectangle is a temporary subsurface.
5. The wallpaper stays in `swaybg`.
6. Rasterize each icon once per MIME type and size with `pkg/svg` or `pkg/image`. Share it between files.

### Drag and drop with Nautilus

- Files go as `text/uri-list` through `wl_data_device`. Nautilus (GTK4) sends and accepts this type.
- **Nautilus → desktop:** the C host reports the drop and its MIME list. Blood reads the URIs and does the copy or move with `fileops`.
- **Desktop → Nautilus:** Blood gives the URI list to the C host. Nautilus does the operation.
- **Not verified:** the exact MIME list and actions that Nautilus 51 offers (milestone 0).

## Freedesktop standards

Use only standards. Do not use Nautilus-specific APIs.

| Function | Standard | Blood approach |
|---|---|---|
| Drag and drop | `text/uri-list` | C host + Blood parser |
| Copy and cut clipboard | `x-special/gnome-copied-files`, `text/uri-list` | C host + Blood parser |
| Open or reveal a folder | `org.freedesktop.FileManager1` D-Bus | Start `dbus-send` with `std.sys.Process` |
| Open a file | `mimeapps.list` + `.desktop` entries | Blood parser |
| Trash | FreeDesktop Trash spec | `fileops` |
| Thumbnails | Thumbnail Managing spec (`~/.cache/thumbnails`) | `pkg/image` |
| Icons | Icon Theme spec + shared-mime-info | `pkg/xml`, `pkg/svg` |
| Desktop folder | `XDG_DESKTOP_DIR` from `~/.config/user-dirs.dirs` | Blood parser |
| Folder changes | inotify | `pkg/watch` |

`dbus-send` is in the `dbus` package on Arch and Void. A D-Bus call happens only on a user action, so a process start is acceptable.

Icon positions: store them in `~/.local/state/dotdesktop/positions`, keyed by file name.

## Toolchain

- Install with the official script (`tools/install/install.sh`) or a release archive. Verify the source and checksum before you install (see `project-conventions`).
- Pin the compiler version in the project. Blood downloads the pinned version automatically.
- System packages (Arch): `clang`, `wayland`, `wayland-protocols`, `freetype2`, `fontconfig`.
- Read `skills/blood/SKILL.md` in the Blood repository before you write Blood. Use `blood guide` and `blood guide std`. After each change, run `blood check` and `blood test`.

## Void Linux

- Void glibc: the prebuilt compiler works.
- Void musl: build on a glibc host for `x86_64-unknown-linux-musl`. The C host needs musl builds of `libwayland-client`, FreeType and Fontconfig in the sysroot.
- No systemd dependencies. Start the desktop from the Sway config with `exec`.

## Milestones

0. **Toolchain and drag and drop spike.** Install Blood. Write the minimum C host: one layer-shell surface on Sway. Log the MIME types and actions of a drop from Nautilus. Drag one test icon into Nautilus as `text/uri-list`. Measure RSS.
1. **Icon grid.** Read `XDG_DESKTOP_DIR`, show icons with subsurfaces, watch with `pkg/watch`. Double-click opens the file or folder. Text through FreeType FFI.
2. **Interaction.** Selection, rubber band, keyboard navigation, rename (layer-shell keyboard interactivity `on_demand`), saved positions.
3. **Drag and drop.** Both directions with Nautilus, move on the desktop, copy and move actions.
4. **File operations.** Clipboard copy, cut and paste. Trash. Context menu as an `xdg_popup` with the layer surface as parent.
5. **Multi-output.** Behavior depends on open question 2.

## Risks

- **Language churn.** Seven releases in five days, with no backward compatibility. Each compiler update can break the build. Update on purpose, not automatically.
- **Small ecosystem.** Missing pieces (D-Bus, text shaping) become our code or C FFI.
- **No upstream contributions.** Fixes in Blood or `pkg/ui` must stay in our repository.
- **Agent knowledge.** Blood is new, so coding agents know little about it. Use the Blood skill and `blood guide`.
- **musl.** The cross-compile path with C libraries is not tested.
- The Nautilus MIME list and the RAM numbers are not verified (milestone 0).

## Open questions

1. Does the desktop draw the wallpaper, or stay transparent above `swaybg`? Transparent uses much less memory.
2. With more than one output: icons on one output or on all outputs?
3. If Blood blocks progress, is the fallback to Rust with the same design (RUST.md)?
