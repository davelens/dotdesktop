//! The context menu: a right press opens an `xdg_popup` with the layer surface as parent; a left
//! release on an item runs the item's key action; Escape, a press outside the menu, or the
//! compositor's `popup_done` closes it. No keyboard navigation in the menu.

use std::{error::Error, fs};

use ab_glyph::FontRef;
use smithay_client_toolkit::{
    compositor::Surface,
    reexports::{
        client::{
            Connection, QueueHandle,
            protocol::{wl_buffer::WlBuffer, wl_pointer::WlPointer, wl_surface::WlSurface},
        },
        protocols::{
            wp::viewporter::client::wp_viewport::WpViewport,
            xdg::shell::client::xdg_positioner::{Anchor, ConstraintAdjustment, Gravity},
        },
    },
    seat::pointer::{PointerEvent, PointerEventKind},
    shell::xdg::{
        XdgPositioner,
        popup::{Popup, PopupConfigure, PopupHandler},
        window::{Window, WindowConfigure, WindowHandler},
    },
};

use crate::{
    State,
    dnd::{BTN_LEFT, pointer_seat},
    keys::KeyAction,
    label,
    select::press_changes,
    shm_buffer,
    theme::{self, Theme},
};

const BTN_RIGHT: u32 = 0x111;
pub const WIDTH: i32 = 160;
pub const ITEM_H: i32 = 28;
pub const DIALOG: (i32, i32) = (360, 132);
pub const BUTTONS: [(i32, i32); 2] = [(12, 174), (186, 348)];
pub const BUTTON_Y: std::ops::Range<i32> = 88..120;

fn button_at(x: f64, y: f64) -> Option<usize> {
    if !(BUTTON_Y.start as f64..BUTTON_Y.end as f64).contains(&y) {
        return None;
    }
    BUTTONS
        .iter()
        .position(|&(left, right)| (left as f64..right as f64).contains(&x))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Icon,
    Computer,
    Trash,
    Confirm,
    Desktop,
}

/// Labels and order of the Nautilus 51.2 `selection-menu` and `background-menu`, mnemonics
/// removed; Paste only when the clipboard holds something pasteable (`paste`).
pub fn items(kind: Kind, paste: bool) -> Vec<(KeyAction, &'static str)> {
    match kind {
        Kind::Confirm => vec![(KeyAction::Cancel, "No"), (KeyAction::ConfirmEmpty, "Yes")],
        Kind::Computer => vec![(KeyAction::Open, "Open")],
        Kind::Trash => vec![
            (KeyAction::Open, "Open"),
            (KeyAction::EmptyTrash, "Empty Trash…"),
        ],
        Kind::Icon => vec![
            (KeyAction::Open, "Open"),
            (KeyAction::Cut, "Cut"),
            (KeyAction::Copy, "Copy"),
            (KeyAction::Rename, "Rename…"),
            (KeyAction::Trash, "Move to Trash"),
        ],
        Kind::Desktop => {
            let mut items = vec![
                (KeyAction::NewFolder, "New Folder"),
                (KeyAction::NewTextFile, "New Text File"),
            ];
            if paste {
                items.push((KeyAction::Paste, "Paste"));
            }
            items
        }
    }
}

/// The item row under a popup-local position; `None` on the 1 px border and outside.
pub fn row_at(x: f64, y: f64, n: usize) -> Option<usize> {
    if !(1.0..(WIDTH - 1) as f64).contains(&x) || y < 1.0 {
        return None;
    }
    let row = ((y - 1.0) / ITEM_H as f64) as usize;
    (row < n).then_some(row)
}

/// Nautilus 51.2: an unselected icon becomes the only selected one; a selected icon and the empty
/// desktop keep the selection.
pub fn right_press_changes(selected: &[bool], hit: Option<usize>) -> Vec<(usize, bool)> {
    match hit {
        Some(i) if !selected[i] => press_changes(selected, Some(i)),
        _ => Vec::new(),
    }
}

impl Kind {
    fn size(self, count: usize) -> (i32, i32) {
        if self == Self::Confirm {
            DIALOG
        } else {
            (WIDTH, 2 + ITEM_H * count as i32)
        }
    }
}

