//! In-place label edit: F2 on one selected icon puts an edit look on its label surface; Enter
//! renames the file in the desktop folder, never over an existing name; Escape or a left press
//! cancels. A new entry starts with its name before the extension selected. Plain keyboard input:
//! no IME or pointer selection, chars not grapheme clusters.

use std::{collections::HashSet, fs, path::Path};

use ab_glyph::FontRef;
use smithay_client_toolkit::{
    reexports::client::{QueueHandle, protocol::wl_buffer::WlBuffer},
    seat::keyboard::{Keysym, Modifiers},
    shell::WaylandSurface,
};

use crate::{
    State, keys::KeyAction, label, positions, select::press_changes, shm_buffer, undo::Op,
};

pub struct Text {
    pub chars: Vec<char>,
    /// A char index, `0..=chars.len()`.
    pub caret: usize,
    /// The other end of the selection; `caret` without one.
    anchor: usize,
}

impl Text {
    pub fn new(name: &str) -> Text {
        let chars: Vec<char> = name.chars().collect();
        let caret = chars.len();
        Text {
            chars,
            caret,
            anchor: caret,
        }
    }

    /// The name with the part before the extension selected (a folder's whole name), so typing
    /// replaces it; the caret at the selection's end.
    pub fn stem_selected(name: &str, folder: bool) -> Text {
        let mut text = Text::new(name);
        if !folder
            && let Some(dot) = text
                .chars
                .iter()
                .rposition(|&c| c == '.')
                .filter(|&d| d > 0)
        {
            text.caret = dot;
        }
        text.anchor = 0;
        text
    }

    /// The selected chars; `None` without a selection.
    pub fn selection(&self) -> Option<std::ops::Range<usize>> {
        let range = self.anchor.min(self.caret)..self.anchor.max(self.caret);
        (!range.is_empty()).then_some(range)
    }

