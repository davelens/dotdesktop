//! Copy and move into a folder, never over an existing name.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    io::Errno,
};

/// `dir` plus the file name of `src`.
fn target(src: &Path, dir: &Path) -> io::Result<PathBuf> {
    let name = src
        .file_name()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "no file name"))?;
    Ok(dir.join(name))
}

/// Copies `src` (a file, a folder tree or a symlink itself) into `dir` under its own name; a
/// present name gives `AlreadyExists`. Keeps content and permission bits only. The first error
/// stops a folder copy and leaves the partial target.
pub fn copy_into(src: &Path, dir: &Path) -> io::Result<PathBuf> {
    let target = target(src, dir)?;
    if fs::symlink_metadata(src)?.is_dir() && dir.canonicalize()?.starts_with(src.canonicalize()?) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "cannot copy a folder into itself",
        ));
    }
    copy(src, &target)?;
    Ok(target)
}

fn copy(src: &Path, target: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    let kind = meta.file_type();
    if kind.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(src)?, target)
    } else if kind.is_dir() {
        fs::create_dir(target)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy(&entry.path(), &target.join(entry.file_name()))?;
        }
        // After the children: a read-only source folder must not block them.
        fs::set_permissions(target, meta.permissions())
    } else if kind.is_file() {
        let mut from = File::open(src)?;
        let mut to = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)?;
        let copied =
            io::copy(&mut from, &mut to).and_then(|_| to.set_permissions(meta.permissions()));
        if copied.is_err() {
            let _ = fs::remove_file(target);
        }
        copied
    } else {
        Err(io::Error::new(
            ErrorKind::Unsupported,
            "not a file, folder or symlink",
        ))
    }
}

/// Moves `src` into `dir` under its own name with `renameat2` `RENAME_NOREPLACE`; across
/// filesystems it copies, then removes the source after the full copy succeeded.
pub fn move_into(src: &Path, dir: &Path) -> io::Result<PathBuf> {
    let target = target(src, dir)?;
    if fs::symlink_metadata(src)?.is_dir() && dir.canonicalize()?.starts_with(src.canonicalize()?) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "cannot move a folder into itself",
        ));
    }
    match renameat_with(CWD, src, CWD, &target, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(target),
        Err(Errno::XDEV) => move_by_copy(src, dir),
        Err(e) => Err(e.into()),
    }
}

/// Moves `src` to the exact path `target` (another folder, another name, or both) with
/// `renameat2` `RENAME_NOREPLACE`: a present target gives `AlreadyExists`. Across filesystems it
/// copies, then removes the source after the full copy succeeded.
pub fn move_to(src: &Path, target: &Path) -> io::Result<()> {
    match renameat_with(CWD, src, CWD, target, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(Errno::XDEV) => {
            copy(src, target)?;
            match fs::symlink_metadata(src)?.is_dir() {
                true => fs::remove_dir_all(src),
                false => fs::remove_file(src),
            }
        }
        Err(e) => Err(e.into()),
    }
}

/// Whether a drop of `uris` into `dir` is a rename: every URI is a local file on the filesystem
/// of `dir`. The default action of a drop is then move, else copy. Empty, a non-`file` URI or a
/// missing path: false. A symlink counts where it is, not where it points.
pub fn same_filesystem(uris: &[String], dir: &Path) -> bool {
    let Ok(dev) = fs::metadata(dir).map(|m| m.dev()) else {
        return false;
    };
    !uris.is_empty()
        && uris.iter().all(|uri| {
            crate::file_path(uri)
                .and_then(|path| fs::symlink_metadata(path).ok())
                .is_some_and(|m| m.dev() == dev)
        })
}

