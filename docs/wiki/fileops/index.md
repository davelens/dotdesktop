[Back to wiki](../index.md)

# fileops

The file crate in `crates/fileops`, shared with a future file manager. Its full scope is listed in `docs/memory/coding-standards.md` (Toolchain).

- [Copy and move](copy-and-move.md): `copy_into`, `move_into`, `same_filesystem`.

Not documented yet: desktop folder and listing (`desktop.rs`), XDG directories (`xdg.rs`), MIME and icon theme lookup, default applications (`apps.rs`), trash (`trash.rs`; `restore` puts an entry back, see [Undo](../desktop/undo.md)), transfer formats (`transfer.rs`), new entries (`create.rs`, see [Context menu](../desktop/context-menu.md)), inotify watch (`watch.rs`: `Watch::new` for the desktop folder, `Watch::files` for theme files, see [Theme](../desktop/theme.md)), URIs (`uri.rs`), rename.
