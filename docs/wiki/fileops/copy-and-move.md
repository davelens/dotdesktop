[Back to fileops](./index.md)

# Copy and move

Copy or move a file or folder into a folder under its own name, never over an existing name.

`crates/fileops/src/copy.rs`

| Function | Behaviour |
|---|---|
| `copy_into(src, dir)` | Copies a file, a folder tree or a symlink itself; keeps content and permission bits. A present name: `AlreadyExists`. Special files: `Unsupported`. The first error stops a folder copy and leaves the partial target. |
| `move_into(src, dir)` | `renameat2` with `RENAME_NOREPLACE` (a real move); on `EXDEV` (another filesystem) it copies, then removes the source only after the full copy. |
| `move_to(src, target)` | Moves to an exact path (another folder, another name, or both), as `move_into` but without the folder-into-itself check; a present `target`: `AlreadyExists`. Used by [undo](../desktop/undo.md). |
| `same_filesystem(uris, dir)` | True when every URI is a local `file://` path on the filesystem (`st_dev`) of `dir`. A symlink counts where it is; `dir` is followed. Empty list, non-`file` URI, missing path: false. |

## Where it is used

- [Drag and drop](../desktop/drag-and-drop.md): `copy_into` / `move_into` for drops; `same_filesystem` for the preferred action.
- Paste (`crates/desktop/src/drop.rs`, `paste_files`): a cut moves, a copy copies.

## Edge cases

- Both refuse a folder into itself (`InvalidInput`: `cannot copy|move a folder into itself`).
- On btrfs, subvolumes have their own `st_dev`: a move between them is a copy, and `same_filesystem` is false.
