//! Icon Theme spec lookup, at scale 1, without `icon-theme.cache`.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum DirType {
    Fixed,
    Scalable,
    Threshold,
}

#[derive(Debug)]
struct Dir {
    path: String,
    size: u32,
    kind: DirType,
    min: u32,
    max: u32,
    threshold: u32,
}

impl Dir {
    /// The spec's `DirectoryMatchesSize`.
    fn matches(&self, size: u32) -> bool {
        match self.kind {
            DirType::Fixed => self.size == size,
            DirType::Scalable => (self.min..=self.max).contains(&size),
            DirType::Threshold => (self.size.saturating_sub(self.threshold)
                ..=self.size + self.threshold)
                .contains(&size),
        }
    }

    /// The spec's `DirectorySizeDistance`.
    fn distance(&self, size: u32) -> u32 {
        let (low, high) = match self.kind {
            DirType::Fixed => return self.size.abs_diff(size),
            DirType::Scalable => (self.min, self.max),
            DirType::Threshold => (
                self.size.saturating_sub(self.threshold),
                self.size + self.threshold,
            ),
        };
        // The spec's Threshold case uses MinSize/MaxSize; the threshold bounds are what it means.
        if size < low {
            low - size
        } else {
            size.saturating_sub(high)
        }
    }
}

struct Theme {
    name: String,
    dirs: Vec<Dir>,
}

pub struct IconTheme {
    base_dirs: Vec<PathBuf>,
    /// The theme, its parents depth-first, then `hicolor`; themes without `index.theme` are left out.
    chain: Vec<Theme>,
}

impl IconTheme {
    pub fn load(name: &str, base_dirs: &[PathBuf]) -> IconTheme {
        let mut chain = Vec::new();
        add_theme(name, base_dirs, &mut chain);
        add_theme("hicolor", base_dirs, &mut chain);
        IconTheme {
            base_dirs: base_dirs.to_vec(),
            chain,
        }
    }

    /// The spec's `FindBestIcon` at scale 1: themes first, then names, then `<base>/<name>.<ext>`.
    pub fn lookup(&self, names: &[String], size: u32) -> Option<PathBuf> {
        self.chain
            .iter()
            .find_map(|theme| {
                names
                    .iter()
                    .find_map(|name| self.lookup_icon(theme, name, size))
            })
            .or_else(|| {
                names
                    .iter()
                    .find_map(|name| self.find_file(Path::new(""), name))
            })
    }

    /// The spec's `LookupIcon`.
    fn lookup_icon(&self, theme: &Theme, name: &str, size: u32) -> Option<PathBuf> {
        let file = |dir: &Dir| self.find_file(&Path::new(&theme.name).join(&dir.path), name);
        if let Some(path) = theme.dirs.iter().filter(|d| d.matches(size)).find_map(file) {
            return Some(path);
        }
        let mut best: Option<(u32, PathBuf)> = None;
        for dir in &theme.dirs {
            let distance = dir.distance(size);
            if best.as_ref().is_none_or(|(d, _)| distance < *d)
                && let Some(path) = file(dir)
            {
                best = Some((distance, path));
            }
        }
        best.map(|(_, path)| path)
    }

    /// `<base>/<sub>/<name>.png|svg` in the first base folder that has it.
    fn find_file(&self, sub: &Path, name: &str) -> Option<PathBuf> {
        self.base_dirs.iter().find_map(|base| {
            ["png", "svg"]
                .iter()
                .map(|ext| base.join(sub).join(format!("{name}.{ext}")))
                .find(|path| path.is_file())
        })
    }
}

fn add_theme(name: &str, base_dirs: &[PathBuf], chain: &mut Vec<Theme>) {
    if chain.iter().any(|t| t.name == name) {
        return;
    }
    let Some(text) = base_dirs
        .iter()
        .find_map(|base| fs::read_to_string(base.join(name).join("index.theme")).ok())
    else {
        return;
    };
    let (dirs, parents) = parse_index(&text);
    chain.push(Theme {
        name: name.to_string(),
        dirs,
    });
    for parent in parents {
        add_theme(&parent, base_dirs, chain);
    }
}

