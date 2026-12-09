# wolf-gnome/src

The GTK front-end's library and binary: the pure seams that hold its decisions, and the widget glue that carries their answers out ([why](../../../notes/crates-wolf-gnome-decisions.md#the-pure-seams)). `lib.rs`'s crate doc lists the seams, and each file's doc comments state that file's rules.

The rationale for the decisions below is in [the decisions of wolf-gnome's `src/`](../../../notes/crates-wolf-gnome-src-decisions.md), with the topic files it links. Read it before changing anything here: most rules in this directory exist because of one of them.

## Layout

- [`overlays/`](overlays/README.md): the file picker, the command palette, the buffer picker, the terminal pickers, the list they are built on and the look they share.
- [`pane_view/`](pane_view/README.md): the child modules of `pane_view.rs`.
- [`preview/`](preview/README.md): the Markdown preview's widget-free rulebooks.
- [`sidebar/`](sidebar/README.md): the sidebar, its file tree and its search panel.
- [`terminal/`](terminal/README.md): the submodules of `terminal.rs`, a terminal pane's seams and its painter.

`lib.rs` declares the files under `overlays/`, `preview/` and `sidebar/` by `#[path]` as top-level modules, such as `crate::search_panel`: those directories group files, and no module path includes them. The files under `pane_view/` are `pane_view.rs`'s child modules instead, so they read `PaneInner`'s private fields, which a module declared in `lib.rs` could read only if every field were `pub(crate)`.

## Conventions

- Every core borrow is taken and dropped in its own statement, so none is live across `TabsHandle`'s `replace`, `close` or `move_tab`: closing a tab or a window takes cores out with `borrow_mut().take()`, and a borrow still live there panics ([why](../../../notes/crates-wolf-gnome-src-decisions.md#threading-and-the-wake)).
- The window-level widgets resolve the selected tab's core at each use, and commands drain from the selected tab alone ([why](../../../notes/crates-wolf-gnome-src-decisions.md#threading-and-the-wake)).
- A refused or failed user action reports through `refusal::refuse`, which logs it and shows it in the toast of the tab the user acted in; a programming error or a developer diagnostic writes stderr alone.
- No file here prints through `eprintln!` or `println!`, which panic when the write fails: a line goes through `lib.rs`'s `stderr_line!` or a `write_all` whose result is discarded. Clippy's `print_stderr` and `print_stdout`, denied in `lib.rs` and `main.rs`, fail the Linux `clippy` gate step on a print macro ([why](../../../notes/crates-wolf-gnome-src-decisions.md#stderr-writes)).
- Every painted text, a grid's, the statusbar strip's, the command line's, the toast's and the popup's, and a terminal pane's, goes through `render.rs`'s `pub(crate)` painter, `GlyphPainter` and the helpers beside it, so it takes one Pango path and both canvases size their surfaces alike; a copy drifts from the grid paint. `GlyphPainter::new` and its `draw` each take the Cairo context; pass the same one.
- `statusbar_layout::blend` is `pub(crate)` for the scrollbar thumb's colour and a terminal cell's faint foreground, since a second copy would round one scale two ways.

## Ports of WolfKeyMap seams

Many seams here port one in [`WolfKeyMap`](../../wolf-macos/Sources/WolfKeyMap/README.md), so a change to the shared rule changes both ([why](../../../notes/crates-wolf-gnome-decisions.md#the-pure-seams)). [The wording check](../../../tools/lint/README.md#what-wolf_gnome_wording-checks) keeps the macOS front-end out of this crate's sources but for a divergence that links its counterpart, so a pair the Swift file does not name is named in this list or in its subdirectory's README.

- `open_request.rs` ports [`FileOpenSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/FileOpenSeam.swift), keyed by `TabRef`, the `(WindowId, TabId)` pair.
- `other_pane_seam.rs` ports [`OtherPaneSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/OtherPaneSeam.swift) with no divergence.
- `pane_zoom.rs` ports [`PaneZoom.swift`](../../wolf-macos/Sources/WolfKeyMap/PaneZoom.swift). Nothing freezes a divider, since none exists while zoomed, and `shown_alone` replaces `visibleRects`, as GTK allocates only the host shown.
- `statusbar_layout.rs` and [`StatusbarText.swift`](../../wolf-macos/Sources/WolfKeyMap/StatusbarText.swift) share their constants, their blend and its half-away-from-zero rounding, and `statusbar_text_table`.
- `titlebar_background.rs` is the counterpart of [`TitlebarBackground.swift`](../../wolf-macos/Sources/WolfKeyMap/TitlebarBackground.swift).
- `stacking.rs` diverges from [`StackingOrder.swift`](../../wolf-macos/Sources/WolfKeyMap/Persistence/StackingOrder.swift) on purpose. Windows rank, not tabs; a torn-off tab's new window ranks once it gains focus, an emptied window leaves the order, and only Wolf's own Minimize marks a window, which any focus unmarks ([why](../../../notes/crates-wolf-gnome-src-decisions.md#application-state)).
- `drawer.rs` ([`DrawerFocusSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/DrawerFocusSeam.swift)), `editor_inset.rs` ([`PaneGeometry.swift`](../../wolf-macos/Sources/WolfKeyMap/PaneGeometry.swift)), `layout.rs` ([`PaneTree.swift`](../../wolf-macos/Sources/WolfKeyMap/PaneTree.swift)), `refresh_coalescer.rs` ([`PickerRefreshCoalescer.swift`](../../wolf-macos/Sources/WolfKeyMap/PickerRefreshCoalescer.swift)) and `scrollbar.rs` ([`ScrollbarGeometry.swift`](../../wolf-macos/Sources/WolfKeyMap/ScrollbarGeometry.swift)) each state the divergence in a doc comment that links the counterpart.

## Windows and tabs

- A row's `app.` or `win.` prefix decides who installs it: the coordinator the `app.` rows, once per process before the first window, and each window's `shell.rs` the `win.` rows before `present()`. Each window registers the accelerators of both, for the menu's labels.
- A tab moving between windows is held by the coordinator's `SharedTabs`, which mints every tab's id, so it keeps its id. While one is in flight, `Coordinator::commit_tree` submits nothing, and Quit and the last window's close are refused ([why](../../../notes/wolf-gnome/the-coordinator-and-its-windows.md#moving-a-tab-between-windows)).
- Closing a tab asks its Neovim, and Close Window and Quit ask every tab. `tabs_ui.rs` decides, and `tab_view.rs`, `window.rs` and the coordinator carry the answers out ([why](../../../notes/crates-wolf-gnome-src-decisions-closing.md)).

## Panes and input

- Every live terminal session's shown flag is set from `wake_pass::shown_sessions` after each full pass, after each `rebuild_pane_area`, which a zoom and a drawer bind run with no wake to follow, and when `set_tab_selected` changes. `tab_selected` starts true, so nothing hides before a tab's first refresh.
- `pane_view.rs` applies a `Split` or a `DrawerOpen` only after the guards that drop a split of the drawer or a second drawer, so a dropped one keeps the zoom, and an `OpenFile` unzooms only when `wolf_core::choose_pane` answers `unzoom`. A restart unzooms; a relaunch re-zooms.
- A click and a placed file make their pane active at once and record it in `pending_focus::PendingFocus`, so `update_active_pane` follows Neovim's current window again only once Neovim reports a window other than the one it was on at the request ([why](../../../notes/crates-wolf-gnome-src-decisions.md#a-requested-pane-is-active-at-once)).
- Show Terminal's choice and New Terminal's terminal go to core with no `focus_win` first, as Close Pane and the split commands do, and land in the active pane, the drawer included ([why](../../../notes/wolf-gnome/terminal-panes.md)).
- `other_pane_seam::target` takes the raw pane-area size, as `drawer::focus_target` does, so the preferred neighbour is the pane `<C-w>h/l` reaches.
- `shell.rs`'s chord controller sits on the window ahead of any overlay's, with no open-overlay guard, since no overlay key is a bound chord.
- `input.rs` maps the keypad keyvals onto the main cluster's named keys rather than Neovim's `<kHome>` family, so one `<Home>` mapping serves both. `KP_Begin` has no named key and is left unmapped.
- `input.rs` forwards Super as `meta`, so an unbound Super chord reaches Neovim, which mangles it, and `actions::action_for_key` ignores Super, so a bound chord held with Super is intercepted instead ([why](../../../notes/wolf-gnome/the-accelerator-namespace.md)).

## Application state

- The search chord and a sidebar toggle click show the sidebar through `state_seam::sidebar_is_shown`, and New Tab captures what it shows ([why](../../../notes/wolf-gnome/application-state.md#new-tab)). A tab switch first records the sidebar into, and captures, the tab it leaves ([why](../../../notes/wolf-gnome/application-state.md#the-extras)), as does a window's last tab leaving it, which no switch follows.
- `open_folder::plan` builds its tab through `state_seam`'s per-tab helpers, as the launch restore does, so the two cannot drift.
- A configured appearance reaches a preview's page only through libadwaita and WebKitGTK, so a GTK version bump can end it with nothing here changed ([why](../../../notes/crates-wolf-gnome-src-decisions.md#the-previews-light-and-dark)).

## Test hooks and packaging

- `SMOKE_TAB_MOVE_ENV`, `SMOKE_TERMINAL_ENV` and `READY_FILE_ENV` are test-only hooks, off by default, which [the smokes](../tests/smoke_headless/README.md) set. A smoke keeps its own copy of a line this crate prints, such as `app::XFT_DPI_PINNED_PREFIX`'s, so a rename is retyped there.
- While `WOLF_GEOMETRY_LOG` is on, its tick keeps each window's frame clock running every frame, so a `WOLF_FRAME_STATS` measurement taken with it on is not of the shipped app.
- `init_lua.rs` joins `INSTALLED_INIT_LUA_RELATIVE` onto the executable's directory, which under the package's wrapper is still `bin/`: the wrapper execs a wrapped sibling, and `current_exe()` reads `/proc/self/exe`.
