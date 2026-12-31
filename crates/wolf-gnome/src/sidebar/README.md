# wolf-gnome/src/sidebar

The window's sidebar: the stack of its Files and Search pages, the header bar's toggles that show, switch and hide it, the file tree, the project-search panel, and the gate every refresh of the two pages passes. Each file is a top-level module, such as `crate::tree_view`, declared in `lib.rs` by `#[path]` ([why](../README.md#layout)), and each file's doc comments state its rules.

The rationale for the decisions below is in [the sidebar's decisions](../../../../notes/crates-wolf-gnome-src-sidebar-decisions.md).

## Decisions

- The sidebar is per window, not per tab ([why](../../../../notes/wolf-gnome/window-structure.md)). It builds on its Files page with no toggle active, until the shell relays the sidebar shown, and each tab records its page and the search panel's fields ([how](../../../../notes/wolf-gnome/application-state.md#the-extras)).
- `sidebar.rs`'s relay is the one site that sets the header bar's Files/Search toggle group, and it carries every show, hide and switch into both pages' refresh gates, so the chords, the palette, the empty state and launch need no sync of their own.
- A refresh of either page passes `tree_gate.rs`'s gate, and a burst of streamed batches arms one trailing refresh through [`refresh_coalescer.rs`](../refresh_coalescer.rs), never a rebuild per wake. Hiding destroys no store, so a catch-up at an unchanged version rightly rebuilds nothing.
- A reveal scrolls from a frame-clock tick after layout, never from `reveal` itself, and a rebuild reveals the current file again ([why](../../../../notes/crates-wolf-gnome-src-sidebar-decisions.md#the-sidebar-reveal)).
- `sidebar_toggles.rs` ports the macOS [`SidebarToolbarSeam`](../../../wolf-macos/Sources/WolfKeyMap/Sidebar/SidebarToolbarSeam.swift). Its Files toggle's tooltip names no chord, since Ctrl+Shift+B toggles whichever page is current.
- The file tree lists the files [Project files](../../../../specs/project-files.md) defines, the set the file picker lists, and hides no name for its leading period.

## The search panel

- `search_panel.rs` diverges from the macOS [`SearchView`](../../../wolf-macos/Sources/WolfMacOS/Sidebar/SearchView.swift) in Escape, focus, the case toggle's default and its status line, and its module doc says how.
- Only a cross-file jump from a result records a navigation entry: `NavTarget::Edit` carries no line number, so a jump to another line of the same file pushes nothing new.
