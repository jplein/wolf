# wolf-gnome/src/overlays

The transient overlays, the file picker, the command palette, the buffer picker, the terminal pickers and the session picker, the list they are built on, and the look they share. Each file is a top-level module, such as `crate::palette`, declared in `lib.rs` by `#[path]` ([why](../README.md#layout)), and each file's doc comments state its rules.

## Conventions

- An overlay's list is an `OverlayList`, the one way to build one. The overlay gives it a row source, a label function, an activation closure and an optional placeholder for its empty search entry, and owns its session and what it does before it opens, never the list's box, search entry, keys, selection or scrolling ([why](overlay_list.rs)).
- The file picker lists the files [Project files](../../../../specs/project-files.md) defines, the set the sidebar's file tree lists, and hides no name for its leading period.
- The buffer picker shows nothing until its candidate snapshot returns, and a refused open returns before any widget is touched.
- Show Terminal, Kill Terminal and Rename Terminal each open their own `OverlayList` from `terminal_picker.rs`, never one list with other actions, over `WolfCore::terminal_list` as it stands at open. A tab with no running terminal refuses and opens nothing ([why](../../../../notes/wolf-gnome/terminal-panes.md)).
- `terminal_picker.rs` ports [`TerminalPickerSeam.swift`](../../../wolf-macos/Sources/WolfKeyMap/Terminal/TerminalPickerSeam.swift)'s rows, query filter, placeholders and Rename Terminal's target over `wolf_core::TerminalInfo`. Its open refusal is this crate's own.
- The session picker is one `OverlayList` over the sessions `wolf_core::session::list_sessions` lists off the main thread at open, its rows `session_ui::picker_rows`.
- `overlay_style.rs`'s bottom margin is scoped to the box's direct `entry` and `label` children: a new direct child of the box gains it, and row labels deliberately do not.
