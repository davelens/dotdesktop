[Back to Desktop](./index.md)

# Outputs

The desktop is one layer surface on one output; other outputs show only the wallpaper (kept by the user at the M5 gate).

`crates/desktop/src/main.rs` (`LayerShellHandler::closed`, `configure`, `OutputHandler::new_output`, `State::new_layer`, `layer_teardown`)

## Workflow

| Event | Behaviour | Log |
|---|---|---|
| Configure with a new size | [Re-layout](icon-grid.md#re-layout) | `resize <w>x<h> rows=<n>` |
| Layer surface closed (its output went) | Icons, menu, edit and presses end; a new surface goes to the compositor's choice of output; icons are made again in their saved cells | `layer closed`, `layer new` |
| Closed before its first configure (no output left) | Wait for the next `wl_output` | `layer wait` |
| `--output <name>`: that output exists or comes back | The surface moves to it (match by `wl_output` name at `new_output`) | `layer move output=<name>` |
| `--output` output missing at the first configure | Warning, compositor's choice | `warning: output <name> not found; …` |

## Edge cases

- The selection is lost on an output loss and on a [scale](scale.md) change.
- A name change through `update_output` is ignored; only the name at `new_output` counts.
- Multi-output behaviour (icons on one output) is a decision in `docs/briefs/desktop-plan.md`.
