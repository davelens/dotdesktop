[Back to wiki](./index.md)

# Preface

dotdesktop is a memory-friendly desktop icon layer for Wayland compositors with `zwlr_layer_shell_v1` (Sway, niri; not GNOME). It shows the files of the desktop folder as icons on a transparent layer surface above the wallpaper tool, and it works with file managers such as Nautilus through freedesktop standards only (`text/uri-list`, `mimeapps.list`, `org.freedesktop.FileManager1`, the Trash spec).

- Rust workspace: `crates/desktop` (the app, binary `dotdesktop`) and `crates/fileops` (file operations, shared with a future file manager).
- Built in milestones M0 – M5 from `docs/briefs/desktop-plan.md` (complete), then changes on request; see [Roadmap](roadmap/index.md).
- Memory is a primary requirement: each icon is a subsurface with a shared raster per MIME type; RSS is recorded by the smoke test (about 15 MB in the debug build).
- License MIT, version in the root `Cargo.toml` (see [Releases](packaging/releases.md)).
