[Back to wiki](../index.md)

# Testing

`bin/check` runs `cargo fmt --check`, clippy with `-D warnings`, `cargo test --workspace` and the smoke test (rules in `docs/memory/coding-standards.md` and `docs/memory/safety.md`).

- [Smoke test](smoke-test.md): `bin/smoke` in a private headless Sway: blocks, helpers, adding a step.
