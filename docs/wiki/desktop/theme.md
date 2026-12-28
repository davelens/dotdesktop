[Back to Desktop](./index.md)

# Theme

The context menu, the selection highlight and the font follow the active dotshell theme, so the desktop looks like the shell. Without dotshell the built-in look stays (light menu, Adwaita blue).

`crates/desktop/src/theme.rs`

## Source

dotshell's state files are its read interface (dotshell ADR 0003); the desktop reads them as `dshell` does, and dotshell does not need to run.

1. Theme name: `$XDG_DATA_HOME/dotshell/general.json` → `.theme` (default `catppuccin-mocha`). No `general.json`: no dotshell, built-in look.
2. Theme file: `$XDG_DATA_HOME/dotshell/themes/<name>.json` (user override) wins over `$XDG_CONFIG_HOME/dotshell/themes/<name>.json` (bundled; `~/.config/dotshell` is the dotshell repository).
3. A broken file or a missing theme: `warning: theme …` and the built-in look. A loaded theme logs `theme name=<name> path=<file>`.

The whole contract is in `theme::load`; a future central theme source replaces only that function (shortcut comment).

## Tokens

dotshell themes are flat JSON maps (`#rrggbb`, or Qt `#aarrggbb`); other keys are ignored.

| Use | Token | Built-in |
|---|---|---|
| Menu background | `bgBase` | `#ffffff` |
| Menu border | `bgBorder` | `#c0bfbc` |
| Menu text | `textPrimary` | `#000000` |
| Hovered menu row | `bgCardHover` | `#99c1f1` |
| Selection, band and drop-target highlight | `accent` at alpha 0x80 (`Theme::highlight`) | `#3584e4` |
| Label and menu font | `fontFamily` (optional) through `fc-match` | `sans-serif` |

## When it is read

- The menu: at each open (`menu_open`); always current.
- The highlight colour and the font: at start only. A theme change shows after a restart of the desktop.

## Workflow of the menu

`label::render_menu(font, labels, scale, theme, hovered)` draws the whole menu, with the hovered row in the hover colour and the text blended over it. A hover change draws the menu again (`menu_hover`), so the menu keeps its font bytes until it closes. The opaque hover colour is why there is no hover overlay surface.

## Edge cases

- Theme names with `/` or a leading `.` are refused.
- `fontFamily` is escaped for fontconfig (`\\`, `-`, `:`, `,`); fontconfig falls back to its best match.
- The GTK export of dotshell (`~/.config/gtk-4.0/gtk.css`) is not used; it only makes GTK apps match.

## Dependencies

`serde_json` 1.0.157, with its dependencies `itoa` 1.0.19 and `zmij` 1.0.23 (provenance checked 2026-12-28: crates.io, repositories `serde-rs/json`, `dtolnay/itoa`, `dtolnay/zmij`, all owned by dtolnay).
