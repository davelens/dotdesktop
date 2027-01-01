[Back to Packaging](./index.md)

# Packages

Distribution packages for Arch and Void; step-by-step repository commands are in `packaging/README.md`.

| Path | Package | Source |
|---|---|---|
| `packaging/arch/dotdesktop/PKGBUILD` | `dotdesktop` | GitHub tarball `…/archive/refs/tags/v<version>.tar.gz` |
| `packaging/arch/dotdesktop-git/PKGBUILD` | `dotdesktop-git` (conflicts with `dotdesktop`) | GitHub `master`; `pkgver` = `<Cargo version>.r<count>.g<hash>` |
| `packaging/void/srcpkgs/dotdesktop/template` | `dotdesktop` | the same tag tarball |

Source repository for packages: `https://github.com/davelens/dotdesktop` (a mirror; the working remote is private).

## Arch

- Rust package guidelines: `cargo fetch --locked`, `cargo build --frozen --release -p dotdesktop`, `cargo test --frozen --workspace`.
- `build()` sets `CARGO_PROFILE_RELEASE_STRIP=false`: Cargo strips debug info from release builds (also with makepkg's `-C debuginfo=2`), and makepkg must split it into the `-debug` package itself.
- Installs `/usr/bin/dotdesktop`, `/usr/lib/systemd/user/dotdesktop.service` and the license.
- The checksum is that of the tag tarball on GitHub; a new version needs `updpkgsums`.

## systemd user unit

`contrib/systemd/dotdesktop.service`: `PartOf=` / `After=` / `Requisite=graphical-session.target` (works with uwsm), `Restart=on-failure` (connection loss exits 0, so no restart at logout), `KillMode=process` (apps opened from the desktop survive a stop). Enable: `systemctl --user enable --now dotdesktop`. The code itself has no systemd dependency.

## Void

`build_style=cargo` with `make_install_args="--path crates/desktop"` (the default `--path .` fails in a workspace), `makedepends=libxkbcommon-devel`, `vlicense LICENSE`. No service in the package: dotsys has a turnstile user service, or start it from the compositor (Sway `exec dotdesktop`, niri `spawn-at-startup "dotdesktop"`). Checksum: `xgensum -i` after tagging.
