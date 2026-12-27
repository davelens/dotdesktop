//! The desktop handler for drops on the desktop (RUST.md "Layers"): dropped `file://` entries are
//! copied (or moved) into the folder icon under the drop, else into the desktop folder, where they
//! take the free cells from the one under the drop. The folder under an accepted drag is
//! highlighted. An own drag dropped on the desktop moves the dragged icons to the free cells from
//! the one under the drop; a dragged folder is no drop target for its own drag.

use std::collections::HashSet;

use smithay_client_toolkit::reexports::client::{
    QueueHandle, protocol::wl_data_device_manager::DndAction,
};
use smithay_client_toolkit::shell::WaylandSurface;

use crate::{State, icon, positions};

impl State {
    /// The folder icon whose grid cell is under `pos` and whose URI is not in `skip`.
    fn drop_folder(&self, pos: (i32, i32), skip: &[String]) -> Option<usize> {
        let cell = icon::cell_at(pos, icon::grid_rows(self.height));
        self.icons.iter().position(|icon| {
            icon.cell == cell
                && icon.entry.kind == fileops::Kind::Folder
                && !skip.contains(&icon.uri)
        })
    }

    /// Highlights the folder icon under `pos` as the drop target; `None` removes the highlight.
    pub fn drop_hover(&mut self, pos: Option<(i32, i32)>, qh: &QueueHandle<State>) {
        let target = pos.and_then(|p| self.drop_folder(p, self.dragged()));
        let mut changed = false;
        for (i, icon) in self.icons.iter_mut().enumerate() {
            let on = Some(i) == target;
            if icon.targeted() != on {
                icon.set_target(
                    on,
                    &self.subcompositor,
                    &self.compositor_state,
                    self.viewporter.as_ref(),
                    &self.highlight_buffer,
                    qh,
                );
                changed = true;
            }
        }
        if !changed {
            return;
        }
        self.layer.commit();
        match target {
            Some(i) => println!("drop target uri={}", self.icons[i].uri),
            None => println!("drop target none"),
        }
    }

    /// The watch makes the icons; `dropped` gives their cells to the next `sync`. A drop on a
    /// folder icon takes no cell: the desktop folder does not change.
    pub fn drop_files(&mut self, uris: &[String], action: DndAction, pos: (i32, i32), own: bool) {
        let rows = icon::grid_rows(self.height);
        let skip: &[String] = match own {
            true => {
                println!("drop own uris={}", uris.len());
                uris
            }
            false => &[],
        };
        let folder = self.drop_folder(pos, skip);
        if own && folder.is_none() {
            return self.move_icons(uris, pos);
        }
        let dest = match folder {
            Some(i) => self.icons[i].entry.path.clone(),
            None => self.desktop.clone(),
        };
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
                true => ("move", fileops::move_into(&path, &dest)),
                false => ("copy", fileops::copy_into(&path, &dest)),
            };
            match done {
                Ok(target) => {
                    println!("drop {verb} uri={uri} to={}", fileops::file_uri(&target));
                    if folder.is_some() {
                        continue;
                    }
                    let name = target.file_name().unwrap_or_default().to_string_lossy();
                    let cell = free.next().expect("the grid has no last column");
                    self.dropped.insert(name.into_owned(), cell);
                }
                Err(e) => eprintln!("warning: drop {uri}: {e}"),
            }
        }
    }

    /// No file operation: the icons of `uris` take the free cells from the one under `pos`.
    fn move_icons(&mut self, uris: &[String], pos: (i32, i32)) {
        let rows = icon::grid_rows(self.height);
        let icons: Vec<(positions::Cell, bool)> = (self.icons.iter())
            .map(|icon| (icon.cell, uris.contains(&icon.uri)))
            .collect();
        let cells = positions::move_cells(&icons, icon::cell_at(pos, rows), rows);
        for (icon, cell) in self.icons.iter_mut().zip(cells) {
            if icon.cell != cell {
                icon.move_to(cell);
                let (x, y) = icon.position;
                println!("move uri={} x={x} y={y}", icon.uri);
            }
        }
        self.layer.commit();
        self.save_positions();
    }
}
