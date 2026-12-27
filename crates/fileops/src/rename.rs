//! Rename in one folder, never over an existing name.

use std::{
    io,
    path::{Path, PathBuf},
};

use rustix::fs::{CWD, RenameFlags, renameat_with};

/// Renames `path` to `new_name` in the same folder with `renameat2` `RENAME_NOREPLACE`: a present
/// target gives `AlreadyExists`. No fallback when the filesystem lacks `RENAME_NOREPLACE`: a
/// check-then-rename could overwrite a file.
pub fn rename(path: &Path, new_name: &str) -> io::Result<PathBuf> {
    if matches!(new_name, "" | "." | "..") || new_name.contains(['/', '\0']) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid file name",
        ));
    }
    let new_path = path.parent().unwrap_or(Path::new("")).join(new_name);
    renameat_with(CWD, path, CWD, &new_path, RenameFlags::NOREPLACE)?;
    Ok(new_path)
}

#[cfg(test)]
mod tests {
    use std::{fs, io::ErrorKind};

    use super::rename;
    use crate::test_util::TempDir;

    #[test]
    fn rename_moves_file() {
        let dir = TempDir::new("rename-moves");
        let a = dir.0.join("a");
        fs::write(&a, "old").unwrap();
        assert_eq!(rename(&a, "b").unwrap(), dir.0.join("b"));
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(dir.0.join("b")).unwrap(), "old");
    }

    #[test]
    fn rename_keeps_existing_target() {
        let dir = TempDir::new("rename-keeps");
        let (a, b) = (dir.0.join("a"), dir.0.join("b"));
        fs::write(&a, "old").unwrap();
        fs::write(&b, "keep").unwrap();
        assert_eq!(
            rename(&a, "b").unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&a).unwrap(), "old");
        assert_eq!(fs::read_to_string(&b).unwrap(), "keep");
    }

    #[test]
    fn rename_rejects_bad_names() {
        let dir = TempDir::new("rename-rejects");
        let a = dir.0.join("a");
        fs::write(&a, "old").unwrap();
        for name in ["", ".", "..", "x/y", "x\0y"] {
            assert_eq!(
                rename(&a, name).unwrap_err().kind(),
                ErrorKind::InvalidInput
            );
        }
        assert_eq!(fs::read_to_string(&a).unwrap(), "old");
    }
}
