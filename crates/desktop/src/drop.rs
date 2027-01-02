//! The desktop handler for drops on the desktop (RUST.md "Layers"): dropped `file://` entries are
//! moved to Trash, copied or moved into a folder, or placed on the desktop. The target under an
//! accepted drag is highlighted. An own drag on the desktop moves icons to free cells from
//! the one under the drop; a dragged folder is no drop target for its own drag. Pasted entries
//! (Ctrl+V) go into the desktop folder and take the first free cells; a pasted image becomes a new
//! file there. Delete moves the selected
//! entries to the home trash.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fileops::{Intent, Transfer};

use smithay_client_toolkit::reexports::client::{
    QueueHandle, protocol::wl_data_device_manager::DndAction,
};
use smithay_client_toolkit::shell::WaylandSurface;

use crate::{State, positions, undo::Op};

impl State {
    /// The folder icon whose grid cell is under `pos` and whose URI is not in `skip`.
    fn drop_folder(&self, pos: (i32, i32), skip: &[String]) -> Option<usize> {
        let cell = self.grid().cell_at(pos);
        self.icons.iter().position(|icon| {
            icon.cell == cell
                && icon
                    .entry
                    .file()
                    .is_some_and(|e| e.kind == fileops::Kind::Folder)
                && !skip.contains(&icon.uri)
        })
    }

    pub fn trash_at(&self, pos: (i32, i32)) -> Option<usize> {
        let cell = self.grid().cell_at(pos);
        self.icons
            .iter()
            .position(|icon| icon.cell == cell && icon.entry == crate::icon::Item::Trash)
    }

    /// The home trash uses rename, so files on another filesystem cannot be trashed.
    pub fn can_trash(&self, uris: &[String]) -> bool {
        let Some(trash) = &self.trash else {
            return false;
        };
        let files = trash.join("files");
        let Some(dir) = files.ancestors().find(|p| p.is_dir()) else {
            return false;
        };
        fileops::same_filesystem(uris, dir)
            && uris.iter().all(|uri| {
                fileops::file_path(uri)
                    .is_some_and(|p| !p.starts_with(trash) && !trash.starts_with(&p))
            })
    }

    /// Highlights an accepted folder or Trash target. Leave clears the highlight.
    pub fn drop_hover(&mut self, pos: Option<(i32, i32)>, qh: &QueueHandle<State>) {
        let mut target = pos.filter(|_| !self.arranging()).and_then(|p| {
            self.trash_at(p)
                .or_else(|| self.drop_folder(p, self.dragged()))
        });
        if let Some(pos) = pos
            && !self.drop_prefer(pos, target)
        {
            target = None;
        }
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
        let grid = self.grid();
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
            Some(i) => self.icons[i]
                .entry
                .file()
                .expect("folder target")
                .path
                .clone(),
            None => self.desktop.clone(),
        };
        let taken: HashSet<positions::Cell> = self.icons.iter().map(|icon| icon.cell).collect();
        let mut free = positions::cells_from(grid.cell_at(pos), grid.columns, grid.rows)
            .filter(|cell| !taken.contains(cell));
        let moving = action.contains(DndAction::Move);
        let mut done = Vec::new();
        for uri in uris {
            let Some(source) = fileops::file_path(uri) else {
                eprintln!("warning: drop {uri}: not a local file");
                continue;
            };
            let from_cell = self.cell_of(&source);
            let Some(target) = transfer_one("drop", &source, uri, &dest, moving) else {
                continue;
            };
            done.push((target.clone(), source, from_cell));
            if folder.is_some() {
                continue;
            }
            let name = target.file_name().unwrap_or_default().to_string_lossy();
            let cell = free
                .next()
                .expect("cells continue right of the last column");
            self.dropped.insert(name.into_owned(), cell);
        }
        self.record_transfer(done, moving);
    }

    /// The undo step of a drop or paste: moved entries go back (to their desktop cell, when they
    /// came from the desktop), copies go to the trash. `done` holds target, source and the
    /// source's desktop cell.
    fn record_transfer(
        &mut self,
        done: Vec<(PathBuf, PathBuf, Option<positions::Cell>)>,
        moving: bool,
    ) {
        let op = match moving {
            true => Op::Move(done),
            false => Op::Trash(done.into_iter().map(|(target, _, _)| target).collect()),
        };
        self.history.record(op);
    }

    /// Copies, or for a cut moves, the URIs of `transfer` into the desktop folder; the watch gives
    /// the new icons their saved or first free cells.
    pub fn paste_files(&mut self, transfer: &Transfer) {
        let moving = transfer.intent == Some(Intent::Cut);
        let intent = match moving {
            true => "cut",
            false => "copy",
        };
        println!("paste intent={intent} uris={}", transfer.uris.len());
        let mut done = Vec::new();
        for uri in &transfer.uris {
            let Some(source) = fileops::file_path(uri) else {
                eprintln!("warning: paste {uri}: not a local file");
                continue;
            };
            let from_cell = self.cell_of(&source);
            if let Some(target) = transfer_one("paste", &source, uri, &self.desktop, moving) {
                done.push((target, source, from_cell));
            }
        }
        self.record_transfer(done, moving);
    }

    /// A pasted image: a new file `image.<ext>` (numbered when taken) in the desktop folder,
    /// shown as a new entry (`show_new`): near `at`, selected, its rename started with `image`
    /// selected.
    pub fn paste_image(
        &mut self,
        bytes: &[u8],
        mime: &str,
        ext: &str,
        at: Option<(i32, i32)>,
        qh: &QueueHandle<State>,
    ) {
        if bytes.is_empty() {
            return eprintln!("warning: paste {mime}: no data");
        }
        match fileops::create_file(&self.desktop, "image", ext, bytes) {
            Ok(path) => {
                println!(
                    "paste image mime={mime} bytes={} to={}",
                    bytes.len(),
                    fileops::file_uri(&path)
                );
                self.history.record(Op::Trash(vec![path.clone()]));
                self.show_new(&path, at, qh);
            }
            Err(e) => eprintln!("warning: paste {mime}: {e}"),
        }
    }

    /// Moves the selected entries to the home trash; the watch removes their icons.
    pub fn trash_selected(&mut self) {
        let paths = self
            .icons
            .iter()
            .filter(|icon| icon.selected())
            .filter_map(|icon| Some((icon.entry.file()?.path.clone(), Some(icon.cell))))
            .collect();
        self.trash_paths(paths);
    }

    pub fn trash_drop(&mut self, uris: &[String], action: DndAction) -> bool {
        if action != DndAction::Move || !self.can_trash(uris) {
            eprintln!("warning: trash drop requires movable local files");
            return false;
        }
        self.trash_paths(
            uris.iter()
                .filter_map(|uri| fileops::file_path(uri))
                .map(|path| {
                    let cell = self.cell_of(&path);
                    (path, cell)
                })
                .collect(),
        )
    }

    fn trash_paths(&mut self, paths: Vec<(PathBuf, Option<positions::Cell>)>) -> bool {
        if paths.is_empty() {
            println!("trash skip selected=0");
            return false;
        }
        let Some(trash) = &self.trash else {
            eprintln!("warning: trash: no home trash");
            return false;
        };
        let count = paths.len();
        println!("trash uris={count}");
        let mut trashed = Vec::new();
        for (path, cell) in paths {
            let uri = fileops::file_uri(&path);
            match fileops::trash(&path, trash) {
                Ok(to) => {
                    println!("trash uri={uri} to={}", fileops::file_uri(&to));
                    trashed.push((to, path, cell));
                }
                Err(e) => eprintln!("warning: trash {uri}: {e}"),
            }
        }
        let complete = trashed.len() == count;
        self.history.record(Op::Restore(trashed));
        complete
    }
}

