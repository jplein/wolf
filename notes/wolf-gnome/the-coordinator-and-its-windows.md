# The coordinator and its windows

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

A part of [the decisions of wolf-gnome's `src/`](../crates-wolf-gnome-src-decisions.md).

A process-scoped coordinator sits above the window-scoped shell, and what lives up there is only what a second copy of would be wrong rather than merely wasteful: the one `AppStateStore`, the window stacking order, the one config read, the one `CellMetrics` measurement, the `app.`-namespace actions and the session's launch plans.

It also holds the test-only [readiness probe](../crates-wolf-gnome-src-decisions.md#the-readiness-file), whose condition spans every window a launch restores, the open channel's listener, the `close-tab` commands held until their tabs close, the tab ids with the tabs moving between windows, the channels to other machines, and the recent folders of every machine. Everything else is per-window and stays there.

The config is read once so two windows cannot disagree about the font mid-session; the metrics because they are deterministic given the config and already shared by `Rc` inside a window; the plans because a launch restores a session rather than a window; and the stacking order because it ranks the windows against each other.

The listener lives up there because a state directory has one socket, a second bind is refused as in use, and a request can name a tab of any window; the held commands because a tab can close in a window other than the one it was in when its command came; and the tab ids because a tab keeps its id when it moves ([below](#moving-a-tab-between-windows)). The store's reason is sharper.

**The store is process-scoped because two stores over one `wolf.sqlite` lose a session silently.** A second store keeps its own unchanged-tree baseline, and each of its writes replaces the whole window state the other wrote. No panic and no corruption — one window's entire session is simply gone. `wolf-ffi` shares one store across macOS windows for the same reason.

The channels to other machines are process-scoped because every caller shares a machine's one broker channel, and a second channel to a machine would fail unseen by the first ([why](../crates-wolf-gnome-src-decisions-sessions.md#tabs-of-another-machine)).

Each window gives a `WindowEntry` naming its tabs by their cores' tab IDs, and its tab recency, through `WindowHandle::window_entry`, and the coordinator orders the entries by the stacking order through `state_seam::window_state` and submits them. Each tab's core posts its own tab, and one that cannot read its tab posts what it last captured, else its seed.

**No window to submit commits nothing at all** — never an empty window state, which would overwrite a whole saved session with one holding no windows. That rule holds at two levels: the store's join drops a window none of whose tabs a core has posted the same way.

Closing one window has three answers, and each guards a different way to lose a session. Closing the last window is quitting, so its entry is kept and the session survives — the path `:qa` takes on a window's only tab, and `:WolfCloseWindow`'s. Closing one of several drops that window, or one the user deliberately dismissed reappears at the next launch.

A close arriving during a quit commits nothing at all. The quit path has already committed the whole window state once, while every core and every pane was still alive, and then closes each window in turn; committing again per window would shrink that state to nothing one window at a time.

**The `app.` rows are installed once for the process and every window's shell installs `win.` rows only.** `gio::ActionMap::add_action` replaces an existing entry, so installing `app.quit` per window would leave the last window's closure owning the whole application's Quit — and closing that window would silently kill Ctrl+Shift+Q for every window still open.

**None of the crate's three display-global CSS providers is installed from up here, and each follows its own policy below it.** [`tree_view.rs`](../../crates/wolf-gnome/src/sidebar/tree_view.rs) adds one per window for its current-file bold, so every extra window adds another identical provider, inert since the rule resolves the same either way. [`overlay_style.rs`](../../crates/wolf-gnome/src/overlays/overlay_style.rs) adds one per process behind a thread-local flag, reaching the effect a hoist would have without the coordinator needing to know that the overlays share a stylesheet.

[`titlebar_background.rs`](../../crates/wolf-gnome/src/titlebar_background.rs) adds one per window whose data is that window's own colour, replaced only when the colour changes and removed at close, so it is per window by necessity rather than by default.

What holds `tree_view`'s call where it is, is evidence: the class reaches no pixel, and [What is still unproven](../crates/wolf-gnome/tests/what-is-still-unproven-sidebar-and-navigation.md) records that for the bold, so moving it would be an unverifiable edit to a startup path. That argument bears on where a call lives, not on whether it is guarded — which is the distinction that lets `overlay_style` carry a flag while `tree_view` carries none.

New Window opens a fresh, empty window at `$HOME` with one tab and that tab's own Neovim. It takes the active window's normal size ([§7](../../specs/application-state.md#7-new-windows-and-tabs)) and nothing else of a window: not the working directory, not the layout. That is what macOS's `makeNewWindow` does and parity is the row's whole subject. New Tab opens the same empty tab in the window it is asked from, planned by the same `restore_plans` call, so neither inherits a project.

**The active window is the stacking order's first, never the window New Window was asked from**, as §2 defines it. Its normal size is `WindowHandle::normal_size`, GTK's default size, which a maximize or a fullscreen leaves at the unmaximized size; the allocation would lend a maximized window's size. With no window to take a size from, the default size stands. The new window opens unmaximized where the compositor puts it, since a plan carries no maximized state.

**Restore is positional, never grouped by working directory.** Every tab runs its own Neovim at its own saved directory, so no two windows or tabs share anything a grouping could save, and inventing one would merge two windows the user opened deliberately. A saved state holding two windows on one directory restores both.

**Raising a window is best-effort on Wayland**, and that is the platform rather than this call: a client cannot raise itself, so `present()` is a request the compositor may decline. Measured under `cage`: two toplevels exist and the newest stays on top, and presenting the backgrounded one raises nothing. A session compositor normally carries it through xdg-activation. Nothing may assert on it here.

**Restore therefore maps the windows backmost first, each after the one behind it.** `restore_session` builds and registers every window unpresented, seeds the stacking order from the plans, and presents them by `state_seam::present_after`: a window that is not minimized waits until the one built before it has painted or been unrealized (`WindowHandle::show_after`).

Windows presented in one burst map in no order GTK promises, and a compositor that focuses each toplevel as it maps, as `cage` does in `view_map` once its seat has a keyboard, turns every map into a focus. So the map order is the order the next save writes. The seed ranks the windows until those focuses arrive, and ranks a window that never gains focus.

Minimized windows are presented at once, and nothing waits on one. The stacking order puts them behind the others whatever their map order, and whether a window minimized before it maps ever paints is unknown, so a link waiting on one could leave every window in front of it unmapped. A quit cancels every pending present (`WindowHandle::cancel_present`), since `close()` does nothing to an unrealized window, which would keep its Neovims and map later.

Under `cage` the last-mapped window is the one keys reach, and the readiness probe's input window. A window planned minimized gets `minimize()` before `present()`, which GTK 4 documents as minimizing it right after it maps; whether mutter activates such a window first, unmarking it, is unmeasured.

Two tabs on one file share the durable swap directory, and that is left alone deliberately. The swap directory outlives the process on purpose — that is what makes swap recovery work — so scoping it per core would break a shipped feature. `shortmess+=A` keeps a live owner's swap quiet instead ([One Neovim per tab](../../specs/application-state.md#8-one-neovim-per-tab)).

Restore, New Window and New Tab never dedupe by working directory, for the same reason restore is not grouped. Open Folder alone focuses a tab already open on the folder rather than opening a second, as [§6](../../specs/application-state.md#6-opening-a-folder) asks.

## Opening a folder

Open Folder lives up here because it spans windows: a tab in any window can be the one it focuses. The dialog, the empty state's Open Folder… button through it, and an Open Recent palette row of this machine's folder all reach `AppShell::open_folder`, which canonicalizes the path and hands it to `Coordinator::open_folder`. That gathers every window's live tabs and asks [`open_folder.rs`](../../crates/wolf-gnome/src/open_folder.rs) for the step.

A focus selects the tab §4's rule picks in its `adw::TabView` and raises its window, best-effort as above, and reads no project state. A fill and a new window read the folder's project state, which marks it used; a new window opens through the same `open_window` a restored one does, at the project state's size, else the active window's normal size. Without a project state, a fill of a tab New Tab made shows the sidebar by the value New Tab captured for it, which `WindowHandle::new_tab_sidebar` reads from the invoking tab; a new window's tab takes none and shows it.

The tab a fill replaces is the current one Open Folder is handed: the menu's window and its selected tab, or a request's current tab, which can be a background tab. A fill raises its window too.

**A fill replaces the empty tab; it never chdirs its Neovim.** Core's tracked cwd moves only when Neovim reports `DirChanged`, and the drawer's shell and a terminal leaf whose saved directory is gone start in that cwd, so a rebuild racing a `:tcd` would start them in the old directory. A gather between the chdir and the rebuild would also write a one-pane tab over the folder's project state.

So `TabsHandle::replace` opens a tab planned from the folder, its Neovim starting there, at the empty tab's page position, and only then closes the empty one through the ordinary close path, since closing a window's last page closes the window. When the new tab's core fails to start, the empty tab stays and nothing else happens.

A fill gives the window the stored size only when the empty tab was its only tab. It also gives the search panel the new tab's recorded fields, as a launch does, or the next `record_selected_sidebar` would overwrite the restored query with the panel's.

Every Open Folder, a focus included, records the folder through `WolfCore::record_recent_dir` on the core of the tab that ends on it. That tab's Neovim starts in the folder, and core records no launch directory. The palette's Open Recent rows read the coordinator's `RecentDirs` over the same `wolf.sqlite`, every machine's folders.

Open Remote Folder's dialog, an Open Recent row of another machine's folder and a request naming another machine, with a file to open in the tab that lands, reach `Coordinator::open_remote_folder`. That machine's broker checks the typed path and finds or starts the folder's session off the main thread, then the folder lands as Open Folder's does, over the tabs of that machine alone. A fill or a new window opens a fresh tab on the session, since the folder's project state is that machine's, and every landing, a focus included, records the folder in the coordinator's recent folders.

## Opening from outside Wolf

The `wolf` command's requests ([§2](../../specs/cli-and-file-open.md#2-the-channel)) come up here because a request spans windows: its `WOLF_SESSION_ID` names a session a tab of any window shows, and a file goes to its project's tab wherever that is.

The first `activate` binds the listener and a main-loop task drains it on each wake, handing each request to [`open_request.rs`](../../crates/wolf-gnome/src/open_request.rs) with every window's live tabs and the session each one's terminals carry, then acting on the route. A directory, and a file outside any named tab, take the Open Folder path above, so §4's focus, fill and new window are one implementation.

**The listener binds before `restore_session`, and its requests still run after the restore.** The drain task runs only once `activate` returns, so a cold launch restores the session before it handles the request that started it. The connection thread answers `Taken` on its own, so bound first, the launching `wolf` gets its reply as soon as the app runs, before any window maps. Bound after the restore, `OpenClient::connect_or_launch` would retry for the whole restore within `wolf`'s `LAUNCH_TIMEOUT`, and a longer restore would make it exit 2.

**`quit` drops the listener right after latching `shutting_down`, and the last window's close drops it too.** A `wolf` connecting to an app that is exiting would otherwise get `Taken` for a request nothing handles. Requests and commands drained while shutting down are dropped, which answers a command `unreachable`.

**Every raise from a request, a command or Open Folder goes through `WindowHandle::raise`, which presents a window only once it has painted.** A request handled during the restore's present chain could otherwise map a window ahead of the ones behind it, out of the saved order.

A file goes to its tab's core through `WolfCore::place_file`, which places it by `choose_pane` on this or a later sync, once a pane is bound, no saved tab waits to be rebuilt and Neovim is `Alive` ([Opening a file and the other pane](../../specs/pane-model.md#opening-a-file-and-the-other-pane)). A crash restart keeps it waiting, so a file sent to a tab Open Folder has just opened waits for that tab's restore, and one sent to a dead Neovim lands after the restart.

A `wolf --wait` rides with its file. The drain is `drain_queued`, never `drain_requests`, which would drop every wait and end each command with `1`. It hands over open requests and window commands in arrival order, and the pane view hands the wait to its tab's core with the file, which takes it on once the file is placed. Any route that loses the file, such as a tab closed first, drops the wait, which answers `1`.

Core makes the pane a file lands in active at once, as it does a clicked pane, the whole-tab split's new pane included ([Focus](../../specs/pane-model.md#focus)).

## Window commands

**The coordinator carries out `new-`, `close-` and `focus-` as the user's own actions.** `listen` attaches the store and calls `take_window_commands`, so the listener answers `list-` and `get-` from the windows last submitted ([why](../wolf-core/opening-files.md#window-and-tab-commands)) and queues every other window command beside the open requests.

`Coordinator::carry_out` runs New Window, New Tab, Close Window, Close Tab or a tab's selection on what [`window_command.rs`](../../crates/wolf-gnome/src/window_command.rs) picks, a pure seam like the crate's other rules ([why](../crates-wolf-gnome-decisions.md#the-pure-seams)).

`new-tab` with no window goes to the stacking order's first window, or opens a window when there is none, and an ID no live window or tab holds is `not-found`, worded as core's `answer_query` words it. A `new-` command whose window or tab cannot open answers `refused`, with the seam's messages.

**A `new-` command of another machine lands after its broker answers.** `carry_out_remote` runs the broker step through `off_main`, `tab_core::find_remote_session` for a `--session` and `tab_core::open_remote_folder` for a `--dir`, since either can wait on `ssh` up to its connect timeout, and `land_remote_command` opens the tab on the main loop and answers. Later queued items may run meanwhile, so such a command can land after an open or a command that arrived behind it, and a named window closed meanwhile answers `refused`.

**A command answers after the commit.** Each one that succeeds calls `commit_tree` before `done`, and `AppStateStore::submit` updates `open_windows` synchronously, so a `list-` or `get-` run after it reports the change, as [§3](../../specs/wolf-command.md#3-commands) asks. A tab's wake would commit the change soon after anyway, so no smoke can tell the explicit commit from its absence; it is the guarantee.

**`close-tab` is held until its tab is gone.** A live Neovim answers Close Tab's ask with `Closing` and closes the tab later, through a drained `close_tab`, so the command is queued as a `HeldClose` before `TabsHandle::close` runs. It is queued first because a close that empties a window deregisters it inside that call, and the deregistration is what answers it.

`TabHandle::request_close_tab` records the Neovim's answer for `take_close_answer`, and `window_command::close_tab_reply` maps whether the tab is still open, and that answer, to the reply. A closed tab commits, which answers it. `Closing` waits. Anything else takes the held close back out, raises the window and answers `refused`.

`settle_closes` answers `done` to every held close whose tab no live window holds. It runs at the end of every `commit_tree`, with or without a store, and at the end of `deregister`, which is the last the coordinator sees when a last tab closes its window, the app's last window included. It answers none while a tab moves between windows, since the moving tab is in no window but has not closed.

**`close-window` reads its outcome from the registry.** GTK's `close()` runs the `close-request` handler before it returns, and that handler either refuses the close or deregisters the window. So a window still registered afterwards was refused: it is raised, and the command answers `refused`. A window still waiting on the restore's present chain is unrealized and ignores `close()`, so its command answers `refused` too ([Present limitations](present-limitations.md)).

**The activation token goes to the compositor with each raise.** `wolf` passes on its `XDG_ACTIVATION_TOKEN` with every request ([§2](../../specs/cli-and-file-open.md#2-the-channel)), and `WindowHandle::raise` sets it as the window's startup ID just before its `present()`. Every raise a request or a command makes passes it on: `focus-window`, `focus-tab` without `--no-focus-window`, `new-window`, `new-tab`, a refused close's, and the open routes', where a new window of Open Folder or Open Remote Folder raises again only to pass one on. A menu, palette or dialog route passes none.

This rests on a reading of GTK 4.22.4's `gdk/gdk.c`, `gdk/wayland/gdktoplevel-wayland.c` and `gtk/gtkwindow.c`. GDK's load-time constructor `stash_and_unset_environment` copies `XDG_ACTIVATION_TOKEN` and unsets it, so no Neovim or shell the app starts inherits it, and a cold launch's first `present()` activates with it. On Wayland, `gtk_window_set_startup_id` on a mapped window sends `xdg_activation_v1.activate` with the token at once, and the next `present()` sends it again and clears it; GTK documents the call for transferring focus from another process.

None of that is measured. `cage` creates no xdg-activation global, so a smoke shows only that a token reaching GTK leaves the command answered, and whether GNOME Shell, niri or sway then raise the window is [unproven](../crates/wolf-gnome/tests/what-is-still-unproven-windows-and-tabs.md).

## Moving a tab between windows

libadwaita moves a page between any two `adw::TabView`s of the process: onto the bar it is dropped on, or, dropped outside every bar, into the view `create-window` answers with. Wolf moves everything it keeps about the tab with the page, and restarts nothing, since the tab's core, terminal sessions, pane view and preview web views all live inside the page. [§7](../../specs/application-state.md#moving-a-tab-between-windows) states the behaviour.

**Tab ids are process-wide, and a moved tab keeps its id.** Minted per window, a moved tab's id could collide with one in the window it joins. A fresh id on arrival would have to be re-keyed in that window's recency, its shown and UI-focused tab, and every `TabRef` held across the move, while a kept one leaves every consumer right, since each keys by `TabId` within one window's readings. `SharedTabs` mints them, and the session the tab's terminals carry moves with it unchanged.

**A tab between two views belongs to neither, so the process holds it.** `transfer_page` is synchronous, measured with libadwaita 1.9.3: the source's selection moves to a neighbour and its `page-detached` fires, then the target's `page-attached` fires before it selects the page, and only then does `is-transferring-page` turn false on every view. `page-detached` tells a departure from a close by whether the tab is still registered, since a confirmed close deregisters its tab first, and a closing window's teardown is flagged.

The window a tab leaves forgets it, drops its UI focus and hands it to `SharedTabs`, and the view it lands in takes it and becomes its owner. Each wake of the tab's drain resolves its owner at that moment, so its wakes follow it, and a wake in transit runs nothing. The drain never ends because a window went away, or a tab whose first window closed would stop painting.

**Nothing is committed while a tab is in transit.** A pointer drag detaches the page as it begins, so a tab can be in flight for a whole drag, and it is in no window, so a save then would write the session without it; the state from before the move stands, and the first commit after it lands writes the move. No window's close reaches a tab in flight, so Quit and the last window's close are refused while one is ([§9](../../specs/application-state.md#9-closing-a-window-and-quitting)).

**A drop outside every bar gets a receiving window**, `Coordinator::open_receiving_window`: a full Wolf window built with no tab, at New Window's size, which starts as an empty-state window at home and takes the tab on `page-attached`. It is refused while quitting.

**A window whose last tab leaves closes from an idle, and asks nothing.** Its `is-transferring-page` notify fires inside `transfer_page` and inside libadwaita's drop path, both of which still touch the view afterwards, so the close waits for an idle and checks again. No tab of the window closed, so there is nothing to ask about.

**Two things on arrival run from an idle.** libadwaita selects the arrived page only after `page-attached` returns, so the search panel of a window the tab is alone in takes the tab's record from an idle, the panel's search running on the selected tab's core. And the selection's focus grab leaves GTK 4.22.4 a focus move pending, which at the window's next paint takes the focus off the tab's strip to the file tree, where `/`, `-` and Return are eaten; grabbing the strip again from an idle clears it, since `gtk_window_root_set_focus` drops a pending move when the same widget is focused again.
