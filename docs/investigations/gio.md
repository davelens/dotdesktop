# Investigation: GIO for dotdesktop

Date: 2026-12-28. Status: closed, do not adopt GIO now.

## Question

Is it a good idea to adopt GIO (GLib's I/O library) for dotdesktop and the future file manager?

## Background

### The trash is a convention, not a system setting

No system setting turns a trash folder on. The program that deletes a file decides to move it to the trash. `rm` unlinks the file permanently and does not use the trash.

Programs that follow the FreeDesktop Trash specification use these locations:

- Home trash: `$XDG_DATA_HOME/Trash` (default `~/.local/share/Trash`). `files/` holds the deleted entries. `info/<name>.trashinfo` holds the original path and the deletion date.
- Other mounted volumes: `$topdir/.Trash/$uid` or `$topdir/.Trash-$uid`. This prevents a file copy across filesystems.
- The first program that trashes a file makes the folder. Examples are GLib/GIO (`gio trash`, GTK file managers, browsers), KDE KIO and `trash-cli`.

macOS is different: Finder owns `~/.Trash`.

### What GIO is

GIO is the I/O library in GLib, the base library of GNOME and GTK. It supplies:

- A virtual filesystem: one API for local files and remote locations (`sftp://`, `smb://`, `mtp://`, `trash://`, `recent://`). The GVfs daemons supply the remote backends.
- File operations: copy, move, delete, trash, file monitors, metadata.
- MIME type detection, default applications (`.desktop` files, `mimeapps.list`), D-Bus (GDBus), sockets, settings (GSettings).

The `gio` CLI (`/usr/bin/gio`, package `glib2`) gives the same operations from a shell:

```sh
gio trash file.txt          # move to ~/.local/share/Trash
gio list trash://           # show trash contents
gio trash --empty           # empty the trash
gio open file.pdf           # open with the default application
gio mime application/pdf    # show the default handler
```

Every GTK program (Nautilus, Firefox, GTK file dialogs) that moves files to the trash uses GIO.

## Findings

### 1. Interoperability comes from the specifications, not from GIO

The freedesktop specifications make programs work together: Trash, XDG Base Directory, Desktop Entry, `mimeapps.list`, shared-mime-info, Icon Theme. GIO is one implementation of them. A program that follows the specifications works with Nautilus without GIO. For example, both programs use the same home trash.

### 2. dotdesktop already implements the specifications it needs

`crates/fileops` (about 3000 lines, dependencies `libc` and `rustix` only) has:

| Function | GIO equivalent | `fileops` |
|---|---|---|
| Home trash with `.trashinfo` | `g_file_trash` | `trash.rs` (`home_trash`, `trash`, `restore`), as GLib `g_local_file_trash` |
| XDG directories | `g_get_user_data_dir` and others | `xdg.rs` |
| MIME lookup | `g_content_type_guess` | `mime.rs` |
| Default applications, `Exec` expansion | `GAppInfo` | `apps.rs` |
| Icon theme lookup | `GIcon`, `GtkIconTheme` | `icons.rs` |
| File monitor | `GFileMonitor` | `watch.rs` (inotify) |
| Copy, move, rename without overwrite | `g_file_copy`, `g_file_move` | `copy.rs`, `rename.rs` (`RENAME_NOREPLACE`) |
| D-Bus (`org.freedesktop.FileManager1`) | GDBus | `zbus` in `crates/desktop` |

The project rule "Use freedesktop standards only" (`docs/memory/coding-standards.md`) is already satisfied without GLib.

### 3. GIO conflicts with the project requirements

- Memory is a primary requirement (`docs/memory/index.md`). GIO loads `libgio-2.0`, `libglib-2.0` and `libgobject-2.0` (about 3.8 MB on disk on Arch, 2026-12-18 builds) and starts GLib worker threads. The RSS effect is not measured. For comparison, the M4b debug build used about 14 MB RSS.
- The event loop is `calloop`. GIO needs a running GLib main loop for monitors, async operations and GDBus. Two event loops in one process need integration code.
- The Rust bindings (`gio` crate, gtk-rs) need the GLib C libraries and their `-devel` packages at build time on Arch and on Void (glibc and musl).

### 4. Gaps that GIO would close

- **Top-directory trash** (`$topdir/.Trash-$uid`): `fileops` has only the home trash, and `trash` moves with `renameat2` only. For a desktop file on a different filesystem from `$XDG_DATA_HOME`, the rename fails with `EXDEV` and the file stays. GIO uses the volume trash.
- **The `directorysizes` cache** of the Trash spec: not written by `fileops`.
- **GVfs locations** (`sftp://`, `smb://`, MTP, removable-drive mount events): not needed for a desktop icon layer. A file manager probably needs them.

## Options

| Option | Advantages | Disadvantages |
|---|---|---|
| A. Keep `fileops`, follow the specifications (current) | No GLib, small RSS, one event loop, full control | We maintain the specification code; no GVfs |
| B. GIO library through the `gio` crate | Complete, tested by GNOME, GVfs included | Memory, second main loop, C build dependencies |
| C. `gio` CLI for specific operations | No link dependency, GVfs available on demand | One process per operation, needs `glib2` installed, output parsing |
| D. Small crates (`trash`, `freedesktop-desktop-entry`, `xdg-mime`) | Less code to maintain | Provenance check for each crate; `fileops` already does this work |

## Recommendation

1. dotdesktop: keep option A. Do not add GIO.
2. Add top-directory trash to `fileops` if a user puts the desktop folder on a different filesystem from `$XDG_DATA_HOME`. Follow the Trash spec section "Trash directories", as GLib does.
3. Future file manager: do this investigation again when remote locations (GVfs) are in scope. Option C, or option B in a separate helper process, can then give GVfs access without GLib in the main process.

## Open points

- The RSS cost of GIO in this process is not measured. Measure it before a decision for option B.
- The file manager's toolkit is not chosen. A GTK toolkit makes option B cheaper.
