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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    File(fileops::Entry),
    Computer,
    Trash,
}

impl Item {
    pub fn file(&self) -> Option<&fileops::Entry> {
        match self {
            Self::File(entry) => Some(entry),
            _ => None,
        }
    }

    // A slash cannot occur in a desktop file name.
    pub fn position_key(&self) -> &str {
        match self {
            Self::File(entry) => &entry.name,
            Self::Computer => "/computer",
            Self::Trash => "/trash",
        }
    }

    pub fn default_cell(&self, grid: Grid) -> Option<Cell> {
        let last = grid.columns - 1;
        match self {
            Self::File(_) => None,
            Self::Computer if grid.rows > 1 => Some((last, grid.rows - 2)),
            Self::Computer => Some((last.saturating_sub(1), 0)),
            Self::Trash => Some((last, grid.rows - 1)),
        }
    }
}

pub struct DesktopIcon {
    pub entry: Item,
    pub cell: Cell,
    pub position: (i32, i32),
    pub surface: WlSurface,
    subsurface: WlSubsurface,
    /// Label surface, a child of `surface`.
    pub label: Option<WlSurface>,
    /// `Label::height`; 0 without a label.
    label_height: u32,
    label_parts: Option<(WlSubsurface, WlBuffer)>,
    /// Show the icon and label buffers (drawn at the output scale) at their logical sizes;
    /// `None` without `wp_viewporter` (buffers at scale 1).
    viewport: Option<WpViewport>,
    label_viewport: Option<WpViewport>,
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
    /// `buffer` is shared by all icons of one kind; `label` (buffer, logical height) belongs to
    /// this icon.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        subcompositor: &SubcompositorState,
        viewporter: Option<&WpViewporter>,
        parent: &WlSurface,
        entry: Item,
        cell: Cell,
        grid: Grid,
        buffer: &WlBuffer,
        label: Option<(WlBuffer, u32)>,
        uri: String,
        qh: &QueueHandle<State>,
    ) -> DesktopIcon {
        let viewport_of = |surface: &WlSurface, w: u32, h: u32| {
            viewporter.map(|viewporter| {
                let viewport = viewporter.get_viewport(surface, qh, ());
                viewport.set_destination(w as i32, h as i32);
                viewport
            })
        };
        let (x, y) = grid.position(cell);
        let (subsurface, surface) = subcompositor.create_subsurface(parent.clone(), qh);
        subsurface.set_position(x, y);
        let viewport = viewport_of(&surface, SIZE, SIZE);
        surface.attach(Some(buffer), 0, 0);
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        let label_height = label.as_ref().map_or(0, |(_, h)| *h);
        let mut label_viewport = None;
        let label = label.map(|(buffer, _)| {
            let (subsurface, label) = subcompositor.create_subsurface(surface.clone(), qh);
            subsurface.set_position(LABEL_OFFSET.0, LABEL_OFFSET.1);
            label_viewport = viewport_of(&label, label::WIDTH, label_height);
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
            viewport,
            label_viewport,
            uri,
            buffer: buffer.clone(),
            highlight: None,
            target: None,
        }
    }

    /// Sync mode: the layer surface's next commit applies it; the label and highlights move along.
    pub fn move_to(&mut self, cell: Cell, grid: Grid) {
        let (x, y) = grid.position(cell);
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

    /// Shows a new shared highlight buffer on the selection and drop target highlights; sync
    /// mode: the parent's next commit applies it.
    pub fn set_highlight_buffer(&self, buffer: &WlBuffer) {
        for highlight in [&self.highlight, &self.target].into_iter().flatten() {
            highlight.surface.attach(Some(buffer), 0, 0);
            highlight.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
            highlight.surface.commit();
        }
        self.surface.commit();
    }

    /// Shows `buffer` (with its logical height) on the label surface, or the icon's own label for
    /// `None`; sync mode: the parent's next commit applies it. Nothing without a label.
    pub fn show_label(&self, buffer: Option<(&WlBuffer, u32)>) {
        let (Some(label), Some((_, own))) = (&self.label, &self.label_parts) else {
            return;
        };
        let (buffer, height) = buffer.unwrap_or((own, self.label_height));
        if let Some(viewport) = &self.label_viewport {
            viewport.set_destination(label::WIDTH as i32, height as i32);
        }
        label.attach(Some(buffer), 0, 0);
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
        for viewport in [self.viewport, self.label_viewport].into_iter().flatten() {
            viewport.destroy();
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

/// The icon grid of an output: the cells that fit between equal left and right margins. Column 0
/// starts at the left margin and the last column ends at the right margin; the width left over
/// spreads over the gaps between the columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub columns: u32,
    pub rows: u32,
    /// Pixels from the left edge of column 0 to the left edge of the last column.
    span: i32,
}

impl Grid {
    pub fn new(width: u32, height: u32) -> Grid {
        let inner = width.saturating_sub(2 * MARGIN as u32) as i32;
        let columns = (inner / CELL_W).max(1) as u32;
        Grid {
            columns,
            rows: grid_rows(height),
            span: (inner - CELL_W).max(0),
        }
    }

    pub fn contains(&self, (column, row): Cell) -> bool {
        column < self.columns && row < self.rows
    }

    /// Left edge of a column, from the left margin; columns right of the last one keep the step.
    fn left(&self, column: u32) -> i32 {
        match self.columns {
            1 => column as i32 * CELL_W,
            n => (i64::from(column) * i64::from(self.span) / i64::from(n - 1)) as i32,
        }
    }

    /// Top-left corner of the icon square of a grid cell.
    pub fn position(&self, (column, row): Cell) -> (i32, i32) {
        (
            MARGIN + self.left(column) + ICON_X,
            MARGIN + row as i32 * CELL_H + ICON_Y,
        )
    }

    /// The grid cell under a layer-surface position, clamped to the grid; a gap between two
    /// columns belongs to the left one.
    pub fn cell_at(&self, (x, y): (i32, i32)) -> Cell {
        let column = match self.columns {
            1 => 0,
            n => {
                let x = i64::from((x - MARGIN).max(0));
                (x * i64::from(n - 1) / i64::from(self.span)).min(i64::from(n - 1)) as u32
            }
        };
        let row = ((y - MARGIN).max(0) / CELL_H).min(self.rows as i32 - 1);
        (column, row as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::{CELL_W, Grid, ICON_X, MARGIN, grid_rows, icon_rects};
    use crate::select::Rect;

    const WIDTHS: [u32; 8] = [100, 200, 1280, 1366, 1916, 1920, 2560, 3840];

    #[test]
    fn shortcut_positions_do_not_share_file_names() {
        use super::Item;
        let grid = Grid::new(1280, 720);
        for (item, name, cell) in [
            (Item::Computer, "My computer", (12, 4)),
            (Item::Trash, "Trash", (12, 5)),
        ] {
            let file = Item::File(fileops::Entry {
                name: name.into(),
                path: name.into(),
                kind: fileops::Kind::File,
            });
            assert_eq!(item.default_cell(grid), Some(cell));
            assert_ne!(file.position_key(), item.position_key());
            assert!(item.position_key().contains('/'));
        }
    }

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
        let grid = Grid::new(1280, 720);
        assert_eq!((grid.columns, grid.rows), (13, 6));
        assert_eq!(grid.position((0, 0)), (32, 24));
        assert_eq!(grid.position((0, 1)), (32, 134));
        assert_eq!(grid.position((0, 2)), (32, 244));
        assert_eq!(grid_rows(720), 6);
    }

    #[test]
    fn cell_at_grid() {
        let grid = Grid::new(1280, 720);
        assert_eq!(grid.cell_at((640, 360)), (6, 3));
        assert_eq!(grid.cell_at((640, 386)), (6, 3));
        assert_eq!(grid.cell_at((0, 0)), (0, 0));
        assert_eq!(grid.cell_at((-5, -5)), (0, 0));
        assert_eq!(grid.cell_at((15, 15)), (0, 0));
        assert_eq!(grid.cell_at((16, 16)), (0, 0));
        assert_eq!(grid.cell_at((112, 126)), (1, 1));
        assert_eq!(grid.cell_at((40, 5000)), (0, 5));
    }

    #[test]
    fn cell_at_clamps_to_last_column() {
        let grid = Grid::new(1920, 1080);
        assert_eq!(grid.cell_at((1919, 30)), (18, 0));
        assert_eq!(grid.cell_at((5000, 30)), (18, 0));
        assert_eq!(Grid::new(100, 720).cell_at((90, 30)), (0, 0));
    }

    #[test]
    fn cell_at_round_trip() {
        for width in WIDTHS {
            let grid = Grid::new(width, 720);
            for cell in (0..grid.columns).flat_map(|c| (0..grid.rows).map(move |r| (c, r))) {
                assert_eq!(grid.cell_at(grid.position(cell)), cell, "{width} {cell:?}");
            }
        }
    }

    #[test]
    fn grid_margins_are_equal() {
        for width in WIDTHS.into_iter().filter(|w| *w >= 2 * 96 + 32) {
            let grid = Grid::new(width, 720);
            let (x, _) = grid.position((grid.columns - 1, 0));
            assert_eq!(width as i32 - (x - ICON_X + CELL_W), MARGIN, "{width}");
        }
        let grid = Grid::new(1920, 1080);
        assert_eq!((grid.columns, grid.rows), (19, 9));
        assert_eq!(grid.position((1, 0)), (131, 24));
        assert_eq!(grid.position((2, 0)), (231, 24));
        assert_eq!(grid.position((18, 0)), (1824, 24));
    }

    #[test]
    fn grid_wraps_to_next_column() {
        assert_eq!(Grid::new(1280, 720).position((1, 0)), (128, 24));
    }

    #[test]
    fn grid_low_output_has_one_row() {
        assert_eq!(grid_rows(100), 1);
        assert_eq!(grid_rows(0), 1);
    }
}
