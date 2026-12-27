//! An inotify watch on one folder, for an event loop.

use std::{
    io,
    mem::MaybeUninit,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::Path,
};

use rustix::{
    fs::inotify::{self, CreateFlags, WatchFlags},
    io::Errno,
};

/// A non-blocking inotify fd that becomes readable when entries of the folder come or go.
pub struct Watch(OwnedFd);

impl Watch {
    /// shortcut: no watch when the folder is missing at start, and none again after it is deleted or moved; watch the parent folder when that matters
    pub fn new(dir: &Path) -> io::Result<Watch> {
        let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
        // Content and metadata changes do not change an icon: the MIME type comes from the name.
        let flags = WatchFlags::CREATE
            | WatchFlags::DELETE
            | WatchFlags::MOVED_FROM
            | WatchFlags::MOVED_TO
            | WatchFlags::DELETE_SELF
            | WatchFlags::MOVE_SELF
            | WatchFlags::ONLYDIR;
        inotify::add_watch(&fd, dir, flags)?;
        Ok(Watch(fd))
    }

    /// Reads all pending events and gives their count; `0` when none are pending.
    pub fn drain(&self) -> io::Result<usize> {
        let mut buf = [MaybeUninit::<u8>::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.0, &mut buf);
        let mut count = 0;
        loop {
            match reader.next() {
                Ok(_) => count += 1,
                Err(Errno::WOULDBLOCK) => return Ok(count),
                Err(e) => return Err(e.into()),
            }
        }
    }
}

impl AsFd for Watch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::Watch;
    use crate::test_util::TempDir;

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
    fn content_write_is_no_event() {
        let tmp = TempDir::new("watch_content");
        fs::write(tmp.0.join("a.txt"), "a").unwrap();
        let watch = Watch::new(&tmp.0).unwrap();
        fs::write(tmp.0.join("a.txt"), "b").unwrap();
        assert_eq!(watch.drain().unwrap(), 0);
    }
}
