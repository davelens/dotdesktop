//! The context menu: a right press opens an `xdg_popup` with the layer surface as parent; a left
//! release on an item runs the item's key action; Escape, a press outside the menu, or the
//! compositor's `popup_done` closes it. No keyboard navigation in the menu.

use std::{error::Error, fs};

use ab_glyph::FontRef;
use smithay_client_toolkit::{
    compositor::{Region, Surface},
    reexports::{
        client::{
            Connection, QueueHandle,
            protocol::{
                wl_buffer::WlBuffer, wl_pointer::WlPointer, wl_subsurface::WlSubsurface,
                wl_surface::WlSurface,
            },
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
};

const BTN_RIGHT: u32 = 0x111;
pub const WIDTH: i32 = 160;
pub const ITEM_H: i32 = 28;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Icon,
    Desktop,
}

/// Labels and order of the Nautilus 51.2 `selection-menu` and `background-menu`, mnemonics removed.
pub fn items(kind: Kind) -> &'static [(KeyAction, &'static str)] {
    match kind {
        Kind::Icon => &[
            (KeyAction::Open, "Open"),
            (KeyAction::Cut, "Cut"),
            (KeyAction::Copy, "Copy"),
            (KeyAction::Rename, "Rename…"),
            (KeyAction::Trash, "Move to Trash"),
        ],
        Kind::Desktop => &[(KeyAction::Paste, "Paste")],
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

pub struct Menu {
    popup: Popup,
    kind: Kind,
    buffer: WlBuffer,
    /// Shows the menu buffer (drawn at the output scale) at its logical size; `None` without
    /// `wp_viewporter`.
    viewport: Option<WpViewport>,
    /// The hover highlight; `None` without `wp_viewporter`.
    hover: Option<(WlSubsurface, WlSurface, WpViewport)>,
    hovered: Option<usize>,
}

impl State {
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
        self.apply_changes(right_press_changes(&self.selection(), hit), qh);
        if let Some(i) = hit {
            self.cursor = Some(self.icons[i].uri.clone());
        }
        if self.xdg_shell.is_none() {
            return;
        }
        let (x, y) = self.layer_pos(surface, px, py);
        let kind = match hit {
            Some(_) => Kind::Icon,
            None => Kind::Desktop,
        };
        let labels: Vec<&str> = items(kind).iter().map(|(_, label)| *label).collect();
        // Font bytes live only until the menu is drawn.
        let data = self.font.as_ref().and_then(|path| fs::read(path).ok());
        let font = data
            .as_deref()
            .and_then(|d| FontRef::try_from_slice(d).ok());
        if font.is_none() {
            eprintln!("warning: menu: no font");
        }
        let pixels = label::render_menu(font.as_ref(), &labels, self.scale);
        drop(font);
        drop(data);
        let h = 2 + ITEM_H * labels.len() as i32;
        let fill = |bytes: &mut [u8]| bytes.copy_from_slice(&pixels);
        let (bw, bh) = (
            label::scaled(WIDTH as u32, self.scale),
            label::scaled(h as u32, self.scale),
        );
        let popup = shm_buffer(&self.shm, bw, bh, fill, qh).and_then(|buffer| {
            match self.menu_popup(pointer, (x, y), h, serial, qh) {
                Ok(popup) => Ok((popup, buffer)),
                Err(e) => {
                    buffer.destroy();
                    Err(e)
                }
            }
        });
        let (popup, buffer) = match popup {
            Ok(made) => made,
            Err(e) => return eprintln!("warning: menu: {e}"),
        };
        let viewport = self.viewporter.as_ref().map(|viewporter| {
            let viewport = viewporter.get_viewport(popup.wl_surface(), qh, ());
            viewport.set_destination(WIDTH, h);
            viewport
        });
        let hover = self.viewporter.as_ref().map(|viewporter| {
            let (subsurface, surface) = self
                .subcompositor
                .create_subsurface(popup.wl_surface().clone(), qh);
            let viewport = viewporter.get_viewport(&surface, qh, ());
            match Region::new(&self.compositor_state) {
                Ok(region) => surface.set_input_region(Some(region.wl_region())),
                Err(e) => eprintln!("warning: menu hover input region: {e}"),
            }
            (subsurface, surface, viewport)
        });
        let names: Vec<&str> = items(kind).iter().map(|(a, _)| a.name()).collect();
        let kind_name = match kind {
            Kind::Icon => "icon",
            Kind::Desktop => "desktop",
        };
        println!(
            "menu open kind={kind_name} x={x} y={y} items={}",
            names.join(",")
        );
        self.menu = Some(Menu {
            popup,
            kind,
            buffer,
            viewport,
            hover,
            hovered: None,
        });
    }

    /// The popup at layer position `(x, y)`, with the grab and the first commit without a buffer.
    fn menu_popup(
        &self,
        pointer: &WlPointer,
        (x, y): (i32, i32),
        h: i32,
        serial: u32,
        qh: &QueueHandle<State>,
    ) -> Result<Popup, Box<dyn Error>> {
        let xdg_shell = self.xdg_shell.as_ref().ok_or("no xdg_wm_base")?;
        let seat = pointer_seat(pointer).ok_or("pointer without seat")?;
        let positioner = XdgPositioner::new(xdg_shell)?;
        positioner.set_size(WIDTH, h);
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
        let Some(menu) = &self.menu else {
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
        let kind = menu.kind;
        let (x, y) = event.position;
        let row = row_at(x, y, items(kind).len());
        match event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                self.menu_hover(row)
            }
            PointerEventKind::Leave { .. } => self.menu_hover(None),
            PointerEventKind::Release {
                button: BTN_LEFT,
                serial,
                ..
            } => {
                let Some(row) = row else {
                    return true;
                };
                let action = items(kind)[row].0;
                println!("menu activate item={}", action.name());
                self.menu_close("activate");
                if let Some(seat) = pointer_seat(pointer).cloned() {
                    self.key(action, &seat, serial, qh);
                }
            }
            _ => {}
        }
        true
    }

    fn menu_hover(&mut self, row: Option<usize>) {
        let Some(menu) = self.menu.as_mut().filter(|menu| menu.hovered != row) else {
            return;
        };
        menu.hovered = row;
        let name = row.map_or("none", |r| items(menu.kind)[r].0.name());
        println!("menu hover item={name}");
        let Some((subsurface, surface, viewport)) = &menu.hover else {
            return;
        };
        match row {
            Some(r) => {
                subsurface.set_position(1, 1 + ITEM_H * r as i32);
                viewport.set_destination(WIDTH - 2, ITEM_H);
                surface.attach(Some(&self.highlight_buffer), 0, 0);
                surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
            }
            None => surface.attach(None, 0, 0),
        }
        surface.commit();
        // Sync mode: the subsurface changes apply with this commit.
        menu.popup.wl_surface().commit();
    }

    /// Destroys the hover parts, the popup and the menu buffer.
    pub fn menu_close(&mut self, reason: &str) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        if let Some((subsurface, surface, viewport)) = menu.hover {
            viewport.destroy();
            subsurface.destroy();
            surface.destroy();
        }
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
    fn menu_items() {
        assert_eq!(
            items(Kind::Icon),
            [
                (KeyAction::Open, "Open"),
                (KeyAction::Cut, "Cut"),
                (KeyAction::Copy, "Copy"),
                (KeyAction::Rename, "Rename…"),
                (KeyAction::Trash, "Move to Trash"),
            ]
        );
        assert_eq!(items(Kind::Desktop), [(KeyAction::Paste, "Paste")]);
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
