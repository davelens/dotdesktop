//! The desktop folder (xdg-user-dirs) and its entries.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Lossy UTF-8 file name, for display and order.
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
}

/// The `XDG_DESKTOP_DIR` value of a `user-dirs.dirs` text, with the GLib
/// `load_user_special_dirs` rules. The last valid line wins.
pub fn parse_user_dirs(text: &str, home: &Path) -> Option<PathBuf> {
    text.lines().rev().find_map(|line| parse_line(line, home))
}

fn parse_line(line: &str, home: &Path) -> Option<PathBuf> {
    let blank = [' ', '\t'];
    let rest = line
        .trim_start_matches(blank)
        .strip_prefix("XDG_DESKTOP_DIR")?;
    let rest = rest.trim_start_matches(blank).strip_prefix('=')?;
    let mut chars = rest.trim_start_matches(blank).strip_prefix('"')?.chars();
    let mut value = String::new();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => value.push(chars.next()?),
            c => value.push(c),
        }
    }
    match value.strip_prefix("$HOME") {
        Some("") => Some(home.to_path_buf()),
        Some(sub) => Some(home.join(sub.trim_start_matches('/'))),
        None if value.starts_with('/') => Some(value.into()),
        None => None,
    }
}

/// The desktop folder from `user-dirs.dirs`, else `$HOME/Desktop`; `None` without `HOME`.
pub fn desktop_dir(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let home = PathBuf::from(env("HOME").filter(|h| !h.is_empty())?);
    // The XDG Base Directory spec ignores relative values.
    let config = env("XDG_CONFIG_HOME")
        .filter(|v| v.starts_with('/'))
        .map_or_else(|| home.join(".config"), PathBuf::from);
    fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|text| parse_user_dirs(&text, &home))
        .or_else(|| Some(home.join("Desktop")))
}

/// Visible entries of `dir`, ordered case-insensitively by name, then by raw name bytes.
pub fn list(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for dir_entry in fs::read_dir(dir)? {
        let dir_entry = match dir_entry {
            Ok(dir_entry) => dir_entry,
            Err(e) => {
                eprintln!("warning: desktop entry: {e}");
                continue;
            }
        };
        let name = dir_entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = dir_entry.path();
        // `metadata` follows symlinks; a broken symlink is a file.
        let kind = match fs::metadata(&path) {
            Ok(meta) if meta.is_dir() => Kind::Folder,
            _ => Kind::File,
        };
        entries.push(Entry { name, path, kind });
    }
    entries.sort_by_cached_key(|e| {
        (
            e.name.to_lowercase(),
            e.path.file_name().map(ToOwned::to_owned),
        )
    });
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, os::unix::fs::symlink};

    use super::*;

    /// A temporary directory removed on drop; never the real home.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(test: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!("fileops-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn parse(text: &str) -> Option<PathBuf> {
        parse_user_dirs(text, Path::new("/home/u"))
    }

    #[test]
    fn user_dirs_home_relative() {
        assert_eq!(
            parse("XDG_DESKTOP_DIR=\"$HOME/Desktop\"\n"),
            Some("/home/u/Desktop".into())
        );
    }

    #[test]
    fn user_dirs_home_alone() {
        assert_eq!(parse("XDG_DESKTOP_DIR=\"$HOME\""), Some("/home/u".into()));
    }

    #[test]
    fn user_dirs_absolute() {
        assert_eq!(
            parse("XDG_DESKTOP_DIR=\"/srv/desk\""),
            Some("/srv/desk".into())
        );
    }

    #[test]
    fn user_dirs_relative_value_ignored() {
        assert_eq!(parse("XDG_DESKTOP_DIR=\"Desktop\""), None);
    }

    #[test]
    fn user_dirs_comment_ignored() {
        assert_eq!(
            parse("# XDG_DESKTOP_DIR=\"/a\"\n#XDG_DESKTOP_DIR=\"/b\""),
            None
        );
    }

    #[test]
    fn user_dirs_escaped_quote() {
        assert_eq!(
            parse(r#"XDG_DESKTOP_DIR="$HOME/my \"desk\"""#),
            Some("/home/u/my \"desk\"".into())
        );
    }

    #[test]
    fn user_dirs_leading_blanks() {
        assert_eq!(
            parse(" \tXDG_DESKTOP_DIR=\"$HOME/D\""),
            Some("/home/u/D".into())
        );
    }

    #[test]
    fn user_dirs_no_key() {
        assert_eq!(parse("XDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\n"), None);
    }

    #[test]
    fn user_dirs_last_line_wins() {
        assert_eq!(
            parse("XDG_DESKTOP_DIR=\"/a\"\nXDG_DESKTOP_DIR=\"/b\"\n"),
            Some("/b".into())
        );
    }

    fn env(vars: &[(&str, &Path)]) -> impl Fn(&str) -> Option<String> {
        let vars: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap().to_string()))
            .collect();
        move |key| vars.get(key).cloned()
    }

    #[test]
    fn desktop_dir_from_xdg_config_home() {
        let tmp = TempDir::new("desktop_dir_from_xdg_config_home");
        let config = tmp.0.join("config");
        fs::create_dir(&config).unwrap();
        fs::write(
            config.join("user-dirs.dirs"),
            "XDG_DESKTOP_DIR=\"$HOME/Bureau\"\n",
        )
        .unwrap();
        let home = tmp.0.join("home");
        assert_eq!(
            desktop_dir(env(&[("HOME", &home), ("XDG_CONFIG_HOME", &config)])),
            Some(home.join("Bureau"))
        );
    }

    #[test]
    fn desktop_dir_without_file() {
        let tmp = TempDir::new("desktop_dir_without_file");
        assert_eq!(
            desktop_dir(env(&[("HOME", &tmp.0)])),
            Some(tmp.0.join("Desktop"))
        );
    }

    #[test]
    fn desktop_dir_without_home() {
        assert_eq!(desktop_dir(env(&[])), None);
    }

    #[test]
    fn list_skips_dotfiles_and_orders_case_insensitively() {
        let tmp = TempDir::new("list_order");
        let dir = &tmp.0;
        fs::write(dir.join("icon file.txt"), "").unwrap();
        fs::write(dir.join("b.txt"), "").unwrap();
        fs::write(dir.join(".hidden"), "").unwrap();
        fs::create_dir(dir.join("Folder")).unwrap();
        let names: Vec<String> = list(dir).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["b.txt", "Folder", "icon file.txt"]);
    }

    #[test]
    fn list_kinds() {
        let tmp = TempDir::new("list_kinds");
        let dir = &tmp.0;
        fs::create_dir(dir.join("a")).unwrap();
        fs::write(dir.join("b"), "").unwrap();
        symlink(dir.join("a"), dir.join("c")).unwrap();
        symlink(dir.join("missing"), dir.join("d")).unwrap();
        let kinds: Vec<(String, Kind)> = list(dir)
            .unwrap()
            .into_iter()
            .map(|e| (e.name, e.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                ("a".into(), Kind::Folder),
                ("b".into(), Kind::File),
                ("c".into(), Kind::Folder),
                ("d".into(), Kind::File),
            ]
        );
        assert_eq!(list(dir).unwrap()[0].path, dir.join("a"));
    }

    #[test]
    fn list_missing_dir_is_err() {
        let tmp = TempDir::new("list_missing");
        assert!(list(&tmp.0.join("nope")).is_err());
    }
}
