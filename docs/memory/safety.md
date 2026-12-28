# Safety

- Tests and smoke runs never read or write the real `~/Desktop` or `~/.local/state/dotdesktop`. They use temporary directories through the desktop folder override (`--path`).
- Tests and smoke runs never read or write the real home trash (`~/.local/share/Trash`). `fileops` trash tests use `TempDir` paths only; `home_trash` is tested with env closures.
- Every smoke start of the desktop unsets `XDG_STATE_HOME` and `XDG_DATA_HOME` and sets `HOME="$tmp/home"`, so the positions file and the trash stay in `$tmp`. Unit tests of positions and `state_home` are pure and write no files.
- Smoke tests start their own headless Sway (`WLR_BACKENDS=headless`, `WLR_RENDERER=pixman`, `WLR_LIBINPUT_NO_DEVICES=1`) with `WAYLAND_DISPLAY`, `SWAYSOCK` and `DISPLAY` unset first. They read the socket name from the log line `Running compositor on wayland display '<name>'`.
- Never send IPC to the user's session (`swaymsg` without an explicit nested `-s` socket) and never kill a process that the script did not start. Kill only the stored PID.
- No writes outside the repository, except temporary directories and `$XDG_RUNTIME_DIR` sockets that the run creates. The smoke test also makes one `mktemp -d /dev/shm/dotdesktop-smoke.XXXXXX` folder (drop sources on a second filesystem) and removes it in `cleanup`.
- No system package installs. Ask the user.
