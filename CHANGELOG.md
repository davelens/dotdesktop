# Changelog

All notable changes to this project are documented in this file. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- New Folder and New Text File in the desktop context menu: an empty `New Folder` or `New Text File.txt` (numbered when the name is taken) at the right-click position, selected and ready to rename, with the name before the extension selected so typing replaces it.
- Folder icons take the dotshell theme's accent colour: their main colour becomes the accent, their shading and emblems a variation of it. A theme change recolours them at once. Without dotshell the icon theme's own folders stay.
- Paste on the desktop saves an image from the clipboard (a browser's or a screenshot tool's copy) as a new file `image.<ext>` at the right-click position, selected and ready to rename with `image` selected.
- Undo (Ctrl+Z) and redo (Ctrl+Shift+Z) of the desktop's own actions, the last 50 steps: icon moves, file moves and copies by drop or paste, renames, new entries and Move to Trash. Undo of a copy or a new entry moves it to the trash; nothing is ever overwritten.
- `bin/install` and `bin/uninstall` work on Void Linux.

### Changed

- The theme comes from the Rust dotshell (`~/.local/share/dotshell-rs`, `/usr/share/dotshell/themes`) instead of its Quickshell predecessor.
- The desktop menu has Paste only when the clipboard holds files or an image.
- Moving several desktop icons keeps their arrangement: the dragged icon goes under the pointer and the others keep their places relative to it. When one would leave the grid, nothing moves. Before, the icons were stacked into the free cells from the drop.

## [0.3.0] - 2026-12-28

### Added

- The context menu, the selection highlight and the label font follow the active dotshell theme (menu: `bgBase`, `bgBorder`, `textPrimary`, `bgCardHover`; highlight: `accent` at 50 %; font: `fontFamily`). A theme change (`dshell theme set`, or an edit of the theme file) shows at once. Without dotshell the built-in look stays.

### Changed

- A drop on the desktop or on a desktop folder icon moves (a rename) when the files are on the same filesystem as the target folder, and copies from another drive or a network location. Before, drops from other applications always copied and the desktop's own drags always moved. Shift and Ctrl still choose.
- A move of a folder into itself is refused with "cannot move a folder into itself".

## [0.2.0] - 2026-12-28

First tagged release.

### Added

- Desktop icon layer for Wayland compositors with `zwlr_layer_shell_v1` (tested on Sway 1.12 and niri 26.04).
- Icons for the desktop folder (`XDG_DESKTOP_DIR`, by default `~/Desktop`, made at the first start when it is missing; or `--path <folder>`), with theme icons, file name labels and live updates through inotify.
- Open files through `mimeapps.list` and folders through `org.freedesktop.FileManager1`.
- Selection by click, rubber band and keyboard; rename with F2; saved icon positions.
- Drag and drop with file managers in both directions, drops onto folder icons and moves on the desktop.
- Copy, cut and paste through the clipboard; Delete moves to the home trash; a context menu.
- Sharp icons and text on scaled outputs, also fractional scales such as 4/3 (`wp_fractional_scale_v1` with `wp_viewporter`); 14 px label text.
- A grid with equal left and right margins: the width left over spreads over the column gaps, and no icon goes past the right edge until the grid is full.
- Output changes: re-layout on a new size, a move to another output when an output goes, and `--output <name>`.
- A clean exit (status 0) when the compositor connection ends; `--version`.
- Arch (`PKGBUILD`, systemd user unit) and Void (`xbps-src` template) packaging.

[Unreleased]: https://github.com/davelens/dotdesktop/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/davelens/dotdesktop/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/davelens/dotdesktop/releases/tag/v0.2.0
