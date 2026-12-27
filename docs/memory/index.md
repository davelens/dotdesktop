# Project memory

- [Coding standards](coding-standards.md): toolchain, full check, layout, decision authority.
- [Safety](safety.md): what tests and runs may touch.

## Platform

- Primary: Arch Linux, Wayland, Sway. Secondary: Void Linux (glibc and musl, runit, no systemd).
- Compositors need `zwlr_layer_shell_v1`. GNOME (Mutter) is not supported.
- Memory use is a primary requirement. Measure RSS at each milestone.