/// The directories (scale 1 only) and `Inherits` of an `index.theme` text.
fn parse_index(text: &str) -> (Vec<Dir>, Vec<String>) {
    let mut sections: HashMap<&str, HashMap<&str, &str>> = HashMap::new();
    let mut current = None;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = Some(section);
        } else if let (Some(section), Some((key, value))) = (current, line.split_once('=')) {
            sections
                .entry(section)
                .or_default()
                .entry(key.trim())
                .or_insert(value.trim());
        }
    }
    let list = |key: &str| -> Vec<String> {
        sections
            .get("Icon Theme")
            .and_then(|s| s.get(key))
            .map_or_else(Vec::new, |v| {
                v.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            })
    };
    // shortcut: scale 1 only, add scaled lookup with fractional scale in M5
    let dirs = list("Directories")
        .into_iter()
        .filter_map(|path| {
            let keys = sections.get(path.as_str())?;
            let num = |key: &str| keys.get(key).and_then(|v| v.parse::<u32>().ok());
            let size = num("Size")?;
            if num("Scale").unwrap_or(1) != 1 {
                return None;
            }
            let kind = match keys.get("Type").copied() {
                Some("Fixed") => DirType::Fixed,
                Some("Scalable") => DirType::Scalable,
                _ => DirType::Threshold,
            };
            Some(Dir {
                path,
                size,
                kind,
                min: num("MinSize").unwrap_or(size),
                max: num("MaxSize").unwrap_or(size),
                threshold: num("Threshold").unwrap_or(2),
            })
        })
        .collect();
    (dirs, list("Inherits"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::TempDir;

    /// Writes `<base>/<theme>/index.theme` and empty icon files.
    fn theme(base: &Path, name: &str, index: &str, files: &[&str]) {
        fs::create_dir_all(base.join(name)).unwrap();
        fs::write(base.join(name).join("index.theme"), index).unwrap();
        for file in files {
            let path = base.join(name).join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    const SCALABLE: &str = "[Icon Theme]\nDirectories=scalable/mimetypes\n\
        [scalable/mimetypes]\nSize=128\nMinSize=8\nMaxSize=512\nType=Scalable\n";

    #[test]
    fn scalable_matches() {
        let tmp = TempDir::new("icons_scalable");
        theme(&tmp.0, "T", SCALABLE, &["scalable/mimetypes/a.svg"]);
        let t = IconTheme::load("T", std::slice::from_ref(&tmp.0));
        assert_eq!(
            t.lookup(&names(&["a"]), 64),
            Some(tmp.0.join("T/scalable/mimetypes/a.svg"))
        );
    }

    #[test]
    fn closest_fixed() {
        let tmp = TempDir::new("icons_closest");
        let index = "[Icon Theme]\nDirectories=16x16/a,48x48/a\n\
            [16x16/a]\nSize=16\nType=Fixed\n[48x48/a]\nSize=48\nType=Fixed\n";
        theme(&tmp.0, "T", index, &["16x16/a/x.png", "48x48/a/x.png"]);
        let t = IconTheme::load("T", std::slice::from_ref(&tmp.0));
        assert_eq!(
            t.lookup(&names(&["x"]), 64),
            Some(tmp.0.join("T/48x48/a/x.png"))
        );
    }

    #[test]
    fn inherits_parent() {
        let tmp = TempDir::new("icons_inherits");
        theme(&tmp.0, "T", "[Icon Theme]\nInherits=P\nDirectories=\n", &[]);
        theme(&tmp.0, "P", SCALABLE, &["scalable/mimetypes/a.svg"]);
        let t = IconTheme::load("T", std::slice::from_ref(&tmp.0));
        assert_eq!(
            t.lookup(&names(&["a"]), 64),
            Some(tmp.0.join("P/scalable/mimetypes/a.svg"))
        );
    }

    #[test]
    fn missing_theme_falls_back_to_hicolor() {
        let tmp = TempDir::new("icons_hicolor");
        theme(&tmp.0, "hicolor", SCALABLE, &["scalable/mimetypes/a.svg"]);
        let t = IconTheme::load("Missing", std::slice::from_ref(&tmp.0));
        assert_eq!(
            t.lookup(&names(&["a"]), 64),
            Some(tmp.0.join("hicolor/scalable/mimetypes/a.svg"))
        );
    }

    #[test]
    fn themes_before_names() {
        let tmp = TempDir::new("icons_order");
        let index = SCALABLE.replace("[Icon Theme]\n", "[Icon Theme]\nInherits=P\n");
        theme(&tmp.0, "T", &index, &["scalable/mimetypes/second.svg"]);
        theme(&tmp.0, "P", SCALABLE, &["scalable/mimetypes/first.svg"]);
        let t = IconTheme::load("T", std::slice::from_ref(&tmp.0));
        assert_eq!(
            t.lookup(&names(&["first", "second"]), 64),
            Some(tmp.0.join("T/scalable/mimetypes/second.svg"))
        );
    }

    #[test]
    fn pixmaps_fallback_and_none() {
        let tmp = TempDir::new("icons_fallback");
        let pixmaps = tmp.0.join("pixmaps");
        fs::create_dir_all(&pixmaps).unwrap();
        fs::write(pixmaps.join("x.png"), "").unwrap();
        let t = IconTheme::load("T", &[tmp.0.join("icons"), pixmaps.clone()]);
        assert_eq!(t.lookup(&names(&["x"]), 64), Some(pixmaps.join("x.png")));
        assert_eq!(t.lookup(&names(&["y"]), 64), None);
    }
}
