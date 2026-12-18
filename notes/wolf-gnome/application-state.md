# Application state

Last verified at commit `a864105de8293f56e7d532edea3cd04df29a9d12`.

A part of [the decisions of wolf-gnome's `src/`](../crates-wolf-gnome-src-decisions.md).

The saved state is the `window_state`, `session_state` and `project_state` rows of `wolf.sqlite`, written through the one `wolf_core::AppStateStore` in the model [application-state.md](../../specs/application-state.md) defines. The model is shared with the macOS front-end, so a Linux-only change to it is a macOS re-verification obligation. `wolf_core::state_dir()` is the single resolution point, and `WOLF_STATE_DIR` overrides it.

Each tab's core captures its own tab, from its own Neovim's snapshot, and posts it to the store, so a background tab's saved tab is as current as the selected one's ([why](../wolf-core/layout-and-state.md#core-captures-the-saved-tab)).

The coordinator submits every window on every render wake of any tab, with no timer and no debounce, and once more as the first thing a window's close handler does. Each window names its tabs by their cores' tab IDs, in tab order, with its tab recency, and a wake records only the waking window's sidebar. Nothing is submitted while a tab is between two windows ([why](the-coordinator-and-its-windows.md#moving-a-tab-between-windows)).

That is affordable because two coalescers already sit beneath it: the store is a no-op on a tree it has already written, and the writer thread coalesces before it writes. The crate's no-polling property survives, and a kill loses at most one coalesce window.

**Tab order is page order — the order the bar draws — and never the order the tabs were opened in.** `AdwTabBar` lets the user rearrange the bar by dragging a tab, with no property that turns that off, and the restore path replays a saved window's tabs positionally, so persisting the order pages were created in would discard that arrangement at the next launch and then write the discard back.

**A restored tab hands its core the saved tab as its seed**, which the core writes until it captures its own; for a tab whose layout binds no pane, that is forever. `persistence::build` hands it, with the empty flag and the sidebar, before the tab's first wake. A tab the user opened has no seed, and its core writes nothing until it captures.

**A launch reattaches each folder tab to its reference's session**, when the app attaches sessions, and a session's server restores its tab itself, so such a tab hands no seed and takes only its sidebar from the saved tab. A saved tab the launch could not open stays in every later save, in a window of its own, so the next launch tries it again ([why](../crates-wolf-gnome-src-decisions-sessions.md#launch-reattaches-every-tab)).

**Each tab restores at its own directory.** Each saved tab is planned through `workspace::launch_decision` with its `directory` alone: a usable one restores the tab there, and a missing one, `""`, `$HOME` or `/` restores an empty tab whose Neovim starts where the decision says. Each tab persists its own Neovim's working directory, so a tab moved with `:tcd` comes back where it was.

**A terminal launch shows its directory without dropping a saved window.** When the process cwd is a usable project that no saved tab holds, `restore_plans` puts one fresh window there in front of the saved windows, which all restore; when a saved tab holds it, the session restores exactly as saved. That keeps the Linux idiom of a terminal launch showing its directory.

**The restore side skips a rebuild by content, never by arity**, and the rule is core's: a lone empty edit pane, which a fresh tab already shows, rebuilds nothing but still takes its saved focus, zoom and drawer, and any other root rebuilds ([Restoring a saved tab](../../specs/pane-model.md#restoring-a-saved-tab)).

**Window position is deliberately never persisted, permanently.** A Wayland client is given neither its own position nor screen geometry, so there is no analogue of the macOS check that a restored frame still intersects a screen — a restored coordinate could not be validated even in principle. Only the size is restored, and `x` and `y` are written as `null` rather than a plausible-looking value a later reader might trust.

**Nothing about the content-width toggle is persisted, deliberately and permanently.** `b:wolf_full_width` is a buffer variable Neovim owns and re-emits on every `BufEnter` and `WinEnter`, and the model has no field for it — adding one would change a model shared with macOS for a Linux-only feature. It would also key by pane path what Neovim keys by buffer, so one file open in two panes would get two persisted answers and one live one. The honest consequence is that the toggle does not survive a quit and relaunch, which is parity: macOS persists nothing either.

**The sidebar preference and the empty state are each tab's own.** `sidebar.visible` carries the tab's preference and never what is on screen: the empty state hides the sidebar without changing what the user asked for, so persisting the visible flag would make one project-less session hide the sidebar of every later one. `state_seam::sidebar_is_shown` combines the two at apply time, and a restored `false` is always reversible — from the header bar's toggle group or from `Ctrl+Shift+B`.

The window's one sidebar, its toggle group and the `win.` actions the empty state disables follow the selected tab, re-applied on every real selection change. A toggle changes the selected tab's preference alone. The sidebar's root stays per window and follows the selected tab through the one settle point.

An empty selected tab whose live cwd is still its own canonical launch cwd neither re-roots nor leaves the empty state, or selecting it beside a folder tab would un-empty it. A typed `:cd` moves its cwd and un-empties that tab alone, even into the folder the sidebar is already rooted at; Open Folder replaces the empty tab with a folder tab instead ([why](the-coordinator-and-its-windows.md#opening-a-folder)).

An empty tab and its window are titled "Wolf", `title::WINDOW_TITLE_FALLBACK`, never by its Neovim's cwd: that is home, which is no folder. The tab sets no tooltip of its own. Both hold while a file opened into the tab from outside shows, since `TabHandle::hide_empty_state` leaves the tab empty. A folder tab is titled by its own Neovim's cwd, as the window title renders it.

**The stacking order is kept from events, because Wayland lets a client query neither which window is in front nor which is minimized.** The coordinator's `stacking::StackingOrder` moves a window to the front when its `is-active` turns true.

GTK 4 never sets `GDK_TOPLEVEL_STATE_MINIMIZED` on Wayland, and `xdg_toplevel`'s `suspended` state also means occluded or on another workspace (GTK merge request 6013), so only Wolf's own Minimize marks a window minimized, and any focus unmarks it. A window not yet ranked, such as a New Window before it gains focus, ranks after every ranked window of its class, in registry order.

A focus or a minimize during a quit updates the order and commits nothing, since the quit path has already committed the whole session. Restore seeds the order from the plans, frontmost first with each window's minimized flag, once every window is built and before any is presented. On a compositor that focuses each window as it maps, those focuses then re-rank the windows in map order, and the restore's present chain makes that order the saved one ([The coordinator and its windows](the-coordinator-and-its-windows.md)).

Each window's tab recency lives in `tab_view`'s `TabsInner`: a real selection change moves the tab to the front, a tab that closes or moves away is forgotten, and a restore reseeds it with the active tab first and the rest in page order, since opening each planned tab selects it in turn. A window's `active_tab` is the selected tab's index, or the most recently selected tab's when the selected tab is not in the window, and the store's join moves it onto the tabs left when a tab's core has posted nothing (`wolf_core::app_state::join_windows`).

## The `wolf` command reads the submitted windows

The `wolf` command's `list-` and `get-` read the windows the coordinator last submitted and the focused window it last reported ([why](../wolf-core/opening-files.md#window-and-tab-commands)), so each must follow every change. A `new-`, `close-` or `focus-` command commits the windows before it answers, so a query run after it reports its change ([why](the-coordinator-and-its-windows.md#window-commands)).

**A reorder wakes the selected tab.** Dragging a tab within its window wakes no tab, and the windows are submitted on a tab's wake, so `page-reordered` wakes the selected tab. Without it, `list-tabs` would report the old order until some tab next woke.

**Focus is the active `GtkWindow`.** `Coordinator::report_focus` gives the store the window whose `is_active()` is true, or none, on both edges of every window's `is-active` and when a window deregisters. It recomputes from every window rather than tracking one edge, so the order in which one window's deactivation and another's activation arrive does not matter, and a closed window is never left reported. Whether `is-active` follows the keyboard under each compositor, with a launcher or a popover holding it, is unmeasured.

## New Tab

**New Tab captures what the sidebar shows, not the preference.** It opens New Window's empty tab, planned by the same `restore_plans` call so the two cannot diverge, and takes one value from the selected tab: `state_seam::sidebar_is_shown` of its preference and emptiness, so a New Tab from an empty tab captures hidden.

The value is taken at New Tab, because the origin may close or change before a folder opens into the new tab, and it is kept in that tab's `TabInner`, in memory only. `open_folder::plan` applies it only to a fill whose folder has no project state; a stored tab keeps its own setting.

A typed `:cd` out of that empty tab is not Open Folder and ignores the captured value: the tab shows the sidebar by its own preference, which New Window's plan sets to shown.

## The extras

A folder tab also writes [§2](../../specs/application-state.md#tab)'s extras: its `focused` pane, its sidebar's page, query and toggles, and its drawer, plus each edit pane's `cursor` and `top_line` and each preview's `scroll`. Core's capture writes them all but the sidebar, which `persistence` hands core from the tab's record below, and an empty tab writes its whole sidebar and nothing that names a pane.

**Each tab keeps its own drawer share**, in its core, and a relaunch restores it through core's restore. The pane view reads it through `DrawerShare::restored`, which refuses a share that is not finite and strictly between 0 and 1. How the divider follows it is [Window structure](window-structure.md)'s.

**The sidebar's page and the search panel's fields are recorded per tab, while the widgets stay per window.** The selected tab's record follows the widgets: the shell records it before every commit of the window and into the tab a switch leaves. A new tab records the Files page, an empty query and the initial toggles, as New Window's does. A switch shows the selected tab's recorded page and leaves the panel's query, toggles and rows alone, since the panel is per window ([Window structure](window-structure.md)).

At launch, when Open Folder fills a tab, and when a moved tab arrives in a window it is alone in, the panel takes the selected tab's record, and runs its search only on the Search page, in a tab with a project, for a query that is not blank. An empty tab's search would be rooted at its Neovim's home directory. A background tab's saved query and toggles therefore give way to the panel's once that tab is selected, which is the price of one panel per window.

## Capture moments

**Cursor, top line and scroll are captured at [§4's moments](../../specs/application-state.md#cursor-and-scroll-capture) only, never on every wake.** Core captures the pane focus leaves itself. At the other moments GNOME asks each tab's core to capture every pane with `WolfCore::capture_views`, which reads an edit pane's cursor only while that core's Neovim is `Alive`.

- **A tab switched away from.** The selection callback names the tab it left, which is captured after its sidebar record. Tab 0's page is selected before the tab is registered, so `open_tab` records that tab as shown itself, or the first switch away from it would name no tab.
- **A window closing.** Only the `KeepSubtree` arm captures; the other two write nothing of the window that survives.
- **Quit.** Every window's cores capture after `shutting_down` latches and before any Neovim exits.

The restart path asks for no capture, and core forgets a dead Neovim's views when its restart generation moves.

**A preview's scroll is pushed by its page, never read.** `evaluate_javascript` is asynchronous, so a quit could not wait for a read. Each preview's `WebView` carries a user script that posts the scroll fraction to a script message handler at load and on scrolling, at most once per animation frame, and the pane hands each report `preview_ui::reported_scroll` accepts to core with `WolfCore::set_preview_scroll`.

## Restoring the extras

`tab_view::open_tab` hands every planned tab that is not empty and has a saved tab to core's `restore_panes`, as saved ([why](../wolf-core/pane-model.md#a-restore-gives-each-edit-leaf-its-saved-mode)), which rebuilds it and applies the extras ([Restoring a saved tab](../../specs/pane-model.md#restoring-a-saved-tab)).

Once the published restore phase leaves `Waiting`, core seeds each leaf's saved view for its captures, and the pane view seeds each preview's saved scroll and each edit pane's pending view, each unless the restore failed or the restored leaves do not number the saved root's, since a leaf Neovim could not make would shift the views onto the wrong panes.

**A restored edit view is applied a second time, once the tab's shown grids have settled.** The rebuild applies it at Neovim's own window size, and sizing each grid afterwards re-scrolls the window ([why](../wolf-core/layout-and-state.md#a-saved-view-is-applied-twice)). So each restored edit pane holds its view as pending. Once core's restore is past `AwaitingDrawer`, and every pane readiness counts is sized as it requested, the pane view sends each shown pane's view through `WolfCore::set_window_cursor`.

Each view applies once, and a later resize re-scrolls by Neovim's own rule. A pane a zoom hides keeps its view until it is shown and settled. Readiness waits until every shown pane's view is queued, so the view lands ahead of any typed key.

**A view still waiting to apply keeps its seed.** Until a restored preview's scroll is applied at its page's load the page reports the top, and until an edit pane's view is applied again Neovim shows a re-scrolled top line. So the pane reports no scroll while a restored one waits, and the pane view holds each pending edit view in core with `WolfCore::hold_view` until `set_window_cursor` has sent it, and a save meanwhile keeps the saved view rather than the passing one ([why](../wolf-core/layout-and-state.md#core-captures-the-saved-tab)).
