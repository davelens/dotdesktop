//! Desktop icons: one subsurface per entry of the desktop folder, placed in a grid.

use smithay_client_toolkit::{
    reexports::client::{
        QueueHandle,
        protocol::{wl_buffer::WlBuffer, wl_subsurface::WlSubsurface, wl_surface::WlSurface},
    },
    subcompositor::SubcompositorState,
};

use crate::State;

pub const SIZE: u32 = 64;
const CELL_W: i32 = 96;
const CELL_H: i32 = 110;
const MARGIN: i32 = 16;
/// Offset of the icon square in its cell.
const ICON_X: i32 = 16;
const ICON_Y: i32 = 8;
/// Top-left corner of the label relative to the icon square.
pub const LABEL_OFFSET: (i32, i32) = (-ICON_X, SIZE as i32 + 4);

pub struct DesktopIcon {
    pub surface: WlSurface,
    _subsurface: WlSubsurface,
    /// Label surface, a child of `surface`.
    pub label: Option<WlSurface>,
    /// Kept for M1d, which destroys them with the icon.
    _label_parts: Option<(WlSubsurface, WlBuffer)>,
    pub uri: String,
}

impl DesktopIcon {
    /// `buffer` is shared by all icons of one kind; `label` belongs to this icon.
    pub fn new(
        subcompositor: &SubcompositorState,
        parent: &WlSurface,
        (x, y): (i32, i32),
        buffer: &WlBuffer,
        label: Option<WlBuffer>,
        uri: String,
        qh: &QueueHandle<State>,
    ) -> DesktopIcon {
        let (subsurface, surface) = subcompositor.create_subsurface(parent.clone(), qh);
        subsurface.set_position(x, y);
        surface.attach(Some(buffer), 0, 0);
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        let label = label.map(|buffer| {
            let (subsurface, label) = subcompositor.create_subsurface(surface.clone(), qh);
            subsurface.set_position(LABEL_OFFSET.0, LABEL_OFFSET.1);
            label.attach(Some(&buffer), 0, 0);
            label.damage_buffer(0, 0, i32::MAX, i32::MAX);
            // Sync mode: the icon's commit below applies it.
            label.commit();
            (label, (subsurface, buffer))
        });
        // Sync mode: the parent's next commit shows it.
        surface.commit();
        let (label, label_parts) = label.unzip();
        DesktopIcon {
            surface,
            _subsurface: subsurface,
            label,
            _label_parts: label_parts,
            uri,
        }
    }
}

/// Top-left corner of the icon square of grid cell `index`, column-major, for an output
/// `height` pixels high.
pub fn grid_position(index: usize, height: u32) -> (i32, i32) {
    let rows = (height.saturating_sub(2 * MARGIN as u32) / CELL_H as u32).max(1) as usize;
    let (column, row) = ((index / rows) as i32, (index % rows) as i32);
    (
        MARGIN + column * CELL_W + ICON_X,
        MARGIN + row * CELL_H + ICON_Y,
    )
}

#[cfg(test)]
mod tests {
    use super::grid_position;

    #[test]
    fn grid_first_column() {
        assert_eq!(grid_position(0, 720), (32, 24));
        assert_eq!(grid_position(1, 720), (32, 134));
        assert_eq!(grid_position(2, 720), (32, 244));
    }

    #[test]
    fn grid_wraps_to_next_column() {
        assert_eq!(grid_position(6, 720), (128, 24));
    }

    #[test]
    fn grid_low_output_has_one_row() {
        assert_eq!(grid_position(1, 100), (128, 24));
    }
}
