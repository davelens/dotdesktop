//! Move into the home trash by the FreeDesktop Trash spec 1.0, as GLib `g_local_file_trash`; no
//! top-directory trash (`$topdir/.Trash`), no `directorysizes` cache.

use std::{
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder, OpenOptions},
    io::{self, ErrorKind, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    io::Errno,
};

use crate::{data_home, file_uri};

/// Puts the trashed entry `trashed` (in `<trash>/files`) back at `original`, never over an
/// existing name, then removes its `.trashinfo`. The entry is back once this returns `Ok`; a
/// `.trashinfo` that cannot be removed stays (an orphan file managers ignore).
pub fn restore(trashed: &Path, original: &Path) -> io::Result<()> {
    crate::move_to(trashed, original)?;
    if let (Some(name), Some(trash_dir)) =
        (trashed.file_name(), trashed.parent().and_then(Path::parent))
    {
        let mut info_name = name.to_owned();
        info_name.push(".trashinfo");
        let _ = fs::remove_file(trash_dir.join("info").join(info_name));
    }
    Ok(())
}

/// `$XDG_DATA_HOME/Trash`.
pub fn home_trash(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    data_home(env).map(|d| d.join("Trash"))
}

/// Only entries in files count, including dotfiles and broken symbolic links.
pub fn has_items(trash_dir: &Path) -> io::Result<bool> {
    match fs::read_dir(trash_dir.join("files")) {
        Ok(mut entries) => Ok(entries.next().transpose()?.is_some()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Removes home trash contents and their matching metadata. Do not follow a
/// substituted trash directory, or remove info for a concurrent move into trash.
pub fn empty_trash(trash_dir: &Path) -> io::Result<()> {
    use rustix::fs::{AtFlags, Mode, OFlags, openat, unlinkat};
    use std::os::fd::AsRawFd;

    let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let root = match openat(CWD, trash_dir, flags, Mode::empty()) {
        Err(Errno::NOENT) => return Ok(()),
        result => result?,
    };
    let files = match openat(&root, "files", flags, Mode::empty()) {
        Err(Errno::NOENT) => return Ok(()),
        result => result?,
    };
    let info = openat(&root, "info", flags, Mode::empty())?;
    // Keep recursive removal relative to the directory we opened.
    for entry in fs::read_dir(format!("/proc/self/fd/{}", files.as_raw_fd()))? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
        let mut name = entry.file_name();
        name.push(".trashinfo");
        match unlinkat(&info, &name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Moves `path` into `trash_dir/files` with a `.trashinfo` in `trash_dir/info`, written first
/// with `O_EXCL`; never overwrites a trashed entry. The new path in `files` on success; on an
/// error the entry stays where it was and no info file is left.
pub fn trash(path: &Path, trash_dir: &Path) -> io::Result<PathBuf> {
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "no file name"))?;
    let path = std::path::absolute(path)?;
    let (files, info) = (trash_dir.join("files"), trash_dir.join("info"));
    for dir in [&files, &info] {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    let text = info_text(&path, &deletion_date());
    let mut n = 0;
    loop {
        n += 1;
        let name = trash_name(file_name, n);
        let mut info_name = name.clone();
        info_name.push(".trashinfo");
        let info_path = info.join(info_name);
        let opened = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&info_path);
        let mut file = match opened {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        if let Err(e) = file.write_all(text.as_bytes()) {
            let _ = fs::remove_file(&info_path);
            return Err(e);
        }
        let target = files.join(&name);
        match renameat_with(CWD, &path, CWD, &target, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(target),
            Err(e) => {
                let _ = fs::remove_file(&info_path);
                if e != Errno::EXIST {
                    return Err(e.into());
                }
            }
        }
    }
}

/// GLib `get_unique_filename`: `a.txt`, `a.2.txt`, `a.3.txt`; `noext`, `noext.2`.
fn trash_name(name: &OsStr, n: u32) -> OsString {
    if n == 1 {
        return name.to_owned();
    }
    let bytes = name.as_bytes();
    let dot = bytes.iter().position(|&b| b == b'.').unwrap_or(bytes.len());
    let mut out = bytes[..dot].to_vec();
    out.extend_from_slice(format!(".{n}").as_bytes());
    out.extend_from_slice(&bytes[dot..]);
    OsString::from_vec(out)
}

/// The `.trashinfo` content; `Path` is escaped as GLib `g_uri_escape_string (path, "/", FALSE)`.
fn info_text(path: &Path, date: &str) -> String {
    let uri = file_uri(path);
    let escaped = &uri["file://".len()..];
    format!("[Trash Info]\nPath={escaped}\nDeletionDate={date}\n")
}

/// Local time now as `YYYY-MM-DDThh:mm:ss`; GLib's `9999-12-31T23:59:59` when it is unknown.
fn deletion_date() -> String {
    // SAFETY: `time` with a null pointer only returns; `localtime_r` writes into `tm` only.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return "9999-12-31T23:59:59".into();
        }
        tm
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        ffi::OsStr,
        fs,
        io::ErrorKind,
        os::unix::{ffi::OsStrExt, fs::PermissionsExt},
        path::{Path, PathBuf},
    };

    use super::{deletion_date, home_trash, info_text, restore, trash, trash_name};
    use crate::{file_uri, test_util::TempDir};

    #[test]
    fn empty_home_trash_preserves_link_targets_and_other_metadata() {
        let tmp = TempDir::new("empty-trash");
        let dir = tmp.0.join("Trash");
        assert!(!super::has_items(&dir).unwrap());
        super::empty_trash(&dir).unwrap();
        let folder = tmp.0.join("folder");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("nested"), "data").unwrap();
        trash(&folder, &dir).unwrap();
        let link = tmp.0.join("link");
        std::os::unix::fs::symlink(&tmp.0, &link).unwrap();
        trash(&link, &dir).unwrap();
        assert!(super::has_items(&dir).unwrap());
        fs::write(dir.join("info/pending.trashinfo"), "pending").unwrap();
        super::empty_trash(&dir).unwrap();
        assert_eq!(fs::read_dir(dir.join("files")).unwrap().count(), 0);
        assert_eq!(fs::read_dir(dir.join("info")).unwrap().count(), 1);
        assert!(dir.join("info/pending.trashinfo").exists());
        assert!(!super::has_items(&dir).unwrap());
    }

    #[test]
    fn empty_refuses_redirected_files_directory() {
        let tmp = TempDir::new("empty-link");
        fs::create_dir(tmp.0.join("info")).unwrap();
        let outside = tmp.0.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), "data").unwrap();
        std::os::unix::fs::symlink(&outside, tmp.0.join("files")).unwrap();
        assert!(super::empty_trash(&tmp.0).is_err());
        assert!(outside.join("keep").exists());
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn info_names(trash_dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(trash_dir.join("info"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn trash_names() {
        let tn = |name: &str, n| trash_name(OsStr::new(name), n);
        assert_eq!(tn("a.txt", 1), "a.txt");
        assert_eq!(tn("a.txt", 2), "a.2.txt");
        assert_eq!(tn("a.tar.gz", 3), "a.3.tar.gz");
        assert_eq!(tn("noext", 2), "noext.2");
        let raw = trash_name(OsStr::from_bytes(b"x\xff.txt"), 2);
        assert_eq!(raw.as_bytes(), b"x\xff.2.txt");
    }

    #[test]
    fn trash_info_text() {
        assert_eq!(
            info_text(Path::new("/tmp/a b%é.txt"), "2026-12-27T10:00:00"),
            "[Trash Info]\nPath=/tmp/a%20b%25%C3%A9.txt\nDeletionDate=2026-12-27T10:00:00\n"
        );
    }

    #[test]
    fn deletion_date_format() {
        let date = deletion_date();
        assert_eq!(date.len(), 19, "{date}");
        for (i, b) in date.bytes().enumerate() {
            match i {
                4 | 7 => assert_eq!(b, b'-', "{date}"),
                10 => assert_eq!(b, b'T', "{date}"),
                13 | 16 => assert_eq!(b, b':', "{date}"),
                _ => assert!(b.is_ascii_digit(), "{date}"),
            }
        }
    }

    #[test]
    fn home_trash_dir() {
        let env = |vars: &[(&str, &str)]| {
            let vars: HashMap<String, String> = (vars.iter())
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            move |key: &str| vars.get(key).cloned()
        };
        assert_eq!(
            home_trash(env(&[("HOME", "/home/u")])),
            Some(PathBuf::from("/home/u/.local/share/Trash"))
        );
        assert_eq!(
            home_trash(env(&[("XDG_DATA_HOME", "/d")])),
            Some(PathBuf::from("/d/Trash"))
        );
        assert_eq!(home_trash(env(&[])), None);
    }

    #[test]
    fn trash_file() {
        let tmp = TempDir::new("trash-file");
        let (src, trash_dir) = (tmp.0.join("a.txt"), tmp.0.join("share/Trash"));
        fs::write(&src, "one").unwrap();
        let target = trash(&src, &trash_dir).unwrap();
        assert_eq!(target, trash_dir.join("files/a.txt"));
        assert_eq!(fs::read_to_string(&target).unwrap(), "one");
        assert!(!src.exists());
        let info_path = trash_dir.join("info/a.txt.trashinfo");
        let info = fs::read_to_string(&info_path).unwrap();
        let path = &file_uri(&src)["file://".len()..];
        let head = format!("[Trash Info]\nPath={path}\nDeletionDate=");
        assert!(info.starts_with(&head), "{info}");
        assert!(info.ends_with('\n'), "{info}");
        for dir in ["", "files", "info"] {
            assert_eq!(mode(&trash_dir.join(dir)), 0o700, "{dir}");
        }
        assert_eq!(mode(&info_path), 0o600);
    }

    #[test]
    fn trash_folder() {
        let tmp = TempDir::new("trash-folder");
        let (src, trash_dir) = (tmp.0.join("dir"), tmp.0.join("Trash"));
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("sub/inner.txt"), "inner").unwrap();
        let target = trash(&src, &trash_dir).unwrap();
        assert_eq!(target, trash_dir.join("files/dir"));
        let inner = fs::read_to_string(target.join("sub/inner.txt")).unwrap();
        assert_eq!(inner, "inner");
        assert!(!src.exists());
        assert_eq!(info_names(&trash_dir), ["dir.trashinfo"]);
    }

    #[test]
    fn trash_same_name() {
        let tmp = TempDir::new("trash-same-name");
        let (src, trash_dir) = (tmp.0.join("a.txt"), tmp.0.join("Trash"));
        fs::write(&src, "first").unwrap();
        trash(&src, &trash_dir).unwrap();
        fs::write(&src, "second").unwrap();
        let target = trash(&src, &trash_dir).unwrap();
        assert_eq!(target, trash_dir.join("files/a.2.txt"));
        let read = |name: &str| fs::read_to_string(trash_dir.join(name)).unwrap();
        assert_eq!(read("files/a.txt"), "first");
        assert_eq!(read("files/a.2.txt"), "second");
        assert_eq!(
            info_names(&trash_dir),
            ["a.2.txt.trashinfo", "a.txt.trashinfo"]
        );
    }

    #[test]
    fn trash_taken_file_name() {
        let tmp = TempDir::new("trash-taken");
        let (src, trash_dir) = (tmp.0.join("a.txt"), tmp.0.join("Trash"));
        fs::create_dir_all(trash_dir.join("files")).unwrap();
        fs::write(trash_dir.join("files/a.txt"), "keep").unwrap();
        fs::write(&src, "new").unwrap();
        let target = trash(&src, &trash_dir).unwrap();
        assert_eq!(target, trash_dir.join("files/a.2.txt"));
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        let kept = fs::read_to_string(trash_dir.join("files/a.txt")).unwrap();
        assert_eq!(kept, "keep");
        assert_eq!(info_names(&trash_dir), ["a.2.txt.trashinfo"]);
    }

    #[test]
    fn trash_missing_source() {
        let tmp = TempDir::new("trash-missing");
        let trash_dir = tmp.0.join("Trash");
        let err = trash(&tmp.0.join("gone.txt"), &trash_dir).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert!(info_names(&trash_dir).is_empty());
    }

    #[test]
    fn restore_puts_back_and_removes_info() {
        let tmp = TempDir::new("trash_restore");
        let (path, trash_dir) = (tmp.0.join("a.txt"), tmp.0.join("Trash"));
        fs::write(&path, "one").unwrap();
        let trashed = trash(&path, &trash_dir).unwrap();
        restore(&trashed, &path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "one");
        assert!(!trashed.exists());
        assert!(!trash_dir.join("info/a.txt.trashinfo").exists());
    }

    #[test]
    fn restore_never_over_a_name() {
        let tmp = TempDir::new("trash_restore_taken");
        let (path, trash_dir) = (tmp.0.join("a.txt"), tmp.0.join("Trash"));
        fs::write(&path, "old").unwrap();
        let trashed = trash(&path, &trash_dir).unwrap();
        fs::write(&path, "new").unwrap();
        assert_eq!(
            restore(&trashed, &path).unwrap_err().kind(),
            ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(fs::read_to_string(&trashed).unwrap(), "old");
        assert!(trash_dir.join("info/a.txt.trashinfo").exists());
    }
}
