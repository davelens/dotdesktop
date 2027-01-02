//! Keyboard: the layer surface takes keyboard focus on demand (a click on it). Arrow keys move
//! the selection, Enter opens the selected icons, Escape clears, Ctrl+A selects all, Ctrl+C and
//! Ctrl+X copy or cut the selected icons to the clipboard (`dnd.rs`), Ctrl+V pastes the clipboard
//! into the desktop folder, Delete moves the selected icons to the trash (`drop.rs`), F2 starts a
//! label edit (`rename.rs`); while it is open, every key goes to the edit only. While the context
//! menu is open (`menu.rs`), Escape closes it and every other key does nothing. No key
//! repeat: SCTK repeats only with `get_keyboard_with_repeat` or a `wl_keyboard` version 10
//! compositor.

use smithay_client_toolkit::{
    reexports::client::{
        Connection, Proxy, QueueHandle,
        protocol::{wl_keyboard::WlKeyboard, wl_seat::WlSeat, wl_surface::WlSurface},
    },
    seat::keyboard::{KeyEvent, KeyboardData, KeyboardHandler, Keysym, Modifiers, RawModifiers},
};

use fileops::Intent;

use crate::{
    State,
    rename::edit_action,
    select::{Dir, arrow_target, band_changes, press_changes},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Up,
    Down,
    Left,
    Right,
    Open,
    Clear,
    SelectAll,
    Rename,
    Copy,
    Cut,
    Paste,
    Trash,
    EmptyTrash,
    ConfirmEmpty,
    Cancel,
    NewFolder,
    NewTextFile,
    Undo,
    Redo,
}

impl KeyAction {
    /// The name in `key action=` and `menu` lines.
    pub fn name(self) -> &'static str {
        match self {
            KeyAction::Up => "up",
            KeyAction::Down => "down",
            KeyAction::Left => "left",
            KeyAction::Right => "right",
            KeyAction::Open => "open",
            KeyAction::Clear => "clear",
            KeyAction::SelectAll => "select-all",
            KeyAction::Rename => "rename",
            KeyAction::Copy => "copy",
            KeyAction::Cut => "cut",
            KeyAction::Paste => "paste",
            KeyAction::Trash => "trash",
            KeyAction::EmptyTrash => "empty-trash",
            KeyAction::ConfirmEmpty => "confirm-empty",
            KeyAction::Cancel => "cancel",
            KeyAction::NewFolder => "new-folder",
            KeyAction::NewTextFile => "new-text-file",
            KeyAction::Undo => "undo",
            KeyAction::Redo => "redo",
        }
    }
}

/// Keysyms, not keycodes: Ctrl+A follows the layout (on AZERTY the `a` key is evdev `KEY_Q`).
pub fn key_action(keysym: Keysym, ctrl: bool, shift: bool) -> Option<KeyAction> {
    match keysym {
        Keysym::Up => Some(KeyAction::Up),
        Keysym::Down => Some(KeyAction::Down),
        Keysym::Left => Some(KeyAction::Left),
        Keysym::Right => Some(KeyAction::Right),
        Keysym::Return | Keysym::KP_Enter => Some(KeyAction::Open),
        Keysym::Escape => Some(KeyAction::Clear),
        Keysym::a | Keysym::A if ctrl => Some(KeyAction::SelectAll),
        Keysym::c | Keysym::C if ctrl => Some(KeyAction::Copy),
        Keysym::x | Keysym::X if ctrl => Some(KeyAction::Cut),
        Keysym::v | Keysym::V if ctrl => Some(KeyAction::Paste),
        // The Shift modifier, not the keysym case: Caps Lock also gives `Z`.
        Keysym::z | Keysym::Z if ctrl && shift => Some(KeyAction::Redo),
        Keysym::z | Keysym::Z if ctrl => Some(KeyAction::Undo),
        Keysym::Delete if !ctrl => Some(KeyAction::Trash),
        Keysym::F2 => Some(KeyAction::Rename),
        _ => None,
    }
}

