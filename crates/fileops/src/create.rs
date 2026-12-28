//! New entries in a folder under a free name: `New Folder`, `New Folder 2`, …

use std::{
    fs::{self, OpenOptions},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

/// Makes an empty folder `New Folder` (or `New Folder <n>`) in `dir`.
pub fn create_folder(dir: &Path) -> io::Result<PathBuf> {
    create(dir, "New Folder", "", |path| fs::create_dir(path))
}

/// Makes an empty file `New Text File.txt` (or `New Text File <n>.txt`) in `dir`; the extension
/// gives it the `text/plain` MIME type.
pub fn create_text_file(dir: &Path) -> io::Result<PathBuf> {
    create(dir, "New Text File", ".txt", |path| {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map(drop)
    })
}

/// The first name that `make` can create without replacing anything (`make` fails with
/// `AlreadyExists` on a present name, so no check-then-create race).
fn create(
    dir: &Path,
    stem: &str,
    ext: &str,
    make: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    for n in 1..=1000 {
        let path = match n {
            1 => dir.join(format!("{stem}{ext}")),
            n => dir.join(format!("{stem} {n}{ext}")),
        };
        match make(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(ErrorKind::AlreadyExists, "no free name"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{create_folder, create_text_file};
    use crate::test_util::TempDir;

    #[test]
    fn folder_names_count_up() {
        let tmp = TempDir::new("create_folder");
        assert_eq!(create_folder(&tmp.0).unwrap(), tmp.0.join("New Folder"));
        assert!(tmp.0.join("New Folder").is_dir());
        // A file with the name also takes it.
        fs::write(tmp.0.join("New Folder 2"), "x").unwrap();
        assert_eq!(create_folder(&tmp.0).unwrap(), tmp.0.join("New Folder 3"));
        assert_eq!(fs::read(tmp.0.join("New Folder 2")).unwrap(), b"x");
    }

    #[test]
    fn text_file_empty_and_never_replaced() {
        let tmp = TempDir::new("create_text");
        fs::write(tmp.0.join("New Text File.txt"), "keep").unwrap();
        let path = create_text_file(&tmp.0).unwrap();
        assert_eq!(path, tmp.0.join("New Text File 2.txt"));
        assert_eq!(fs::read(&path).unwrap(), b"");
        assert_eq!(fs::read(tmp.0.join("New Text File.txt")).unwrap(), b"keep");
    }

    #[test]
    fn missing_folder_is_err() {
        let tmp = TempDir::new("create_missing");
        assert!(create_folder(&tmp.0.join("missing")).is_err());
        assert!(create_text_file(&tmp.0.join("missing")).is_err());
    }
}
