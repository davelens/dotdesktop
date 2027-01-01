# Packaging

| Path | Package | Source |
|---|---|---|
| `arch/dotdesktop/PKGBUILD` | `dotdesktop` (release) | GitHub tarball of tag `v<version>` |
| `arch/dotdesktop-git/PKGBUILD` | `dotdesktop-git` (conflicts with `dotdesktop`) | GitHub `master` |
| `void/srcpkgs/dotdesktop/template` | `dotdesktop` | GitHub tarball of tag `v<version>` |

Both distributions install `/usr/bin/dotdesktop`. Arch also installs the systemd user unit `/usr/lib/systemd/user/dotdesktop.service`. To install the working tree without a repository, run `bin/install` (Arch and Void).

Void has no unit: start the desktop from the compositor (Sway: `exec dotdesktop`; niri: `spawn-at-startup "dotdesktop"`).

## 1. Release a version

1. Move the `[Unreleased]` notes in `CHANGELOG.md` under `## [<version>] - <date>`. Set the same version in `Cargo.toml` (`[workspace.package]`), `arch/dotdesktop/PKGBUILD` (`pkgver`, `pkgrel=1`) and the Void `template` (`version`, `revision=1`). Run `bin/check`. Commit.
2. `git tag -a v0.1.0 -m 'dotdesktop 0.1.0'`, then push `master` and the tag to GitHub (`https://github.com/davelens/dotdesktop`).
3. Fill the checksums (the placeholders fail on purpose until then):
   - Arch: `cd packaging/arch/dotdesktop && updpkgsums` (`pacman-contrib`).
   - Void: `xgensum -i srcpkgs/dotdesktop` in `void-packages` (`xtools`), or `curl -sL https://github.com/davelens/dotdesktop/archive/refs/tags/v0.1.0.tar.gz | sha256sum`. Both packages download this same URL, so the two checksums are equal.
4. Commit the checksums. A packaging-only fix later raises `pkgrel` / `revision`, not the version.

## 2. Arch: a pacman repository

Build in a clean chroot (devtools), so that only the declared dependencies are present:

```sh
cd packaging/arch/dotdesktop
pkgctl build            # or: makepkg -s  (builds on the host)
```

Sign the package and add it to a repository folder (one-time: a GPG key for signing):

```sh
gpg --detach-sign --no-armor dotdesktop-0.1.0-1-x86_64.pkg.tar.zst
repo-add --sign --verify /srv/repo/x86_64/dotdesktop.db.tar.zst dotdesktop-0.1.0-1-x86_64.pkg.tar.zst
cp dotdesktop-0.1.0-1-x86_64.pkg.tar.zst{,.sig} /srv/repo/x86_64/
```

Serve `/srv/repo` over HTTPS (or use it as a `file://` path). On each machine:

```sh
sudo pacman-key --add key.asc && sudo pacman-key --lsign-key <KEYID>
```

```ini
# /etc/pacman.conf
[dotdesktop]
SigLevel = Required
Server = https://<host>/repo/$arch
```

```sh
sudo pacman -Syu dotdesktop
systemctl --user enable --now dotdesktop
```

## 3. Void: an xbps repository

```sh
git clone --depth 1 https://github.com/void-linux/void-packages && cd void-packages
./xbps-src binary-bootstrap
cp -r <this repo>/packaging/void/srcpkgs/dotdesktop srcpkgs/
./xbps-src pkg dotdesktop                    # glibc
./xbps-src -a x86_64-musl pkg dotdesktop     # musl (cross build)
```

`xbps-src pkg` puts the package in `hostdir/binpkgs` and adds it to that folder's repository index. Sign the index and the packages (one-time: `openssl genrsa -out privkey.pem 4096`):

```sh
xbps-rindex --sign --signedby 'davelens' --privkey privkey.pem hostdir/binpkgs
xbps-rindex --sign-pkg --privkey privkey.pem hostdir/binpkgs/*.xbps
```

Serve `hostdir/binpkgs` over HTTPS (or use the local path). On each machine:

```sh
echo 'repository=https://<host>/void' | sudo tee /etc/xbps.d/20-dotdesktop.conf
sudo xbps-install -S dotdesktop              # asks once to import the repository key
```

The template uses Void's `rust` package, not the pinned toolchain in `rust-toolchain.toml`.