pub struct Menu {
    kind: Kind,
    pressed: Option<usize>,
    popup: Popup,
    items: Vec<(KeyAction, &'static str)>,
    buffer: WlBuffer,
    /// Shows the menu buffer (drawn at the output scale) at its logical size; `None` without
    /// `wp_viewporter`.
    viewport: Option<WpViewport>,
    /// The layer position of the right press: new entries go to the free cell nearest it.
    at: (i32, i32),
    /// Read at the open; the menu is drawn again with each hover change.
    theme: Theme,
    /// The font bytes, kept until the menu closes; `None` without a usable font.
    font: Option<Vec<u8>>,
    hovered: Option<usize>,
}

impl State {
    fn menu_buffer(
        &self,
        kind: Kind,
        items: &[(KeyAction, &str)],
        theme: &Theme,
        font: Option<&[u8]>,
        hovered: Option<usize>,
        qh: &QueueHandle<State>,
    ) -> Result<WlBuffer, Box<dyn Error>> {
        let labels: Vec<_> = items.iter().map(|(_, label)| *label).collect();
        let font = font.and_then(|data| FontRef::try_from_slice(data).ok());
        let pixels = if kind == Kind::Confirm {
            label::render_confirmation(
                font.as_ref().ok_or("no confirmation font")?,
                &labels,
                self.scale,
                theme,
                hovered,
            )
        } else {
            label::render_menu(font.as_ref(), &labels, self.scale, theme, hovered)
        };
        let (w, h) = kind.size(labels.len());
        let fill = |bytes: &mut [u8]| bytes.copy_from_slice(&pixels);
        shm_buffer(
            &self.shm,
            label::scaled(w as u32, self.scale),
            label::scaled(h as u32, self.scale),
            fill,
            qh,
        )
    }

    /// A right press with no menu open.
    fn menu_open(
        &mut self,
        pointer: &WlPointer,
        surface: &WlSurface,
        (px, py): (f64, f64),
        serial: u32,
        qh: &QueueHandle<State>,
    ) {
        self.rename_cancel();
        let hit = self
            .icons
            .iter()
            .position(|icon| &icon.surface == surface || icon.label.as_ref() == Some(surface));
        let changes = if hit.is_some_and(|i| self.icons[i].entry.file().is_none()) {
            press_changes(&self.selection(), hit)
        } else {
            right_press_changes(&self.selection(), hit)
        };
        self.apply_changes(changes, qh);
        if let Some(i) = hit {
            self.cursor = Some(self.icons[i].uri.clone());
        }
        if self.xdg_shell.is_none() {
            return;
        }
        let (x, y) = self.layer_pos(surface, px, py);
        let kind = match hit {
            Some(i) => match self.icons[i].entry {
                crate::icon::Item::Computer => Kind::Computer,
                crate::icon::Item::Trash => Kind::Trash,
                crate::icon::Item::File(_) => Kind::Icon,
            },
            None => Kind::Desktop,
        };
        self.show_popup(kind, pointer, (x, y), serial, qh);
    }

    fn show_popup(
        &mut self,
        kind: Kind,
        pointer: &WlPointer,
        (x, y): (i32, i32),
        serial: u32,
        qh: &QueueHandle<State>,
    ) {
        let theme = theme::load(|key| std::env::var(key).ok());
        let font = (self.font.as_ref())
            .and_then(|path| fs::read(path).ok())
            .filter(|data| FontRef::try_from_slice(data).is_ok());
        if font.is_none() {
            eprintln!("warning: menu: no font");
        }
        let paste = pointer_seat(pointer).and_then(|seat| self.paste_offer(seat));
        let mut items = items(kind, paste.is_some());
        if kind == Kind::Trash && (font.is_none() || self.trash.is_none()) {
            items.truncate(1);
        }
        let (w, h) = kind.size(items.len());
        let buffer = self.menu_buffer(kind, &items, &theme, font.as_deref(), None, qh);
        let popup =
            buffer.and_then(
                |buffer| match self.menu_popup(pointer, (x, y), (w, h), serial, qh) {
                    Ok(popup) => Ok((popup, buffer)),
                    Err(e) => {
                        buffer.destroy();
                        Err(e)
                    }
                },
            );
        let (popup, buffer) = match popup {
            Ok(made) => made,
            Err(e) => return eprintln!("warning: menu: {e}"),
        };
        let viewport = self.viewporter.as_ref().map(|viewporter| {
            let viewport = viewporter.get_viewport(popup.wl_surface(), qh, ());
            viewport.set_destination(w, h);
            viewport
        });
        let names: Vec<&str> = items.iter().map(|(a, _)| a.name()).collect();
        let kind_name = match kind {
            Kind::Icon => "icon",
            Kind::Computer => "computer",
            Kind::Trash => "trash",
            Kind::Confirm => "confirm-empty",
            Kind::Desktop => "desktop",
        };
        println!(
            "menu open kind={kind_name} x={x} y={y} items={}",
            names.join(",")
        );
        self.menu = Some(Menu {
            kind,
            pressed: None,
            popup,
            items,
            buffer,
            viewport,
            at: (x, y),
            theme,
            font,
            hovered: None,
        });
    }

