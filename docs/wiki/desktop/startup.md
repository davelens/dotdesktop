[Back to Desktop](./index.md)

# Start-up

What `dotdesktop` does from launch to its event loop, and how it ends.

`crates/desktop/src/main.rs` (`main`)

## Command line

| Flag | Effect |
|---|---|
| `--path <folder>` | Desktop folder to show. A missing folder is not made (warning). |
| `--output <name>` | Put the desktop on the `wl_output` with that name; see [Outputs](outputs.md). |
| `--hide-my-computer` | Hide [My computer](icon-grid.md#system-icons). |
| `--hide-trash` | Hide [Trash](icon-grid.md#system-icons). Delete still moves files to the home trash. |
| `--version` | Print `dotdesktop <version>` (`CARGO_PKG_VERSION`) and exit 0. |
| `--probe` | Test mode: exit after the first configure and never write the positions file. |

`--path` was called `--desktop` before 0.2.0; old briefs still use the old name.

## Desktop folder

- Without `--path`: `XDG_DESKTOP_DIR` from `$XDG_CONFIG_HOME/user-dirs.dirs`, else `$HOME/Desktop` (`fileops::desktop_dir`). When that folder does not exist it is made and the log says `desktop created dir=<folder>`.
- No `HOME`: `error: HOME is not set`, exit 2.

## Theme and font

At start the desktop reads the dotshell [theme](theme.md) for the highlight colour and the font family (`label::find_font`, `fc-match`; logs `font path=<file>`), and watches the dotshell folders for theme changes.

## Compositor detection

`crates/desktop/src/platform.rs`

- Capabilities come from `wl_registry` (`Capabilities::from_globals`). Missing `zwlr_layer_shell_v1`, `wl_compositor`, `wl_subcompositor`, `wl_shm` or `wl_seat`: `error: compositor lacks <global>`, exit 2. Missing optional globals turn features off with a warning (no `wl_data_device_manager`: no drag and drop; no `xdg_wm_base`: no menu; no `wp_viewporter`: full-size background buffer and no [scale](scale.md)).
- Identity (`Compositor::detect`) only selects `Quirks` (empty today). First match: `NIRI_SOCKET` whose file name contains `.<WAYLAND_DISPLAY file name>.` (niri nested in Sway inherits `SWAYSOCK`); then `SWAYSOCK`, `HYPRLAND_INSTANCE_SIGNATURE`, `NIRI_SOCKET`; then `XDG_CURRENT_DESKTOP`.

## Exit

| Cause | Log | Exit |
|---|---|---|
| SIGINT / SIGTERM | – | 0 |
| Compositor connection lost (the compositor quit) | `compositor connection lost: <error>` (after the dependency's `Io error: …` line) | 0 |
| Wayland protocol error | `error: wayland protocol error: <error>` | 1 |
| Start-up errors above | `error: …` | 2 |

Exit 0 on connection loss matters for the systemd unit (`Restart=on-failure` does not restart it at logout); see [Packages](../packaging/packages.md).
