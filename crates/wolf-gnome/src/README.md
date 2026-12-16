# wolf-gnome/src

The GTK front-end's library and binary: the pure seams that hold its decisions, and the widget glue that carries their answers out ([why](../../../notes/crates-wolf-gnome-decisions.md#the-pure-seams)).

The rationale for the decisions below is in [the decisions of wolf-gnome's `src/`](../../../notes/crates-wolf-gnome-src-decisions.md), with the topic files it links.

## Layout

- [`overlays/`](overlays/README.md): the file picker, the command palette, the buffer picker, the terminal pickers, the session picker, the list they are built on and the look they share.
- [`pane_view/`](pane_view/README.md): the child modules of `pane_view.rs`.
- [`preview/`](preview/README.md): the Markdown preview's widget-free rulebooks.
- [`sidebar/`](sidebar/README.md): the sidebar, its file tree and its search panel.
- [`terminal/`](terminal/README.md): the submodules of `terminal.rs`, a terminal pane's seams and its painter.

`lib.rs` declares the files under `overlays/`, `preview/` and `sidebar/` by `#[path]` as top-level modules, such as `crate::search_panel`: those directories group files, and no module path includes them. The files under `pane_view/` are `pane_view.rs`'s child modules instead ([why](pane_view/README.md)).

## Conventions

- Every core borrow is taken and dropped in its own statement, so none is live across `TabsHandle`'s `replace`, `close` or `move_tab`: closing a tab or a window takes cores out with `borrow_mut().take()`, and a borrow still live there panics ([why](../../../notes/crates-wolf-gnome-src-decisions.md#threading-and-the-wake)).
- The window-level widgets resolve the selected tab's core at each use, and commands drain from the selected tab alone ([why](../../../notes/crates-wolf-gnome-src-decisions.md#threading-and-the-wake)).
- A refused or failed user action reports through `refusal::refuse`, which logs it and shows it in the toast of the tab the user acted in; a programming error or a developer diagnostic writes stderr alone.
- No file here prints through `eprintln!` or `println!`, which panic when the write fails: a line goes through `lib.rs`'s `stderr_line!` or a `write_all` whose result is discarded ([why](../../../notes/crates-wolf-gnome-src-decisions.md#stderr-writes)).
- Every painted text, a terminal pane's included, goes through `render.rs`'s `GlyphPainter` and the helpers beside it, so both canvases size their surfaces alike; a copy drifts from the grid paint. `GlyphPainter` paints a character drawn from code through `shape_paint.rs`, snapped to device pixels, and every other through Pango ([why](../../../notes/crates-wolf-gnome-src-decisions.md#cells-drawn-from-code)).

## Ports of WolfKeyMap seams

Many seams here port one in [`WolfKeyMap`](../../wolf-macos/Sources/WolfKeyMap/README.md), so a change to the shared rule changes both ([why](../../../notes/crates-wolf-gnome-decisions.md#the-pure-seams)). [The wording check](../../../tools/lint/README.md#what-wolf_gnome_wording-checks) keeps the macOS front-end out of this crate's sources but for a divergence that links its counterpart, so a pair the Swift file does not name is named in this list or in its subdirectory's README.

- `open_request.rs` ports [`FileOpenSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/FileOpenSeam.swift), keyed by `TabRef`, the `(WindowId, TabId)` pair.
- `layout.rs`'s `shown_alone` and [`PaneZoom.swift`](../../wolf-macos/Sources/WolfKeyMap/PaneZoom.swift) share K10, `shown_alone` standing in for `visibleRects`, as GTK allocates only the host shown. Nothing freezes a divider here, since none exists while zoomed.
- `statusbar_layout.rs` and [`StatusbarText.swift`](../../wolf-macos/Sources/WolfKeyMap/StatusbarText.swift) share their constants, their blend and its half-away-from-zero rounding, and `statusbar_text_table`.
- `titlebar_background.rs` is the counterpart of [`TitlebarBackground.swift`](../../wolf-macos/Sources/WolfKeyMap/TitlebarBackground.swift).
- `session_ui.rs` ports [`AttachSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/AttachSeam.swift), [`EndSessionSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/EndSessionSeam.swift), [`SessionPickerSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/SessionPickerSeam.swift) and [`RestartSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/RestartSeam.swift).
- `remote_ui.rs` ports [`RemoteSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/RemoteSeam.swift) and [`RefusalSeam.swift`](../../wolf-macos/Sources/WolfKeyMap/RefusalSeam.swift)'s remote texts.
- `stacking.rs` diverges from [`StackingOrder.swift`](../../wolf-macos/Sources/WolfKeyMap/Persistence/StackingOrder.swift) on purpose. Windows rank, not tabs; a torn-off tab's new window ranks once it gains focus, an emptied window leaves the order, and only Wolf's own Minimize marks a window, which any focus unmarks ([why](../../../notes/crates-wolf-gnome-src-decisions.md#application-state)).
- `editor_inset.rs` ([`PaneGeometry.swift`](../../wolf-macos/Sources/WolfKeyMap/PaneGeometry.swift)), `refresh_coalescer.rs` ([`PickerRefreshCoalescer.swift`](../../wolf-macos/Sources/WolfKeyMap/PickerRefreshCoalescer.swift)) and `scrollbar.rs` ([`ScrollbarGeometry.swift`](../../wolf-macos/Sources/WolfKeyMap/ScrollbarGeometry.swift)) each state the divergence in a doc comment that links the counterpart.

## Windows and tabs

- A row's `app.` or `win.` prefix decides who installs it: the coordinator the `app.` rows, once per process before the first window, and each window's `shell.rs` the `win.` rows before `present()`. Each window registers the accelerators of both, for the menu's labels.
- A tab moving between windows is held by the coordinator's `SharedTabs`, which mints every tab's id, so it keeps its id. While one is in flight, `Coordinator::commit_tree` submits nothing, and Quit and the last window's close are refused ([why](../../../notes/wolf-gnome/the-coordinator-and-its-windows.md#moving-a-tab-between-windows)).
- Closing a tab asks its Neovim, and Close Window and Quit ask every tab, but for a tab that detaches from its session, which closes unasked. `tabs_ui.rs` decides, and `tab_view.rs`, `window.rs` and the coordinator carry the answers out ([why](../../../notes/crates-wolf-gnome-src-decisions-closing.md)).

## Sessions

- `tab_core::attaches_sessions`, read once, decides whether folder tabs attach to session servers, as [Sessions](../README.md#sessions) gives ([why](../../../notes/crates-wolf-gnome-src-decisions-sessions.md#modes)). A tab that names a session attaches to it in either mode ([why](../../../notes/crates-wolf-gnome-src-decisions-sessions.md#explicit-sessions-attach-in-either-mode)).
- A wake first acts on `session_ui::wake_action`: an ended session closes its tab unasked, and a lost connection replaces the tab on the same session and Wolf tab ID, or offers Start Again once no server runs it or `session_ui::gives_up` ([why](../../../notes/crates-wolf-gnome-src-decisions-sessions.md#ended-or-lost)), but restarts a session of another version once instead.
- Launch attaches folder tabs one at a time before any window shows, with no cap, each restoring only its sidebar when its server restored it, and restarts those of another version one at a time once the windows show. Every commit carries the saved tabs it could not open, and a launch that opens none opens the empty state ([why](../../../notes/crates-wolf-gnome-src-decisions-sessions.md#launch-reattaches-every-tab)). Open Folder reads the project state before it opens a session ([why](../../../notes/crates-wolf-gnome-src-decisions-sessions.md#open-folder-reads-the-project-state-first)).
- Tab opening hands its `tab_core::NotStarted` to the route, which refuses with its message or, for a session of another version, restarts it through `Coordinator::restart_session` and runs again once ([Versions](../../../specs/sessions.md#versions), [why](../../../notes/crates-wolf-gnome-src-decisions-sessions.md#a-session-of-another-version)).
- A tab of another machine, named by `TabCore::machine`, is a client of its session there through the coordinator's `Remotes`. Its broker calls run off the main thread, its attach and launch's calls on it ([why](../../../notes/crates-wolf-gnome-src-decisions-sessions.md#tabs-of-another-machine)).
- End Session ends the selected tab's session as [Ending a session](../../../specs/application-state.md#ending-a-session) gives, waiting for its server's answer off the main thread, its refusal asking through a `gtk::AlertDialog` ([why](../../../notes/crates-wolf-gnome-src-decisions-sessions.md#end-sessions-dialog)).
- A tab paints its session at the driver's sizes, clipped or padded, and claims the driver as `tabs_ui::claimant` gives; a terminal pane sends buttonless motion only as `terminal::input::sends_motion` gives ([why](../../../notes/crates-wolf-gnome-src-decisions-sessions.md#the-driver)).

## Panes and input

- Every live terminal session's shown flag is set from `wake_pass::shown_sessions` after each full pass, after each `rebuild_pane_area` and when `set_tab_selected` changes. `tab_selected` starts true, so nothing hides before a tab's first refresh.
- The pane view paints the layout core publishes, which `TabHandle::wake_pass` advances once per wake through `sync_panes`, and sends every pane operation and placed file to core ([Pane model](../../../specs/pane-model.md)). A divider drag sends its adjacent pair's fraction, and every paned re-derives its position from the published weights ([why](../../../notes/wolf-gnome/pane-weights-and-dividers.md)).
- Show Terminal's choice and New Terminal's terminal go to core with no `focus_win` first and land in the active pane, the drawer included, while Close Pane and the split commands go through core's operations, which focus the active pane's window first ([why](../../../notes/wolf-gnome/terminal-panes.md)).
- `shell.rs`'s chord controller sits on the window ahead of any overlay's, with no open-overlay guard, since no overlay key is a bound chord.
- `input.rs` maps the keypad keyvals onto the main cluster's named keys rather than Neovim's `<kHome>` family, so one `<Home>` mapping serves both.
- `input.rs` forwards Super as `meta`, so an unbound Super chord reaches Neovim, which mangles it, and `actions::action_for_key` ignores Super, so a bound chord held with Super is intercepted instead ([why](../../../notes/wolf-gnome/the-accelerator-namespace.md)).

## Application state

- The search chord and a sidebar toggle click show the sidebar through `state_seam::sidebar_is_shown`, and New Tab captures what it shows ([why](../../../notes/wolf-gnome/application-state.md#new-tab)). A tab switch first records the sidebar into, and captures, the tab it leaves ([why](../../../notes/wolf-gnome/application-state.md#the-extras)), as does a window's last tab leaving it, which no switch follows.
- Each tab's core captures and posts its own tab. `persistence` hands it what only GNOME holds, the empty flag and the sidebar, before the tab's first wake and on every change; a preview pane reports its scroll to core; and the pane view holds each restored edit pane's view in core with `WolfCore::hold_view` until it applies it again ([why](../../../notes/wolf-gnome/application-state.md#restoring-the-extras)).
- The listener answers the `wolf` command's `list-` and `get-` from the coordinator's store. The coordinator carries out `new-`, `close-` and `focus-` on what `window_command.rs` decides, answers each once the windows it changed are submitted, and hands a request's activation token to each raise it makes ([why](../../../notes/wolf-gnome/the-coordinator-and-its-windows.md#window-commands)). A tab reorder wakes the selected tab, since a reorder alone submits nothing ([why](../../../notes/wolf-gnome/application-state.md#the-wolf-command-reads-the-submitted-windows)).
- A `new-` command's `--session` plans its tab as the session picker does, but for a session a folder tab runs inside the app, which it refuses, and its `--dir` through `open_folder::plan`, never Open Folder's focus of a tab already on the session ([Attaching](../../../specs/wolf-command.md#3-commands)). A command or a request naming another machine lands as Open Remote Folder does once that machine's broker answers, through `open_folder::remote_plan` or `open_request::remote_route` ([why](../../../notes/wolf-gnome/the-coordinator-and-its-windows.md#window-commands)).
- `open_folder::plan` builds its tab through `state_seam`'s per-tab helpers, as the launch restore does, so the two cannot drift.
- A configured appearance reaches a preview's palette only through libadwaita and WebKitGTK, so a GTK version bump can end it with nothing here changed ([why](../../../notes/crates-wolf-gnome-src-decisions.md#the-previews-light-and-dark)).

## Test hooks and packaging

- `SMOKE_TAB_MOVE_ENV`, `SMOKE_TERMINAL_ENV` and `READY_FILE_ENV` are test-only hooks, off by default, which [the smokes](../tests/smoke_headless/README.md) set. A smoke keeps its own copy of a line this crate prints, such as `app::XFT_DPI_PINNED_PREFIX`'s, so a rename is retyped there.
- A `WOLF_FRAME_STATS` measurement taken with `WOLF_GEOMETRY_LOG` on is not of the shipped app ([why](../../../notes/crates-wolf-gnome-src-decisions.md#threading-and-the-wake)).
- `init_lua.rs` joins `INSTALLED_INIT_LUA_RELATIVE` onto the executable's directory, which under the package's wrapper is still `bin/`: the wrapper execs a wrapped sibling, and `current_exe()` reads `/proc/self/exe`.
