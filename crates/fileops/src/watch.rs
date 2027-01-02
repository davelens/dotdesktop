//! An inotify watch on one folder, for an event loop.

use std::{
    cell::Cell,
    io,
    mem::MaybeUninit,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::{Path, PathBuf},
};

use rustix::{
    fs::inotify::{self, CreateFlags, WatchFlags},
    io::Errno,
};

/// A non-blocking inotify fd that becomes readable when entries of the folder come or go.
pub struct Watch {
    fd: OwnedFd,
    follow: Option<(PathBuf, Cell<i32>)>,
}

fn watch_dir(fd: &OwnedFd, dir: &Path) -> rustix::io::Result<i32> {
    let flags = WatchFlags::CREATE
        | WatchFlags::DELETE
        | WatchFlags::MOVED_FROM
        | WatchFlags::MOVED_TO
        | WatchFlags::DELETE_SELF
        | WatchFlags::MOVE_SELF
        | WatchFlags::ONLYDIR;
    inotify::add_watch(fd, dir, flags)
}

// Watch the parent before retrying a missing child, so creation cannot be missed.
fn nearest(fd: &OwnedFd, dir: &Path) -> io::Result<i32> {
    match (watch_dir(fd, dir), dir.parent()) {
        (Err(Errno::NOENT), Some(parent)) => {
            let ancestor = nearest(fd, parent)?;
            match watch_dir(fd, dir) {
                Ok(child) => {
                    let _ = inotify::remove_watch(fd, ancestor);
                    Ok(child)
                }
                Err(Errno::NOENT) => Ok(ancestor),
                Err(e) => Err(e.into()),
            }
        }
        (result, _) => Ok(result?),
    }
}

impl Watch {
    pub fn new(dir: &Path) -> io::Result<Watch> {
        let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
        watch_dir(&fd, dir)?;
        Ok(Watch { fd, follow: None })
    }

    /// Follow a directory that may not exist yet or may be replaced.
    pub fn follow(dir: &Path) -> io::Result<Watch> {
        let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
        let wd = nearest(&fd, dir)?;
        Ok(Watch {
            fd,
            follow: Some((dir.to_owned(), Cell::new(wd))),
        })
    }

    /// A watch on several folders that also reports files written in place (an editor's save):
    /// for configuration files such as a theme. Missing folders are skipped; `NotFound` when none
    /// is watched.
    pub fn files(dirs: &[PathBuf]) -> io::Result<Watch> {
        let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
        let flags = WatchFlags::CREATE
            | WatchFlags::DELETE
            | WatchFlags::MOVED_FROM
            | WatchFlags::MOVED_TO
            | WatchFlags::CLOSE_WRITE
            | WatchFlags::ONLYDIR;
        let watched = (dirs.iter())
            .filter(|dir| inotify::add_watch(&fd, dir.as_path(), flags).is_ok())
            .count();
        if watched == 0 {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no folder to watch",
            ));
        }
        Ok(Watch { fd, follow: None })
    }

    /// Reads all pending events and gives their count; `0` when none are pending.
    pub fn drain(&self) -> io::Result<usize> {
        let mut buf = [MaybeUninit::<u8>::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.fd, &mut buf);
        let mut count = 0;
        loop {
            match reader.next() {
                Ok(_) => count += 1,
                Err(Errno::WOULDBLOCK) => break,
                Err(e) => return Err(e.into()),
            }
        }
        if count > 0
            && let Some((dir, wd)) = &self.follow
        {
            let next = nearest(&self.fd, dir)?;
            let previous = wd.replace(next);
            if previous != next {
                let _ = inotify::remove_watch(&self.fd, previous);
            }
        }
        Ok(count)
    }
}

impl AsFd for Watch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::Watch;
    use crate::test_util::TempDir;

    #[test]
    fn follow_missing_folder_and_its_replacement() {
        let tmp = TempDir::new("follow");
        let files = tmp.0.join("Trash/files");
        let watch = Watch::follow(&files).unwrap();
        assert!(!files.exists());
        fs::create_dir_all(&files).unwrap();
        assert!(watch.drain().unwrap() > 0);
        watch.drain().unwrap();
        fs::write(files.join(".hidden"), "").unwrap();
        assert!(watch.drain().unwrap() > 0);
        fs::rename(&files, tmp.0.join("old")).unwrap();
        fs::create_dir(&files).unwrap();
        assert!(watch.drain().unwrap() > 0);
        watch.drain().unwrap();
        fs::write(files.join("second"), "").unwrap();
        assert!(watch.drain().unwrap() > 0);
    }

    #[test]
    fn new_on_missing_dir_is_err() {
        let tmp = TempDir::new("watch_missing");
        assert!(Watch::new(&tmp.0.join("missing")).is_err());
    }

    #[test]
    fn no_change_no_events() {
        let tmp = TempDir::new("watch_none");
        let watch = Watch::new(&tmp.0).unwrap();
        assert_eq!(watch.drain().unwrap(), 0);
    }

    #[test]
    fn create_is_event() {
        let tmp = TempDir::new("watch_create");
        let watch = Watch::new(&tmp.0).unwrap();
        fs::write(tmp.0.join("a.txt"), "a").unwrap();
        assert!(watch.drain().unwrap() >= 1);
        assert_eq!(watch.drain().unwrap(), 0);
    }

    #[test]
    fn rename_is_event() {
        let tmp = TempDir::new("watch_rename");
        fs::write(tmp.0.join("a.txt"), "a").unwrap();
        let watch = Watch::new(&tmp.0).unwrap();
        fs::rename(tmp.0.join("a.txt"), tmp.0.join("b.txt")).unwrap();
        assert_eq!(watch.drain().unwrap(), 2);
    }

    #[test]
    fn delete_is_event() {
        let tmp = TempDir::new("watch_delete");
        fs::write(tmp.0.join("a.txt"), "a").unwrap();
        let watch = Watch::new(&tmp.0).unwrap();
        fs::remove_file(tmp.0.join("a.txt")).unwrap();
        assert!(watch.drain().unwrap() >= 1);
    }

    #[test]
    fn files_content_write_is_event() {
        let tmp = TempDir::new("watch_files_content");
        let (a, b) = (tmp.0.join("a"), tmp.0.join("b"));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(b.join("theme.json"), "{}").unwrap();
        let watch = Watch::files(&[a.clone(), tmp.0.join("missing"), b.clone()]).unwrap();
        assert_eq!(watch.drain().unwrap(), 0);
        fs::write(b.join("theme.json"), "{\"x\": 1}").unwrap();
        assert!(watch.drain().unwrap() >= 1);
        fs::write(a.join("new.json"), "{}").unwrap();
        assert!(watch.drain().unwrap() >= 1);
    }

    #[test]
    fn files_with_no_folder_is_err() {
        let tmp = TempDir::new("watch_files_none");
        assert!(Watch::files(&[tmp.0.join("missing")]).is_err());
        assert!(Watch::files(&[]).is_err());
    }

    #[test]
    fn content_write_is_no_event() {
        let tmp = TempDir::new("watch_content");
        fs::write(tmp.0.join("a.txt"), "a").unwrap();
        let watch = Watch::new(&tmp.0).unwrap();
        fs::write(tmp.0.join("a.txt"), "b").unwrap();
        assert_eq!(watch.drain().unwrap(), 0);
    }
}
