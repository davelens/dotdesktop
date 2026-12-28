[Back to Packaging](./index.md)

# Releases

How a version is set and released.

- One version for the workspace: `[workspace.package] version` in the root `Cargo.toml`; both crates inherit it. `dotdesktop --version` shows it.
- Notes: `CHANGELOG.md` (Keep a Changelog); new work goes under `[Unreleased]`.
- Tags: annotated `v<version>`. First tagged release: `v0.2.0` (2026-12-28; `v0.1.0` was never tagged).

## Release steps

1. Move the `[Unreleased]` notes under `## [<version>] - <date>`; update the compare links at the end.
2. Set the version in `Cargo.toml` (updates `Cargo.lock`), `pkgver` / `pkgrel=1` in the Arch release PKGBUILD, `version` / `revision=1` in the Void template. Run `bin/check`.
3. Commit `chore(release): <version>`, tag `git tag -a v<version> -m 'dotdesktop <version>'`.
4. Push `master` and the tag to GitHub (never `--mirror`: it would push local checkpoint refs), then fill the checksums (`updpkgsums`, `xgensum -i`) and commit them.

A packaging-only fix raises `pkgrel` / `revision`, not the version.
