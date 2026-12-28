[Back to Desktop](./index.md)

# Context menu

A right press opens a menu with the actions for the icons under it, or for the empty desktop. Its look follows the [theme](theme.md).

`crates/desktop/src/menu.rs`

## Items

| Menu | Items (in order) | Log names |
|---|---|---|
| Icon (`Kind::Icon`) | Open, Cut, Copy, Rename…, Move to Trash | `open,cut,copy,rename,trash` |
| Empty desktop (`Kind::Desktop`) | New Folder, New Text File, Paste | `new-folder,new-text-file,paste` |

An item runs the same `KeyAction` as its key (Enter, Ctrl+X, Ctrl+C, F2, Delete, Ctrl+V); New Folder and New Text File have no key.

## Workflow

1. A right press on an unselected icon selects only it; on a selected icon or the empty desktop the selection stays (Nautilus 51.2). Logs `menu open kind=<icon|desktop> x= y= items=…`.
2. The menu is an `xdg_popup` of the layer surface at the press position, `menu::WIDTH` (160) × `2 + 28 × items` logical pixels.
3. A left release on a row runs its action (`menu activate item=<name>`, `menu close reason=activate`). Escape, a press outside or the compositor's `popup_done` closes it (`reason=escape|press|done`).

## New Folder and New Text File

`State::new_entry` (`rename.rs`), with `fileops::create_folder` and `fileops::create_text_file` (`crates/fileops/src/create.rs`):

1. Makes an empty folder `New Folder` or an empty file `New Text File.txt` in the desktop folder. A present name takes the next number: `New Folder 2`, `New Text File 2.txt`. The create fails on a present name (`create_dir`, `create_new`), so nothing is replaced. Logs `new uri=<uri>`.
2. The entry gets the free cell nearest the right press (as a drop does) and shows at once, without waiting for the watch.
3. It becomes the only selected icon and its rename starts with the name before the extension selected: `New Text File` of `New Text File.txt`, a folder's whole name (`Text::stem_selected`; logs `rename start … caret=13 select=0..13`). Typing replaces the selection and keeps `.txt`; Enter renames, Escape keeps the default name.

## Selection in the rename edit

Only a new entry starts with a selection; F2 still puts the caret at the end. The selection has the theme's `accent` at 25 % over white under it (libadwaita's text selection) and no caret. Any key ends it: an insert, Backspace or Delete replaces the selected chars; Left and Home go to its start, Right to its end, End to the end of the name. The extension is the part from the last `.` (`a.tar.gz` selects `a.tar`); a name with only a leading `.` is selected whole. No selection by Shift+arrows or the pointer.

| Case | Result |
|---|---|
| Desktop folder not writable or missing | `warning: new-folder: <error>` (or `new-text-file`); nothing changes |
| 1000 names taken | `warning: …: no free name` |
| No font | The entry is made and selected; `warning: rename: no font` |
