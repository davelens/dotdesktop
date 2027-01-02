[Back to Desktop](./index.md)

# Drag and drop

Files move between the desktop and file managers through `wl_data_device` with `text/uri-list`. The drop target does the file operation.

`crates/desktop/src/dnd.rs` (Wayland glue), `crates/desktop/src/dnd/machine.rs` (`Core`, pure, tested), `crates/desktop/src/drop.rs` (file operations)

## Drops onto the desktop

- A drag that includes [My computer or Trash](icon-grid.md#system-icons) only rearranges icons. It uses `application/x-dotdesktop-icons` with no data transfer. The desktop uses its own selection from drag start, even over folder icons. Other apps receive no file URIs.
- Accepted file format: `text/uri-list` (`fileops::Registry::default`).
- [Trash](icon-grid.md#trash-contents) highlights when the source offers a move and all files or folders are local and on the home trash filesystem. A drop uses the same home trash and [undo](undo.md) step as Delete. The desktop checks the target before reading the drop and checks the actual URIs again before moving anything. A rejected Trash drop does not copy files to the desktop.
- Other targets: the folder icon whose cell is under the pointer (highlighted during the drag, `drop target uri=…`), else the desktop folder. A drop of the desktop's own icons on the empty desktop moves only the icons (`drop own`, `move_icons`), no file operation: the pressed icon (`State::drag_anchor`) goes to the cell under the pointer and the others keep their offsets to it, so a dragged row or column keeps its shape (`positions::move_cells`). When one would leave the grid, nothing moves (`move skip reason=overflow uris=<n>`). One whose cell is held by another icon takes the first free cell from there.
- The file operation runs before `wl_data_offer.finish`: `fileops::copy_into`, or `move_into` when the negotiated action contains move; never over an existing name. Log: `drop copy|move uri=<src> to=<target>`. New icons take the free cells from the cell under the drop.

## Move or copy (preferred action)

`State::drop_prefer` sets the preferred action on the offer at each hover: **move** when every source is a local file on the filesystem of the target folder (`fileops::same_filesystem`, a rename), else **copy** (another drive, a network mount, a non-`file` URI, or sources not known yet). It logs `drop prefer=move|copy` on a change.

- Own drags know their URIs (`State::dragged`). For another client's drag, `drop_peek` reads `text/uri-list` at `enter` (`Dnd::peek`, keyed by the enter serial); until it arrives the preference is copy.
- The compositor applies modifiers: Shift = move, Ctrl = copy. Trash offers only move, never copy.
- Cut/Paste through the clipboard is explicit: a cut paste always moves (across drives: copy, then delete).

## Drags out of the desktop

- A left press on an icon and a motion past 8 px start a drag of the selection (or of the pressed icon); actions `copy | move`, MIME types of the registry. The drag icon is the icon's shared raster at the grab offset.
- The target chooses the action. **Nautilus** (51.2) picks move only for files in its own cache on the same filesystem (`nautilus_dnd_get_preferred_action`), so a drag from the desktop copies unless the user holds Shift; it has no setting for this. A source cannot express a preference: `wl_data_source.set_actions` is sent once, before the target is known.
- Nautilus asks for `text/uri-list` several times while hovering and closes some pipes early; a `dnd source error Broken pipe` line from that is harmless.

## Pointer cursor

When the pointer enters any desktop surface after a drag or a change of focus, `State::pointer_frame` requests the default arrow before menu handling. SCTK uses the compositor's cursor shape protocol when available and a themed cursor surface otherwise.

## Edge cases

- A folder dropped into itself is refused: `cannot copy a folder into itself` / `cannot move a folder into itself`.
- An offer that enters during the desktop's own drag counts as its own (shortcut for multi-seat).
