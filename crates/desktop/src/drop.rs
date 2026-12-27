//! The desktop handler for drops on the desktop (RUST.md "Layers"): dropped `file://` entries are
//! copied (or moved) into the desktop folder and take the free cells from the one under the drop.

use std::collections::HashSet;

use smithay_client_toolkit::reexports::client::protocol::wl_data_device_manager::DndAction;

use crate::{State, icon, positions};

impl State {
    /// The watch makes the icons; `dropped` gives their cells to the next `sync`.
    pub fn drop_files(&mut self, uris: &[String], action: DndAction, pos: (i32, i32)) {
        let rows = icon::grid_rows(self.height);
        let taken: HashSet<positions::Cell> = self.icons.iter().map(|icon| icon.cell).collect();
        let mut free = positions::cells_from(icon::cell_at(pos, rows), rows)
            .filter(|cell| !taken.contains(cell));
        let moving = action.contains(DndAction::Move);
        // shortcut: synchronous copy in the event loop, move it to a worker thread when large drops freeze the desktop
        for uri in uris {
            let Some(path) = fileops::file_path(uri) else {
                eprintln!("warning: drop {uri}: not a local file");
                continue;
            };
            let (verb, done) = match moving {
                true => ("move", fileops::move_into(&path, &self.desktop)),
                false => ("copy", fileops::copy_into(&path, &self.desktop)),
            };
            match done {
                Ok(target) => {
                    println!("drop {verb} uri={uri} to={}", fileops::file_uri(&target));
                    let name = target.file_name().unwrap_or_default().to_string_lossy();
                    let cell = free.next().expect("the grid has no last column");
                    self.dropped.insert(name.into_owned(), cell);
                }
                Err(e) => eprintln!("warning: drop {uri}: {e}"),
            }
        }
    }
}
