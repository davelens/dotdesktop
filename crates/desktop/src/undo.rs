//! Undo and redo (Ctrl+Z, Ctrl+Shift+Z) of the desktop's own actions: icon moves, file moves and
//! copies by drop or paste, renames, new entries, and moves to the trash. Each step holds the
//! operation that reverses it; running it gives the operation for the other direction. Only what
//! the desktop did itself: a drag into another application is that application's to undo.

use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
};

use smithay_client_toolkit::{reexports::client::QueueHandle, shell::WaylandSurface};

use crate::{State, positions::Cell};

/// Steps kept for undo; the oldest goes first.
pub const DEPTH: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Icons (by name) to put back into these cells.
    Arrange(Vec<(String, Cell)>),
    /// Entries to move `from` → `to`, with the desktop cell for `to`.
    Move(Vec<(PathBuf, PathBuf, Option<Cell>)>),
    /// Entries to move to the home trash.
    Trash(Vec<PathBuf>),
    /// Trashed entries to put back `trashed` → `original`, with the desktop cell for `original`.
    Restore(Vec<(PathBuf, PathBuf, Option<Cell>)>),
}

impl Op {
    /// The name in `undo op=` and `redo op=` lines.
    pub fn name(&self) -> &'static str {
        match self {
            Op::Arrange(_) => "arrange",
            Op::Move(_) => "move",
            Op::Trash(_) => "trash",
            Op::Restore(_) => "restore",
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Op::Arrange(items) => items.is_empty(),
            Op::Move(items) | Op::Restore(items) => items.is_empty(),
            Op::Trash(items) => items.is_empty(),
        }
    }
}

#[derive(Default)]
pub struct History {
    undo: VecDeque<Op>,
    redo: Vec<Op>,
}

impl History {
    pub fn forget_restores(&mut self) {
        self.undo.retain(|op| !matches!(op, Op::Restore(_)));
        self.redo.retain(|op| !matches!(op, Op::Restore(_)));
    }

    /// A new user action: its reversing `op` becomes the next undo; the redo steps end.
    pub fn record(&mut self, op: Op) {
        if op.is_empty() {
            return;
        }
        self.redo.clear();
        self.push_undo(op);
    }

    pub fn take_undo(&mut self) -> Option<Op> {
        self.undo.pop_back()
    }

    pub fn take_redo(&mut self) -> Option<Op> {
        self.redo.pop()
    }

    /// The reverse of an undone step.
    pub fn push_redo(&mut self, op: Op) {
        if !op.is_empty() {
            self.redo.push(op);
        }
    }

    /// The reverse of a redone step; the other redo steps stay.
    pub fn push_undo(&mut self, op: Op) {
        if op.is_empty() {
            return;
        }
        if self.undo.len() == DEPTH {
            self.undo.pop_front();
        }
        self.undo.push_back(op);
    }
}

impl State {
    /// Ctrl+Z: reverses the last step; its reverse becomes the next redo.
    pub fn undo(&mut self, qh: &QueueHandle<State>) {
        let Some(op) = self.history.take_undo() else {
            return println!("undo none");
        };
        println!("undo op={}", op.name());
        let reverse = self.run(op, "undo", qh);
        self.history.push_redo(reverse);
    }

    /// Ctrl+Shift+Z: does the last undone step again.
    pub fn redo(&mut self, qh: &QueueHandle<State>) {
        let Some(op) = self.history.take_redo() else {
            return println!("redo none");
        };
        println!("redo op={}", op.name());
        let reverse = self.run(op, "redo", qh);
        self.history.push_undo(reverse);
    }

    /// The desktop cell of the icon of `path`; `None` outside the desktop folder.
    pub fn cell_of(&self, path: &Path) -> Option<Cell> {
        self.icons
            .iter()
            .find(|icon| icon.entry.file().is_some_and(|e| e.path == path))
            .map(|icon| icon.cell)
    }

