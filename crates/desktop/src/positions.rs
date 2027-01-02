//! Saved grid cells, keyed by file name or a slash-prefixed system icon key. The file has one line
//! per icon, `<column> <row> <name>`, sorted by cell; in the name `\` is `\\` and a newline is
//! `\n`. New entries take their saved cell when it is free and inside the grid, then (second pass)
//! the first free cell in column-major order, so an unsaved name cannot take a later name's cell.
//! A move on the desktop gives the moved icons the free cells from the one under the drop.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
};

/// (column, row), column-major.
pub type Cell = (u32, u32);

pub fn parse(text: &str) -> HashMap<String, Cell> {
    text.split('\n')
        .filter_map(|line| {
            let mut parts = line.splitn(3, ' ');
            let column = parts.next()?.parse().ok()?;
            let row = parts.next()?.parse().ok()?;
            let name = unescape(parts.next()?).filter(|n| !n.is_empty())?;
            Some((name, (column, row)))
        })
        .collect()
}

fn unescape(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next()? {
                '\\' => '\\',
                'n' => '\n',
                _ => return None,
            },
            c => c,
        });
    }
    Some(out)
}

pub fn format(cells: &HashMap<String, Cell>) -> String {
    let mut lines: Vec<(&Cell, &String)> = cells.iter().map(|(n, c)| (c, n)).collect();
    lines.sort();
    lines
        .into_iter()
        .map(|((column, row), name)| {
            let name = name.replace('\\', "\\\\").replace('\n', "\\n");
            format!("{column} {row} {name}\n")
        })
        .collect()
}

/// The cells of columns `from..to`, column-major.
fn columns(from: u32, to: u32, rows: u32) -> impl Iterator<Item = Cell> {
    (from..to).flat_map(move |column| (0..rows).map(move |row| (column, row)))
}

/// The cells of new entries, in `names` order; `taken` holds the cells of kept icons.
// shortcut: a full grid puts further icons in the columns right of the output; add scrolling or
// a second output when desktop folders hold that many entries
pub fn place(
    names: &[&str],
    saved: &HashMap<String, Cell>,
    taken: &HashSet<Cell>,
    grid_columns: u32,
    rows: u32,
) -> Vec<Cell> {
    let mut given: HashSet<Cell> = HashSet::new();
    let mut cells: Vec<Option<Cell>> = names
        .iter()
        .map(|name| {
            let cell = *saved.get(*name)?;
            let inside = cell.0 < grid_columns && cell.1 < rows;
            (inside && !taken.contains(&cell) && given.insert(cell)).then_some(cell)
        })
        .collect();
    let mut free = columns(0, u32::MAX, rows);
    for cell in cells.iter_mut().filter(|c| c.is_none()) {
        *cell = free.find(|c| !taken.contains(c) && !given.contains(c));
    }
    cells.into_iter().flatten().collect()
}

/// The grid cells from `start` in column-major order, then the cells before it, then the cells
/// right of the last column (see `place`).
pub fn cells_from(start: Cell, grid_columns: u32, rows: u32) -> impl Iterator<Item = Cell> {
    let index = (start.0 * rows + start.1) as usize;
    columns(0, grid_columns, rows)
        .skip(index)
        .chain(columns(0, grid_columns, rows).take(index))
        .chain(columns(grid_columns, u32::MAX, rows))
}

/// The new cell of each `(cell, moving)` icon, in order, for a move that puts the `anchor` cell
/// (the dragged icon's) at `target`: moving icons keep their offsets to it, so a dragged row stays
/// a row. A moving icon whose new cell a kept icon holds takes the first free cell from there
/// (`cells_from`). `None` when a moving icon would leave the grid: then nothing moves.
pub fn move_cells(
    icons: &[(Cell, bool)],
    anchor: Cell,
    target: Cell,
    grid_columns: u32,
    rows: u32,
) -> Option<Vec<Cell>> {
    let shift = |(c, r): Cell| {
        let c = (i64::from(c) + i64::from(target.0) - i64::from(anchor.0))
            .try_into()
            .ok()?;
        let r = (i64::from(r) + i64::from(target.1) - i64::from(anchor.1))
            .try_into()
            .ok()?;
        (c < grid_columns && r < rows).then_some((c, r))
    };
    let wanted: Vec<Option<Cell>> = (icons.iter())
        .map(|&(cell, moving)| match moving {
            true => shift(cell).map(Some),
            false => Some(None),
        })
        .collect::<Option<_>>()?;
    let kept: HashSet<Cell> = icons.iter().filter(|i| !i.1).map(|i| i.0).collect();
    let mut taken: HashSet<Cell> = kept.clone();
    taken.extend(wanted.iter().flatten().filter(|cell| !kept.contains(cell)));
    let cells = icons
        .iter()
        .zip(&wanted)
        .map(|(&(cell, _), wanted)| match wanted {
            None => cell,
            Some(want) if !kept.contains(want) => *want,
            Some(want) => {
                let free = cells_from(*want, grid_columns, rows)
                    .find(|c| !taken.contains(c))
                    .expect("cells continue right of the last column");
                taken.insert(free);
                free
            }
        });
    Some(cells.collect())
}

/// An empty map when the file does not exist yet.
pub fn load(path: &Path) -> io::Result<HashMap<String, Cell>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(parse(&text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(e) => Err(e),
    }
}