    pub fn string(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn apply(&mut self, action: &EditAction) {
        match action {
            EditAction::SelectAll => {
                self.anchor = 0;
                self.caret = self.chars.len();
                return;
            }
            EditAction::WordLeft { select } | EditAction::WordRight { select } => {
                if matches!(action, EditAction::WordLeft { .. }) {
                    self.caret = self.previous_word();
                } else {
                    self.caret += word_distance(self.chars[self.caret..].iter().copied());
                }
                if !select {
                    self.anchor = self.caret;
                }
                return;
            }
            _ => {}
        }
        if let Some(range) = self.selection() {
            self.caret = range.start;
            match action {
                EditAction::Right => self.caret = range.end,
                EditAction::Backspace
                | EditAction::WordBackspace
                | EditAction::Delete
                | EditAction::Insert(_) => {
                    self.chars.drain(range);
                }
                _ => {}
            }
            self.anchor = self.caret;
            match action {
                EditAction::Home | EditAction::End | EditAction::Insert(_) => {}
                _ => return,
            }
        }
        self.apply_plain(action);
        self.anchor = self.caret;
    }

    fn previous_word(&self) -> usize {
        self.caret - word_distance(self.chars[..self.caret].iter().rev().copied())
    }

    fn apply_plain(&mut self, action: &EditAction) {
        let len = self.chars.len();
        match action {
            EditAction::Left => self.caret = self.caret.saturating_sub(1),
            EditAction::Right => self.caret = (self.caret + 1).min(len),
            EditAction::Home => self.caret = 0,
            EditAction::End => self.caret = len,
            EditAction::WordBackspace => {
                let start = self.previous_word();
                self.chars.drain(start..self.caret);
                self.caret = start;
            }
            EditAction::Backspace if self.caret > 0 => {
                self.caret -= 1;
                self.chars.remove(self.caret);
            }
            EditAction::Delete if self.caret < len => {
                self.chars.remove(self.caret);
            }
            EditAction::Insert(s) => {
                let caret = self.caret;
                self.chars.splice(caret..caret, s.chars());
                self.caret += s.chars().count();
            }
            _ => {}
        }
    }
}

/// Skip separators, then select the next run of letters and digits in either direction.
fn word_distance(chars: impl Iterator<Item = char>) -> usize {
    let mut chars = chars.peekable();
    let mut distance = 0;
    while chars.next_if(|c| !c.is_alphanumeric()).is_some() {
        distance += 1;
    }
    distance + chars.take_while(|c| c.is_alphanumeric()).count()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditAction {
    SelectAll,
    WordLeft { select: bool },
    WordRight { select: bool },
    WordBackspace,
    Commit,
    Cancel,
    Left,
    Right,
    Home,
    End,
    Backspace,
    Delete,
    Insert(String),
}

/// `utf8` comes from SCTK's xkb compose state: a held-back dead key gives `None`.
pub fn edit_action(keysym: Keysym, utf8: Option<&str>, modifiers: Modifiers) -> Option<EditAction> {
    let Modifiers {
        ctrl, alt, shift, ..
    } = modifiers;
    let word = ctrl || alt;
    Some(match keysym {
        Keysym::Return | Keysym::KP_Enter => EditAction::Commit,
        Keysym::Escape => EditAction::Cancel,
        Keysym::a | Keysym::A if ctrl => EditAction::SelectAll,
        Keysym::Left if word => EditAction::WordLeft { select: shift },
        Keysym::Right if word => EditAction::WordRight { select: shift },
        Keysym::BackSpace if word => EditAction::WordBackspace,
        Keysym::Left => EditAction::Left,
        Keysym::Right => EditAction::Right,
        Keysym::Home => EditAction::Home,
        Keysym::End => EditAction::End,
        Keysym::BackSpace => EditAction::Backspace,
        Keysym::Delete => EditAction::Delete,
        _ => {
            let s = utf8.filter(|s| !ctrl && !s.is_empty() && !s.chars().any(char::is_control))?;
            EditAction::Insert(s.to_string())
        }
    })
}

pub struct Edit {
    pub uri: String,
    text: Text,
    /// The label font, read once at F2 and freed at the end of the edit.
    font: Vec<u8>,
    buffer: Option<WlBuffer>,
}

impl Edit {
    /// Destroy after the edited icon's label shows another buffer or the icon is destroyed.
    pub fn destroy(self) {
        if let Some(buffer) = self.buffer {
            buffer.destroy();
        }
    }
}

impl State {
    /// "New Folder" and "New Text File": makes the entry in the desktop folder, in the free cell
    /// nearest `at` (else the first free cell), selects it and starts its rename.
    pub fn new_entry(
        &mut self,
        action: KeyAction,
        at: Option<(i32, i32)>,
        qh: &QueueHandle<State>,
    ) {
        let made = match action {
            KeyAction::NewFolder => fileops::create_folder(&self.desktop),
            _ => fileops::create_text_file(&self.desktop),
        };
        let path = match made {
            Ok(path) => path,
            Err(e) => return eprintln!("warning: {}: {e}", action.name()),
        };
        println!("new uri={}", fileops::file_uri(&path));
        self.history.record(Op::Trash(vec![path.clone()]));
        self.show_new(&path, at, qh);
    }

    /// A new entry at `path` in the desktop folder (made by the desktop): the free cell nearest
    /// `at` (else the first free cell), shown at once, selected, its rename started with the name
    /// before the extension selected.
    pub fn show_new(&mut self, path: &Path, at: Option<(i32, i32)>, qh: &QueueHandle<State>) {
        if let (Some(at), Some(name)) = (at, path.file_name()) {
            let grid = self.grid();
            let taken: HashSet<positions::Cell> = self.icons.iter().map(|icon| icon.cell).collect();
            let cell = positions::cells_from(grid.cell_at(at), grid.columns, grid.rows)
                .find(|cell| !taken.contains(cell))
                .expect("cells continue right of the last column");
            self.dropped
                .insert(name.to_string_lossy().into_owned(), cell);
        }
        // Without waiting for the watch; its later wakeup keeps all icons.
        let entries = fileops::list(&self.desktop).unwrap_or_else(|e| {
            eprintln!("warning: desktop folder {}: {e}", self.desktop.display());
            Vec::new()
        });
        self.sync(entries, qh);
        self.layer.commit();
        if let Some(i) = self
            .icons
            .iter()
            .position(|icon| icon.entry.file().is_some_and(|e| e.path == path))
        {
            self.apply_changes(press_changes(&self.selection(), Some(i)), qh);
            self.cursor = Some(self.icons[i].uri.clone());
            self.rename_start(true, qh);
        }
    }

    /// F2: starts an edit of the one selected icon, the caret at the end; with `select_stem` the
    /// name before the extension is selected (a new entry).
    pub fn rename_start(&mut self, select_stem: bool, qh: &QueueHandle<State>) {
        let selected: Vec<usize> = (self.icons.iter().enumerate())
            .filter(|(_, icon)| icon.selected())
            .map(|(i, _)| i)
            .collect();
        let [i] = selected[..] else {
            println!("rename skip selected={}", selected.len());
            return;
        };
        let icon = &self.icons[i];
        let Some(entry) = icon.entry.file() else {
            return;
        };
        let (Some(_), Some(path)) = (&icon.label, &self.font) else {
            eprintln!("warning: rename: no font");
            return;
        };
        let font = match fs::read(path) {
            Ok(font) => font,
            Err(e) => return eprintln!("warning: font {}: {e}", path.display()),
        };
        if let Err(e) = FontRef::try_from_slice(&font) {
            return eprintln!("warning: font {}: {e}", path.display());
        }
        let text = match select_stem {
            true => Text::stem_selected(&entry.name, entry.kind == fileops::Kind::Folder),
            false => Text::new(&entry.name),
        };
        let select =
            (text.selection()).map_or(String::new(), |r| format!(" select={}..{}", r.start, r.end));
        println!(
            "rename start uri={} text={} caret={}{select}",
            icon.uri,
            text.string(),
            text.caret
        );
        self.edit = Some(Edit {
            uri: icon.uri.clone(),
            text,
            font,
            buffer: None,
        });
        self.rename_draw(qh);
    }

    pub fn rename_key(&mut self, action: EditAction, qh: &QueueHandle<State>) {
        let Some(edit) = &mut self.edit else {
            return;
        };
        let Some(icon) = self.icons.iter().find(|icon| icon.uri == edit.uri) else {
            return self.rename_cancel();
        };
        let entry = icon.entry.file().expect("only files can be renamed");
        match action {
            EditAction::Cancel => self.rename_cancel(),
            EditAction::Commit => {
                let text = edit.text.string();
                if text == entry.name {
                    return self.rename_cancel();
                }
                let new_path = match fileops::rename(&entry.path, &text) {
                    Ok(new_path) => new_path,
                    Err(e) => return eprintln!("warning: rename {} to {text}: {e}", edit.uri),
                };
                let undo = Op::Move(vec![(
                    new_path.clone(),
                    entry.path.clone(),
                    Some(icon.cell),
                )]);
                println!(
                    "rename uri={} to={}",
                    edit.uri,
                    fileops::file_uri(&new_path)
                );
                // The new name gets the old name's cell; the old name stays in `saved`, so the
                // map that `sync` builds differs and is written.
                if let (Some(&cell), Some(name)) =
                    (self.saved.get(&entry.name), new_path.file_name())
                {
                    self.saved.insert(name.to_string_lossy().into_owned(), cell);
                }
                self.history.record(undo);
                self.rename_end();
                // Without waiting for the watch; its later wakeup keeps all icons.
                let entries = fileops::list(&self.desktop).unwrap_or_else(|e| {
                    eprintln!("warning: desktop folder {}: {e}", self.desktop.display());
                    Vec::new()
                });
                self.sync(entries, qh);
                self.layer.commit();
                // None for a hidden name (a leading '.').
                if let Some(i) = self
                    .icons
                    .iter()
                    .position(|i| i.entry.file().is_some_and(|e| e.path == new_path))
                {
                    self.apply_changes(press_changes(&self.selection(), Some(i)), qh);
                    self.cursor = Some(self.icons[i].uri.clone());
                }
            }
            action => {
                edit.text.apply(&action);
                println!(
                    "rename edit text={} caret={}",
                    edit.text.string(),
                    edit.text.caret
                );
                self.rename_draw(qh);
            }
        }
    }

    /// Ends an open edit, unchanged; nothing without one.
    pub fn rename_cancel(&mut self) {
        if let Some(edit) = &self.edit {
            println!("rename cancel uri={}", edit.uri);
            self.rename_end();
        }
    }

    /// The icon's own label again; the font bytes are freed.
    fn rename_end(&mut self) {
        let Some(edit) = self.edit.take() else {
            return;
        };
        if let Some(icon) = self.icons.iter().find(|icon| icon.uri == edit.uri) {
            icon.show_label(None);
        }
        self.layer.commit();
        edit.destroy();
    }

    fn rename_draw(&mut self, qh: &QueueHandle<State>) {
        let Some(edit) = &mut self.edit else {
            return;
        };
        let Some(icon) = self.icons.iter().find(|icon| icon.uri == edit.uri) else {
            return;
        };
        let Ok(font) = FontRef::try_from_slice(&edit.font) else {
            return;
        };
        let label = label::render_edit(
            &font,
            &edit.text.chars,
            edit.text.caret,
            edit.text.selection(),
            self.colors.accent,
            self.scale,
        );
        let fill = |bytes: &mut [u8]| bytes.copy_from_slice(&label.pixels);
        let buffer = shm_buffer(&self.shm, label.width, label.buffer_height, fill, qh)
            .expect("create edit label wl_shm buffer");
        icon.show_label(Some((&buffer, label.height)));
        self.layer.commit();
        if let Some(old) = edit.buffer.replace(buffer) {
            old.destroy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EditAction, Keysym, Modifiers, Text, edit_action};

    fn ctrl() -> Modifiers {
        Modifiers {
            ctrl: true,
            ..Default::default()
        }
    }

    #[test]
    fn edit_actions_map() {
        let plain = Modifiers::default();
        assert_eq!(
            edit_action(Keysym::Return, Some("\r"), plain),
            Some(EditAction::Commit)
        );
        assert_eq!(
            edit_action(Keysym::KP_Enter, Some("\r"), plain),
            Some(EditAction::Commit)
        );
        assert_eq!(
            edit_action(Keysym::Escape, Some("\u{1b}"), plain),
            Some(EditAction::Cancel)
        );
        assert_eq!(
            edit_action(Keysym::BackSpace, Some("\u{8}"), plain),
            Some(EditAction::Backspace)
        );
        assert_eq!(
            edit_action(Keysym::a, Some("a"), plain),
            Some(EditAction::Insert("a".into()))
        );
        assert_eq!(
            edit_action(Keysym::A, Some("A"), ctrl()),
            Some(EditAction::SelectAll)
        );
        assert_eq!(edit_action(Keysym::c, Some("c"), ctrl()), None);
        assert_eq!(edit_action(Keysym::Tab, Some("\t"), plain), None);
        assert_eq!(edit_action(Keysym::dead_acute, None, plain), None);
    }

    #[test]
    fn word_selection_keeps_the_anchor_and_replaces_the_selection() {
        let mut text = Text::new("été report.txt");
        let mods = Modifiers {
            shift: true,
            ..ctrl()
        };
        let left = edit_action(Keysym::Left, None, mods).unwrap();
        let right = edit_action(Keysym::Right, None, mods).unwrap();
        text.apply(&left);
        assert_eq!(text.selection(), Some(11..14));
        text.apply(&left);
        assert_eq!(text.selection(), Some(4..14));
        text.apply(&right);
        assert_eq!(text.selection(), Some(10..14));
        text.apply(&right);
        assert_eq!(text.selection(), None);
        text.apply(&EditAction::Home);
        text.apply(&right);
        assert_eq!(text.selection(), Some(0..3));
        text.apply(&EditAction::Insert("new".into()));
        assert_eq!(text.string(), "new report.txt");
    }

    #[test]
    fn select_all_includes_the_extension_and_replaces_the_stem_selection() {
        let mut text = Text::stem_selected("New File.txt", false);
        text.apply(&edit_action(Keysym::a, Some("\u{1}"), ctrl()).unwrap());
        assert_eq!(text.selection(), Some(0..12));
        text.apply(&EditAction::Backspace);
        assert_eq!(text.string(), "");
    }

    #[test]
    fn word_movement_and_backspace_with_ctrl_or_alt() {
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        for mods in [ctrl(), alt] {
            let left = edit_action(Keysym::Left, None, mods).unwrap();
            let right = edit_action(Keysym::Right, None, mods).unwrap();
            let back = edit_action(Keysym::BackSpace, None, mods).unwrap();
            let mut text = Text::new("été report.txt");
            text.apply(&left);
            assert_eq!((text.caret, text.selection()), (11, None));
            text.apply(&left);
            assert_eq!(text.caret, 4);
            text.apply(&right);
            assert_eq!(text.caret, 10);
            text.apply(&back);
            assert_eq!(text.string(), "été .txt");
            text.apply(&back);
            text.apply(&back);
            assert_eq!((text.string(), text.caret), (".txt".into(), 0));
            let mut new = Text::stem_selected("New File.txt", false);
            new.apply(&back);
            assert_eq!(new.string(), ".txt");
        }
    }

    #[test]
    fn text_edits() {
        let mut text = Text::new("b.txt");
        let mut step = |action: EditAction, want: &str, caret: usize| {
            text.apply(&action);
            assert_eq!((text.string().as_str(), text.caret), (want, caret));
        };
        assert_eq!(Text::new("b.txt").caret, 5);
        step(EditAction::Backspace, "b.tx", 4);
        step(EditAction::Home, "b.tx", 0);
        step(EditAction::Backspace, "b.tx", 0);
        step(EditAction::Delete, ".tx", 0);
        step(EditAction::Insert("é".into()), "é.tx", 1);
        step(EditAction::End, "é.tx", 4);
        step(EditAction::Right, "é.tx", 4);
        step(EditAction::Left, "é.tx", 3);
        step(EditAction::Insert("ab".into()), "é.tabx", 5);
    }

    #[test]
    fn stem_selected() {
        let file = Text::stem_selected("New Text File.txt", false);
        assert_eq!((file.selection(), file.caret), (Some(0..13), 13));
        let folder = Text::stem_selected("New Folder", true);
        assert_eq!(folder.selection(), Some(0..10));
        assert_eq!(Text::stem_selected("v1.2", true).selection(), Some(0..4));
        assert_eq!(
            Text::stem_selected(".hidden", false).selection(),
            Some(0..7)
        );
        assert_eq!(
            Text::stem_selected("a.tar.gz", false).selection(),
            Some(0..5)
        );
        assert_eq!(Text::new("x.txt").selection(), None);
    }

    #[test]
    fn selection_edits() {
        let run = |action: EditAction| {
            let mut text = Text::stem_selected("New Text File.txt", false);
            text.apply(&action);
            (text.string(), text.caret, text.selection())
        };
        assert_eq!(
            run(EditAction::Insert("n".into())),
            ("n.txt".into(), 1, None)
        );
        assert_eq!(run(EditAction::Backspace), (".txt".into(), 0, None));
        assert_eq!(run(EditAction::Delete), (".txt".into(), 0, None));
        assert_eq!(run(EditAction::Left), ("New Text File.txt".into(), 0, None));
        assert_eq!(
            run(EditAction::Right),
            ("New Text File.txt".into(), 13, None)
        );
        assert_eq!(run(EditAction::Home), ("New Text File.txt".into(), 0, None));
        assert_eq!(run(EditAction::End), ("New Text File.txt".into(), 17, None));
    }
}
