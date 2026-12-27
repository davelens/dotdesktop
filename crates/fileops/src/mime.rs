//! MIME types by file name (shared-mime-info `globs2`) and their icon names.

use std::{collections::HashMap, fs, path::PathBuf};

use crate::Kind;

const UNKNOWN: &str = "application/octet-stream";

struct Glob {
    weight: u32,
    mime: String,
    /// Lowercase unless `cs`.
    pattern: Vec<char>,
    cs: bool,
}

#[derive(Default)]
pub struct MimeDb {
    globs: Vec<Glob>,
    icons: HashMap<String, String>,
    generic_icons: HashMap<String, String>,
}

impl MimeDb {
    /// Reads `mime/globs2`, `mime/icons` and `mime/generic-icons` of each data folder; missing files are skipped.
    pub fn load(data_dirs: &[PathBuf]) -> MimeDb {
        let read = |file: &str| {
            data_dirs
                .iter()
                .filter_map(|dir| fs::read_to_string(dir.join("mime").join(file)).ok())
                .collect::<Vec<_>>()
                .join("\n")
        };
        MimeDb::from_texts(&read("globs2"), &read("icons"), &read("generic-icons"))
    }

    /// Earlier lines win ties and duplicate icon entries.
    pub fn from_texts(globs2: &str, icons: &str, generic_icons: &str) -> MimeDb {
        let globs = lines(globs2)
            .filter_map(|line| {
                let mut fields = line.split(':');
                let weight = fields.next()?.parse().ok()?;
                let mime = fields.next()?;
                // shortcut: __NOGLOBS__ ignored, honour it when a user database must hide system globs
                let glob = fields
                    .next()
                    .filter(|g| !g.is_empty() && *g != "__NOGLOBS__")?;
                let cs = fields
                    .next()
                    .is_some_and(|flags| flags.split(',').any(|f| f == "cs"));
                let pattern = match cs {
                    true => glob.chars().collect(),
                    false => glob.to_lowercase().chars().collect(),
                };
                Some(Glob {
                    weight,
                    mime: mime.to_string(),
                    pattern,
                    cs,
                })
            })
            .collect();
        MimeDb {
            globs,
            icons: icon_map(icons),
            generic_icons: icon_map(generic_icons),
        }
    }

    /// Highest weight, then longest glob, then first loaded; folders are `inode/directory`.
    pub fn mime_type(&self, name: &str, kind: Kind) -> &str {
        if kind == Kind::Folder {
            return "inode/directory";
        }
        let exact: Vec<char> = name.chars().collect();
        let lower: Vec<char> = name.to_lowercase().chars().collect();
        let mut best: Option<&Glob> = None;
        for glob in &self.globs {
            let name = if glob.cs { &exact } else { &lower };
            let better = best
                .is_none_or(|b| (glob.weight, glob.pattern.len()) > (b.weight, b.pattern.len()));
            if better && glob_match(&glob.pattern, name) {
                best = Some(glob);
            }
        }
        best.map_or(UNKNOWN, |g| &g.mime)
    }

    /// The type's icon (else `media-subtype`), then its generic icon (else `media-x-generic`).
    pub fn icon_names(&self, mime: &str) -> Vec<String> {
        let mut names = vec![
            self.icons
                .get(mime)
                .cloned()
                .unwrap_or_else(|| mime.replace('/', "-")),
        ];
        let generic = self.generic_icons.get(mime).cloned().unwrap_or_else(|| {
            let media = mime.split('/').next().unwrap_or(mime);
            format!("{media}-x-generic")
        });
        if !names.contains(&generic) {
            names.push(generic);
        }
        names
    }
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

fn icon_map(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for (mime, icon) in lines(text).filter_map(|l| l.split_once(':')) {
        map.entry(mime.to_string())
            .or_insert_with(|| icon.to_string());
    }
    map
}

/// `*`, `?` and `[...]` classes (ranges, leading `!` or `^` negates).
fn glob_match(p: &[char], s: &[char]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some('*') => (0..=s.len()).any(|i| glob_match(&p[1..], &s[i..])),
        Some('?') => !s.is_empty() && glob_match(&p[1..], &s[1..]),
        Some('[') => match (s.first(), class(&p[1..], s.first().copied())) {
            (Some(_), Some((true, used))) => glob_match(&p[1 + used..], &s[1..]),
            (_, Some(_)) => false,
            // No closing `]`: a literal `[`.
            (c, None) => c == Some(&'[') && glob_match(&p[1..], &s[1..]),
        },
        Some(c) => s.first() == Some(c) && glob_match(&p[1..], &s[1..]),
    }
}

