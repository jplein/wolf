# wolf-gnome/src/sidebar

The window's sidebar: the stack of its Files and Search pages, the header bar's toggles that show, switch and hide it, the file tree, the project-search panel, and the gate every refresh of the two pages passes. Each file is a top-level module, such as `crate::tree_view`, declared in [`lib.rs`](../README.md#librs) by `#[path]` ([why](../README.md#files)).

## Files

#### `search_panel.rs`

Purpose: [`sidebar.rs`](#sidebarrs)'s Search page, a field and three toggles over streaming ripgrep matches grouped by file. Escape stops a running search and hands focus to the editor.

**Decisions**

- The rows and the status line come from core's [`SearchSession::projection`](../../../wolf-core/src/search.rs), so the panel neither projects nor caps the matches itself.
- The wake drain only arms [`refresh_coalescer.rs`](../README.md#refresh_coalescerrs)'s trailing refresh. A drain that rebuilds on every wake never yields while `rg` outruns it, so the window cannot paint and Escape is never delivered.
- Regex on and `All` off (Markdown-only) match the counterpart; case starts off, since `ignorecase()` blocks.
- The list's `navigation-sidebar` class keeps the selection tint neutral, for OCR of the preselected row.
- Escape, focus, the case default and the status line diverge from the [macOS panel](../../../wolf-macos/Sources/WolfMacOS/Sidebar/SearchView.swift); the module doc says why.

**Gotchas**

- Only a cross-file jump records history: `NavTarget::Edit` carries no line number.

#### `sidebar.rs`

Purpose: the window's sidebar, a `gtk::Stack` of Files ([`tree_view.rs`](#tree_viewrs)) and Search ([`search_panel.rs`](#search_panelrs)) with no switcher, both built for the window's life; it owns the header bar's [toggle group](#sidebar_togglesrs). `panel_visibility` is the pure seam: a page is live only while the sidebar is shown and the page current.

**Decisions**

- One relay carries every switch, show and hide into both pages' refresh gates, and is the only site setting the toggle group, from `active_toggle`, so the chords, the palette, the empty state and launch need no sync of their own.

**Gotchas**

- It opens on Files with no toggle active until the shell relays the sidebar shown; each tab records its page ([how](../../../../notes/wolf-gnome/application-state.md#the-extras)).

#### `sidebar_toggles.rs`

Purpose: the header bar's sidebar control, an `adw::ToggleGroup` of Files and Search after Back/Forward, which shows the sidebar's page, switches it and hides the sidebar. The counterpart of [`SidebarToolbarSeam.swift`](../../../wolf-macos/Sources/WolfKeyMap/Sidebar/SidebarToolbarSeam.swift); the pure seams are `active_toggle`, `toggle_click` (the active toggle hides, another shows its page) and `toggle_at`.

**Decisions**

- `adw::ToggleGroup` emits nothing for a click on its active toggle, which must hide the sidebar. So a capture-phase `gtk::GestureClick` claims every primary press before the toggles see it, and maps the release to a half with `toggle_at`; no click reaches the group's own activation.
- The group never takes focus, so Space and Enter stay with Neovim and keyboard activation cannot run the group's own logic around the rule.

**Gotchas**

- The Files tooltip names no chord: Ctrl+Shift+B toggles whichever page is current.

#### `tree.rs`

Purpose: a re-export shim over `wolf_core::tree`, which projects the flat file list for every front-end; it keeps the `crate::tree::…` paths resolving.

#### `tree_gate.rs`

Purpose: the pure gate (`TreeRefreshGate`) every refresh of the sidebar's two pages passes, visibility first and version second. A refresh requested while hidden is refused and owed, and `set_visible` answers `true` only for the catch-up that owes.

**Decisions**

- The search panel resets the version tracking on every run, since each `SearchSession` numbers its versions from 1, as a re-root's `FileSearch` does.

**Gotchas**

- Hiding destroys no store, so a catch-up at an unchanged version rightly rebuilds nothing.

#### `tree_view.rs`

Purpose: the file-tree sidebar, a `gtk::ListView` over a `gtk::TreeListModel` and [`sidebar.rs`](#sidebarrs)'s Files page. A file click tries `opener` first, and `start` is false in the empty state, where nothing is walked. It reads no cwd: [`shell.rs`](../README.md#shellrs) calls `reroot`, and `release_core` runs at a tab's close.

**Decisions**

- A reveal expands the current file's ancestors and selects its row at once, retrying on every refresh, and a rebuild re-reveals it. The scroll runs later, from a frame-clock tick while mapped and after layout, since an earlier `scroll_to` draws rows blank ([The sidebar reveal](../../../../notes/crates-wolf-gnome-src-sidebar-decisions.md#the-sidebar-reveal)).
- The current-file bold moves through a registry of bound labels, which is what the [version gate](#tree_gaters) costs: a suppressed rebuild re-binds no row.

**Gotchas**

- Manual expansion below the root does not survive a rebuild ([Present limitations](../../../../notes/wolf-gnome/present-limitations.md)).