/// Copies or moves the entry at `path` (of `uri`) into `dest`, without overwrite; prints
/// `<prefix> <copy|move> uri=… to=…` or a `warning: <prefix> <uri>: …` line. The target path on
/// success.
fn transfer_one(
    prefix: &str,
    path: &Path,
    uri: &str,
    dest: &Path,
    moving: bool,
) -> Option<PathBuf> {
    // shortcut: synchronous copy in the event loop, move it to a worker thread when large drops freeze the desktop
    let (verb, done) = match moving {
        true => ("move", fileops::move_into(path, dest)),
        false => ("copy", fileops::copy_into(path, dest)),
    };
    match done {
        Ok(target) => {
            println!(
                "{prefix} {verb} uri={uri} to={}",
                fileops::file_uri(&target)
            );
            Some(target)
        }
        Err(e) => {
            eprintln!("warning: {prefix} {uri}: {e}");
            None
        }
    }
}

impl State {
    /// No file operation: the icons of `uris` keep their offsets to the dragged icon, which goes
    /// to the cell under `pos`; nothing moves when one would leave the grid.
    pub fn move_icons(&mut self, uris: &[String], pos: (i32, i32)) {
        let grid = self.grid();
        let icons: Vec<(positions::Cell, bool)> = (self.icons.iter())
            .map(|icon| (icon.cell, uris.contains(&icon.uri)))
            .collect();
        let anchor = (self.icons.iter())
            .find(|icon| Some(icon.uri.as_str()) == self.drag_anchor())
            .or_else(|| self.icons.iter().find(|icon| uris.contains(&icon.uri)))
            .map(|icon| icon.cell);
        let Some(anchor) = anchor else {
            return;
        };
        let target = grid.cell_at(pos);
        let Some(cells) = positions::move_cells(&icons, anchor, target, grid.columns, grid.rows)
        else {
            return println!("move skip reason=overflow uris={}", uris.len());
        };
        let mut before = Vec::new();
        for (icon, cell) in self.icons.iter_mut().zip(cells) {
            if icon.cell != cell {
                before.push((icon.entry.position_key().to_owned(), icon.cell));
                icon.move_to(cell, grid);
                let (x, y) = icon.position;
                println!("move uri={} x={x} y={y}", icon.uri);
            }
        }
        self.history.record(Op::Arrange(before));
        self.layer.commit();
        self.save_positions();
    }
}
