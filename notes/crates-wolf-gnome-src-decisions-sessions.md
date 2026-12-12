# wolf-gnome/src decisions: sessions

Last verified at commit `edbaae9a8d566fb58a14f9dd2fbbb55d58b8da38`.

A part of [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md), the rationale behind the decisions of [`crates/wolf-gnome/src/README.md`](../crates/wolf-gnome/src/README.md#sessions) that concern tabs attached to session servers. [Sessions](../specs/sessions.md) owns the protocol, and [application-state §8](../specs/application-state.md#8-one-neovim-per-tab) and [§9](../specs/application-state.md#9-closing-a-window-and-quitting) what a tab's session means to the user. The macOS front-end takes the same decisions, with [its own rationale](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md).

## Modes

`tab_core::attaches_sessions`, read once, decides for the whole run, by `session_ui::attaches_sessions` over the process: folder tabs attach to session servers when an executable `wolf` sits beside the app's executable and that `wolf` would find a captive `init.lua` for a server. Otherwise a folder tab's core runs in a session server inside the app, as an empty tab's always does. No tab runs a `WolfCore` in the app, since the applications have no in-process mode ([Decisions taken](session-implementation-plan.md#decisions-taken)). A build that cannot start a server process serves its folder tabs rather than refusing them, so that a development build and the default smokes keep their folder tabs, whose sessions then end with the app.

The `init.lua` condition is GNOME's own, forced by the build layout rather than by GTK. `registry::start_server` undoes the launch record, and the server resolves `WOLF_INIT_LUA`, else `../share/wolf/nvim/init.lua` beside its `bin/wolf` ([`runtime.rs`](../crates/wolf-core/src/bin/wolf/runtime.rs)). The dev shell exports no `WOLF_INIT_LUA`, and `target/debug/wolf` has no `share/` beside it, so without the condition a `cargo run -p wolf-gnome` after a workspace build would start servers that fail and refuse every folder tab. With it, a development build serves its folder tabs inside the app, and the package, which installs `share/wolf/nvim/init.lua` and whose wrapper never sets `WOLF_INIT_LUA`, attaches.

An empty tab's core is `SessionClient::start_in_process`, a session server inside the app, in either mode, since its Neovim gives the window its colours. It has no socket, writes no saved state and ends with the tab, so its close keeps the unsaved check of a tab whose Neovim ends with it. Open Folder into it replaces the tab, as a fill always does, so the folder's session takes the place of the app's server.

`cage_command` removes `WOLF_INIT_LUA`, so a default GNOME smoke's development app serves every tab inside itself, because a server process started from a cage would outlive it ([Launching](crates-wolf-gnome-tests-smoke_headless-decisions.md#launching)).

## Explicit sessions attach in either mode

`session_ui::core_start` attaches a tab that names a session, `TabSession::Start` or `TabSession::Running`, even when the app does not attach, so the session picker opens a running session with no `wolf` beside the app, as it attaches over a socket alone. A saved session needs `wolf` to start it, and its row refuses through `session_ui::session_not_opened` without one. The launch names a reference's session only in attach mode (`session_ui::launch_session`), so an app that does not attach serves every launch tab of this machine inside itself, while a tab of another machine attaches there in either mode.

## Ended or lost

A client reads `ended` only from the server's `ended` message, which every attached client receives ([Sessions](../specs/sessions.md#the-frozen-messages)), so `session_ui::wake_action` tells a session that ended, whose tab closes unasked on every client, from a connection that dropped, which reconnects. The ended check comes first, since an ended session's connection drops too.

A lost tab shows the reconnecting overlay, and `Coordinator::reconnect` replaces it with a tab attached to its running session, retrying after `session_ui::retry_delay`. Once `registry::running` reads no server, or a tab of another machine's broker lists none, the overlay offers Start Again, which starts the session under its ID and attaches to it. A tab whose server was the app's has no session to reach, so its overlay offers Start Again at once, which opens a fresh empty tab in its place.

Once `session_ui::gives_up` answers true, after `session_ui::ATTEMPT_LIMIT` attempts as on macOS, the loop stops, and the overlay says the tab could not reconnect and offers Start Again too. An attach can fail while a server runs, and a link to another machine can stay down, so without the limit the loop would retry for as long as the tab is open. Start Again starts the session only when no server runs it, so it attaches to a server that still runs.

Reconnecting replaces the tab through `WindowHandle::replace_tab`, rather than its client inside the core cell, because the file tree, the content search and the pickers' sessions mirror searches the old client's server streamed over the lost connection, and a new tab restarts them all. The new tab keeps the Wolf tab ID, which names the tab in the window state.

`liveness_ui_of` asks `may_auto_restart` only of a dead Neovim: through a client it is a request, and on every wake, while its answer decides nothing for a live or stalled one.

## A session of another version

A route attaches on the main thread as before, since `TabsInner::open_tab` builds the tab's widgets around the core it starts, and tab opening hands its `tab_core::NotStarted` back to the route rather than refusing itself, because only the route knows whether to refuse, answer a command `refused` or restart. `Coordinator::restart_session` runs the restart off the main thread, since it waits for the old server to end, up to `registry::RESTART_WAIT`, and then for a new one to start. Its prompt is a `gtk::AlertDialog`, as [End Session's](#end-sessions-dialog) is, modal to the route's window, else the frontmost.

Once the session restarted, the route runs again from the top with `restarted` set, rather than resuming a stored continuation, so it re-resolves a target that changed while the restart ran, such as a current tab that closed. `restarted` makes a route restart a session at most once, so a server that comes back on another version still refuses rather than looping.

The reconnect stops retrying at a version mismatch, since every attempt would fail the same way, and `reattach` restarts the session once. It then reattaches with `cold_start` false: the restart left a server running, and a cold start of a tab of another machine goes through `start_again_remote`, which would lose `restarted`. A restart that opens no tab sets `SessionLink::OtherVersion`, whose overlay offers Start Again, and logs the refusal through `refusal::refuse`, whose toast a lost tab does not show, since its overlay says why.

## Tabs of another machine

A tab of another machine is a client of its session there, through the broker channel the coordinator's one `Remotes` keeps for that machine ([Remote](../specs/sessions.md#remote)). It lives in the coordinator, not a window, because Open Remote Folder, a reconnect and Start Again span windows, and a second `Remotes` would open a second channel to a machine, whose failure the first never sees. `TabCore::machine` names the machine, and is `None` for this one.

A broker call can wait on `ssh` up to its connect timeout while the link is down, so Open Remote Folder's `tab_core::open_remote_folder`, a reconnect's `tab_core::remote_running`, Start Again's `tab_core::ensure_remote`, and a `wolf` command's or request's of another machine, `tab_core::find_remote_session` among them, run on a thread of their own and hand their answers to the main loop.

The relay attach inside `tab_core::start` runs on the main thread, as a local attach does, since `TabsInner::open_tab` builds the tab's widgets around the core it starts. Launch makes its calls on the main thread before any window shows, as it attaches a local tab.

Its directories are the other machine's, so nothing that reads this machine's disk counts them: Open Folder and a request from outside Wolf of this machine pass it over, a request of its machine counts only that machine's tabs, and launch skips `workspace::launch_decision`'s directory check for it.

Its tree, searches, file picker and preview images are its server's, as [the client](../specs/sessions.md#the-client) has them, so they list and show that machine's files. No widget registers a drop target, and a preview's web view cancels every load its pane did not issue, so a file dropped from this machine reaches a tab only as a request from outside Wolf.

The palette's Open Recent rows read the coordinator's recent folders of every machine, not a tab's core, which knows this machine's alone. A folder of another machine is never checked on this disk. Its row reads `<machine>:<path>` and carries its machine, which `palette::palette_action_for` makes an Open Remote Folder of that folder.

Open File and Save As in such a tab take a typed path, since a file chooser browses this machine: an absolute path, or one relative to the session's folder. A leading `~` is refused, since the session's Neovim takes it as a file named `~` under its folder. Save As sends no `force`, because no chooser asked whether to replace a file, so Neovim's `E13` refuses an existing one rather than overwrite what nobody confirmed.

## Launch reattaches every tab

At launch each folder tab asks the store for its reference's session, starts it under its ID through `registry::ensure` when no server runs it, and attaches. The server restored the tab, so the tab restores only its sidebar, seeds core with nothing and rebuilds no layout. The tabs attach one after another on the main thread before any window shows: a reattach is a socket connect, and only a cold start after a reboot costs a server's start. A folder tab whose reference names no session opens its directory's through `registry::open_dir`, and seeds its saved tab only when that session is new.

No cap bounds a launch. Each tab's Neovim lives in its own server, whose cost a launch pays only on a cold start, so the review's question of how much of a saved session to restore closes as on macOS. The launch keeps `workspace::launch_decision`'s directory rule, in which home and `/` are no project.

A saved tab that opened no tab, whether its session could be neither reached nor started or its window failed, is carried: `state_seam::unopened_window` keeps it as `TabEntry::Saved` in a window of its own, which `state_seam::with_orphans` adds to every commit, so every save keeps its reference ([application-state §5](../specs/application-state.md#5-restoring-at-launch)). The coordinator marks each carried tab's session served through `AppStateStore::serve_tab`, so the store writes no row over the one its server writes.

A saved tab whose reference names another machine is planned a folder tab at its saved directory, started there under its ID (`state_seam::on_machine`). Launch reaches each machine's broker once before any window is built, and leaves out the tabs of a machine it cannot reach (`state_seam::without_machines`) rather than wait on `ssh` again for each, and a toast names those machines. The tabs left out are carried as above, so the next launch tries them again.

A tab whose session's server speaks another version is carried as above, and once the windows show, `Coordinator::restart_launch_tabs` restarts each such session in turn, so each prompt names one folder and launch keeps no main-thread wait for a restart.

A restarted tab opens in the window of its saved window's ID while one is open, and leaves the carried orphans through `state_seam::without_tab`, so the next commit names it once. A new window opened for it takes a fresh ID, because `state_seam::unopened_window` keeps the saved ID on the orphan of a window none of whose tabs opened, and two windows of one ID would be written; the restarts of that saved window's other tabs find the new window through the map the chain carries.

When no saved window opens, launch opens the empty state in a window of its own, as a first run does (`state_seam::opens_empty_state`), and the app exits only when that window fails too. Exiting at once would commit nothing, so every launch would exit again while a saved tab's machine is down.

## Open Folder reads the project state first

Open Folder reads the directory's project state before its tab attaches to the directory's session, because a new session's server writes that project state from its own first capture, and a read after it would find the new server's empty tab. A found or started session's tab is its server's, of which the tab restores only the sidebar; a new session's tab opens the project state's tab, as a served tab does.

## End Session's dialog

End Session waits for its server's answer on a thread of its own, through the `SessionEnder` of the tab's client, and acts on it on the main loop, since a server on another machine can take up to the client's request timeout to answer. A second End Session of the tab does nothing while one waits.

End Session's refusal asks through a `gtk::AlertDialog`, a toplevel of its own, rather than an `adw::AlertDialog`, which libadwaita draws inside the window. A dialog inside the window would fall under [window structure](wolf-gnome/window-structure.md)'s focus regime, which `about.rs` avoids by the same choice of a toplevel, so this differs from macOS's sheet. Its second button ends the session forced, after re-resolving the tab, which may have closed while the dialog was open.

## The driver

The session takes its sizes from its driver ([The driver](../specs/sessions.md#the-driver)), so a tab whose client does not drive shows grids sized for another client's panes. It paints them as they are: `draw_pane` fills the pane with the editor's background and clips the grid to its grid rectangle, and `TerminalCanvas::paint` clips a terminal's frame to that rectangle over the frame's default background. So a larger grid is clipped and a smaller one padded with no widget of its own, and a key typed there reaches the session, which makes the client the driver.

`TabsHandle::sync_ui_focus` has a tab's client claim the driver when `tabs_ui::claimant` names the tab: when the UI focus moves to it, the selected tab of an active window. A wake that finds the same tab focused names none, so it takes nothing from a client that typed since the tab gained focus. The client sends the sizes it holds as it becomes the driver, the pane area among them, so the pane view resends none.

GTK hands a scroll to the window under the pointer, active or not, a premise [PC9](crates-wolf-core-src-session-decisions-spikes.md#pc9-two-clients-of-one-session-on-gnome) checks, and a scroll is input, so it gives that window's client the session as typing does.

Buttonless motion over a terminal pane whose program tracks the mouse is input too, so the pane sends it only while its tab holds the focus (`terminal::input::sends_motion`): a pointer passing over a window that is not active would otherwise take the session and its sizes. macOS gets the same from a tracking area that reports motion in the key window alone.
