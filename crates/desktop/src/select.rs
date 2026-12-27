//! Icon selection: a left press selects only the pressed icon, a press on the empty desktop
//! clears; each selected icon shows a highlight subsurface (see `icon.rs`).

use smithay_client_toolkit::{reexports::client::QueueHandle, shell::WaylandSurface};

use crate::State;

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
    pub fn press_select(&mut self, hit: Option<usize>, qh: &QueueHandle<State>) {
        let selected: Vec<bool> = self.icons.iter().map(|icon| icon.selected()).collect();
        let changes = press_changes(&selected, hit);
        if changes.is_empty() {
            return;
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
        // Sync mode: the new highlights apply with this commit.
        self.layer.commit();
    }
}

#[cfg(test)]
mod tests {
    use super::press_changes;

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
