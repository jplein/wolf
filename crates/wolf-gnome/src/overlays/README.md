# wolf-gnome/src/overlays

The transient overlays, the file picker, the command palette and the buffer picker, the list they are built on, and the look they share. Each file is a top-level module, such as `crate::palette`, declared in `lib.rs` by `#[path]` ([why](../README.md#layout)), and each file's doc comments state its rules.

## Conventions

- An overlay's list is an `OverlayList`, the one way to build one. The overlay gives it a row source, a label function and an activation closure, and owns its session and what it does before it opens, never the list's box, search entry, keys, selection or scrolling ([why](overlay_list.rs)).
- The buffer picker shows nothing until its candidate snapshot returns, and a refused open returns before any widget is touched.
- `overlay_style.rs`'s bottom margin is scoped to the box's direct `entry` and `label` children: a new direct child of the box gains it, and row labels deliberately do not.
