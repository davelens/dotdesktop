# M5d goal: nested niri is detected as `niri`, a lost compositor connection ends the desktop with one clean line and exit 0, a nested niri smoke block in the private headless Sway proves both, and the user's Nautilus hand check on Sway and nested niri closes M5 and the plan

Fourth and last slice of milestone M5 (Outputs) and the last slice of [desktop-plan.md](desktop-plan.md). Predecessor: [M5c](desktop-m5c-goal.md) (done 2026-12-28, evidence in its Outcome: `bin/check` exit 0, `dotdesktop` 75 and `fileops` 94 tests, 76 `… ok` smoke lines, `rss_kb` 14528 – 14776 in the debug build). It builds on `crates/desktop/src/platform.rs` (`Compositor::detect` and its tests), `crates/desktop/src/main.rs` (the dispatch loop `while !state.exit { event_loop.dispatch(None, &mut state)?; state.selection_cleared(); }` and `conn.roundtrip()?` at the end of `main`), `bin/smoke` (`wait_for`, `logged`, `out_icons`, `$out_labels`, `$shrunk`, `$pos_file`, `$share`, `$tmp/xdg`, the `SWAY_BIN` skip, `cleanup` and its PID list, the "Output choice" block that ends with the fourth desktop's SIGTERM and exit check) and the two M0c follow-ups under M5 in the plan. It implements the plan's M5 accept line ("compositor matrix on each installed compositor (Sway, niri)"; "the user confirms on each compositor in the matrix") and the plan's "Done when" list.

## Slicing

Cut in the [M5a brief](desktop-m5a-goal.md#slicing), approved by delegation (user AFK).

- M5a (done): output size: a layer configure with a new size re-lays out the grid.
- M5b (done): output loss: a closed layer surface is made again on the compositor's choice of output.
- M5c (done): output choice: `--output <name>`, with the move back when that output comes back.
- **M5d**: compositor matrix and M5 gate: nested niri detection fix, clean exit on connection loss, a nested niri smoke block, RSS, the user's Nautilus hand check on Sway and nested niri (the slice blocks until the user confirms), the plan's "Done when" items, the plan line removed from `AGENTS.md`.

## Scope

### Facts settled in trial runs while this brief was written

Private headless Sway 1.12 with `tests/smoke/sway.conf` (started as `bin/smoke` starts it), the M5c debug build, `HOME` and the desktop folder in a `mktemp -d` folder, only stored PIDs killed:

- The desktop on the private Sway; `kill -TERM <sway pid>`: the desktop prints `Io error: Broken pipe (os error 32)` (wayland-backend 0.3.17 `store_and_return_error` → `log_error!`, which is `eprintln!` without its `log` feature), then `Error: OtherError(IoError(Os { code: 32, kind: BrokenPipe, message: "Broken pipe" }))` (the `?` of `event_loop.dispatch` in `main`), exit 1.
- niri 26.04 runs nested in the private headless Sway: `env -u DISPLAY -u NIRI_SOCKET niri -c <empty config> -- sh -c '…'` with `WAYLAND_DISPLAY` and `SWAYSOCK` of the private Sway. niri uses its winit backend (`failed building default dmabuf feedback, falling back to v3: error getting EGL device render node` at DEBUG, then it runs). Its command sees `WAYLAND_DISPLAY=wayland-3`, `NIRI_SOCKET=/run/user/1000/niri.wayland-3.<pid>.sock`, `SWAYSOCK` of the outer Sway (inherited) and `XDG_CURRENT_DESKTOP=sway:wlroots` (inherited; niri sets it only with `--session`).
- The desktop under that niri prints `compositor=sway` (the M0c bug reproduced), `background=TinyShm`, `icons=8 rasters=1 labels=8` and `configured 1276x693` (niri's window size; it depends on the Sway layout, so the smoke matches it with a regex), then `keyboard enter`.
- `kill -TERM <niri pid>`: niri exits 0. The desktop prints `Io error: Broken pipe (os error 32)` and `Error: OtherError(IoError(…BrokenPipe…))`, exit 1, in one run, and `Io error: Connection reset by peer (os error 104)` and `Error: Io(Os { code: 104, kind: ConnectionReset, … })`, exit 1, in another run. So the error comes from `event_loop.dispatch` or from the last `conn.roundtrip()`; both must take the new path.
- niri does not kill the processes that it starts when it quits: a `sh -c '"$bin" … & echo $! >pidfile; wait $!; echo "exit=$?" >>log'` command records the desktop's PID and its exit status after niri is gone.
- `niri validate -c <file>` accepts an empty file and `xwayland-satellite {\n    off\n}`. `xwayland-satellite` is not installed now (niri logs a WARN and disables it); the config turns it off so that no X socket is made when it is installed.
- `which Hyprland hyprland`: nothing (plan decision: not in the matrix).

### Nested niri detection (`crates/desktop/src/platform.rs`)

- `Compositor::detect`, before the `SWAYSOCK` / `HYPRLAND_INSTANCE_SIGNATURE` / `NIRI_SOCKET` loop: when `NIRI_SOCKET` and `WAYLAND_DISPLAY` are both set and the file name of `NIRI_SOCKET` contains `.<d>.`, where `<d>` is the file name of `WAYLAND_DISPLAY` (it can be an absolute path), return `Compositor::Niri`. A doc line on the check: niri names its socket `niri.<display>.<pid>.sock`, so only a `NIRI_SOCKET` of the current display wins over an inherited `SWAYSOCK`. The rest of the table stays in its order.
- Unit tests first (in `platform.rs` `tests`, with the `detect` helper):
  - `nested_niri_under_sway_is_niri`: `SWAYSOCK=/run/user/1000/sway-ipc.1000.1.sock`, `NIRI_SOCKET=/run/user/1000/niri.wayland-3.2.sock`, `WAYLAND_DISPLAY=wayland-3` → `Niri`.
  - `niri_socket_of_another_display_is_not_first`: `SWAYSOCK=…`, `NIRI_SOCKET=/run/user/1000/niri.wayland-1.2.sock`, `WAYLAND_DISPLAY=wayland-3` → `Sway` (Sway nested in niri); and `NIRI_SOCKET=/run/user/1000/niri.wayland-10.2.sock`, `WAYLAND_DISPLAY=wayland-1`, `SWAYSOCK=…` → `Sway` (no prefix match).
  - The existing tests stay unchanged (`niri_socket_is_niri` with no `WAYLAND_DISPLAY` still gives `Niri` through the table).

### Clean exit on connection loss (`crates/desktop/src/main.rs`)

- An error from the dispatch loop or from the last `conn.roundtrip()` no longer goes out of `main` through `?`:
  - `conn.protocol_error()` is `Some(e)`: `eprintln!("error: wayland protocol error: {e}")`, return `ExitCode::FAILURE` (a protocol error is a bug in the desktop).
  - Else: `eprintln!("compositor connection lost: {e}")` (`e` is the error's `Display`), return `ExitCode::SUCCESS`.
- The dependency's own `Io error: …` line stays (see Decisions). The other `?` in `main` (start-up errors) stay as they are.
- No new unit test: this is the event-loop exit of `main`; the smoke blocks below test both compositors.

### Smoke test (`bin/smoke`)

After the fourth desktop's SIGTERM and exit check (`output choice: exit $status after SIGTERM`) and before `smoke: ok`, two new blocks. `NIRI_BIN=${NIRI_BIN:-niri}` next to `SWAY_BIN`. New PID variables `niri_pid=` and `niri_desk_pid=` go into the `cleanup` list (before `$sway_pid`). `mv "$tmp/run.log" "$tmp/run4.log"` before block B (the fourth desktop has exited).

A. "Compositor matrix: nested niri". When `command -v "$NIRI_BIN"` fails: `echo "smoke: skip niri (niri not found)"` and skip the block.

1. `printf 'xwayland-satellite {\n    off\n}\n' >"$tmp/niri.kdl"`.
2. Start: `env -u NIRI_SOCKET "$NIRI_BIN" -c "$tmp/niri.kdl" -- sh -c '…' >"$tmp/niri.log" 2>&1 &`, `niri_pid=$!`. niri inherits the exported `WAYLAND_DISPLAY` and `SWAYSOCK` of the private Sway (the bug condition) and the smoke's `DBUS_SESSION_BUS_ADDRESS` (the private bus or `unix:path=$tmp/no-bus`). The `sh -c` command starts the desktop as the other starts do: `env -u XDG_DATA_HOME -u XDG_CONFIG_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME HOME="$tmp/home" XDG_DATA_DIRS="$share" XDG_CONFIG_DIRS="$tmp/xdg" "$bin" --desktop "$tmp/out" >"$tmp/niri-run.log" 2>&1 &`, writes `$!` to `$tmp/niri-desk.pid`, `wait`s for it and appends `exit=<status>` to `$tmp/niri-run.log`. Pass the paths into the `sh -c` text safely (positional arguments `sh -c '…' sh "$bin" "$tmp" "$share"` or quoted expansion; the run picks one).
3. `wait_for "$tmp/niri-run.log" '^configured [0-9]+x[0-9]+$'` (fail `niri: no configure`); `niri_desk_pid=$(cat "$tmp/niri-desk.pid")`. Exact lines in `$tmp/niri-run.log`: `compositor=niri`, `icons=8 rasters=1 labels=$out_labels`. Positions file = `$shrunk`. Print `smoke: niri rss_kb=<VmRSS of $niri_desk_pid>` and the `compositor=`, `background=` and `configured ` lines as `smoke: niri: …`. `smoke: niri ok`.
4. Loss: `kill -TERM "$niri_pid"`; `wait "$niri_pid"` gives 0 (fail `niri: exit <status> after SIGTERM`); `niri_pid=`. `wait_for "$tmp/niri-run.log" '^exit='` (fail `niri connection loss: the desktop did not exit`); `niri_desk_pid=`. Pass: `exit=0`; one `^compositor connection lost: ` line; no `^Error:` line. Echo the lines after `keyboard enter` (or the last 3 lines) as `smoke: niri: …`. `smoke: niri connection loss ok`.

B. "Connection loss" (Sway; always, as the last block).

1. Start a fifth desktop as the fourth (same `env` line, `--desktop "$tmp/out"`, no `--output`) to `$tmp/run.log`, `desk_pid=$!`; `wait_for "$tmp/run.log" '^configured [0-9]+x[0-9]+$'`.
2. `kill -TERM "$sway_pid"`; `wait "$sway_pid" || true`; `sway_pid=`. `wait "$desk_pid"` gives 0 (fail `connection loss: exit <status>`); `desk_pid=`. Pass: one `^compositor connection lost: ` line; no `^Error:` line; positions file = `$shrunk`. Echo the last 3 run log lines as `smoke: run: …`. `smoke: connection loss ok`.

Then the existing `smoke: ok`. Nothing after block B uses the Sway.

`… ok` lines: 76 + 3 = 79 with niri; 77 and the skip line without it.

### Hand check (the user, at the M5 gate)

The run does not start the desktop, Nautilus or niri in the user's session. It writes these steps into the `Blocked:` line of the Outcome and stops; the user does them and reports the terminal lines.

1. Setup, in the repository: `cargo build`, then `rm -rf /tmp/dotdesktop-check && mkdir -p /tmp/dotdesktop-check/{desktop/folder,files/target,state} && echo one > /tmp/dotdesktop-check/files/one.txt && echo two > /tmp/dotdesktop-check/desktop/two.txt`.
2. Sway, on an empty workspace: `XDG_STATE_HOME=/tmp/dotdesktop-check/state target/debug/dotdesktop --desktop /tmp/dotdesktop-check/desktop`. Open `nautilus /tmp/dotdesktop-check/files` and float it (`floating toggle`) away from the icons at the top left.
   - The first line is `compositor=sway`.
   - Nautilus → desktop: drag `one.txt` to an empty desktop area. Expected: `drop copy uri=file:///tmp/dotdesktop-check/files/one.txt to=file:///tmp/dotdesktop-check/desktop/one.txt` and the icon in the cell under the drop.
   - Desktop → Nautilus: drag the `two.txt` icon into the `target` folder. Expected: `files/target/two.txt` exists; `dnd source send mime=text/uri-list` and `dnd source finished`.
   - Stop the desktop with Ctrl+C.
3. Nested niri: run the setup command of step 1 again, then from the repository: `niri -- sh -c 'XDG_STATE_HOME=/tmp/dotdesktop-check/state target/debug/dotdesktop --desktop /tmp/dotdesktop-check/desktop >/tmp/dotdesktop-niri.log 2>&1 & dbus-run-session -- nautilus /tmp/dotdesktop-check/files'` (niri does not pass the output of its commands, so the log goes to a file).
   - Do both drags of step 2.
   - Quit niri with its quit action (default `Mod+Shift+E`, then confirm).
   - `cat /tmp/dotdesktop-niri.log`. Expected: the first line `compositor=niri`; the drag lines of step 2; a `compositor connection lost: …` line and no `Error:` line at the end.
4. Gate question: M5 put the icons on one output; the other outputs show only the wallpaper (M5a decision, taken while you were away). Keep it, or name another behaviour.
5. Report the terminal lines of steps 2 and 3, whether `one.txt` and `target/two.txt` appeared on each compositor, and the answer to step 4.

## Decisions

- Detection fix: a `NIRI_SOCKET` whose file name contains `.<WAYLAND_DISPLAY file name>.` wins first; the rest of the table keeps its order (approved by delegation (user AFK): the M0c follow-up proposal; the trial shows that niri names its socket `niri.<display>.<pid>.sock` and that nested niri inherits `SWAYSOCK`; Sway's `sway-ipc.<uid>.<pid>.sock` and Hyprland's signature do not name the display, so only niri's marker can be proven current; the dots stop `wayland-1` from matching `wayland-10`; identity still selects only `Quirks`, which are empty).
- Connection loss: one line `compositor connection lost: <error>` and exit 0; a protocol error prints `error: wayland protocol error: <error>` and exits 1 (approved by delegation (user AFK): the M0c follow-up calls the loss expected (the compositor quits at the end of the session); a protocol error is a desktop bug and must stay visible to a supervisor).
- The dependency's `Io error: <error>` line before it stays (approved by delegation (user AFK): wayland-backend 0.3.17 prints it with `eprintln!` when its `log` feature is off; hiding it needs a feature change on a dependency for one line, and the line names the cause).
- A nested niri smoke block inside the private headless Sway (approved by delegation (user AFK): the trial shows that niri 26.04 runs there, reproduces the detection bug and the connection loss; the block gives the compositor matrix an automated check in each `bin/check`; it skips with a message when niri is not installed (`NIRI_BIN` as `SWAY_BIN`), so it never fails silently on a machine without niri, for example Void without niri).
- A Sway connection-loss block as the last smoke block (approved by delegation (user AFK): it runs on every machine with Sway; it kills the stored `sway_pid`, which `cleanup` already kills).
- The hand check on Sway and nested niri; the slice blocks until the user reports it (approved by the user with the plan: "the user confirms on each compositor in the matrix").
- The multi-output behaviour is put to the user at the gate (hand check step 4). An answer that keeps it is recorded; another behaviour is recorded as a follow-up for a new plan and is not built in this slice (approved by delegation (user AFK): the plan's "Done when" list does not depend on it, and a change is a new feature with its own slices).
- The compositor matrix is Sway 1.12 and nested niri 26.04; Hyprland stays out until it is installed (plan decision, approved by delegation).
- RSS: recorded (the first desktop's `smoke: rss_kb=` and `smoke: niri rss_kb=`), no ceiling (plan decision).
- Safety scope: as in `docs/memory/safety.md`. Every new desktop start unsets `XDG_STATE_HOME` and `XDG_DATA_HOME` and sets `HOME="$tmp/home"`. niri runs only nested in the private headless Sway, with `-c "$tmp/niri.kdl"` (not the user's niri config), `NIRI_SOCKET` unset, the smoke's private D-Bus address, and no `niri msg` IPC; its sockets are in `$XDG_RUNTIME_DIR` and end with it. Only stored PIDs are killed (`niri_pid`, `niri_desk_pid` from the PID file, `desk_pid`, `sway_pid`). No IPC to the user's Sway session; no file writes outside the repository, `$tmp` and test temporary folders; the run does not start the desktop, Nautilus or niri in the user's session (the hand check is the user's, in `/tmp/dotdesktop-check`); no new crates; no system package installs; no commits (reserved for the user).

## Reference

- niri 26.04 (Arch package `niri`): `niri --help` (`-c <config>`, `-- <command>…`), `niri validate`, its socket name `niri.<display>.<pid>.sock` (trial fact above) and the [niri wiki](https://github.com/YaLTeR/niri/wiki) page "Configuration: Miscellaneous" (`xwayland-satellite { off; }`). The run reads the installed binary's behaviour and records any difference.
- Sway 1.12 `sway-ipc(7)` (`man 7 sway-ipc`): the `SWAYSOCK` socket path.
- wayland-backend 0.3.17 `src/rs/client_impl/mod.rs` (`store_and_return_error`) and `src/types/client.rs` (`WaylandError` `Display`); wayland-client 0.31.15 `Connection::protocol_error`; calloop-wayland-source 0.4.2 `src/lib.rs` (error mapping); all in the cargo registry.
- [docs/plans/RUST.md](../plans/RUST.md): "Compositor support" ("Compositor identity" table, "Development compositors"), "Milestones" item 5.
- The M5c behaviour of `bin/smoke` (76 `… ok` lines with `fc-match`) is the oracle for every unchanged line.
- Real peer for the hand check: Nautilus 51.2 (Arch package `nautilus`) on Sway 1.12 and nested niri 26.04.

## Acceptance checklist

1. Unit tests — Check: `cargo test --workspace`. Pass: exit 0; `dotdesktop` 77 (75 + `nested_niri_under_sway_is_niri`, `niri_socket_of_another_display_is_not_first`), `fileops` 94.
2. No new crate — Check: `git diff Cargo.lock`; `git diff crates/*/Cargo.toml`. Pass: both empty.
3. Earlier behaviour unchanged — Check: `bin/smoke`. Pass: exit 0; every `… ok` line of the M5c baseline with all their existing checks, `smoke: output choice back ok` and the fourth desktop's exit 0 after SIGTERM unchanged.
4. Nested niri — Check: the same `bin/smoke` run. Pass: `smoke: niri ok` (`compositor=niri`, `icons=8 rasters=1 labels=$out_labels`, a `configured` line, positions file = `$shrunk`, `smoke: niri rss_kb=…`) and `smoke: niri connection loss ok` (niri exit 0, desktop `exit=0`, one `compositor connection lost: ` line, no `Error:` line).
5. Sway connection loss — Check: the same `bin/smoke` run. Pass: `smoke: connection loss ok` (desktop exit 0, one `compositor connection lost: ` line, no `Error:` line, positions file = `$shrunk`); `smoke: ok`; 79 `… ok` lines.
6. Code — Check: `rg -n 'compositor connection lost' crates/desktop/src/main.rs`; `rg -n 'protocol_error' crates/desktop/src/main.rs`; `rg -n 'event_loop.dispatch\(None, &mut state\)\?' crates/desktop/src/main.rs`; `rg -n 'conn.roundtrip\(\)\?' crates/desktop/src/main.rs`. Pass: the first two find one line each; the last two find nothing.
7. Stable, skip paths and session — Check: 3 more consecutive `bin/smoke` runs; `SWAY_BIN=/nonexistent bin/smoke`; `NIRI_BIN=/nonexistent bin/smoke`; `pgrep -af 'sway|niri|dotdesktop|dnd_client|clip_client|grim|fc-match|smoke-open|fm1_service|dbus-daemon --config-file=/tmp'` after a run; `rg -n 'pkill|killall' bin tests crates`; `rg -n 'swaymsg' bin tests crates`; `rg -n 'NIRI_BIN"' bin/smoke`; `rg -c -- '-u XDG_STATE_HOME' bin/smoke`; `rg -c -- '-u XDG_DATA_HOME' bin/smoke`; `ls ~/.local/state/dotdesktop`, `ls -A ~/Desktop` and `find ~/.local/share/Trash -maxdepth 2 2>/dev/null | sha256sum` before and after the runs. Pass: all 3 exit 0 with 79 `… ok` lines each; the Sway skip run exits 0 with `smoke: skip (sway not found)`; the niri skip run exits 0 with `smoke: skip niri (niri not found)`, 77 `… ok` lines and `smoke: ok`; pgrep shows only the user's session processes; `pkill|killall` finds nothing; every `swaymsg` line has `swaymsg -s "$SWAYSOCK"`; every niri start line has `-c "$tmp/niri.kdl"` and `-u NIRI_SOCKET`; the counts are 7 each; all three before/after results are the same.
8. Hand check — Check: the user does the steps of Scope ("Hand check") and reports. Pass: on Sway and on nested niri, the Nautilus drop logs `drop copy … to=file:///tmp/dotdesktop-check/desktop/one.txt` and the icon drag puts `two.txt` into `files/target` with `dnd source finished`; the niri log starts with `compositor=niri` and ends with `compositor connection lost: …` and no `Error:` line; the user answers step 4. Until the user reports it: write `Blocked: waiting for the user's hand check` with the steps and the evidence of items 1 – 7 in the Outcome, and stop.
9. Records — this brief's Outcome (the niri and Sway connection-loss lines, `rss_kb` of the first desktop and of the niri desktop, the user's hand check lines and step 4 answer, differences from Scope, follow-ups); RUST.md: the "Compositor identity" table (the niri socket row first, with its condition), "Development compositors" (niri runs nested in headless Sway for the smoke), "Milestones" item 5 (compositor matrix Sway 1.12 and nested niri 26.04, clean exit on connection loss (M5d)); `docs/memory/coding-standards.md` "Full check" (the nested niri smoke block, its skip with a message without niri); in [desktop-plan.md](desktop-plan.md): the M5d row `done` with a link to this brief, M5 set to `(done)` with a link to this brief's evidence and its RSS, the two M0c follow-ups under M5 marked done in M5d, follow-up lines under M5 for this slice's limits, the `Next:` line set to `Next: none — complete`, and the multi-output Decisions line updated with the user's step 4 answer; the plan's "Done when" checks (`grep -c '(open)' docs/briefs/desktop-plan.md` gives `0`; the user's confirmation in this Outcome); the `Active plan:` line removed from `AGENTS.md`. Then `bin/check`. Pass: exit 0.

## Outcome

Done 2026-12-28: every checklist item passes. Nested niri is detected as `niri`, a lost compositor connection ends the desktop with `compositor connection lost: …` and exit 0, the smoke test has a nested niri block and a Sway connection-loss block (79 `… ok` lines), and the user confirmed Nautilus drag and drop in both directions on Sway 1.12 and nested niri 26.04. M5 and the plan are complete.

### Hand check (the user, 2026-12-28)

- Sway: first line `compositor=sway`. Nautilus → desktop: `drop copy uri=file:///tmp/dotdesktop-check/files/one.txt to=file:///tmp/dotdesktop-check/desktop/one.txt`, then `icon x=224 y=354 … uri=file:///tmp/dotdesktop-check/desktop/one.txt` (the cell under the drop at `x=209 y=440`). Desktop → Nautilus: `dnd source start uris=1`, `dnd source uri=file:///tmp/dotdesktop-check/desktop/two.txt`, `dnd source send mime=text/uri-list` (more than one), `dnd source dropped`, `dnd source finished`, `dnd event source-finished action=copy`. One `dnd source error Broken pipe (os error 32)` among the sends (Nautilus closed one of its repeated reads early); the drag still finished. The step 3 setup removed the Sway files, so the Sway file result is from these log lines.
- Nested niri: first line `compositor=niri` (`background=TinyShm`, `configured 1259x1531`, then `resize 1259x1499 rows=13`). Nautilus → desktop: `drop copy uri=file:///tmp/dotdesktop-check/files/one.txt to=file:///tmp/dotdesktop-check/desktop/one.txt` and its icon. Two moves of `one.txt` on the desktop (`drop own uris=1`, `move … x=224 y=464`, `move … x=224 y=244`). Desktop → Nautilus: `two.txt` with `dnd source send mime=text/uri-list`, `dnd source finished`, `dnd event source-finished action=copy`. Last lines: `Io error: Broken pipe (os error 32)` and `compositor connection lost: other error during loop operation: underlying IO error: Broken pipe (os error 32)`; no `Error:` line (`grep -c '^Error:' /tmp/dotdesktop-niri.log` gives 0). On disk after the niri run: `/tmp/dotdesktop-check/desktop/one.txt` and `/tmp/dotdesktop-check/files/target/two.txt` (content `two`).
- Step 4: "keep it" — icons on one output, the other outputs show only the wallpaper. Recorded in the plan's Decisions.

### Evidence (2026-12-28)

1. `cargo test --workspace`: exit 0; `dotdesktop` 77 passed (75 + `nested_niri_under_sway_is_niri`, `niri_socket_of_another_display_is_not_first`; the first failed before the fix with `left: Sway right: Niri`), `fileops` 94 passed.
2. `git diff Cargo.lock` and `git diff crates/*/Cargo.toml`: empty. No new crates.
3. `bin/smoke`: exit 0; all 76 M5c `… ok` lines, `smoke: output choice back ok` and the fourth desktop's exit 0 after SIGTERM unchanged.
4. Nested niri: `smoke: niri ok` (`compositor=niri`, `background=TinyShm`, `configured 1916x1053`, `icons=8 rasters=1 labels=8`, positions file = `$shrunk`) and `smoke: niri connection loss ok`. niri exit 0; the desktop's last lines:
   ```
   Io error: Broken pipe (os error 32)
   compositor connection lost: other error during loop operation: underlying IO error: Broken pipe (os error 32)
   exit=0
   ```
5. Sway connection loss: `smoke: connection loss ok` (exit 0, positions file = `$shrunk`); last lines `Io error: Broken pipe (os error 32)` and `compositor connection lost: other error during loop operation: underlying IO error: Broken pipe (os error 32)`; then `smoke: ok`; 79 `^smoke: .+ ok$` lines.
6. `rg` in `crates/desktop/src/main.rs`: `compositor connection lost` line 323, `protocol_error` line 319; `event_loop.dispatch(None, &mut state)?` and `conn.roundtrip()?`: nothing.
7. After the last code change: `bin/check` exit 0, then 3 more `bin/smoke` runs: exit 0 with 79 `… ok` lines each. `SWAY_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip (sway not found)`. `NIRI_BIN=/nonexistent bin/smoke`: exit 0, `smoke: skip niri (niri not found)`, 77 `… ok` lines, `smoke: ok` (the Sway connection-loss block still passes). `pgrep -af …` after the runs: only the user's session processes (uwsm, `sway` 3569, swaybg, swayidle, tmux). `pkill|killall`: nothing. Every `swaymsg` line has `swaymsg -s "$SWAYSOCK"`. The niri start line (1810) has `-u NIRI_SOCKET` and `-c "$tmp/niri.kdl"`. `-u XDG_STATE_HOME`: 7, `-u XDG_DATA_HOME`: 7. A hash of `ls ~/.local/state/dotdesktop`, `ls -A ~/Desktop` and the Trash `find | sha256sum`: the same before and after the runs.
8. Hand check: above. Pass on Sway and nested niri.
9. RUST.md: "Compositor identity" niri socket row first with its condition, "Development compositors" niri row (nested smoke block), "Milestones" item 5 (matrix and clean exit). `coding-standards.md` "Full check": the nested niri block and its skip. `desktop-plan.md`: both M0c follow-ups marked done in M5d, M5d follow-ups added, the M5d row `done` with its brief, M5 `(done)` with this Outcome and its RSS, `Next: none — complete`, the multi-output Decisions line with the user's answer; `grep -c '^### .*(open)' docs/briefs/desktop-plan.md` gives 0 (see Differences). The `Active plan:` line is removed from `AGENTS.md`. Final `bin/check` after all records: exit 0; `dotdesktop` 77, `fileops` 94; 79 `… ok` lines and `smoke: ok`; `rss_kb=14888`, `niri rss_kb=12404`.

RSS (debug build, VmRSS): first desktop `rss_kb` 14712 – 14900; niri desktop `rss_kb` 12248 – 12840 (5 runs).

### Differences from Scope

- The niri window is `1916x1053` in this Sway layout (the trial saw `1276x693`); the smoke matches it with a regex, as planned.
- The loss line text is calloop's `Display`: `other error during loop operation: underlying IO error: Broken pipe (os error 32)`.
- The loop in `main` is a `loop` with `break` on the error, not a closure with `?`: the closure form kept the `dispatch(None, &mut state)?` text that item 6 forbids.
- The niri block passes the paths to `sh -c` as positional arguments (`sh "$bin" "$tmp" "$share"`).
- The `… ok` count is `^smoke: .+ ok$` (79); `smoke: ok` is one more line.
- The plan's "Done when" check `grep -c '(open)' docs/briefs/desktop-plan.md` gives 1 when every milestone is `(done)`: it matches its own check line. The check is now `grep -c '^### .*(open)' …` (milestone headings only), which gives 0 (approved by delegation (user AFK): the intent is "every milestone reads `(done)`"; the old pattern can never give 0 while the check line exists).

### Follow-ups

In [desktop-plan.md](desktop-plan.md) under M5: the dependency's `Io error:` line stays; the protocol-error path is not tested; niri is tested only nested by the smoke; Hyprland is not in the matrix; one `dnd source error Broken pipe` during the Sway drag to Nautilus (the drag still finished).

<!-- The /goal run replaces "Not started." with "Done <YYYY-MM-DD>: …" (evidence per checklist item, counts, differences from Scope, follow-ups) or, when it stops short, "Blocked: …" (the cause and what unblocks it). -->
