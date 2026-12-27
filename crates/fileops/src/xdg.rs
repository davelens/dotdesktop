//! XDG Base Directory data, config and state folders, `$XDG_CURRENT_DESKTOP`, and Icon Theme
//! spec base folders.

use std::path::PathBuf;

/// `$XDG_DATA_HOME` (else `$HOME/.local/share`), then `$XDG_DATA_DIRS`; relative values are ignored.
pub fn data_dirs(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let data_home = data_home(&env);
    let dirs = env("XDG_DATA_DIRS")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    data_home
        .into_iter()
        .chain(
            dirs.split(':')
                .filter(|d| d.starts_with('/'))
                .map(PathBuf::from),
        )
        .collect()
}

/// `$XDG_CONFIG_HOME` (else `$HOME/.config`), then `$XDG_CONFIG_DIRS` (else `/etc/xdg`); relative
/// values are ignored.
pub fn config_dirs(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let home = env("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    let config_home = env("XDG_CONFIG_HOME")
        .filter(|v| v.starts_with('/'))
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".config")));
    let dirs = env("XDG_CONFIG_DIRS")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/etc/xdg".into());
    config_home
        .into_iter()
        .chain(
            dirs.split(':')
                .filter(|d| d.starts_with('/'))
                .map(PathBuf::from),
        )
        .collect()
}

/// `$XDG_DATA_HOME` (else `$HOME/.local/share`); a relative value is ignored.
pub fn data_home(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("XDG_DATA_HOME")
        .filter(|v| v.starts_with('/'))
        .map(PathBuf::from)
        .or_else(|| {
            env("HOME")
                .filter(|h| !h.is_empty())
                .map(|h| PathBuf::from(h).join(".local/share"))
        })
}

/// `$XDG_STATE_HOME` (else `$HOME/.local/state`); a relative value is ignored.
pub fn state_home(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("XDG_STATE_HOME")
        .filter(|v| v.starts_with('/'))
        .map(PathBuf::from)
        .or_else(|| {
            env("HOME")
                .filter(|h| !h.is_empty())
                .map(|h| PathBuf::from(h).join(".local/state"))
        })
}

/// `$XDG_CURRENT_DESKTOP` names, ASCII-lowercased, in order.
pub fn current_desktops(env: impl Fn(&str) -> Option<String>) -> Vec<String> {
    env("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// `$HOME/.icons`, then `<data dir>/icons` for each data folder, then `/usr/share/pixmaps`.
pub fn icon_dirs(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let home = env("HOME").filter(|h| !h.is_empty());
    home.map(|h| PathBuf::from(h).join(".icons"))
        .into_iter()
        .chain(data_dirs(env).into_iter().map(|d| d.join("icons")))
        .chain([PathBuf::from("/usr/share/pixmaps")])
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn env(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |key| vars.get(key).cloned()
    }

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn defaults_with_home_only() {
        let e = env(&[("HOME", "/home/u")]);
        assert_eq!(
            data_dirs(&e),
            paths(&["/home/u/.local/share", "/usr/local/share", "/usr/share"])
        );
        assert_eq!(
            icon_dirs(&e),
            paths(&[
                "/home/u/.icons",
                "/home/u/.local/share/icons",
                "/usr/local/share/icons",
                "/usr/share/icons",
                "/usr/share/pixmaps",
            ])
        );
    }

    #[test]
    fn set_values_relative_ignored() {
        let e = env(&[
            ("HOME", "/home/u"),
            ("XDG_DATA_HOME", "/data"),
            ("XDG_DATA_DIRS", "/a:rel/b:/c"),
        ]);
        assert_eq!(data_dirs(&e), paths(&["/data", "/a", "/c"]));
        let e = env(&[("HOME", "/home/u"), ("XDG_DATA_HOME", "rel")]);
        assert_eq!(data_dirs(&e)[0], PathBuf::from("/home/u/.local/share"));
    }

    #[test]
    fn config_dirs_and_desktops() {
        let e = env(&[("HOME", "/home/u")]);
        assert_eq!(config_dirs(&e), paths(&["/home/u/.config", "/etc/xdg"]));
        assert!(current_desktops(&e).is_empty());
        let e = env(&[
            ("HOME", "/home/u"),
            ("XDG_CONFIG_HOME", "/cfg"),
            ("XDG_CONFIG_DIRS", "/a:rel:/b"),
            ("XDG_CURRENT_DESKTOP", "sway:wlroots"),
        ]);
        assert_eq!(config_dirs(&e), paths(&["/cfg", "/a", "/b"]));
        assert_eq!(current_desktops(&e), ["sway", "wlroots"]);
        let e = env(&[
            ("HOME", "/home/u"),
            ("XDG_CONFIG_HOME", "rel"),
            ("XDG_CURRENT_DESKTOP", "GNOME::Classic"),
        ]);
        assert_eq!(config_dirs(&e)[0], PathBuf::from("/home/u/.config"));
        assert_eq!(current_desktops(&e), ["gnome", "classic"]);
    }

    #[test]
    fn state_home_dirs() {
        let st = |vars: &[(&str, &str)]| state_home(env(vars));
        assert_eq!(
            st(&[("HOME", "/home/u")]),
            Some("/home/u/.local/state".into())
        );
        assert_eq!(
            st(&[("HOME", "/home/u"), ("XDG_STATE_HOME", "/st")]),
            Some("/st".into())
        );
        assert_eq!(
            st(&[("HOME", "/home/u"), ("XDG_STATE_HOME", "rel")]),
            Some("/home/u/.local/state".into())
        );
        assert_eq!(st(&[("XDG_STATE_HOME", "/st")]), Some("/st".into()));
        assert_eq!(st(&[]), None);
        assert_eq!(st(&[("HOME", "")]), None);
    }

    #[test]
    fn data_home_dirs() {
        let dh = |vars: &[(&str, &str)]| data_home(env(vars));
        assert_eq!(
            dh(&[("HOME", "/home/u")]),
            Some("/home/u/.local/share".into())
        );
        assert_eq!(
            dh(&[("HOME", "/home/u"), ("XDG_DATA_HOME", "/d")]),
            Some("/d".into())
        );
        assert_eq!(
            dh(&[("HOME", "/home/u"), ("XDG_DATA_HOME", "rel")]),
            Some("/home/u/.local/share".into())
        );
        assert_eq!(dh(&[("XDG_DATA_HOME", "/d")]), Some("/d".into()));
        assert_eq!(dh(&[]), None);
        assert_eq!(dh(&[("HOME", "")]), None);
    }

    #[test]
    fn without_home() {
        let e = env(&[("XDG_DATA_DIRS", "/a")]);
        assert_eq!(data_dirs(&e), paths(&["/a"]));
        assert_eq!(icon_dirs(&e), paths(&["/a/icons", "/usr/share/pixmaps"]));
    }
}
