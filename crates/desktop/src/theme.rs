//! The dotshell theme: colors for the context menu and the selection highlight, and the font
//! family. Read as `dshell` reads it (dotshell ADR 0003: its state files are the interface):
//! `$XDG_DATA_HOME/dotshell-rs/general.json` `.theme` names the theme (default `catppuccin-mocha`),
//! and `$XDG_DATA_HOME/dotshell-rs/themes/<name>.json` (user) wins over
//! `$XDG_CONFIG_HOME/dotshell-rs/themes/<name>.json` (a linked checkout) and the package's
//! `/usr/share/dotshell/themes/<name>.json`. Without dotshell: the built-in look.
// shortcut: dotshell's file layout is the contract; replace `load` when a central theme source exists

use std::{fs, io::ErrorKind, path::PathBuf};

use serde_json::Value;

/// Colors are non-premultiplied 0xAARRGGBB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub menu_bg: u32,
    pub menu_border: u32,
    pub menu_text: u32,
    pub menu_hover: u32,
    pub accent: u32,
    /// `fontFamily`; `None`: fontconfig's `sans-serif`.
    pub font_family: Option<String>,
}

impl Default for Theme {
    /// The built-in look: a light menu and the Adwaita accent #3584e4.
    fn default() -> Theme {
        Theme {
            menu_bg: 0xFFFF_FFFF,
            menu_border: 0xFFC0_BFBC,
            menu_text: 0xFF00_0000,
            // The accent at alpha 0x80 over white, as the selection highlight looks on the menu.
            menu_hover: 0xFF99_C1F1,
            accent: 0xFF35_84E4,
            font_family: None,
        }
    }
}

impl Theme {
    /// The colour folder icons take (`raster::tint`): the theme's accent; `None` with the
    /// built-in accent, so the icon theme's own folders stay.
    pub fn folder_tint(&self) -> Option<u32> {
        (self.accent != Theme::default().accent).then_some(self.accent)
    }

    /// The selection highlight: the accent at alpha 0x80, premultiplied ARGB.
    pub fn highlight(&self) -> u32 {
        let [_, r, g, b] = self.accent.to_be_bytes();
        let pm = |c: u8| (u32::from(c) * 0x80 / 0xFF) as u8;
        u32::from_be_bytes([0x80, pm(r), pm(g), pm(b)])
    }
}

/// The themes that the dotshell package installs.
const PACKAGED: &str = "/usr/share/dotshell/themes";