    /// The popup at layer position `(x, y)`, with the grab and the first commit without a buffer.
    fn menu_popup(
        &self,
        pointer: &WlPointer,
        (x, y): (i32, i32),
        (w, h): (i32, i32),
        serial: u32,
        qh: &QueueHandle<State>,
    ) -> Result<Popup, Box<dyn Error>> {
        let xdg_shell = self.xdg_shell.as_ref().ok_or("no xdg_wm_base")?;
        let seat = pointer_seat(pointer).ok_or("pointer without seat")?;
        let positioner = XdgPositioner::new(xdg_shell)?;
        positioner.set_size(w, h);
        positioner.set_anchor_rect(x, y, 1, 1);
        positioner.set_anchor(Anchor::TopLeft);
        positioner.set_gravity(Gravity::BottomRight);
        positioner.set_constraint_adjustment(
            ConstraintAdjustment::FlipX
                | ConstraintAdjustment::FlipY
                | ConstraintAdjustment::SlideX
                | ConstraintAdjustment::SlideY,
        );
        let surface = Surface::new(&self.compositor_state, qh)?;
        let popup = Popup::from_surface(None, &positioner, qh, surface, xdg_shell)?;
        // Both before the popup's first commit (layer-shell and xdg-shell).
        self.layer.get_popup(popup.xdg_popup());
        popup.xdg_popup().grab(seat, serial);
        popup.wl_surface().commit();
        Ok(popup)
    }

    /// `true` when the menu consumes the event: a right press with no menu, every event on the
    /// popup, and a press on another surface (it closes the menu).
    pub fn menu_pointer(
        &mut self,
        pointer: &WlPointer,
        event: &PointerEvent,
        qh: &QueueHandle<State>,
    ) -> bool {
        let Some(menu) = &mut self.menu else {
            if let PointerEventKind::Press {
                button: BTN_RIGHT,
                serial,
                ..
            } = event.kind
            {
                self.menu_open(pointer, &event.surface, event.position, serial, qh);
                return true;
            }
            return false;
        };
        if &event.surface != menu.popup.wl_surface() {
            if let PointerEventKind::Press { .. } = event.kind {
                self.menu_close("press");
                return true;
            }
            return false;
        }
        let at = menu.at;
        let (x, y) = event.position;
        let confirm = menu.kind == Kind::Confirm;
        let row = if confirm {
            button_at(x, y)
        } else {
            row_at(x, y, menu.items.len())
        };
        match event.kind {
            PointerEventKind::Press {
                button: BTN_LEFT, ..
            } if confirm => menu.pressed = row,
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                self.menu_hover(row, qh)
            }
            PointerEventKind::Leave { .. } => self.menu_hover(None, qh),
            PointerEventKind::Release {
                button: BTN_LEFT,
                serial,
                ..
            } => {
                if confirm && menu.pressed.take() != row {
                    return true;
                }
                let Some(row) = row else {
                    return true;
                };
                let action = menu.items[row].0;
                if action == KeyAction::ConfirmEmpty {
                    self.confirm_empty();
                    return true;
                }
                println!("menu activate item={}", action.name());
                self.menu_close("activate");
                match action {
                    KeyAction::EmptyTrash => {
                        let center = (
                            (self.width as i32 - DIALOG.0) / 2,
                            (self.height as i32 - DIALOG.1) / 2,
                        );
                        self.show_popup(Kind::Confirm, pointer, center, serial, qh);
                    }
                    KeyAction::Cancel => (),
                    KeyAction::NewFolder | KeyAction::NewTextFile => {
                        self.new_entry(action, Some(at), qh)
                    }
                    KeyAction::Paste => {
                        if let Some(seat) = pointer_seat(pointer).cloned() {
                            self.paste(&seat, serial, Some(at), qh);
                        }
                    }
                    _ => {
                        if let Some(seat) = pointer_seat(pointer).cloned() {
                            self.key(action, &seat, serial, qh);
                        }
                    }
                }
            }
            _ => {}
        }
        true
    }

    pub fn confirm_empty(&mut self) {
        if !self
            .menu
            .as_ref()
            .is_some_and(|menu| menu.kind == Kind::Confirm)
        {
            return;
        }
        println!("menu activate item={}", KeyAction::ConfirmEmpty.name());
        self.menu_close("activate");
        if let Some(dir) = &self.trash {
            self.history.forget_restores();
            match fileops::empty_trash(dir) {
                Ok(()) => println!("trash emptied"),
                Err(e) => eprintln!("warning: empty trash: {e}"),
            }
        }
    }

