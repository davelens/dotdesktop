//! File operations shared by the desktop and a future file manager.

pub mod apps;
pub mod copy;
pub mod create;
pub mod desktop;
pub mod icons;
pub mod mime;
pub mod rename;
pub mod transfer;
pub mod trash;
pub mod uri;
pub mod watch;
pub mod xdg;

pub use apps::{App, default_app};
pub use copy::{copy_into, move_into, move_to, same_filesystem};
pub use create::{create_file, create_folder, create_text_file};
pub use desktop::{Entry, Kind, desktop_dir, list, parse_user_dirs};
pub use icons::IconTheme;
pub use mime::MimeDb;
pub use rename::rename;
pub use transfer::{GnomeCopiedFiles, Intent, Registry, Transfer, TransferFormat, UriList};
pub use trash::{empty_trash, home_trash, restore, trash};
pub use uri::{file_path, file_uri};
pub use watch::Watch;
pub use xdg::{config_dirs, current_desktops, data_dirs, data_home, icon_dirs, state_home};

#[cfg(test)]
mod test_util {
    use std::{fs, path::PathBuf};

    /// A temporary directory removed on drop; never the real home.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(test: &str) -> TempDir {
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
}
