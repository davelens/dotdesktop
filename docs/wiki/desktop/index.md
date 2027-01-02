[Back to wiki](../index.md)

# Desktop

The layer-shell app in `crates/desktop`.

- [Start-up](startup.md): command line, desktop folder, compositor detection, exit codes.
- [Icon grid](icon-grid.md): cells, movable system icons, trash contents, equal margins, saved positions, placement and re-layout.
- [Scale](scale.md): sharp icons and text on scaled outputs (fractional scale and viewports).
- [Drag and drop](drag-and-drop.md): drops onto the desktop and Trash, the move-or-copy rule, drags out, Nautilus behaviour.
- [Outputs](outputs.md): output size changes, output loss, `--output`.
- [Theme](theme.md): menu colours, selection highlight and font from the active dotshell theme.
- [Context menu](context-menu.md): Empty Trash, icon and desktop items, New Folder and New Text File.
- [Undo and redo](undo.md): Ctrl+Z and Ctrl+Shift+Z for moves, copies, renames, new entries and the trash.

Not documented yet: selection and rubber band (`select.rs`), keyboard (`keys.rs`), rename (`rename.rs`), clipboard and paste, trash.
