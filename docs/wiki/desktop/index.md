[Back to wiki](../index.md)

# Desktop

The layer-shell app in `crates/desktop`.

- [Start-up](startup.md): command line, desktop folder, compositor detection, exit codes.
- [Icon grid](icon-grid.md): cells, equal margins, saved positions, placement and re-layout.
- [Scale](scale.md): sharp icons and text on scaled outputs (fractional scale and viewports).
- [Drag and drop](drag-and-drop.md): drops onto the desktop, the move-or-copy rule, drags out, Nautilus behaviour.
- [Outputs](outputs.md): output size changes, output loss, `--output`.

Not documented yet: selection and rubber band (`select.rs`), keyboard (`keys.rs`), rename (`rename.rs`), clipboard and paste, trash, context menu (`menu.rs`: icon items Open, Cut, Copy, Rename…, Move to Trash; desktop item Paste).
