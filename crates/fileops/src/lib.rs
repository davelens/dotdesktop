//! File operations shared by the desktop and a future file manager.

pub mod desktop;
pub mod uri;

pub use desktop::{Entry, Kind, desktop_dir, list, parse_user_dirs};
pub use uri::file_uri;
