# wolf-gnome/src/overlays

The transient overlays, the file picker, the command palette and the buffer picker, and the look they share. Each file is a top-level module, such as `crate::palette`, declared in `lib.rs` by `#[path]` ([why](../README.md#layout)), and each file's doc comments state its rules.

## Conventions

- The overlays share their selection rules, `picker.rs`'s `pub(crate)` helpers, and their look, `overlay_style.rs`'s one CSS class, but no widget type ([why](picker.rs)).
- The buffer picker shows nothing until its candidate snapshot returns, and a refused open returns before any widget is touched.
- `overlay_style.rs`'s bottom margin is scoped to the box's direct `entry` and `label` children: a new direct child of the box gains it, and row labels deliberately do not.
