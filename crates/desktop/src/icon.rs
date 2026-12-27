//! Desktop icons: one subsurface per entry of the desktop folder, placed in a grid. A selected
//! icon has a highlight: a child subsurface below the icon that covers its grid cell.

use smithay_client_toolkit::{
    compositor::{CompositorState, Region},
    reexports::{
        client::{
            QueueHandle,
            protocol::{wl_buffer::WlBuffer, wl_subsurface::WlSubsurface, wl_surface::WlSurface},
        },
        protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    subcompositor::SubcompositorState,
};

use crate::State;

pub const SIZE: u32 = 64;
pub const CELL_W: i32 = 96;
pub const CELL_H: i32 = 110;
const MARGIN: i32 = 16;
/// Offset of the icon square in its cell.
const ICON_X: i32 = 16;
const ICON_Y: i32 = 8;
/// Top-left corner of the label relative to the icon square.
pub const LABEL_OFFSET: (i32, i32) = (-ICON_X, SIZE as i32 + 4);

pub struct DesktopIcon {
    pub entry: fileops::Entry,
    pub position: (i32, i32),
    pub surface: WlSurface,
    subsurface: WlSubsurface,
    /// Label surface, a child of `surface`.
    pub label: Option<WlSurface>,
    label_parts: Option<(WlSubsurface, WlBuffer)>,
    pub uri: String,
    highlight: Option<Highlight>,
}

/// The selection highlight: a child of the icon surface, with the shared highlight buffer.
struct Highlight {
    subsurface: WlSubsurface,
    surface: WlSurface,
    /// Scales the 1×1 buffer to the cell; `None` with a cell-size buffer.
    viewport: Option<WpViewport>,
}

impl DesktopIcon {
    /// `buffer` is shared by all icons of one kind; `label` belongs to this icon.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        subcompositor: &SubcompositorState,
        parent: &WlSurface,
        entry: fileops::Entry,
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
            entry,
            position: (x, y),
            surface,
            subsurface,
            label,
            label_parts,
            uri,
            highlight: None,
        }
    }

    pub fn selected(&self) -> bool {
        self.highlight.is_some()
    }

    /// Shows the highlight; sync mode: the parent's next commit applies it.
    pub fn select(
        &mut self,
        subcompositor: &SubcompositorState,
        compositor: &CompositorState,
        viewporter: Option<&WpViewporter>,
        buffer: &WlBuffer,
        qh: &QueueHandle<State>,
    ) {
        if self.selected() {
            return;
        }
        let (subsurface, surface) = subcompositor.create_subsurface(self.surface.clone(), qh);
        subsurface.set_position(-ICON_X, -ICON_Y);
        subsurface.place_below(&self.surface);
        let viewport = viewporter.map(|viewporter| {
            let viewport = viewporter.get_viewport(&surface, qh, ());
            viewport.set_destination(CELL_W, CELL_H);
            viewport
        });
        surface.attach(Some(buffer), 0, 0);
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        // Empty input region: a press on the cell margin goes to the layer surface.
        match Region::new(compositor) {
            Ok(region) => surface.set_input_region(Some(region.wl_region())),
            Err(e) => eprintln!("warning: highlight input region: {e}"),
        }
        surface.commit();
        self.surface.commit();
        self.highlight = Some(Highlight {
            subsurface,
            surface,
            viewport,
        });
    }

    /// Unmaps the highlight at once; the shared buffer stays.
    pub fn unselect(&mut self) {
        let Some(highlight) = self.highlight.take() else {
            return;
        };
        if let Some(viewport) = highlight.viewport {
            viewport.destroy();
        }
        highlight.subsurface.destroy();
        highlight.surface.destroy();
    }

    /// Sync mode: the parent's next commit applies it.
    pub fn set_position(&mut self, (x, y): (i32, i32)) {
        self.subsurface.set_position(x, y);
        self.position = (x, y);
    }

    /// Unmaps the icon and its label at once; the shared icon buffer stays.
    pub fn destroy(mut self) {
        self.unselect();
        if let (Some(label), Some((subsurface, buffer))) = (self.label, self.label_parts) {
            subsurface.destroy();
            label.destroy();
            buffer.destroy();
        }
        self.subsurface.destroy();
        self.surface.destroy();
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
