//! Icon selection: a left press selects only the pressed icon, a press on the empty desktop
//! clears; each selected icon shows a highlight subsurface (see `icon.rs`). A press on an icon of
//! a multi-selection keeps it until the release. A left drag on the empty desktop is the rubber
//! band: one rectangle subsurface, and the selection is exactly the icons it touches.

use smithay_client_toolkit::{
    compositor::Region,
    reexports::{
        client::{
            QueueHandle,
            protocol::{wl_pointer::WlPointer, wl_subsurface::WlSubsurface, wl_surface::WlSurface},
        },
        protocols::wp::viewporter::client::wp_viewport::WpViewport,
    },
    shell::WaylandSurface,
};

use crate::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// At least 1×1: `wp_viewport.set_destination` with a zero size is a protocol error.
    pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> Rect {
        Rect {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (a.0 - b.0).abs().max(1),
            h: (a.1 - b.1).abs().max(1),
        }
    }

    /// Half-open: rectangles that only share an edge do not intersect; a zero-size rectangle
    /// intersects nothing.
    pub fn intersects(&self, other: &Rect) -> bool {
        [self.w, self.h, other.w, other.h].iter().all(|&n| n > 0)
            && self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }
}

/// A press on a selected icon of a multi-selection changes nothing until the release.
pub fn press_keeps(selected: &[bool], hit: Option<usize>) -> bool {
    hit.is_some_and(|i| selected[i]) && selected.iter().filter(|&&s| s).count() > 1
}

/// The changes that make the selection equal to the icons that the band touches.
pub fn band_changes(selected: &[bool], touched: &[bool]) -> Vec<(usize, bool)> {
    (0..selected.len())
        .filter(|&i| selected[i] != touched[i])
        .map(|i| (i, touched[i]))
        .collect()
}

/// A left press on the empty desktop, until the release.
pub struct Band {
    pub pointer: WlPointer,
    /// The press position, layer-local.
    pub start: (i32, i32),
    pub started: bool,
    /// The rectangle after the threshold; `None` without `wp_viewporter`.
    rect: Option<(WlSubsurface, WlSurface, WpViewport)>,
}

impl Band {
    pub fn new(pointer: WlPointer, start: (i32, i32)) -> Band {
        Band {
            pointer,
            start,
            started: false,
            rect: None,
        }
    }
}

/// The `(icon index, new selected state)` changes of a left press on icon `hit` (`None`: the
/// empty desktop): every other selected icon is unselected, then `hit` is selected.
pub fn press_changes(selected: &[bool], hit: Option<usize>) -> Vec<(usize, bool)> {
    let mut changes: Vec<(usize, bool)> = (0..selected.len())
        .filter(|&i| selected[i] && Some(i) != hit)
        .map(|i| (i, false))
        .collect();
    if let Some(i) = hit.filter(|&i| !selected[i]) {
        changes.push((i, true));
    }
    changes
}

impl State {
    fn selection(&self) -> Vec<bool> {
        self.icons.iter().map(|icon| icon.selected()).collect()
    }

    /// `true` when the press keeps a multi-selection: the release then selects only `hit`.
    pub fn press_select(&mut self, hit: Option<usize>, qh: &QueueHandle<State>) -> bool {
        let selected = self.selection();
        if press_keeps(&selected, hit) {
            return true;
        }
        self.apply_changes(press_changes(&selected, hit), qh);
        false
    }

    /// The release of a press that kept a multi-selection.
    pub fn release_select(&mut self, hit: usize, qh: &QueueHandle<State>) {
        let changes = press_changes(&self.selection(), Some(hit));
        self.apply_changes(changes, qh);
    }

    /// A band motion to `pos`; `band.started` is set. One layer commit for the rectangle and the
    /// highlights (sync mode).
    pub fn band_motion(&mut self, band: &mut Band, pos: (i32, i32), qh: &QueueHandle<State>) {
        let rect = Rect::from_corners(band.start, pos);
        if band.rect.is_none()
            && let Some(viewporter) = &self.viewporter
        {
            // A new subsurface is the top-most of its siblings: above the icons.
            let (subsurface, surface) = self
                .subcompositor
                .create_subsurface(self.layer.wl_surface().clone(), qh);
            let viewport = viewporter.get_viewport(&surface, qh, ());
            surface.attach(Some(&self.highlight_buffer), 0, 0);
            surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
            match Region::new(&self.compositor_state) {
                Ok(region) => surface.set_input_region(Some(region.wl_region())),
                Err(e) => eprintln!("warning: band input region: {e}"),
            }
            band.rect = Some((subsurface, surface, viewport));
        }
        let touched: Vec<bool> = self
            .icons
            .iter()
            .map(|icon| icon.touched_by(&rect))
            .collect();
        let changes = band_changes(&self.selection(), &touched);
        self.apply_changes_uncommitted(changes, qh);
        if let Some((subsurface, surface, viewport)) = &band.rect {
            subsurface.set_position(rect.x, rect.y);
            viewport.set_destination(rect.w, rect.h);
            surface.commit();
        }
        self.layer.commit();
    }

