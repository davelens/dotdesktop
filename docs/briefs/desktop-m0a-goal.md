# M0a goal: a transparent layer surface that detects its compositor, proven by `bin/check` in headless Sway

First slice of milestone M0 (Spike) in [desktop-plan.md](desktop-plan.md). No predecessor: the repository holds only docs. It builds the tracer bullet that later slices widen: the Cargo workspace, the full check, the `platform` module (RUST.md "Compositor support") and the background part of RUST.md "Memory design" (items 1–2).

## Slicing

- **M0a**: workspace, `bin/check`, platform detection, transparent layer surface, headless Sway smoke test.
- M0b: incoming drops. Data device logs MIME types and actions, reads `text/uri-list`. Test client drags onto the desktop.
- M0c: outgoing drag from one test icon subsurface, test client receives URIs, RSS recorded, user's Nautilus and niri hand check.

Slicing approved by the user with the plan.

## Scope

### Workspace and toolchain

- `Cargo.toml` (workspace, `resolver = "3"`, member `crates/desktop`), `rust-toolchain.toml` with `channel = "1.100.1"` and components `rustfmt`, `clippy`.
- `crates/desktop`: package and binary `dotdesktop`. Create `crates/fileops` in M1, not now; update the workspace line in `docs/memory/coding-standards.md` to say so.
- Crates: `smithay-client-toolkit` 0.21.x (layer-shell, shm, registry, calloop event loop), `wayland-client` 0.31.x, `wayland-protocols` 0.32.x with the features `client` and `staging` (for `wp_single_pixel_buffer_manager_v1`) only when SCTK's re-exports do not cover them. All are from the Smithay organisation; do the provenance check and record versions in the Outcome.

### `platform` module (`crates/desktop/src/platform.rs`)

- `Compositor` enum and `Compositor::detect(env: impl Fn(&str) -> Option<String>) -> Compositor`: the RUST.md "Compositor identity" table, first match wins: `SWAYSOCK` → Sway, `HYPRLAND_INSTANCE_SIGNATURE` → Hyprland, `NIRI_SOCKET` → niri, then `XDG_CURRENT_DESKTOP` (split on `:`, case-insensitive) for `sway`, `Hyprland`, `niri`, `KDE`, `COSMIC`, `labwc`, `river`, `Wayfire`, else `Unknown`. Pass the env lookup as a function so tests never change the process environment.
- `Capabilities::from_globals(interfaces: &[&str]) -> Result<Capabilities, MissingGlobal>`: required globals `zwlr_layer_shell_v1`, `wl_compositor`, `wl_subcompositor`, `wl_shm`, `wl_seat` give `MissingGlobal(<name>)` when absent. `wl_data_device_manager` is optional with a warning. Optional fields: `single_pixel_buffer`, `viewporter`, `fractional_scale`, `cursor_shape`, `text_input_v3`, `data_device`.
- `BackgroundStrategy` chosen from `Capabilities`: `SinglePixel` (single-pixel buffer + viewporter), `TinyShm` (1×1 `wl_shm` buffer + viewporter), `FullShm` (full-size transparent `wl_shm` buffer, log a memory warning).
- `Quirks` struct with no fields and `Quirks::for_compositor(Compositor)`.

### Binary (`crates/desktop/src/main.rs`)

- Connect, scan `wl_registry`, build `Capabilities`. On `MissingGlobal`, print `error: compositor lacks <global>` to stderr and exit 2.
- Print one line per fact to stdout, stable for the smoke test: `compositor=<name>`, `capability <name>=<yes|no>` for each field, `background=<strategy>`.
- Open one layer surface: layer `bottom`, anchors on all four edges, exclusive zone `0`, keyboard interactivity `none`, namespace `dotdesktop`. Attach the transparent background with the chosen strategy and set the viewporter destination to the configured size. The input region stays the full surface.
- On the first configure, print `configured <w>x<h>`.
- `--probe`: exit 0 after the first configure is committed. Without it, keep running until the compositor closes the surface or SIGINT/SIGTERM.

### Full check and smoke test

