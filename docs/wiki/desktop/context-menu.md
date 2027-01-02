[Back to Desktop](./index.md)

# Context menu

A right press opens a menu with the actions for the icons under it, or for the empty desktop. Its look follows the [theme](theme.md).

`crates/desktop/src/menu.rs`

## Items

| Menu | Items (in order) | Log names |
|---|---|---|
| Icon (`Kind::Icon`) | Open, Cut, Copy, Rename…, Move to Trash | `open,cut,copy,rename,trash` |
| My computer | Open | `open` |
| Trash | Open, Empty Trash… | `open,empty-trash` |
| Empty desktop (`Kind::Desktop`) | New Folder, New Text File, Paste (only when the clipboard holds files or an image) | `new-folder,new-text-file[,paste]` |

Open, Cut, Copy, Rename, Move to Trash and Paste use the same actions as Enter, Ctrl+X, Ctrl+C, F2, Delete and Ctrl+V. Empty Trash, New Folder and New Text File have no key.

## Workflow

1. A right press on an unselected icon selects only it; on a selected file or the empty desktop the selection stays. A system icon always becomes the only selection. Logs `menu open kind=<icon|computer|trash|desktop> x= y= items=…`.
2. The menu is an `xdg_popup` of the layer surface at the press position, `menu::WIDTH` (160) × `2 + 28 × items` logical pixels.
3. A left release on a row runs its action (`menu activate item=<name>`, `menu close reason=activate`). Escape, a press outside or the compositor's `popup_done` closes it (`reason=escape|press|done`).

## Empty Trash

Right-click Trash and select **Empty Trash…**. The menu closes and a centered modal asks whether to permanently delete all items in the home trash. Click **Yes** or press Enter (including keypad Enter) to confirm. **No**, Escape or a click outside cancels. Without a font or a home trash path, only Open is available.

Confirmation permanently removes items from `$XDG_DATA_HOME/Trash/files` (default `~/.local/share/Trash/files`) and their matching `.trashinfo` files. It does not empty trash on other drives, even if the file manager shows it. The first error stops the operation and logs a warning. The desktop discards [undo and redo](undo.md) steps that restore trashed entries so they cannot restore a later item with the same name.

## Paste

At each open the desktop menu asks `State::paste_offer` for the seat's clipboard; without a pasteable offer it has no Paste row (and is one row shorter). `paste_source` (`dnd.rs`) chooses what Paste (and Ctrl+V) reads:

| Offer | Paste |
|---|---|
| `x-special/gnome-copied-files` (a file manager's copy or cut) | The files, copied or moved into the desktop folder |
| An image: `image/png`, `webp`, `jpeg`, `gif`, `avif`, `bmp`, `tiff`, `svg+xml` (in that order of preference) | A new file `image.<ext>` (numbered when taken: `image 2.png`) with the image data, `State::paste_image` with `fileops::create_file`; logs `paste image mime= bytes= to=`. It is shown like a new entry (`State::show_new`): in the free cell nearest the right press (Ctrl+V: the first free cell), selected, its rename started with `image` selected |
| `text/uri-list` | The files |
| Nothing of these (for example only `text/plain`) | No Paste row; Ctrl+V logs `paste reject mimes=…` |

An image wins over `text/uri-list` because browsers offer their web address next to a copied image. The image data is saved as offered, not checked or converted. Empty data writes nothing (`warning: paste <mime>: no data`). Pasted files take the first free cells (the watch).

## New Folder and New Text File

`State::new_entry` (`rename.rs`), with `fileops::create_folder` and `fileops::create_text_file` (`crates/fileops/src/create.rs`); steps 2 and 3 are `State::show_new`, which a pasted image also uses:

1. Makes an empty folder `New Folder` or an empty file `New Text File.txt` in the desktop folder. A present name takes the next number: `New Folder 2`, `New Text File 2.txt`. The create fails on a present name (`create_dir`, `create_new`), so nothing is replaced. Logs `new uri=<uri>`.
2. The entry gets the free cell nearest the right press (as a drop does) and shows at once, without waiting for the watch.
3. It becomes the only selected icon and its rename starts with the name before the extension selected: `New Text File` of `New Text File.txt`, a folder's whole name (`Text::stem_selected`; logs `rename start … caret=13 select=0..13`). Typing replaces the selection and keeps `.txt`; Enter renames, Escape keeps the default name.

## Selection in the rename edit

The name input centers each line under the icon, including wrapped lines. The caret and selection follow the text as it changes. An empty input has a centered caret.

Only a new entry starts with a selection; F2 still puts the caret at the end. The selection has the theme's `accent` at 25 % over white under it (libadwaita's text selection) and no caret. Ctrl+A selects the whole name, including the extension. Hold Ctrl or Alt and press Left or Right to move by one word. Add Shift to extend or shrink the selection. Ctrl+Backspace or Alt+Backspace deletes the previous word, or only the selection if there is one. Spaces and punctuation, including dots and underscores, separate words. Typing replaces the selection. Backspace and Delete remove it. Left and Right collapse it to the start or end. Home and End go to the ends of the name. The extension is the part from the last `.` (`a.tar.gz` selects `a.tar`); a name with only a leading `.` is selected whole. Shift+arrows without Ctrl and the pointer do not select text.

| Case | Result |
|---|---|
| Desktop folder not writable or missing | `warning: new-folder: <error>` (or `new-text-file`); nothing changes |
| 1000 names taken | `warning: …: no free name` |
| No font | The entry is made and selected; `warning: rename: no font` |