/// Writes a temporary file and renames it over `path`: a crash never leaves a half-written file.
pub fn save(path: &Path, cells: &HashMap<String, Cell>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    fs::write(&tmp, format(cells))?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::{Cell, cells_from, format, move_cells, parse, place};

    fn map(items: &[(&str, Cell)]) -> HashMap<String, Cell> {
        items.iter().map(|(n, c)| (n.to_string(), *c)).collect()
    }

    #[test]
    fn place_fills_first_free() {
        let taken = HashSet::from([(0, 0), (0, 2)]);
        assert_eq!(
            place(&["a", "b", "c"], &HashMap::new(), &taken, 8, 3),
            [(0, 1), (1, 0), (1, 1)]
        );
    }

    #[test]
    fn place_past_last_column_only_when_full() {
        assert_eq!(
            place(&["a", "b", "c"], &HashMap::new(), &HashSet::new(), 1, 2),
            [(0, 0), (0, 1), (1, 0)]
        );
    }

    #[test]
    fn place_saved_first() {
        let saved = map(&[("b", (0, 0))]);
        assert_eq!(
            place(&["a", "b"], &saved, &HashSet::new(), 8, 3),
            [(0, 1), (0, 0)]
        );
    }

    #[test]
    fn place_skips_bad_saved() {
        let saved = map(&[("a", (0, 0)), ("b", (0, 0)), ("c", (0, 5)), ("d", (2, 0))]);
        let taken = HashSet::from([(0, 1)]);
        assert_eq!(
            place(&["a", "b", "c", "d"], &saved, &taken, 2, 3),
            [(0, 0), (0, 2), (1, 0), (1, 1)]
        );
        let saved = map(&[("a", (0, 1))]);
        assert_eq!(place(&["a"], &saved, &taken, 2, 3), [(0, 0)]);
    }

    #[test]
    fn cells_from_column_major() {
        let cells: Vec<Cell> = cells_from((6, 4), 8, 6).take(4).collect();
        assert_eq!(cells, [(6, 4), (6, 5), (7, 0), (7, 1)]);
    }

    #[test]
    fn cells_from_wraps_then_passes_last_column() {
        let cells: Vec<Cell> = cells_from((1, 1), 2, 2).take(5).collect();
        assert_eq!(cells, [(1, 1), (0, 0), (0, 1), (1, 0), (2, 0)]);
    }

    #[test]
    fn move_cells_keep_their_offsets() {
        // A row of three, dragged by its middle icon two rows down.
        let row = [
            ((0, 0), true),
            ((1, 0), true),
            ((2, 0), true),
            ((5, 5), false),
        ];
        assert_eq!(
            move_cells(&row, (1, 0), (1, 2), 8, 3),
            Some(vec![(0, 2), (1, 2), (2, 2), (5, 5)])
        );
        // Onto their own cells, shifted by one: a moving icon's cell is free.
        assert_eq!(
            move_cells(&row, (1, 0), (2, 0), 8, 3),
            Some(vec![(1, 0), (2, 0), (3, 0), (5, 5)])
        );
        assert_eq!(
            move_cells(&[((0, 1), true)], (0, 1), (0, 1), 8, 3),
            Some(vec![(0, 1)])
        );
    }

    #[test]
    fn move_cells_overflow_moves_nothing() {
        let row = [((0, 0), true), ((1, 0), true), ((2, 0), true)];
        assert_eq!(move_cells(&row, (1, 0), (7, 0), 8, 3), None);
        assert_eq!(move_cells(&row, (1, 0), (0, 0), 8, 3), None);
        let column = [((0, 0), true), ((0, 1), true)];
        assert_eq!(move_cells(&column, (0, 0), (4, 2), 8, 3), None);
        assert_eq!(move_cells(&column, (0, 1), (4, 0), 8, 3), None);
    }

    #[test]
    fn move_cells_on_a_kept_icon_take_the_next_free_cell() {
        // (1, 2) is held: that icon takes the first free cell from there, column-major.
        let icons = [
            ((0, 0), true),
            ((1, 0), true),
            ((1, 2), false),
            ((2, 0), false),
        ];
        assert_eq!(
            move_cells(&icons, (0, 0), (0, 2), 8, 3),
            Some(vec![(0, 2), (2, 1), (1, 2), (2, 0)])
        );
        // A target that another moving icon takes is not free either.
        let icons = [((0, 0), true), ((0, 1), true), ((0, 2), false)];
        assert_eq!(
            move_cells(&icons, (0, 0), (0, 1), 8, 3),
            Some(vec![(0, 1), (1, 0), (0, 2)])
        );
    }

    #[test]
    fn positions_round_trip() {
        let cells = map(&[
            ("b.txt", (0, 0)),
            ("icon file.txt", (0, 1)),
            ("back\\slash", (1, 0)),
            ("two\nlines", (1, 1)),
            ("cr\r", (0, 1)),
            ("tab\there", (1, 0)),
        ]);
        assert_eq!(parse(&format(&cells)), cells);
        let cells = map(&[("b.txt", (0, 1)), ("a", (0, 0))]);
        assert_eq!(format(&cells), "0 0 a\n0 1 b.txt\n");
    }

    #[test]
    fn positions_parse_skips_bad_lines() {
        let text = "0 0 a\n\nx 1 b\n1 2\n1 2 \n1 3 c\\t\n1 4 d\\\n2 0 a b\n0 1 a\n";
        assert_eq!(parse(text), map(&[("a", (0, 1)), ("a b", (2, 0))]));
    }
}