impl State {
    /// `serial` is the key press serial, or the button release serial of a menu click.
    pub fn key(&mut self, action: KeyAction, seat: &WlSeat, serial: u32, qh: &QueueHandle<State>) {
        let selected = self.selection();
        let dir = match action {
            KeyAction::Up => Dir::Up,
            KeyAction::Down => Dir::Down,
            KeyAction::Left => Dir::Left,
            KeyAction::Right => Dir::Right,
            KeyAction::Open => {
                let opened: Vec<_> = (self.icons.iter().zip(&selected))
                    .filter(|(_, s)| **s)
                    .map(|(icon, _)| (icon.entry.clone(), icon.uri.clone()))
                    .collect();
                for (entry, uri) in opened {
                    self.open(&entry, &uri);
                }
                return;
            }
            KeyAction::Clear => return self.apply_changes(press_changes(&selected, None), qh),
            KeyAction::SelectAll => {
                let all: Vec<_> = self
                    .icons
                    .iter()
                    .map(|icon| icon.entry.file().is_some())
                    .collect();
                return self.apply_changes(band_changes(&selected, &all), qh);
            }
            KeyAction::Rename => return self.rename_start(false, qh),
            KeyAction::Copy => return self.clipboard_set(Intent::Copy, seat, serial, qh),
            KeyAction::Cut => return self.clipboard_set(Intent::Cut, seat, serial, qh),
            KeyAction::Paste => return self.paste(seat, serial, None, qh),
            KeyAction::Trash => return self.trash_selected(),
            KeyAction::EmptyTrash | KeyAction::ConfirmEmpty | KeyAction::Cancel => return,
            KeyAction::NewFolder | KeyAction::NewTextFile => {
                return self.new_entry(action, None, qh);
            }
            KeyAction::Undo => return self.undo(qh),
            KeyAction::Redo => return self.redo(qh),
        };
        let positions: Vec<_> = self.icons.iter().map(|icon| icon.position).collect();
        if let Some(t) = arrow_target(&selected, self.cursor_index(), &positions, dir) {
            self.apply_changes(press_changes(&selected, Some(t)), qh);
            self.cursor = Some(self.icons[t].uri.clone());
        }
    }
}

impl KeyboardHandler for State {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        println!("keyboard enter");
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
    ) {
        println!("keyboard leave");
        self.ctrl = false;
        self.shift = false;
    }

    fn press_key(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        keyboard: &WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        if self.menu.is_some() {
            match event.keysym {
                Keysym::Escape => self.menu_close("escape"),
                Keysym::Return | Keysym::KP_Enter => self.confirm_empty(),
                _ => (),
            }
            return;
        }
        if self.edit.is_some() {
            if let Some(action) = edit_action(event.keysym, event.utf8.as_deref(), self.ctrl) {
                self.rename_key(action, qh);
            }
            return;
        }
        let Some(action) = key_action(event.keysym, self.ctrl, self.shift) else {
            return;
        };
        println!("key action={}", action.name());
        let data = keyboard.data::<KeyboardData<State, ()>>();
        let seat = data
            .expect("SCTK keyboards carry KeyboardData")
            .seat()
            .clone();
        self.key(action, &seat, serial, qh);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.ctrl = modifiers.ctrl;
        self.shift = modifiers.shift;
    }
}

#[cfg(test)]
mod tests {
    use super::{KeyAction, Keysym, key_action};

    #[test]
    fn key_actions_map() {
        assert_eq!(key_action(Keysym::Up, false, false), Some(KeyAction::Up));
        assert_eq!(
            key_action(Keysym::KP_Enter, false, false),
            Some(KeyAction::Open)
        );
        assert_eq!(
            key_action(Keysym::Escape, true, false),
            Some(KeyAction::Clear)
        );
        assert_eq!(
            key_action(Keysym::a, true, false),
            Some(KeyAction::SelectAll)
        );
        assert_eq!(
            key_action(Keysym::A, true, false),
            Some(KeyAction::SelectAll)
        );
        assert_eq!(key_action(Keysym::a, false, false), None);
        assert_eq!(
            key_action(Keysym::F2, false, false),
            Some(KeyAction::Rename)
        );
        assert_eq!(key_action(Keysym::c, true, false), Some(KeyAction::Copy));
        assert_eq!(key_action(Keysym::C, true, false), Some(KeyAction::Copy));
        assert_eq!(key_action(Keysym::x, true, false), Some(KeyAction::Cut));
        assert_eq!(key_action(Keysym::X, true, false), Some(KeyAction::Cut));
        assert_eq!(key_action(Keysym::c, false, false), None);
        assert_eq!(key_action(Keysym::x, false, false), None);
        assert_eq!(key_action(Keysym::v, true, false), Some(KeyAction::Paste));
        assert_eq!(key_action(Keysym::V, true, false), Some(KeyAction::Paste));
        assert_eq!(key_action(Keysym::z, true, false), Some(KeyAction::Undo));
        // Caps Lock gives `Z` without Shift: still undo.
        assert_eq!(key_action(Keysym::Z, true, false), Some(KeyAction::Undo));
        assert_eq!(key_action(Keysym::Z, true, true), Some(KeyAction::Redo));
        assert_eq!(key_action(Keysym::z, true, true), Some(KeyAction::Redo));
        assert_eq!(key_action(Keysym::y, true, false), None);
        assert_eq!(key_action(Keysym::z, false, false), None);
        assert_eq!(key_action(Keysym::Z, false, true), None);
        assert_eq!(key_action(Keysym::v, false, false), None);
        assert_eq!(
            key_action(Keysym::Delete, false, false),
            Some(KeyAction::Trash)
        );
        assert_eq!(key_action(Keysym::Delete, true, false), None);
        assert_eq!(KeyAction::Trash.name(), "trash");
        assert_eq!(KeyAction::SelectAll.name(), "select-all");
    }
}