- `bin/check`: as in `docs/memory/coding-standards.md` (fmt, clippy with `-D warnings`, test, `bin/smoke`). `set -euo pipefail`, stops at the first failure.
- `bin/smoke`: follows `docs/memory/safety.md`. `SWAY_BIN` (default `sway`) not executable → print `smoke: skip (sway not found)` and exit 0. Else:
  - Start `"$SWAY_BIN" -c tests/smoke/sway.conf` with `WAYLAND_DISPLAY`, `SWAYSOCK`, `DISPLAY` unset and `WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1`; store its PID; read the socket from `Running compositor on wayland display '<name>'` in its log (timeout 10 s); set `SWAYSOCK=$XDG_RUNTIME_DIR/sway-ipc.$(id -u).<pid>.sock`.
  - Run the built `dotdesktop --probe` against it; assert `compositor=sway`, `capability single_pixel_buffer=yes`, `capability viewporter=yes`, `background=SinglePixel`, `configured 1280x720`, exit 0.
  - Run `dotdesktop` without `--probe`, wait for `configured`, print `smoke: rss_kb=<VmRSS>` from `/proc/<pid>/status`, then stop it with SIGTERM and assert exit 0.
  - A `trap` kills only the stored PIDs and removes the temporary directory on every exit path.
- `tests/smoke/sway.conf`: `output HEADLESS-1 resolution 1280x720` and `swaybg_command -` (no wallpaper process).

Facts already settled: headless Sway 1.12 starts with these variables inside the user's Sway session and takes the next free socket (`wayland-2` during the check); its IPC socket is `sway-ipc.<uid>.<pid>.sock`.

## Decisions

- `fileops` is created in M1, when it gets its first code (approved by delegation: no empty crates).
- Exclusive zone `0`, so icons stay out of the exclusive zones of bars (approved by delegation).
- `FullShm` is implemented, because it shares the `wl_shm` path with `TinyShm`. It is only covered by the unit test of strategy selection (approved by delegation: Sway offers the better protocols).
- Safety scope: as in `docs/memory/safety.md`. No access to `~/Desktop`; no IPC to the user's session; only the stored PIDs are killed; no commits (reserved for the user).

## Reference

