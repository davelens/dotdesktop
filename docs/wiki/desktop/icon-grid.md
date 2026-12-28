[Back to Desktop](./index.md)

# Icon grid

Where icons sit: a grid of cells inside the output with equal left and right margins, and saved cells per file name.

`crates/desktop/src/icon.rs` (`Grid`), `crates/desktop/src/positions.rs`

## Geometry (logical pixels)

| Constant | Value | Meaning |
|---|---|---|
| `CELL_W` × `CELL_H` | 96 × 110 | One cell: icon square plus label |
| `MARGIN` | 16 | Left, right and top margin |
| `SIZE` | 64 | Icon square; at (`ICON_X` 16, `ICON_Y` 8) in its cell |
| `label::WIDTH` | 96 | Label width, two lines at most, 14 px font |

- `Grid::new(width, height)`: `columns` = whole cells between the two margins (at least 1), `rows` = `grid_rows(height)`. Column 0 starts at the left margin, the last column ends at the right margin, and the leftover width spreads over the column gaps (1920 px: 19 columns, columns at x = 32, 131, 231, …; 1280 px: 13 columns, no spread).
- `Grid::cell_at(pos)` clamps to the grid; a gap belongs to the column on its left. `Grid::position(cell)` gives the icon square's top-left corner.
- The grid is column-major: a column fills top to bottom, then the next column.

## Saved positions

- File: `$XDG_STATE_HOME/dotdesktop/positions` (or `~/.local/state/…`). One line per icon: `<column> <row> <name>`, sorted by cell; `\\` and `\n` escape the name. Written atomically (temp file + rename) when the cells change, never with `--probe`; an empty icon list keeps the file.
- `positions::place`: a new entry takes its saved cell when it is inside the grid and free; the others then take the first free cells, column-major. A saved cell outside the grid falls back to a free cell.
- Only a full grid puts further icons in columns right of the output (shortcut comment in `place`).
- Drops of new files take the free cells from the cell under the drop, wrap to column 0 and only then pass the last column (`positions::cells_from`).
- Own moves keep the group's shape around the pressed icon; a cell outside the grid cancels the whole move (`positions::move_cells`, see [Drag and drop](drag-and-drop.md)).

## Re-layout

`State::relayout` (on a configure with a new size): icons outside the new grid move to the first free cells (`move uri=… x=… y=…` lines), and every other icon gets its cell's new position, because the column gaps follow the width. Moved cells are saved; a later larger output does not move them back.