fn move_by_copy(src: &Path, dir: &Path) -> io::Result<PathBuf> {
    let target = copy_into(src, dir)?;
    match fs::symlink_metadata(src)?.is_dir() {
        true => fs::remove_dir_all(src)?,
        false => fs::remove_file(src)?,
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::ErrorKind,
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
    };

    use super::{copy_into, move_by_copy, move_into, move_to, same_filesystem};
    use crate::{test_util::TempDir, uri::file_uri};

    #[test]
    fn copy_file_into() {
        let tmp = TempDir::new("copy-file");
        let (src, dir) = (tmp.0.join("a.txt"), tmp.0.join("dir"));
        fs::write(&src, "one").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o640)).unwrap();
        fs::create_dir(&dir).unwrap();
        let target = copy_into(&src, &dir).unwrap();
        assert_eq!(target, dir.join("a.txt"));
        assert_eq!(fs::read_to_string(&target).unwrap(), "one");
        let mode = fs::metadata(&target).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
        assert_eq!(fs::read_to_string(&src).unwrap(), "one");
    }

    /// `root/tree` with `file.txt`, `sub/inner.txt` and `link -> file.txt`.
    fn make_tree(root: &std::path::Path) -> std::path::PathBuf {
        let tree = root.join("tree");
        fs::create_dir_all(tree.join("sub")).unwrap();
        fs::write(tree.join("file.txt"), "file").unwrap();
        fs::write(tree.join("sub/inner.txt"), "inner").unwrap();
        symlink("file.txt", tree.join("link")).unwrap();
        tree
    }

    fn assert_tree(tree: &std::path::Path) {
        assert_eq!(fs::read_to_string(tree.join("file.txt")).unwrap(), "file");
        assert_eq!(
            fs::read_to_string(tree.join("sub/inner.txt")).unwrap(),
            "inner"
        );
        let link = tree.join("link");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(
            fs::read_link(&link).unwrap(),
            std::path::Path::new("file.txt")
        );
    }

    #[test]
    fn copy_folder_into() {
        let tmp = TempDir::new("copy-folder");
        let src = make_tree(&tmp.0);
        let dir = tmp.0.join("dir");
        fs::create_dir(&dir).unwrap();
        let target = copy_into(&src, &dir).unwrap();
        assert_eq!(target, dir.join("tree"));
        assert_tree(&target);
        assert_tree(&src);
    }

    #[test]
    fn copy_keeps_existing_target() {
        let tmp = TempDir::new("copy-keeps");
        let (src, dir) = (tmp.0.join("a"), tmp.0.join("dir"));
        fs::write(&src, "new").unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a"), "keep").unwrap();
        assert_eq!(
            copy_into(&src, &dir).unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "keep");
    }

    #[test]
    fn copy_into_itself_rejected() {
        let tmp = TempDir::new("copy-itself");
        let d = tmp.0.join("d");
        fs::create_dir_all(d.join("sub")).unwrap();
        assert_eq!(
            copy_into(&d, &d.join("sub")).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        assert!(!d.join("sub/d").exists());
    }

    #[test]
    fn move_into_itself_rejected() {
        let tmp = TempDir::new("move-itself");
        let d = tmp.0.join("d");
        fs::create_dir_all(d.join("sub")).unwrap();
        let err = move_into(&d, &d).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
        assert_eq!(err.to_string(), "cannot move a folder into itself");
        assert!(d.join("sub").is_dir());
    }

    #[test]
    fn same_filesystem_in_one_folder() {
        let tmp = TempDir::new("same-fs");
        let (a, dir) = (tmp.0.join("a"), tmp.0.join("dir"));
        fs::write(&a, "a").unwrap();
        fs::create_dir(&dir).unwrap();
        symlink("/proc", tmp.0.join("link")).unwrap();
        let uris = [file_uri(&a), file_uri(&dir), file_uri(&tmp.0.join("link"))];
        assert!(same_filesystem(&uris, &dir));
    }

    #[test]
    fn same_filesystem_false_cases() {
        let tmp = TempDir::new("same-fs-false");
        let a = tmp.0.join("a");
        fs::write(&a, "a").unwrap();
        // Another filesystem: /proc is never the temporary folder's; only its metadata is read.
        assert!(!same_filesystem(&[file_uri(&a)], Path::new("/proc")));
        assert!(!same_filesystem(
            &[file_uri(&a), "http://localhost/x".into()],
            &tmp.0
        ));
        assert!(!same_filesystem(
            &[file_uri(&tmp.0.join("missing"))],
            &tmp.0
        ));
        assert!(!same_filesystem(&[file_uri(&a)], &tmp.0.join("missing")));
        assert!(!same_filesystem(&[], &tmp.0));
    }

    #[test]
    fn copy_rejects_special_file() {
        let tmp = TempDir::new("copy-special");
        let (src, dir) = (tmp.0.join("sock"), tmp.0.join("dir"));
        let _listener = std::os::unix::net::UnixListener::bind(&src).unwrap();
        fs::create_dir(&dir).unwrap();
        assert_eq!(
            copy_into(&src, &dir).unwrap_err().kind(),
            ErrorKind::Unsupported
        );
        assert!(fs::symlink_metadata(dir.join("sock")).is_err());
    }

    #[test]
    fn move_into_renames() {
        let tmp = TempDir::new("move-renames");
        let (src, dir) = (tmp.0.join("a"), tmp.0.join("dir"));
        fs::write(&src, "one").unwrap();
        fs::create_dir(&dir).unwrap();
        assert_eq!(move_into(&src, &dir).unwrap(), dir.join("a"));
        assert!(!src.exists());
        assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "one");
    }

    #[test]
    fn move_keeps_existing_target() {
        let tmp = TempDir::new("move-keeps");
        let (src, dir) = (tmp.0.join("a"), tmp.0.join("dir"));
        fs::write(&src, "new").unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a"), "keep").unwrap();
        assert_eq!(
            move_into(&src, &dir).unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&src).unwrap(), "new");
        assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "keep");
    }

    #[test]
    fn move_to_exact_path_never_over_a_name() {
        let tmp = TempDir::new("move-to");
        let (a, dir) = (tmp.0.join("a.txt"), tmp.0.join("dir"));
        fs::write(&a, "one").unwrap();
        fs::create_dir(&dir).unwrap();
        move_to(&a, &dir.join("b.txt")).unwrap();
        assert_eq!(fs::read_to_string(dir.join("b.txt")).unwrap(), "one");
        assert!(!a.exists());
        fs::write(&a, "two").unwrap();
        let err = move_to(&a, &dir.join("b.txt")).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&a).unwrap(), "two");
        assert!(move_to(&tmp.0.join("missing"), &tmp.0.join("x")).is_err());
    }

    #[test]
    fn move_by_copy_removes_source() {
        let tmp = TempDir::new("move-by-copy");
        let src = make_tree(&tmp.0);
        let dir = tmp.0.join("dir");
        fs::create_dir(&dir).unwrap();
        let target = move_by_copy(&src, &dir).unwrap();
        assert_tree(&target);
        assert!(fs::symlink_metadata(&src).is_err());
    }
}
