# Coding standards

## Toolchain

- Rust 1.100.1, pinned in `rust-toolchain.toml` (installed through mise).
- The build needs `libxkbcommon` with its pkg-config file (SCTK feature `xkbcommon`): Arch `libxkbcommon`, Void `libxkbcommon-devel`.
- Cargo workspace: `crates/desktop` (the layer-shell app) and `crates/fileops` (desktop folder, `data_home`, the home trash (`home_trash`) and the move into it with a `.trashinfo` (`trash`), listing, inotify watch, `file_uri` and `file_path` (`file://` URIs, both directions), MIME lookup, icon theme lookup, default application lookup (`mimeapps.list`) `Exec` expansion with the app launch command, rename in one folder without overwrite (`renameat2` `RENAME_NOREPLACE`), copy and move into a folder without overwrite (`copy_into`, `move_into`), and the transfer formats (`Transfer`, `Intent`, `TransferFormat`, `UriList`, `GnomeCopiedFiles`, `Registry` with `Registry::clipboard`); shared with a future file manager). Split more only when the file manager work starts.

## Packaging

- License: MIT (`LICENSE`, `license` in each crate manifest).
- `packaging/README.md` has the release and repository steps. Arch: `packaging/arch/dotdesktop` (tag tarball) and `packaging/arch/dotdesktop-git` (`master`) install `/usr/bin/dotdesktop` and the optional user unit `contrib/systemd/dotdesktop.service` (bound to `graphical-session.target`). Void: `packaging/void/srcpkgs/dotdesktop/template` (`build_style=cargo`, no service; started by the compositor). Both build from `https://github.com/davelens/dotdesktop`. The code itself has no systemd dependency.
- Version: one value in the root `Cargo.toml` `[workspace.package]` (both crates inherit it), shown by `dotdesktop --version`. Releases are tags `v<version>` with notes in `CHANGELOG.md` (Keep a Changelog). A version bump changes `Cargo.toml`, `CHANGELOG.md`, the release PKGBUILD and the Void template together.
- `bin/install` builds the working tree (`git ls-files` tracked and untracked, not ignored, with real file times so the incremental build in the kept `src/` sees changes; not `git archive`, whose commit-time mtimes made cargo skip rebuilds) as the Arch package `dotdesktop` (local tarball, `--skipchecksums`) and installs only the main package; `bin/uninstall` disables the user service and removes every installed `dotdesktop` package. On Void both use XBPS through `packaging/void/install`. Both keep the user's data.

## Full check

- `bin/check` runs, in order: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, then the headless Sway smoke tests.
- The smoke tests skip with a message when `sway` is not installed. They never fail silently.
- The smoke tests include a nested niri block (niri in the private headless Sway, `-c "$tmp/niri.kdl"`, `NIRI_SOCKET` unset). Without niri it prints `smoke: skip niri (niri not found)` and the other blocks run (`NIRI_BIN` as `SWAY_BIN`).
- Every slice ends with `bin/check` exit 0.

## Rules

- Use freedesktop standards only. Do not call file-manager-specific APIs.
- No GLib/GIO: `fileops` implements the freedesktop specs itself (memory, one `calloop` event loop, no C build dependencies). Examine this again for the file manager if remote locations (GVfs) are in scope. See [GIO investigation](../investigations/gio.md).
- Select protocol features by `wl_registry` capability, not by compositor name. Compositor identity only selects `Quirks`. Each quirk names the compositor and version in a comment.
- Restore the default pointer cursor when an action ends or is cancelled. If the compositor takes pointer focus, restore it on the next pointer enter.
- No systemd or logind dependencies.
- Before adding a crate, do the provenance check in `project-conventions` and record the crate and version in the slice's Outcome.

## Decision authority

- the LLM model takes technical decisions during `/goal` runs and records them in the brief's Outcome.
- Reserved for the user: commits, pushes, destructive actions outside the repository, system package installs.