    /// Draws the menu again with `row` in the theme's hover colour.
    fn menu_hover(&mut self, row: Option<usize>, qh: &QueueHandle<State>) {
        let Some(menu) = self.menu.as_mut().filter(|menu| menu.hovered != row) else {
            return;
        };
        menu.hovered = row;
        let name = row.map_or("none", |r| menu.items[r].0.name());
        println!("menu hover item={name}");
        let menu = self.menu.as_ref().expect("checked above");
        let buffer = self.menu_buffer(
            menu.kind,
            &menu.items,
            &menu.theme,
            menu.font.as_deref(),
            row,
            qh,
        );
        let buffer = match buffer {
            Ok(buffer) => buffer,
            Err(e) => {
                self.menu_close("error");
                return eprintln!("warning: menu: {e}");
            }
        };
        let menu = self.menu.as_mut().expect("checked above");
        let surface = menu.popup.wl_surface();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        surface.commit();
        std::mem::replace(&mut menu.buffer, buffer).destroy();
    }

    /// Destroys the hover parts, the popup and the menu buffer.
    pub fn menu_close(&mut self, reason: &str) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        if let Some(viewport) = menu.viewport {
            viewport.destroy();
        }
        // Destroys the xdg_popup, then the xdg_surface and the wl_surface.
        drop(menu.popup);
        menu.buffer.destroy();
        println!("menu close reason={reason}");
    }
}

impl PopupHandler for State {
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        popup: &Popup,
        config: PopupConfigure,
    ) {
        let Some(menu) = self.menu.as_ref().filter(|menu| &menu.popup == popup) else {
            return;
        };
        // SCTK sent `ack_configure` before this call.
        let surface = popup.wl_surface();
        surface.attach(Some(&menu.buffer), 0, 0);
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        surface.commit();
        let (x, y) = config.position;
        println!(
            "menu configure x={x} y={y} w={} h={}",
            config.width, config.height
        );
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, popup: &Popup) {
        if self.menu.as_ref().is_some_and(|menu| &menu.popup == popup) {
            self.menu_close("done");
        }
    }
}

/// `XdgShell::bind` also binds `zxdg_decoration_manager_v1`, whose dispatch needs this; the
/// desktop makes no windows.
impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {}

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        _: WindowConfigure,
        _: u32,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::{KeyAction, Kind, items, row_at};

    #[test]
    fn only_confirmation_buttons_are_clickable() {
        assert_eq!(super::button_at(90.0, 104.0), Some(0));
        assert_eq!(super::button_at(270.0, 104.0), Some(1));
        assert_eq!(super::button_at(180.0, 104.0), None);
        assert_eq!(super::button_at(270.0, 50.0), None);
        assert_eq!(super::button_at(350.0, 120.0), None);
        assert_eq!(
            items(Kind::Confirm, false),
            [(KeyAction::Cancel, "No"), (KeyAction::ConfirmEmpty, "Yes")]
        );
    }

    #[test]
    fn menu_items() {
        assert_eq!(
            items(Kind::Icon, true),
            [
                (KeyAction::Open, "Open"),
                (KeyAction::Cut, "Cut"),
                (KeyAction::Copy, "Copy"),
                (KeyAction::Rename, "Rename…"),
                (KeyAction::Trash, "Move to Trash"),
            ]
        );
        assert_eq!(
            items(Kind::Desktop, true),
            [
                (KeyAction::NewFolder, "New Folder"),
                (KeyAction::NewTextFile, "New Text File"),
                (KeyAction::Paste, "Paste")
            ]
        );
        // Nothing pasteable on the clipboard: no Paste.
        assert_eq!(
            items(Kind::Desktop, false),
            [
                (KeyAction::NewFolder, "New Folder"),
                (KeyAction::NewTextFile, "New Text File")
            ]
        );
    }

    #[test]
    fn menu_row_at() {
        for (x, y, row) in [
            (80.0, 0.0, None),
            (80.0, 1.0, Some(0)),
            (80.0, 28.9, Some(0)),
            (80.0, 29.0, Some(1)),
            (80.0, 140.9, Some(4)),
            (80.0, 141.0, None),
            (0.0, 15.0, None),
            (158.9, 15.0, Some(0)),
            (159.0, 15.0, None),
        ] {
            assert_eq!(row_at(x, y, 5), row, "({x}, {y})");
        }
    }

    #[test]
    fn right_press_changes() {
        use super::right_press_changes as changes;
        assert_eq!(
            changes(&[false, true, false], Some(2)),
            [(1, false), (2, true)]
        );
        assert_eq!(changes(&[true, true], Some(1)), []);
        assert_eq!(changes(&[true, false], None), []);
    }
}
