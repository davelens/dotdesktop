//! Desktop icons: one subsurface per entry of the desktop folder, each in a grid cell
//! (`positions.rs`). A selected icon has a highlight: a child subsurface below the icon that
//! covers its grid cell. An icon under an accepted drag that a drop goes into (a folder) has a
//! drop target highlight, the same subsurface as the selection highlight.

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

use crate::{State, label, positions::Cell, select::Rect};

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
    pub cell: Cell,
    pub position: (i32, i32),
    pub surface: WlSurface,
    subsurface: WlSubsurface,
    /// Label surface, a child of `surface`.
    pub label: Option<WlSurface>,
    /// `Label::height`; 0 without a label.
    label_height: u32,
    label_parts: Option<(WlSubsurface, WlBuffer)>,
    pub uri: String,
    /// The shared raster on `surface`: the drag icon of a drag from this icon.
    pub buffer: WlBuffer,
    highlight: Option<Highlight>,
    target: Option<Highlight>,
}

/// The selection or drop target highlight: a child of the icon surface, with the shared
/// highlight buffer.
struct Highlight {
    subsurface: WlSubsurface,
    surface: WlSurface,
    /// Scales the 1×1 buffer to the cell; `None` with a cell-size buffer.
    viewport: Option<WpViewport>,
}

impl Highlight {
    /// Sync mode: the parent's next commit applies it.
    fn new(
        icon: &WlSurface,
        subcompositor: &SubcompositorState,
        compositor: &CompositorState,
        viewporter: Option<&WpViewporter>,
        buffer: &WlBuffer,
        qh: &QueueHandle<State>,
    ) -> Highlight {
        let (subsurface, surface) = subcompositor.create_subsurface(icon.clone(), qh);
        subsurface.set_position(-ICON_X, -ICON_Y);
        subsurface.place_below(icon);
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
        icon.commit();
        Highlight {
            subsurface,
            surface,
            viewport,
        }
    }