- [docs/plans/RUST.md](../plans/RUST.md): "Compositor support" (Detection, Quirks), "Memory design" items 1–2, "Testing" (Detection, Integration).
- [wlr-layer-shell-unstable-v1](https://wayland.app/protocols/wlr-layer-shell-unstable-v1), [viewporter](https://wayland.app/protocols/viewporter), [single-pixel-buffer-v1](https://wayland.app/protocols/single-pixel-buffer-v1).
- SCTK 0.21 docs on docs.rs: `shell::wlr_layer`, `shm`, `registry`.

## Acceptance checklist

1. Detection unit tests — Check: `cargo test -p dotdesktop platform`. Pass: exit 0, with one test per row of the compositor identity table, one for `Unknown`, one for first-match order (`SWAYSOCK` and `XDG_CURRENT_DESKTOP=KDE` → Sway), one for `XDG_CURRENT_DESKTOP=sway:wlroots` → Sway, and one for `XDG_CURRENT_DESKTOP=GNOME` → `Unknown`.
2. Capability unit tests — Check: `cargo test -p dotdesktop platform`. Pass: each required global missing gives `MissingGlobal` with its name; no data device gives `data_device=false` and no error; the three strategy cases select `SinglePixel`, `TinyShm` and `FullShm`.
3. Smoke skip path — Check: `SWAY_BIN=/nonexistent bin/smoke`. Pass: exit 0 and stdout has `smoke: skip (sway not found)`.
4. Smoke in headless Sway — Check: `bin/smoke`. Pass: exit 0, and the probe output has the five asserted lines of Scope.
5. No leftover processes — Check: `bin/smoke; pgrep -af 'tests/smoke/sway.conf|dotdesktop'`. Pass: `pgrep` finds nothing.
6. User session untouched — Check: `rg -n 'swaymsg|pkill|killall|Desktop' bin tests crates`. Pass: no `swaymsg` without `-s`, no `pkill`/`killall`, no `~/Desktop` path.
7. RSS recorded — Check: the `smoke: rss_kb=` line of item 4. Pass: the value is in this brief's Outcome.
8. Records — this brief's Outcome, the M0a row in [desktop-plan.md](desktop-plan.md) set to `done`, its `Next:` line set to `M0b — incoming drops: data device logs MIME types and actions, reads text/uri-list; test client drags onto the desktop`, and the workspace line in `docs/memory/coding-standards.md`. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-27: `bin/check` exit 0 (fmt, clippy `-D warnings`, 14 unit tests, `bin/smoke` in headless Sway 1.12 on `wayland-2`).

Evidence per checklist item:

1. Detection: `cargo test -p dotdesktop platform` exit 0. One test each for `SWAYSOCK`, `HYPRLAND_INSTANCE_SIGNATURE`, `NIRI_SOCKET`, the `XDG_CURRENT_DESKTOP` row (all eight names, as written and in upper case), `Unknown`, first match (`SWAYSOCK` + `KDE` → Sway), `sway:wlroots` → Sway, `GNOME` → `Unknown`.
2. Capabilities: each of the five required globals missing gives `MissingGlobal(<name>)`; no `wl_data_device_manager` gives `data_device=false` and no error; `SinglePixel`, `TinyShm` and `FullShm` selection tests pass.
3. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, prints `smoke: skip (sway not found)`.
4. `bin/smoke`: exit 0. Probe prints `compositor=sway`, `capability single_pixel_buffer=yes`, `capability viewporter=yes`, `background=SinglePixel`, `configured 1280x720` (also `fractional_scale`, `cursor_shape`, `text_input_v3`, `data_device` = yes). SIGTERM run exits 0.
5. After `bin/smoke`, `pgrep -af 'tests/smoke/sway.conf|target/debug/dotdesktop'` finds nothing; only the user's own `sway`, `swaybg`, `swayidle` remain, and no nested `sway-ipc`/`wayland-2` socket is left in `$XDG_RUNTIME_DIR`. The literal pattern of the brief (`...|dotdesktop`) also matches the user's tmux session (`tmux new-session -s davelens/dotdesktop ...`) and the shell that runs the check, because their command lines contain the repository path. Neither was started by the smoke test.
6. `rg -n 'swaymsg|pkill|killall|Desktop' bin tests crates`: no matches.
7. RSS: `smoke: rss_kb=3636` (3.6 MB, debug build, idle after the first configure, 1280×720 output).
8. This Outcome, the plan's M0a row and `Next:` line, and the workspace line in `docs/memory/coding-standards.md` are updated; `bin/check` exit 0.

Crates (provenance check on crates.io: owners `elinorbgr` and `github:smithay:publishers`, repositories under github.com/Smithay, about 100 M downloads each, no yanked or unusual recent releases):

- `smithay-client-toolkit` 0.21.1, `default-features = false, features = ["calloop"]` (no xkbcommon until keyboard input is needed).
- `calloop` 0.14.5 with feature `signals`, for SIGINT/SIGTERM through `signalfd`. Same version that SCTK uses.
- `wayland-client` 0.31.15 and `wayland-protocols` 0.32.13 (with `staging`) come in through SCTK; the code uses `smithay_client_toolkit::reexports::{client, protocols}`, so they are not direct dependencies, as the Scope allows.

Differences from the Scope:

- `bin/smoke` starts Sway with `-V`. Without it, Sway 1.12 does not log the `Running compositor on wayland display` line (it is INFO level). Approved by delegation (user AFK): the only way to read the socket name from the log.
- `tests/smoke/sway.conf` adds `xwayland disable`, so the nested Sway does not create X11 sockets in `/tmp/.X11-unix` (outside the repository, see `docs/memory/safety.md`). Approved by delegation (user AFK).
- `crates/desktop/Cargo.toml` has no `license` field: the user has not chosen a license.
- Exit status on other errors (no Wayland connection, bind failure) is 1, from `main` returning `Err`.

Follow-ups:

- `TinyShm` and `FullShm` are covered only by the selection unit tests; no installed compositor lacks the single-pixel buffer or viewporter.
- `FullShm` makes a new buffer on every configure, also when the size does not change. Configures are rare; change it if a compositor sends many.
- `.gitignore` holds `target/`.

<!-- Replace the line above with `Done <YYYY-MM-DD>: …` (evidence, crate versions, RSS, differences, follow-ups) or, when the run stops short, `Blocked: …` (the cause and what unblocks it). -->