    /// Unmaps the rectangle at once and prints the band end, when the band started.
    pub fn band_end(&mut self, band: Band) {
        if let Some((subsurface, surface, viewport)) = band.rect {
            viewport.destroy();
            subsurface.destroy();
            surface.destroy();
        }
        if band.started {
            let n = self.icons.iter().filter(|icon| icon.selected()).count();
            println!("band end selected={n}");
        }
    }

    /// Prints and applies the changes with one layer commit; nothing for no change.
    fn apply_changes(&mut self, changes: Vec<(usize, bool)>, qh: &QueueHandle<State>) {
        if self.apply_changes_uncommitted(changes, qh) {
            // Sync mode: the new highlights apply with this commit.
            self.layer.commit();
        }
    }

    /// `true` when anything changed; the caller commits the layer surface.
    fn apply_changes_uncommitted(
        &mut self,
        changes: Vec<(usize, bool)>,
        qh: &QueueHandle<State>,
    ) -> bool {
        if changes.is_empty() {
            return false;
        }
        for (i, select) in changes {
            let icon = &mut self.icons[i];
            if select {
                println!("select uri={}", icon.uri);
                icon.select(
                    &self.subcompositor,
                    &self.compositor_state,
                    self.viewporter.as_ref(),
                    &self.highlight_buffer,
                    qh,
                );
            } else {
                println!("unselect uri={}", icon.uri);
                icon.unselect();
            }
        }
        let n = self.icons.iter().filter(|icon| icon.selected()).count();
        println!("selected={n}");
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Rect, band_changes, press_changes, press_keeps};

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn rect_from_reversed_corners() {
        assert_eq!(
            Rect::from_corners((200, 40), (80, 100)),
            rect(80, 40, 120, 60)
        );
    }

    #[test]
    fn rect_from_corners_min_size() {
        assert_eq!(Rect::from_corners((10, 10), (30, 10)), rect(10, 10, 20, 1));
    }

    #[test]
    fn rect_edges_do_not_intersect() {
        assert!(!rect(0, 0, 10, 10).intersects(&rect(10, 0, 10, 10)));
        assert!(rect(0, 0, 10, 10).intersects(&rect(9, 9, 10, 10)));
        assert!(!rect(5, 0, 0, 10).intersects(&rect(0, 0, 10, 10)));
    }

    #[test]
    fn press_keeps_multi_selection() {
        assert!(press_keeps(&[true, true], Some(0)));
        assert!(!press_keeps(&[true, false], Some(0)));
        assert!(!press_keeps(&[true, true, false], Some(2)));
        assert!(!press_keeps(&[true, true], None));
    }

    #[test]
    fn band_changes_index_order() {
        assert_eq!(
            band_changes(&[true, false, false], &[false, true, false]),
            [(0, false), (1, true)]
        );
        assert_eq!(band_changes(&[true, false], &[true, false]), []);
    }

    #[test]
    fn press_other_icon_switches() {
        assert_eq!(
            press_changes(&[true, false], Some(1)),
            [(0, false), (1, true)]
        );
    }

    #[test]
    fn press_only_selected_icon_changes_nothing() {
        assert_eq!(press_changes(&[false, true], Some(1)), []);
    }

    #[test]
    fn press_empty_desktop_clears() {
        assert_eq!(
            press_changes(&[true, false, true], None),
            [(0, false), (2, false)]
        );
    }

    #[test]
    fn press_empty_desktop_nothing_selected() {
        assert_eq!(press_changes(&[false, false], None), []);
    }

    #[test]
    fn press_icon_nothing_selected() {
        assert_eq!(press_changes(&[false, false], Some(0)), [(0, true)]);
    }
}
