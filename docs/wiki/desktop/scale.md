[Back to Desktop](./index.md)

# Scale

Icons and text are drawn at the output's scale, so they stay sharp on scaled outputs (for example 4/3 on a laptop panel) instead of being enlarged by the compositor.

`crates/desktop/src/main.rs` (`State::set_scale`), `crates/desktop/src/label.rs`

## Workflow

1. The scale is kept in 120ths (`State::scale`, 120 = 1×). It comes from `wp_fractional_scale_v1` on the layer surface (`PreferredScale`), or without that protocol from the integer `preferred_buffer_scale` (`scale_factor_changed`). Without `wp_viewporter` it stays 120.
2. Physical size = `label::scaled(logical, scale)` = `(logical × scale + 60) / 120`.
3. Buffers are drawn at the physical size and shown at the logical size by a `wp_viewport`: icon rasters (`raster::load` at `scaled(64)`; SVGs are redrawn), labels and the rename edit (`label::render`, `render_edit`), the context menu (`render_menu`), the drag icon (`dnd::DragIcon`). Highlights, the band and the background are 1×1 buffers with viewports and need nothing.
4. Text is laid out with the font at the logical size (line breaks do not depend on the scale) and drawn with the font at the physical size; the shadow, caret and menu border are `scaled(1)` px.
5. A scale change logs `scale <n>/120 icon_px=<px> label_px=<px>`, frees the rasters and makes the icons again in their cells, as an output loss does; the selection ends. Before the first configure only the rasters are freed.

## Edge cases

- `Label.height` is logical (hit tests, viewport destination); `Label.width` × `buffer_height` is the physical buffer.
- `DesktopIcon::show_label(Some((buffer, logical_height)))` also sets the label viewport, because the edit is higher than the label.
- `new_layer` makes a new `wp_fractional_scale_v1` for each new layer surface.