    /// Unmaps the highlight at once; the shared buffer stays.
    fn destroy(self) {
        if let Some(viewport) = self.viewport {
            viewport.destroy();
        }
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

impl DesktopIcon {
    /// `buffer` is shared by all icons of one kind; `label` belongs to this icon.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        subcompositor: &SubcompositorState,
        parent: &WlSurface,
        entry: fileops::Entry,
        cell: Cell,
        buffer: &WlBuffer,
        label: Option<(WlBuffer, u32)>,
        uri: String,
        qh: &QueueHandle<State>,
    ) -> DesktopIcon {
        let (x, y) = cell_position(cell);
        let (subsurface, surface) = subcompositor.create_subsurface(parent.clone(), qh);
        subsurface.set_position(x, y);
        surface.attach(Some(buffer), 0, 0);
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        let label_height = label.as_ref().map_or(0, |(_, h)| *h);
        let label = label.map(|(buffer, _)| {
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
            cell,
            position: (x, y),
            surface,
            subsurface,
            label,
            label_height,
            label_parts,
            uri,
            buffer: buffer.clone(),
            highlight: None,
            target: None,
        }
    }

    /// Sync mode: the layer surface's next commit applies it; the label and highlights move along.
    pub fn move_to(&mut self, cell: Cell) {
        let (x, y) = cell_position(cell);
        self.subsurface.set_position(x, y);
        self.cell = cell;
        self.position = (x, y);
    }

    /// The band touches the icon square or the label; the cell margins do not count.
    pub fn touched_by(&self, band: &Rect) -> bool {
        icon_rects(self.position, self.label_height)
            .iter()
            .any(|r| r.intersects(band))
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
        self.highlight = Some(Highlight::new(
            &self.surface,
            subcompositor,
            compositor,
            viewporter,
            buffer,
            qh,
        ));
    }

    /// Unmaps the highlight at once; the shared buffer stays.
    pub fn unselect(&mut self) {
        if let Some(highlight) = self.highlight.take() {
            highlight.destroy();
        }
    }

    pub fn targeted(&self) -> bool {
        self.target.is_some()
    }

    /// Shows or removes the drop target highlight; sync mode: the parent's next commit applies it.
    pub fn set_target(
        &mut self,
        on: bool,
        subcompositor: &SubcompositorState,
        compositor: &CompositorState,
        viewporter: Option<&WpViewporter>,
        buffer: &WlBuffer,
        qh: &QueueHandle<State>,
    ) {
        if on && !self.targeted() {
            self.target = Some(Highlight::new(
                &self.surface,
                subcompositor,
                compositor,
                viewporter,
                buffer,
                qh,
            ));
        } else if let Some(target) = self.target.take_if(|_| !on) {
            target.destroy();
        }
    }

    /// Shows `buffer` on the label surface, or the icon's own label for `None`; sync mode: the
    /// parent's next commit applies it. Nothing without a label.
    pub fn show_label(&self, buffer: Option<&WlBuffer>) {
        let (Some(label), Some((_, own))) = (&self.label, &self.label_parts) else {
            return;
        };
        label.attach(Some(buffer.unwrap_or(own)), 0, 0);
        label.damage_buffer(0, 0, i32::MAX, i32::MAX);
        label.commit();
        self.surface.commit();
    }

    /// Unmaps the icon and its label at once; the shared icon buffer stays.
    pub fn destroy(mut self) {
        self.unselect();
        if let Some(target) = self.target.take() {
            target.destroy();
        }
        if let (Some(label), Some((subsurface, buffer))) = (self.label, self.label_parts) {
            subsurface.destroy();
            label.destroy();
            buffer.destroy();
        }
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

/// The icon square and the label of an icon at `(x, y)`; the label is 0 high without one.
pub fn icon_rects((x, y): (i32, i32), label_height: u32) -> [Rect; 2] {
    [
        Rect {
            x,
            y,
            w: SIZE as i32,
            h: SIZE as i32,
        },
        Rect {
            x: x + LABEL_OFFSET.0,
            y: y + LABEL_OFFSET.1,
            w: label::WIDTH as i32,
            h: label_height as i32,
        },
    ]
}

/// Grid rows on an output `height` pixels high; at least 1.
pub fn grid_rows(height: u32) -> u32 {
    (height.saturating_sub(2 * MARGIN as u32) / CELL_H as u32).max(1)
}

/// Top-left corner of the icon square of a grid cell.
pub fn cell_position((column, row): Cell) -> (i32, i32) {
    (
        MARGIN + column as i32 * CELL_W + ICON_X,
        MARGIN + row as i32 * CELL_H + ICON_Y,
    )
}

/// The grid cell under a layer-surface position; the row is clamped to the grid.
pub fn cell_at((x, y): (i32, i32), rows: u32) -> Cell {
    let column = (x - MARGIN).max(0) / CELL_W;
    let row = ((y - MARGIN).max(0) / CELL_H).min(rows as i32 - 1);
    (column as u32, row as u32)
}

#[cfg(test)]
mod tests {
    use super::{cell_at, cell_position, grid_rows, icon_rects};
    use crate::select::Rect;

    #[test]
    fn band_touches_label_only() {
        let [square, label] = icon_rects((32, 24), 18);
        assert_eq!(
            square,
            Rect {
                x: 32,
                y: 24,
                w: 64,
                h: 64
            }
        );
        assert_eq!(
            label,
            Rect {
                x: 16,
                y: 92,
                w: 96,
                h: 18
            }
        );
        let band = Rect::from_corners((200, 95), (100, 100));
        assert!(label.intersects(&band));
        assert!(!square.intersects(&band));
    }

    #[test]
    fn grid_first_column() {
        assert_eq!(cell_position((0, 0)), (32, 24));
        assert_eq!(cell_position((0, 1)), (32, 134));
        assert_eq!(cell_position((0, 2)), (32, 244));
        assert_eq!(grid_rows(720), 6);
    }

    #[test]
    fn cell_at_grid() {
        assert_eq!(cell_at((640, 360), 6), (6, 3));
        assert_eq!(cell_at((640, 386), 6), (6, 3));
        assert_eq!(cell_at((0, 0), 6), (0, 0));
        assert_eq!(cell_at((-5, -5), 6), (0, 0));
        assert_eq!(cell_at((15, 15), 6), (0, 0));
        assert_eq!(cell_at((16, 16), 6), (0, 0));
        assert_eq!(cell_at((112, 126), 6), (1, 1));
        assert_eq!(cell_at((40, 5000), 6), (0, 5));
        for c in (0..3).flat_map(|column| (0..6).map(move |row| (column, row))) {
            assert_eq!(cell_at(cell_position(c), 6), c);
        }
    }

    #[test]
    fn grid_wraps_to_next_column() {
        assert_eq!(cell_position((1, 0)), (128, 24));
    }

    #[test]
    fn grid_low_output_has_one_row() {
        assert_eq!(grid_rows(100), 1);
        assert_eq!(grid_rows(0), 1);
    }
}