    /// Runs `op` and gives its reverse, with only the entries that succeeded. An entry that cannot
    /// be done safely (its target name taken, its source gone) is skipped with a warning; nothing
    /// is overwritten.
    fn run(&mut self, op: Op, verb: &str, qh: &QueueHandle<State>) -> Op {
        let uri = |path: &Path| fileops::file_uri(path);
        let reverse = match op {
            Op::Arrange(items) => return self.arrange(items, verb),
            Op::Move(items) => {
                let mut reverse = Vec::new();
                for (from, to, cell) in items {
                    let from_cell = self.cell_of(&from);
                    match fileops::move_to(&from, &to) {
                        Ok(()) => {
                            println!("{verb} move uri={} to={}", uri(&from), uri(&to));
                            self.wish(&to, cell);
                            reverse.push((to, from, from_cell));
                        }
                        Err(e) => eprintln!("warning: {verb} move {}: {e}", uri(&from)),
                    }
                }
                Op::Move(reverse)
            }
            Op::Trash(items) => {
                let Some(trash) = self.trash.clone() else {
                    eprintln!("warning: {verb} trash: no home trash");
                    return Op::Restore(Vec::new());
                };
                let mut reverse = Vec::new();
                for path in items {
                    let cell = self.cell_of(&path);
                    match fileops::trash(&path, &trash) {
                        Ok(trashed) => {
                            println!("{verb} trash uri={} to={}", uri(&path), uri(&trashed));
                            reverse.push((trashed, path, cell));
                        }
                        Err(e) => eprintln!("warning: {verb} trash {}: {e}", uri(&path)),
                    }
                }
                Op::Restore(reverse)
            }
            Op::Restore(items) => {
                let mut reverse = Vec::new();
                for (trashed, original, cell) in items {
                    match fileops::restore(&trashed, &original) {
                        Ok(()) => {
                            println!("{verb} restore uri={} to={}", uri(&trashed), uri(&original));
                            self.wish(&original, cell);
                            reverse.push(original);
                        }
                        Err(e) => eprintln!("warning: {verb} restore {}: {e}", uri(&trashed)),
                    }
                }
                Op::Trash(reverse)
            }
        };
        // Without waiting for the watch; its later wakeup keeps all icons.
        let entries = fileops::list(&self.desktop).unwrap_or_else(|e| {
            eprintln!("warning: desktop folder {}: {e}", self.desktop.display());
            Vec::new()
        });
        self.sync(entries, qh);
        self.layer.commit();
        reverse
    }

    /// An entry that comes back into the desktop folder asks for its old cell (the next `sync`
    /// gives it when it is free).
    fn wish(&mut self, path: &Path, cell: Option<Cell>) {
        if let (Some(cell), Some(name)) = (cell, path.file_name())
            && path.parent() == Some(self.desktop.as_path())
        {
            self.dropped
                .insert(name.to_string_lossy().into_owned(), cell);
        }
    }

    /// Puts the named icons into their cells; an icon that is gone, a cell outside the grid or a
    /// cell another icon holds is skipped.
    fn arrange(&mut self, items: Vec<(String, Cell)>, verb: &str) -> Op {
        let grid = self.grid();
        let moving: HashSet<String> = items.iter().map(|(name, _)| name.clone()).collect();
        let mut reverse = Vec::new();
        for (name, cell) in items {
            let Some(i) = self
                .icons
                .iter()
                .position(|icon| icon.entry.position_key() == name)
            else {
                eprintln!("warning: {verb} arrange {name}: gone");
                continue;
            };
            let held = (self.icons.iter())
                .any(|icon| icon.cell == cell && !moving.contains(icon.entry.position_key()));
            if held || cell.0 >= grid.columns || cell.1 >= grid.rows {
                eprintln!(
                    "warning: {verb} arrange {name}: cell {} {} not free",
                    cell.0, cell.1
                );
                continue;
            }
            let icon = &mut self.icons[i];
            reverse.push((name, icon.cell));
            icon.move_to(cell, grid);
            let (x, y) = icon.position;
            println!("{verb} arrange uri={} x={x} y={y}", icon.uri);
        }
        self.layer.commit();
        self.save_positions();
        Op::Arrange(reverse)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{DEPTH, History, Op};

    fn trash(name: &str) -> Op {
        Op::Trash(vec![PathBuf::from(name)])
    }

    #[test]
    fn empty_trash_invalidates_only_restores_in_both_directions() {
        let mut h = History::default();
        let restore = Op::Restore(vec![("trashed".into(), "original".into(), None)]);
        h.record(trash("keep"));
        h.record(restore.clone());
        h.push_redo(restore);
        h.forget_restores();
        assert_eq!(h.take_undo(), Some(trash("keep")));
        assert_eq!(h.take_redo(), None);
    }

    #[test]
    fn undo_then_redo_then_new_action() {
        let mut h = History::default();
        h.record(trash("a"));
        h.record(trash("b"));
        assert_eq!(h.take_undo(), Some(trash("b")));
        h.push_redo(trash("b-redo"));
        assert_eq!(h.take_redo(), Some(trash("b-redo")));
        h.push_undo(trash("b-again"));
        h.push_redo(trash("x"));
        // A new action ends the redo steps.
        h.record(trash("c"));
        assert_eq!(h.take_redo(), None);
        assert_eq!(h.take_undo(), Some(trash("c")));
        assert_eq!(h.take_undo(), Some(trash("b-again")));
        assert_eq!(h.take_undo(), Some(trash("a")));
        assert_eq!(h.take_undo(), None);
    }

    #[test]
    fn depth_drops_the_oldest_and_empty_steps_are_skipped() {
        let mut h = History::default();
        for i in 0..DEPTH + 2 {
            h.record(trash(&i.to_string()));
        }
        h.record(Op::Move(Vec::new()));
        let all: Vec<Op> = std::iter::from_fn(|| h.take_undo()).collect();
        assert_eq!(all.len(), DEPTH);
        assert_eq!(all.first(), Some(&trash(&(DEPTH + 1).to_string())));
        assert_eq!(all.last(), Some(&trash("2")));
    }
}
