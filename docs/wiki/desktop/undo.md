[Back to Desktop](./index.md)

# Undo and redo

Ctrl+Z reverses the desktop's last action and Ctrl+Shift+Z does it again (the GNOME and KDE redo key), through a history of the last 50 steps. The Shift modifier counts, not the letter case: Caps Lock + Ctrl+Z is still undo. Ctrl+Y does nothing.

`crates/desktop/src/undo.rs`

## What can be undone

Each user action is one step (a drop of three files is one step). A step holds the operation that reverses it; running it gives the operation for the other direction (`State::run`).

| Action (where it is recorded) | Undo | Redo |
|---|---|---|
| Icons moved on the desktop (`move_icons`) | The icons go back to their cells (`Op::Arrange`) | They move again |
| Files moved by a drop or a cut paste, also into a folder icon (`drop_files`, `paste_files`) | Moved back to where they were, to their old desktop cell (`Op::Move`, `fileops::move_to`) | Moved again |
| Rename (`rename_key`) | The old name, in the same cell | The new name |
| Files copied by a drop or a paste; New Folder, New Text File, a pasted image | Moved to the home trash (`Op::Trash`) | Restored from the trash (`fileops::restore`) |
| Delete / Move to Trash / drop on Trash (`trash_paths`) | Restored to their old names and cells; the `.trashinfo` is removed (`Op::Restore`) | Moved to the trash again |

Undo of a copy uses the trash, not a delete, so edits made to a copy are not lost; a redo restores that same file.

## Not undone

- A drag from the desktop into another application: that application does the move (for example Nautilus, which has its own Ctrl+Z).
- [Empty Trash](context-menu.md#empty-trash) permanently deletes home trash contents and clears restore steps.
- The clipboard: undo of a cut paste moves the files back but does not put them on the clipboard again.

## History

- In memory only (`undo::History`, `DEPTH` = 50): lost at a restart. The oldest step goes first.
- A new action ends the redo steps; an undo or redo keeps them.
- Ctrl+Z with no step logs `undo none` (Ctrl+Shift+Z: `redo none`).

## Safety

- Nothing is overwritten: `move_to` and `restore` use `renameat2` `RENAME_NOREPLACE` (across filesystems: copy, then remove the source), and a present name gives `AlreadyExists`.
- An entry that cannot be done (its name taken, its file gone, an icon cell held or outside the grid) is skipped with `warning: <undo|redo> <op> <uri>: <error>`; the others in the step still run. Only the entries that succeeded go into the reverse step.
- After a file operation the desktop lists the folder at once; an entry that comes back asks for its old cell (`dropped`), which it gets when it is free.

## Log

`key action=undo`, `undo op=<arrange|move|trash|restore>`, then one line per entry: `undo arrange uri= x= y=`, `undo move uri= to=`, `undo trash uri= to=`, `undo restore uri= to=` (`redo …` the same).
