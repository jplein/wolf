# wolf-macos/Sources/WolfMacOS decisions: sessions

Last verified at commit `6576f149c9788cc2970672337edf2ff88949f728`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern tabs attached to session servers. [Sessions](../specs/sessions.md) owns the protocol, and [application-state §8](../specs/application-state.md#8-one-neovim-per-tab) and [§9](../specs/application-state.md#9-closing-a-window-and-quitting) what a tab's session means to the user.

## Modes

`TabCore.attachesSessions`, read once, decides for the whole run: folder tabs attach to session servers when the bundle holds an executable `Contents/Resources/bin/wolf`, and otherwise run their core in a session server inside the app through `wolf_ffi_start_served`, as every empty tab does ([the next section](#empty-tabs-keep-a-server-of-the-apps)).

No tab runs a core in process, since the applications have no in-process mode ([Decisions taken](session-implementation-plan.md#decisions-taken)). A bundle that cannot start a server process serves its folder tabs rather than refusing them, so that such a build keeps its folder tabs, whose sessions then end with the app.

An xctest bundle has no `bin/wolf`, so every `WolfMacOSTests` tab is served inside the test process, and so is every `LiveCore` handle. The app smoke's bundle attaches its folder tab, so the smoke kills that session's server after each run, for the reason the docstring of [`tools/wolf-macos-app-smoke.py`](../tools/wolf-macos-app-smoke.py) gives.

## Empty tabs keep a server of the app's

An empty tab has no session, but its Neovim gives the window its colours, so New Tab, New Window, a fresh launch, a restored empty tab and a restored tab whose directory is missing start `wolf_ffi_start_served`: a session server inside the app, which the tab's client owns. It has no socket, so nothing lists it, it writes no saved state, and it ends with the tab, so its close keeps the unsaved check of a tab whose Neovim ends with it.

Opening a folder in such a tab replaces it, as a fill always does ([Opening a folder](crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#opening-a-folder)). A server inside the app cannot become a daemon, so it is never turned into the folder's session. A `:cd` out of an empty tab makes a folder tab whose session stays inside the app, and the store writes its row as for any tab served inside the app, so its next launch cold-starts that session as a daemon.

## A tab on a session detaches

Closing a tab attached to a daemon loses nothing, so it asks nothing: `CloseTabSeam.decision` and `WindowCloseSeam.tabUnsaved` answer close and clean for a `detaches` tab before any liveness gate. Its handle's `shutdown`, `kill` and a caught panic all detach, never end or kill the session ([wolf-ffi](crates-wolf-ffi-src-decisions.md#a-handles-core)). The liveness gates stay for a tab whose Neovim ends with it.

## Ended or lost

A client reads `ended` only from the server's `ended` message, which every attached client receives ([Sessions](../specs/sessions.md#the-frozen-messages)), so `AttachSeam.wakeAction` tells a session that ended, whose tab closes unasked on every client, from a connection that dropped, which reconnects. The ended check comes first, since an ended session's connection drops too.

A lost tab shows the reconnecting overlay once and, while `wolf_ffi_session_running` reads the session's socket live, `AppDelegate.reconnect(_:attempt:)` attaches a new tab in its place, retrying after `AttachSeam.retryDelay(attempt:)`. Once no server answers, the overlay offers Start Again, which starts the session under its ID and attaches to it. A tab whose server was the app's has no session to reach, so its overlay offers Start Again at once, which opens a fresh empty tab in its place.

Once `AttachSeam.givesUp(attempt:)` answers true the loop stops, and the overlay says the tab could not reconnect and offers Start Again too. An attach can fail while a server runs, and a link to another machine can stay down, so without the limit the loop would retry for as long as the tab is open. Start Again starts the session only when no server runs it, so it attaches to a server that still runs.

Reconnecting replaces the tab, rather than its client inside the handle, because the file tree, the content search and the pickers' sessions mirror searches the old client's server streamed over the lost connection, and a new tab restarts them all. The new tab keeps the Wolf tab ID, which names the tab in the window state, and takes a new controller ID: the old controller's deferred `removeController` drops the stacking entry of its own controller ID, which would otherwise be the new tab's.

## A session of another version

A route attaches through `attachTabCore` on the main thread, so the tab registers its wake token before any of its wakes reaches the main queue ([Tabs of another machine](#tabs-of-another-machine)). `restartSession` runs the restart on a global queue, as End Session's wait is, since it waits for the old server to end, up to `RESTART_WAIT` in wolf-core's registry, and then for a new one to start. Its prompt is a sheet on the route's window, else app-modal, as for launch and a `new-window`.

That window closing before the person answers is Cancel, through `RestartPrompt`, which watches the window from the restart's start. Offscreen, AppKit calls a sheet's handler neither when its window closes under it nor for a sheet begun on a closed window, so without it a `wolf` command waiting on the route would wait out `COMMAND_TIMEOUT`. A display's behaviour is a person's check, [PC10](crates-wolf-core-src-session-decisions-spikes.md#pc10-a-session-of-another-version-on-macos)'s.

Those readings are of a plain window's sheet. In the macOS worker on macOS 27.3.1 (26C91), ordering an `NSAlert`'s panel traps the process, whether by `beginSheetModal(for:)`, by `beginSheet(_:)` or alone by `orderFront(_:)`, and the test's log keeps no line of it. So `RestartPromptTests` begin a plain window's sheet through `RestartPrompt`'s `beginSheet`, and the alert's own sheet is PC10's.

Once the session restarted, the route runs again from the top with `restarted` set, rather than resuming a stored continuation, so it re-resolves a target that changed while the restart ran: `openSession`, whose view was torn down, opens a new window. `restarted` makes a route restart a session at most once, so a server that comes back on another version refuses rather than looping.

The reconnect stops retrying at a version mismatch, since every attempt would fail the same way, and `reattach` restarts the session once. It then reattaches with `coldStart` false: the restart left a server running, and a cold start of a tab of another machine asks its broker again and drops `restarted`. A restart that opens no tab shows `.otherVersion`, whose Start Again goes through the same path, and refuses in the lost tab, whose toast its overlay hides.

## Tabs of another machine

A tab of another machine is a client of its session there, over the broker channel wolf-ffi keeps for that machine in a `Remotes` ([Remote](../specs/sessions.md#remote)). `TabCore.machine` names the machine, and is `""` for this one.

A broker call can wait on `ssh` up to its connect timeout while the link is down, so Open Remote Folder's `wolf_ffi_remote_open`, a reconnect's `wolf_ffi_remote_running`, Start Again's `wolf_ffi_remote_ensure`, and a `wolf` command's or request's of another machine run on a global queue and hand their answers to the main thread.

The attach, `wolf_ffi_attach_remote`, runs on the main thread, as a local attach does, so the tab registers its wake token before any of its wakes reaches the main queue. Launch makes the calls on the main thread before any window shows, as it attaches a local tab, and a machine it could not reach leaves its later tabs out rather than wait on `ssh` again.

Its directories are the other machine's, so nothing that reads this machine's disk counts them: Open Folder, a request from outside Wolf of this machine and the launch's directory check pass it over, a request of its machine counts only that machine's tabs, and its window has no `representedURL`. No view of a tab registers for a dropped file, and a preview's web view cancels every load its container did not issue, so a file dropped from this machine reaches a tab only as a request from outside Wolf.

Open File in such a tab takes a typed path, since an open panel browses this machine: an absolute path, or one relative to the session's directory, which `wolf_path_cmd` resolves in the session's Neovim. A leading `~` is refused, since nothing expands it to the other machine's home. macOS has no Save As; `:saveas` takes a typed path in the session's Neovim.

## Launch reattaches, one tab at a time

At launch each folder tab asks the store for its reference's session through `wolf_ffi_app_state_tab_session`, starts it under its ID through `wolf_ffi_session_ensure` when no server runs it, and attaches. The server restored the tab, so the view restores only its sidebar, `RestoredTabState.seeds` being `false`. The tabs attach one after another on the main thread, before any window shows: a reattach is a socket connect, and only a cold start after a reboot costs a server's start.

A tab that cannot attach is an orphan, as a tab whose core failed to start is, and `wolf_ffi_app_state_serve_tab` marks its session served, so the store writes no row over the one its server writes. A folder tab whose reference names no session opens its directory's through `wolf_ffi_session_open`, and seeds the saved tab only when that session is new.

When no saved tab opens, launch opens the empty state in a window of its own, as a first run does (`RestoreSeam.opensEmptyState`), and quits only when that tab's core fails to start too. The tabs left out stay orphans, which every commit carries whole, as the bridge tabs launch read, so the next launch tries them again, and the toast names each machine launch could not reach. Quitting at once would commit nothing, so every launch would quit again until their sessions answered, as while their machine is offline.

A tab whose session's server speaks another version is left out as an orphan too, and recorded in `launchRestarts`. After `handleOpenRequests()`, `restartLaunchTabs` restarts each such session in turn, so each prompt names one folder and launch keeps no main-thread wait for a restart. A restarted tab lands in the window of its saved window's ID while that is open, else beside the tab an earlier restart of that window opened, else in a new window at the saved frame, and leaves `orphanWindows` through `SessionSeam.orphans(_:without:)`, so the next commit names it once.

## Open Folder reads the project state first

Open Folder reads the directory's project state before `wolf_ffi_session_open`, because a new session's server writes that project state from its own first capture, and a read after it would find the new server's empty tab. A found or started session's tab is its server's, which the view restores only the sidebar of; a new session's tab opens the project state's tab, as a tab served inside the app does.

## The session picker attaches without starting a running session

`AppDelegate.openSession(_:from:restarted:)` attaches to a session the listing read as running at once, and runs `wolf_ffi_session_ensure` only for a saved one. So the picker opens a running session even when the bundle holds no `wolf` to start one with.

## The driver

The session takes its sizes from its driver ([The driver](../specs/sessions.md#the-driver)), so a tab whose client does not drive shows grids sized for another client's panes. It paints them as they are: the editor painter clips a grid to its pane's grid rect over the editor's background, and a `TerminalPaneView` clips to its bounds over its frame's default background. So a larger grid is clipped and a smaller one padded with no view of its own, and a key typed there reaches the session, which makes the client the driver.

`refreshTabFocus()` has a tab's client claim the driver when `TabFocusSeam.claimant` names the tab: when focus moves to it, its window main in the active application. A picker panel taking key moves no focus, and a refresh that finds the same tab focused names none, so it takes nothing from a client that typed since the tab gained focus. The client sends the sizes it holds as it becomes the driver, the pane area among them, so the view resends none.

AppKit sends a scroll to the window under the pointer, key or not, a premise [PC8](crates-wolf-core-src-session-decisions-spikes.md#pc8-two-clients-of-one-session-on-macos) checks, and a scroll is input, so it gives that window's client the session as typing does. Pointer motion with no button reaches only the key window, whose tracking area is `.activeInKeyWindow`.
