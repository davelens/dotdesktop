# dotdesktop wiki

How the desktop works: features, rules and the code that holds them. Project-wide conventions and safety rules are in `docs/memory/`; the design is in `docs/plans/RUST.md`; past slices are in `docs/briefs/`.

- [Preface](preface.md): what the project is and how it is built.
- [Desktop](desktop/index.md): the layer-shell app (`crates/desktop`): start-up, grid, scale, drag and drop, outputs.
- [fileops](fileops/index.md): the shared file crate (`crates/fileops`): copy, move, filesystem checks.
- [Packaging](packaging/index.md): Arch and Void packages, `bin/install`, releases.
- [Testing](testing/index.md): the headless Sway smoke test.
- [Roadmap](roadmap/index.md): what was built, per year.