/// The active dotshell theme; the built-in look without dotshell, and with a warning when its
/// files are broken.
pub fn load(env: impl Fn(&str) -> Option<String>) -> Theme {
    let Some(data) = fileops::data_home(&env) else {
        return Theme::default();
    };
    let general = data.join("dotshell-rs/general.json");
    let name = match fs::read(&general) {
        Ok(bytes) => match theme_name(&bytes) {
            Ok(name) => name,
            Err(e) => return warn(&format!("{}: {e}", general.display())),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => return Theme::default(),
        Err(e) => return warn(&format!("{}: {e}", general.display())),
    };
    let config = fileops::config_dirs(&env).into_iter().next();
    for path in candidates(&name, &data, config) {
        match fs::read(&path) {
            Ok(bytes) => {
                return match parse(&bytes) {
                    Ok(theme) => {
                        println!("theme name={name} path={}", path.display());
                        theme
                    }
                    Err(e) => warn(&format!("{}: {e}", path.display())),
                };
            }
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return warn(&format!("{}: {e}", path.display())),
        }
    }
    warn(&format!("{name} not found"))
}

/// The folders whose changes can change the theme: dotshell's data folder (`general.json`, written
/// by the shell for `dshell theme set`) and the theme folders.
pub fn watch_dirs(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let data = fileops::data_home(&env).map(|d| d.join("dotshell-rs"));
    let config = fileops::config_dirs(&env).into_iter().next();
    (data.iter().flat_map(|d| [d.clone(), d.join("themes")]))
        .chain(config.map(|c| c.join("dotshell-rs/themes")))
        .chain([PACKAGED.into()])
        .collect()
}

fn warn(message: &str) -> Theme {
    eprintln!("warning: theme {message}");
    Theme::default()
}

/// `.theme` of dotshell's `general.json`; `dshell`'s default without one. A name that is not a
/// plain file name is an error.
fn theme_name(general: &[u8]) -> Result<String, String> {
    let json: Value = serde_json::from_slice(general).map_err(|e| e.to_string())?;
    let name = json
        .get("theme")
        .and_then(Value::as_str)
        .unwrap_or("catppuccin-mocha");
    if name.is_empty() || name.starts_with('.') || name.contains('/') {
        return Err(format!("bad theme name '{name}'"));
    }
    Ok(name.to_string())
}

/// The theme files in lookup order: the user override, a linked checkout, the package.
fn candidates(
    name: &str,
    data_home: &std::path::Path,
    config_home: Option<PathBuf>,
) -> Vec<PathBuf> {
    let file = format!("dotshell-rs/themes/{name}.json");
    std::iter::once(data_home.join(&file))
        .chain(config_home.map(|c| c.join(&file)))
        .chain([PathBuf::from(format!("{PACKAGED}/{name}.json"))])
        .collect()
}

/// A dotshell theme file: a flat JSON map of color tokens (`#rrggbb`, or Qt's `#aarrggbb`).
fn parse(bytes: &[u8]) -> Result<Theme, String> {
    let json: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let color = |key: &str| {
        let value = json.get(key).and_then(Value::as_str);
        value
            .and_then(parse_color)
            .ok_or_else(|| format!("{key}: not a color: {}", value.unwrap_or("missing")))
    };
    let font_family = (json.get("fontFamily").and_then(Value::as_str))
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(String::from);
    Ok(Theme {
        menu_bg: color("bgBase")?,
        menu_border: color("bgBorder")?,
        menu_text: color("textPrimary")?,
        menu_hover: color("bgCardHover")?,
        accent: color("accent")?,
        font_family,
    })
}

fn parse_color(s: &str) -> Option<u32> {
    let hex = s.strip_prefix('#')?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(0xFF00_0000 | value),
        8 => Some(value),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Theme, candidates, parse, parse_color, theme_name, watch_dirs};

    const MOCHA: &str = r##"{
      "name": "Catppuccin Mocha",
      "_catppuccin": { "bgBase": "base" },
      "bgBase": "#1e1e2e", "bgBorder": "#585b70", "bgCardHover": "#45475a",
      "textPrimary": "#cdd6f4", "accent": "#89b4fa", "overlay": "#80000000"
    }"##;

    #[test]
    fn parse_dotshell_theme() {
        let theme = parse(MOCHA.as_bytes()).unwrap();
        assert_eq!(
            theme,
            Theme {
                menu_bg: 0xFF1E_1E2E,
                menu_border: 0xFF58_5B70,
                menu_text: 0xFFCD_D6F4,
                menu_hover: 0xFF45_475A,
                accent: 0xFF89_B4FA,
                font_family: None,
            }
        );
        let with_font = MOCHA.replace("\"name\"", "\"fontFamily\": \" Inter \", \"name\"");
        assert_eq!(
            parse(with_font.as_bytes()).unwrap().font_family.as_deref(),
            Some("Inter")
        );
    }

    #[test]
    fn parse_errors_name_the_token() {
        let missing = MOCHA.replace("\"accent\": \"#89b4fa\",", "");
        assert_eq!(
            parse(missing.as_bytes()).unwrap_err(),
            "accent: not a color: missing"
        );
        let bad = MOCHA.replace("#45475a", "blue");
        assert_eq!(
            parse(bad.as_bytes()).unwrap_err(),
            "bgCardHover: not a color: blue"
        );
        assert!(parse(b"not json").is_err());
    }

    #[test]
    fn colors_rgb_and_qt_argb() {
        assert_eq!(parse_color("#89b4fa"), Some(0xFF89_B4FA));
        assert_eq!(parse_color("#80000000"), Some(0x8000_0000));
        assert_eq!(parse_color("89b4fa"), None);
        assert_eq!(parse_color("#fff"), None);
        assert_eq!(parse_color("#zzzzzz"), None);
    }

    #[test]
    fn highlight_is_accent_at_half_alpha() {
        assert_eq!(Theme::default().highlight(), 0x801A_4272);
        let mocha = parse(MOCHA.as_bytes()).unwrap();
        assert_eq!(mocha.highlight(), 0x8044_5A7D);
    }

    #[test]
    fn folder_tint_only_with_a_theme_accent() {
        assert_eq!(Theme::default().folder_tint(), None);
        assert_eq!(
            parse(MOCHA.as_bytes()).unwrap().folder_tint(),
            Some(0xFF89_B4FA)
        );
    }

    #[test]
    fn theme_name_from_general_json() {
        assert_eq!(theme_name(br#"{"theme": "nord"}"#).unwrap(), "nord");
        assert_eq!(theme_name(b"{}").unwrap(), "catppuccin-mocha");
        assert!(theme_name(br#"{"theme": "../x"}"#).is_err());
        assert!(theme_name(br#"{"theme": ".hidden"}"#).is_err());
        assert!(theme_name(b"[").is_err());
    }

    #[test]
    fn watched_folders() {
        let env = |key: &str| (key == "HOME").then(|| "/h".to_string());
        assert_eq!(
            watch_dirs(env),
            [
                PathBuf::from("/h/.local/share/dotshell-rs"),
                PathBuf::from("/h/.local/share/dotshell-rs/themes"),
                PathBuf::from("/h/.config/dotshell-rs/themes"),
                PathBuf::from("/usr/share/dotshell/themes")
            ]
        );
    }

    #[test]
    fn user_theme_before_bundled() {
        let data = Path::new("/d");
        assert_eq!(
            candidates("nord", data, Some(PathBuf::from("/c"))),
            [
                PathBuf::from("/d/dotshell-rs/themes/nord.json"),
                PathBuf::from("/c/dotshell-rs/themes/nord.json"),
                PathBuf::from("/usr/share/dotshell/themes/nord.json")
            ]
        );
        assert_eq!(candidates("nord", data, None).len(), 2);
    }
}
