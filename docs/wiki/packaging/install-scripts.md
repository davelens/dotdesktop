[Back to Packaging](./index.md)

# Install scripts

Local Arch or Void install and removal without GitHub or a repository.

`bin/install`, `bin/uninstall`

## bin/install

1. Reads the version from the root `Cargo.toml`; stops when `pkgver` in `packaging/arch/dotdesktop/PKGBUILD` differs.
2. Packs the **working tree** into `packaging/arch/dotdesktop/dotdesktop-<version>.tar.gz`: `git ls-files --cached --others --exclude-standard` (uncommitted changes and new non-ignored files included, deleted files skipped) with real file mtimes. makepkg uses the local file instead of the download.
3. `makepkg -sf --skipchecksums`, then `sudo pacman -U` of the main package only (not `-debug`, which `OPTIONS=(debug)` also builds).
4. `systemctl --user try-restart dotdesktop.service`; notes when a `dotdesktop` outside the service still runs the old binary.

Why not `git archive`: it packs only HEAD, and it sets every mtime to the commit time, so cargo's incremental build in the kept `src/` skipped changed files.

The installed version stays `<version>-1` between releases; pacman reinstalls it. The script prints `git describe --dirty` of what it builds.

### Void

Without `makepkg`, `bin/install` runs `packaging/void/install` after the version check: it builds the working tree with `cargo build --release --locked`, fills a folder with `package()` of the Arch PKGBUILD without the systemd unit, and installs that as an XBPS package from a temporary repository (`xbps-create`, `xbps-rindex`, `xbps-install -f`). It does not run the tests. It restarts the turnstile user service `~/.config/service/dotdesktop` when dotsys has set that up.

## bin/uninstall

Finds the installed `dotdesktop`, `dotdesktop-git` and `-debug` packages, runs `systemctl --user disable --now dotdesktop.service` (before the unit file goes), then `sudo pacman -R`. On Void it stops and removes the turnstile user service, then runs `xbps-remove`. User data stays (desktop folder, `~/.local/state/dotdesktop`).
