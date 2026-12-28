//! In-place label edit: F2 on one selected icon puts an edit look on its label surface; Enter
//! renames the file in the desktop folder, never over an existing name; Escape or a left press
//! cancels. Plain keyboard input: no IME, no text selection, chars not grapheme clusters.

use std::fs;

use ab_glyph::FontRef;
use smithay_client_toolkit::{
    reexports::client::{QueueHandle, protocol::wl_buffer::WlBuffer},
    seat::keyboard::Keysym,
    shell::WaylandSurface,
};

use crate::{State, label, select::press_changes, shm_buffer};

pub struct Text {
    pub chars: Vec<char>,
    /// A char index, `0..=chars.len()`.
    pub caret: usize,
}

impl Text {
    pub fn new(name: &str) -> Text {
        let chars: Vec<char> = name.chars().collect();
        let caret = chars.len();
        Text { chars, caret }
    }

    pub fn string(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn apply(&mut self, action: &EditAction) {
        let len = self.chars.len();
        match action {
            EditAction::Left => self.caret = self.caret.saturating_sub(1),
            EditAction::Right => self.caret = (self.caret + 1).min(len),
            EditAction::Home => self.caret = 0,
            EditAction::End => self.caret = len,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditAction {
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
pub fn edit_action(keysym: Keysym, utf8: Option<&str>, ctrl: bool) -> Option<EditAction> {
    Some(match keysym {
        Keysym::Return | Keysym::KP_Enter => EditAction::Commit,
        Keysym::Escape => EditAction::Cancel,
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
    /// F2: starts an edit of the one selected icon.
    pub fn rename_start(&mut self, qh: &QueueHandle<State>) {
        let selected: Vec<usize> = (self.icons.iter().enumerate())
            .filter(|(_, icon)| icon.selected())
            .map(|(i, _)| i)
            .collect();
        let [i] = selected[..] else {
            println!("rename skip selected={}", selected.len());
            return;
        };
        let icon = &self.icons[i];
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
        let text = Text::new(&icon.entry.name);
        println!(
            "rename start uri={} text={} caret={}",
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
        match action {
            EditAction::Cancel => self.rename_cancel(),
            EditAction::Commit => {
                let text = edit.text.string();
                if text == icon.entry.name {
                    return self.rename_cancel();
                }
                let new_path = match fileops::rename(&icon.entry.path, &text) {
                    Ok(new_path) => new_path,
                    Err(e) => return eprintln!("warning: rename {} to {text}: {e}", edit.uri),
                };
                println!(
                    "rename uri={} to={}",
                    edit.uri,
                    fileops::file_uri(&new_path)
                );
                // The new name gets the old name's cell; the old name stays in `saved`, so the
                // map that `sync` builds differs and is written.
                if let (Some(&cell), Some(name)) =
                    (self.saved.get(&icon.entry.name), new_path.file_name())
                {
                    self.saved.insert(name.to_string_lossy().into_owned(), cell);
                }
                self.rename_end();
                // Without waiting for the watch; its later wakeup keeps all icons.
                let entries = fileops::list(&self.desktop).unwrap_or_else(|e| {
                    eprintln!("warning: desktop folder {}: {e}", self.desktop.display());
                    Vec::new()
                });
                self.sync(entries, qh);
                self.layer.commit();
                // None for a hidden name (a leading '.').
                if let Some(i) = self.icons.iter().position(|i| i.entry.path == new_path) {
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
        let label = label::render_edit(&font, &edit.text.chars, edit.text.caret, self.scale);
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
    use super::{EditAction, Keysym, Text, edit_action};

    #[test]
    fn edit_actions_map() {
        let insert = |s: &str| Some(EditAction::Insert(s.into()));
        assert_eq!(
            edit_action(Keysym::Return, Some("\r"), false),
            Some(EditAction::Commit)
        );
        assert_eq!(
            edit_action(Keysym::KP_Enter, Some("\r"), false),
            Some(EditAction::Commit)
        );
        assert_eq!(
            edit_action(Keysym::Escape, Some("\u{1b}"), false),
            Some(EditAction::Cancel)
        );
        assert_eq!(
            edit_action(Keysym::BackSpace, Some("\u{8}"), false),
            Some(EditAction::Backspace)
        );
        assert_eq!(edit_action(Keysym::a, Some("a"), false), insert("a"));
        assert_eq!(edit_action(Keysym::a, Some("a"), true), None);
        assert_eq!(edit_action(Keysym::Tab, Some("\t"), false), None);
        assert_eq!(edit_action(Keysym::dead_acute, None, false), None);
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
}