/// Whether `c` is in the class that `p` starts (after `[`), and the length up to and with `]`.
fn class(p: &[char], c: Option<char>) -> Option<(bool, usize)> {
    let negate = matches!(p.first(), Some('!' | '^'));
    let mut i = usize::from(negate);
    let start = i;
    let mut matched = false;
    loop {
        let lo = *p.get(i)?;
        if lo == ']' && i > start {
            return Some((c.is_some() && matched != negate, i + 1));
        }
        match (p.get(i + 1), p.get(i + 2)) {
            (Some('-'), Some(&hi)) if hi != ']' => {
                matched |= c.is_some_and(|c| (lo..=hi).contains(&c));
                i += 3;
            }
            _ => {
                matched |= c == Some(lo);
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::TempDir;

    const GLOBS: &str = "# This file was automatically generated\n\
        50:text/plain:*.txt\n\
        50:text/x-gs:*.gs:cs\n\
        80:text/html:*.html\n\
        50:text/plain:*\n\
        50:application/gzip:*.gz\n\
        50:application/x-compressed-tar:*.tar.gz\n\
        60:application/x-sharedlib:*.so.[0-9]*\n\
        50:text/x-makefile:makefile\n";

    fn mime(name: &str) -> String {
        let db = MimeDb::from_texts(GLOBS, "", "");
        db.mime_type(name, Kind::File).to_string()
    }

    #[test]
    fn suffix_and_case() {
        assert_eq!(mime("b.txt"), "text/plain");
        assert_eq!(mime("B.TXT"), "text/plain");
    }

    #[test]
    fn case_sensitive_flag() {
        assert_eq!(mime("a.gs"), "text/x-gs");
        assert_ne!(mime("a.GS"), "text/x-gs");
    }

    #[test]
    fn weight_wins() {
        assert_eq!(mime("a.html"), "text/html");
    }

    #[test]
    fn longest_glob_wins() {
        assert_eq!(mime("a.tar.gz"), "application/x-compressed-tar");
        assert_eq!(mime("a.gz"), "application/gzip");
    }

    #[test]
    fn class_glob() {
        assert_eq!(mime("libx.so.1"), "application/x-sharedlib");
        assert_ne!(mime("libx.so.x"), "application/x-sharedlib");
        assert!(glob_match(&['[', '!', 'a', ']'], &['b']));
        assert!(!glob_match(&['[', '^', 'a', '-', 'c', ']'], &['b']));
        assert!(glob_match(&['[', 'a'], &['[', 'a']));
    }

    #[test]
    fn literal_name() {
        assert_eq!(mime("Makefile"), "text/x-makefile");
    }

    #[test]
    fn no_match_and_folder() {
        let db = MimeDb::from_texts("50:text/plain:*.txt\n", "", "");
        assert_eq!(db.mime_type("notes.qqq", Kind::File), UNKNOWN);
        assert_eq!(db.mime_type("a.txt", Kind::Folder), "inode/directory");
        let empty = MimeDb::from_texts("", "", "");
        assert_eq!(empty.mime_type("a.txt", Kind::File), UNKNOWN);
    }

    #[test]
    fn icon_names() {
        let db = MimeDb::from_texts(
            "",
            "application/x-foo:foo-icon\n",
            "inode/directory:folder\n",
        );
        assert_eq!(
            db.icon_names("text/plain"),
            ["text-plain", "text-x-generic"]
        );
        assert_eq!(
            db.icon_names("inode/directory"),
            ["inode-directory", "folder"]
        );
        assert_eq!(
            db.icon_names("application/x-foo"),
            ["foo-icon", "application-x-generic"]
        );
    }

    #[test]
    fn load_data_dirs() {
        let tmp = TempDir::new("mime_load");
        let dir = &tmp.0;
        fs::create_dir_all(dir.join("a/mime")).unwrap();
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(dir.join("a/mime/globs2"), "50:text/plain:*.txt\n").unwrap();
        let db = MimeDb::load(&[dir.join("a")]);
        let empty = MimeDb::load(&[dir.join("b")]);
        assert_eq!(db.mime_type("a.txt", Kind::File), "text/plain");
        assert_eq!(empty.mime_type("a.txt", Kind::File), UNKNOWN);
    }
}
