# wolf-macos/Sources/WolfMacOS decisions: the coordinator

Last verified at commit `b81ee806df3b78eae68534d51e48b4be70494fb3`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern the coordinator.

## Closing a tab asks its Neovim

A user's close of a tab whose Neovim ends with it must not drop unsaved changes, and only the tab's own Neovim knows of them. A tab on a session loses nothing by closing, and closes unasked ([why](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#a-tab-on-a-session-detaches)).

The tab's close button closes the tab's `NSWindow` and calls nothing of Wolf's, so the check lives in `windowShouldClose(_:)`, decided by [`CloseTabSeam`](../crates/wolf-macos/Sources/WolfKeyMap/CloseTabSeam.swift), and Close Tab dispatches `performClose(_:)` to reach it. An unconfirmed close of a live tab answers no and asks the tab's Neovim through `request_close_tab`, which runs `:qa`'s check. The tab is raised first, so a background tab's E37 or E162 shows in its own toast.

A drained `close_tab` is Neovim's own verdict, since Neovim sends it only once its check has passed or a `!` forced the quit. So the drain dispatches it confirmed, through `CloseTabSeam.Confirmation`, and the window closes without asking again.

The confirmation lasts for that close only and clears once it returns, whether or not the window closed, so a close AppKit declines leaves the tab's next close asking. The menu and the palette reach the same `CommandDispatcher` arm unconfirmed, so they ask, and each command keeps one implementation ([§6](../specs/command-lifecycle.md#6-dispatch--crateswolf-macossourceswolfmacoscommanddispatcherswift)).

AppKit declines a drained close unasked while the window's close button is disabled: `performClose(_:)` then neither asks the delegate nor closes, which `TabCloseGateTests` asserts as its premise. An attached sheet disables the button, by a third-party measurement no worker here can repeat, and Open File and Open Folder attach one, so a `close_tab` drained while one is up leaves the tab open. [`TabCloseGate`](../crates/wolf-macos/Sources/WolfMacOS/TabCloseGate.swift) holds the confirmation apart from the window controller, so a test drives that path.

A dead or stalled Neovim, a tab with no core, or an ask with no answer within core's RPC timeout closes unchecked, and the tab's teardown kills its Neovim rather than quitting it with `qa!`, which a Neovim that was only busy would obey once free. A wedged tab must stay closable, and its swap files, which the kill leaves, keep its edits recoverable ([§8](../specs/architecture.md#8-the-captive-neovim-is-hermetic-pinned-and-markdown-only)). A stalled Neovim is not asked at all, since a call has already outlasted the timeout and asking again would stall the UI for another.

A Neovim that waits on the user, on a half-typed command or at a prompt, answers `.waiting` at once, unasked, and the window stays open: the raised tab shows what its Neovim waits on. A drained `close_tab`, Neovim's own verdict, a `!` included, clears the unchecked mark, so that tab's Neovim quits with `qa!` rather than being killed.

A close after the user has confirmed termination, `isTerminating`, is never refused. In a tab group of several windows the check runs only once [the group's own close](#closing-a-window-and-quitting-ask-every-tab) is told apart from one tab's.

## Closing a window and quitting ask every tab

[§9](../specs/application-state.md#9-closing-a-window-and-quitting) gives what Close Window, a tab group's red close button and Quit refuse on, and in what order they ask. Each asks every tab it would close whose Neovim ends with it through the silent `request_unsaved`, and [`WindowCloseSeam`](../crates/wolf-macos/Sources/WolfKeyMap/WindowCloseSeam.swift) decides, a wedged tab counting as clean [as for Close Tab](#closing-a-tab-asks-its-neovim); Quit takes the groups by the coordinator's `StackingOrder`.

Only the tab chosen is then raised and asked to echo, through `showUnsaved()`, because an echoing ask would echo in every unsaved tab, background ones included.

A tab whose Neovim waits on the user refuses as an unsaved one does, raised without an echo, since core answers its `show_unsaved` with `false` at once, unsent. `unsavedAnswer()` marks an unreachable tab, so its teardown kills its Neovim; Close Window and Quit ask every such tab they close, so the mark is fresh when it closes.

Close Window runs `AppDelegate.closeWindow(_:)` over the window's tab group, because each tab is its own `NSWindow` and closing the key window closes one tab. After the check it closes the group with `close()`, which calls no `windowShouldClose(_:)`, so Close Tab's check cannot refuse a window the path has checked. One loop closes the group in one runloop turn, so the [close burst](#state-is-a-tree-and-the-coordinator-submits-its-windows) commits the tree read at its first close.

AppKit sends `windowShouldClose(_:)` to every window of a tab group when its red button is clicked, and to one window for a tab's own close button or `performClose(_:)`. Ghostty's `macos/Sources/Helpers/TabGroupCloseCoordinator.swift` relies on the same, and no automated test here can measure it. So a window of a group of several answers no and files the request with the coordinator's `CloseScopeSeam`, which waits `WindowCloseSeam.closeScopeSettle`, Ghostty's debounce, for the rest of the group.

When every window of the group asked, it takes Close Window's path. Otherwise each window that asked takes Close Tab's check through `closeTabChecked()`, so a group tab's own close is asked one settle later. A one-tab window keeps Close Tab's synchronous check: for one tab the two checks agree, and that path needs no settle.

Quit's check is `applicationShouldTerminate(_:)`, which the Dock's Quit, a logout and a shutdown reach too, so a refusal stops them at Wolf as in a macOS document app. A refusal raises the tab, deminiaturizing its window and selecting the tab, and answers `.terminateCancel`. A terminate after the last window closed finds no live view and answers `.terminateNow`, since that window's own close was checked.

## State is a tree, and the coordinator submits its windows

The coordinator walks its live windows and tabs and submits the windows of the window state of [application-state.md](../specs/application-state.md) through [`WindowStateCodec`](../crates/wolf-macos/Sources/WolfKeyMap/Persistence/WindowStateCodec.swift), naming each live tab by its core's tab ID, and the window state is restored at launch before the windows show. Each tab's core captures and posts its own tab, and the store joins the two ([why](wolf-core/layout-and-state.md#core-captures-the-saved-tab)).

The walk first hands each tab's core its folder flag and sidebar, through `pushTabState()`.

The stacking order is the coordinator's own [`StackingOrder`](../crates/wolf-macos/Sources/WolfKeyMap/Persistence/StackingOrder.swift), never asked of AppKit. A tab moves to the front when its window becomes main, the edge tab focus follows, so a picker panel taking key moves nothing. A minimize marks the window's whole tab group, which AppKit minimizes as one.

Every Alive render-wake pass, which a burst of core wakes shares, requests a commit, beside the other triggers. A pane opened, split or closed writes through its core's post without one, once the windows naming the tab are submitted, but a launch's first windows and a tab added to a window are submitted only by a commit, and a force quit or crash skips the terminate commit.

A tab's build hands its core the folder flag before any wake can let the core capture, then, for a restored tab, the tab as saved through `seed_tab`, which the core writes until it captures its own. A tab attached to a session its server restored seeds nothing, since the server holds the tab ([why](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#launch-reattaches-one-tab-at-a-time)). What a core writes while it cannot read its tab, after a failed rebuild or with its saved folder missing included, is core's rule ([why](wolf-core/layout-and-state.md#core-captures-the-saved-tab)).

**Closing the last window is quitting, so it commits the tree with that window in it.** The app terminates after its last window closes, and a commit after the close would find no live view. The commit writes the tree as it stood at the first close of that runloop turn, because the tabs that close in one turn close their windows in turn, and by the last close the earlier tabs are torn down.

Only tabs that close without waiting on their Neovim close in one turn: a group closed by [Close Window's path](#closing-a-window-and-quitting-ask-every-tab), confirmed tabs, and tabs whose Neovim is not asked or gives no answer.

A tab whose Neovim is asked closes on its own drained `close_tab`, in a turn of its own, so it ends its burst alone and drops, and a later close of the last tab keeps only that tab. Any other close commits without the closing view, and a close during termination commits nothing over the terminate commit. A walk with no live view or no window commits nothing at all, because it would erase the session.

Saved tabs that no view took at launch, because their core failed to start or their session could not be attached, are never retried in that run. They are carried into every commit whole, as saved tabs no core holds, under their window's saved frame, active tab and minimized flag, so the next launch tries them again. Each keeps its saved tab ID, and their window keeps its saved ID unless a tab of that window opened, whose tab group then holds it; it then takes a fresh ID, minted once at launch, so a commit does not rewrite it.

**At quit, the window state is on disk before any Neovim exits**, in the order [§4](../specs/application-state.md#cursor-and-scroll-capture) gives, through `SessionSeam.terminate` once [Quit's check](#closing-a-window-and-quitting-ask-every-tab) passes. `wolf_ffi_app_state_flush` blocks on the writer, because `WolfCoreHandle::shutdown` does not flush the store, so nothing else orders the two.

The passive launch working directory is deliberately not written and not recorded in the recent-directories list, which is what keeps Open Recent clean. Each folder tab's views rebuild `FfiAppTab.restored()`, in which a missing file is an empty pane and a zoom on it is dropped, while its core takes the tab as saved, for its seed and for its restore, which rewrites it the same way.

The windows come back frontmost first: assembly orders them back to front, each with its selected tab in front of its group, then minimizes the minimized ones and makes the first other one key. Only then does the launch seed the stacking order from them, because each restored `build()` makes its window key in creation order, and those focus changes would reorder it.

## A window's ID is its tab group's

A window here is a native tab group, so its ID ([§2](../specs/application-state.md#window)) is the group's, and `TabGroupIds` keeps it by the `NSWindowTabGroup` object, which it holds weakly. So a tab dropped on another window's bar takes that window's ID, a torn-off tab's new window takes a fresh one, and the window it left keeps its own.

That rests on AppKit keeping a group's object for the windows that stay when a tab joins or leaves it, as a probe on the macOS worker measured: `addTabbedWindow(_:ordered:)` moves the added window into the receiver's group, `moveTabToNewWindow(_:)` and `NSWindowTabGroup.removeWindow(_:)` give the moved window a new group, and `mergeAllWindows(_:)` keeps the group of the window it is sent to. A drag between windows is unmeasured, and is taken to move the dragged window as `addTabbedWindow(_:ordered:)` does.

An ID kept on each tab's view could not tell the two sides of a move apart: two one-tab windows merged would hold an ID each, with nothing to say which window the merge kept. The launch restore seeds each group it assembles with its saved ID before any commit asks for one.

## The focused window

The `wolf` command reports a window `focused` by [§3](../specs/wolf-command.md#3-commands)'s rule, which is `TabFocusSeam`'s: Wolf is the active application and the window's tab is main, so a picker panel changes nothing. `reportFocusedWindow()` maps that focused tab to its tab group's ID and gives it to the store through `wolf_ffi_app_state_set_focused`, only when it differs from the ID it last gave.

It runs at the end of every `refreshTabFocus()` and at the start of every `snapshotNow()`. A tab torn off into a new group keeps its main window, so no focus refresh follows, but the group's membership changes and schedules a snapshot, which reports the tab's new window ID.

## The per-tab extras

[§2](../specs/application-state.md#2-the-state-model) gives what a tab saves beyond its layout. The drawer is no layout leaf, so a focus on it is the tab's `focused` reference and its zoom is `SavedDrawer.zoomed`, never a leaf mark.

**Cursors and scroll are captured by core, at the moments the front-end owns.** Core captures the pane focus leaves itself. Of [§4's other moments](../specs/application-state.md#cursor-and-scroll-capture), `refreshTabFocus` captures the tab the main window leaves, `closeCommit` every live tab of the closing group before the burst reads, and the quit every tab, each through `WolfWindowController.captureViewports()`, which asks the tab's core.

No capture schedules a commit itself: the focus change rides a render wake and a tab switch reorders the stacking, which schedule one, and a close and the quit commit explicitly.

A preview reports its scroll to core once its page has loaded and while no saved scroll waits for it in `pendingSavedScrolls`, since the page shows a scroll the user never chose until then.

**A saved scroll waits for the page.** `seedRestoredViews()` records each restored preview's fraction by its window, which `previewDidFinishLoad` applies at the first finished load, ahead of a reload restore, which it drops. A queued fragment drops it instead, since a fragment jump is explicit navigation. The live source cursor is recorded as followed, so the follow coalescer does not scroll over the restore.

**The saved scrolls seed only a whole rebuild.** Core rebuilds the tab, its drawer, zoom and focus included ([Restoring a saved tab](../specs/pane-model.md#restoring-a-saved-tab)), and seeds the views its saved tab writes.

Once its restore leaves waiting, `seedRestoredViews()` zips the saved previews' scrolls onto the published leaves' windows. It seeds nothing when they number differently, since a leaf Neovim could not make leaves the tree and the scrolls would shift onto the wrong panes, and nothing for a failed restore. macOS applies no restored edit view again after the rebuild, so it holds none in core ([why](wolf-core/layout-and-state.md#core-captures-the-saved-tab)).

**The sidebar schedules its own writes.** A mode switch, a toggle click and Return wake no core, so `SidebarContainerView.onChange` schedules the snapshot. A toggle click runs no search. The saved query is the field's text, and a restore runs it only for a `search` sidebar with a non-empty query, while a `tree` sidebar keeps its query and toggles unrun.

## Opening a folder

[§6](../specs/application-state.md#6-opening-a-folder) is the rule. File > Open Folder…, the empty state's Open Folder… button, and File > Open Recent and the palette's Open Recent row of a folder of this machine all reach `AppDelegate.openFolder(_:from:restarted:then:)` with the key window's view, `nil` when no Wolf window is key. It canonicalizes the path and asks [`OpenFolderSeam`](../crates/wolf-macos/Sources/WolfKeyMap/Persistence/OpenFolderSeam.swift) for the step over the live tabs of this machine.

A focus's `raise()` deminiaturizes a minimized window first, since ordering it front alone leaves it in the Dock.

Open Remote Folder's dialog, File > Open Recent and the palette's Open Recent row of another machine's folder, and a request naming another machine reach `openRemoteFolder(machine:path:from:then:)`, whose `then` opens the request's file in the tab that lands, and which steps over that machine's tabs ([why](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#tabs-of-another-machine)).

**A fill replaces the empty tab; it never chdirs it.** Core's cwd moves only when Neovim reports `DirChanged`, so a rebuild racing a chdir would start the drawer's shell and a terminal leaf whose saved directory is gone in the old directory. A snapshot between the chdir and the rebuild would also write a one-pane tab over the folder's project state. So a new tab on the folder, its Neovim started there, joins the empty tab's group with `addTabbedWindow(_:ordered: .above)` and becomes key, and only then does the empty window close.

The new tab opens first because closing the last window quits; when its core fails to start or its session to attach, the empty tab stays and the toast says why. The close waits a runloop turn, since the dialog calls in from that window's own sheet completion.

A tab Open Folder opens is a folder tab whatever `StateSeam.launchDecision` would say of the folder, because opening a folder is an explicit act, as a typed `:cd /` is. Only a fill and a new window read the project state, which marks it used, and they read it before they open the folder's session ([why](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#open-folder-reads-the-project-state-first)).

**A fill of New Tab's tab takes the sidebar its origin showed.** `makeNewTab(from:)` reads `key.sidebarVisible` at once, since the origin may close or change before a folder opens, and `fill(_:with:)` hands it to the folder's tab for `OpenFolderSeam.sidebarVisible`. It lives in memory only, so no other empty tab carries one. A typed `:cd` ignores it: `didOpenFolder()` reveals the sidebar.

Every Open Folder, a focus included, records the folder through `record_recent_dir` on the core of the tab that lands on it. That tab's Neovim starts in the folder, and core never records a launch directory.

The palette's Open Recent rows are the folders File > Open Recent lists, the invoking tab's own included, whose row focuses that tab harmlessly. The menu and the palette open a recent folder alike, choosing between `openFolder` and `openRemoteFolder` through `PaletteSeam.recentOpen(machine:path:)`. An Open Recent row for a folder open elsewhere focuses §4's tab, which can be a background tab, while a Switch to Window row raises a window as it stands.

## Opening files from outside Wolf

[The `wolf` command and opening files](../specs/cli-and-file-open.md) is the rule. Core resolves each request, and its pane model places the file; the coordinator routes it through [`FileOpenSeam`](../crates/wolf-macos/Sources/WolfKeyMap/FileOpenSeam.swift).

**The listener binds before the restore, and requests wait for its end.** `applicationDidFinishLaunching` binds the open channel before the launch restore, so a `wolf` that launched the app connects as soon as it can. `handleOpenRequests()` keeps each request in `openQueue` until the restore, or a fresh run's empty window, is in place, so a cold launch restores the session first ([§2](../specs/cli-and-file-open.md#when-wolf-is-not-running)). Quitting stops the listener first, so no `wolf` hands a request to an app that is quitting.

**The socket and Finder share one queue.** `application(_:open:)` resolves each URL as a request with no `WOLF_SESSION_ID` ([§7](../specs/cli-and-file-open.md#7-finder-and-gnome-files)) and appends it to `openQueue`, so both sources take one path in arrival order. AppKit can deliver the URLs of a launch from Finder before `applicationDidFinishLaunching`, and the queue holds them through the restore.

**A file's project opens through Open Folder in full.** A file with no live named tab goes to `openFolder(_:from:restarted:then:)` on its project directory `P`, then into the tab that lands. When `P` is open, that is [Opening a folder](#opening-a-folder)'s focus by §4's rule, which is exactly [§5.1](../specs/cli-and-file-open.md#51-choosing-the-tab) step 3, and otherwise a fill or a new window. Like any Open Folder, it records `P` in the recent directories.

**A folder tab counts as on its launch directory until Neovim reports one.** `persistedCwd` falls back to `TabCore.launchCwd` through `OpenFolderSeam.liveDirectory`. Without it, two files of one new project opened together, as Finder does for a multi-selection, would open the project twice, because the first file's new tab has not reported its cwd when the second routes.

**A file sent to an empty tab opens there.** An empty tab's drawer can run a shell, whose `WOLF_SESSION_ID` names the session of the server inside the app that runs the tab's core. That server binds no socket, so `wolf` sends the file to the application, and §5.1 rule 1 still takes the tab whose terminals carry that session. `WolfWindowController.openFile` hides the empty state so the file shows, and the tab stays empty, with no folder.

**A file waits in core.** `PaneContainerView.openFile` hands the path to `place_file`, or to `place_file_waiting` with a `wolf --wait`, and core's model holds it until the tab is ready ([why](wolf-core/pane-model.md#the-restores-phases)), so the view queues nothing.

**The whole-tab split binds in core.** `open_split_left` answers the new window and emits no `Split` intent ([why](wolf-core/opening-files.md#opening-files-from-outside-wolf)), so core's model binds it as a new pane left of the whole tree. With the drawer open, Neovim's own layout then differs from the published one, which is harmless because Wolf owns the geometry.

## Window and tab commands

`new-`, `close-` and `focus-` from the `wolf` command ([§3](../specs/wolf-command.md#3-commands)) reach `performWindowCommand(_:)` through `openQueue`, beside the open requests, so they wait for the launch restore as a request does and act in arrival order with them. A window is found by its tab group's ID over the live groups, a tab by its core's tab ID over the live views, and an ID that finds none is answered `not-found`.

**A command is answered after `snapshotNow()`.** The listener answers `list-` and `get-` from the windows last submitted, and an ordinary change submits only after `snapshotCoalesceDelay`, so a `list-` run straight after a command that answered before its snapshot would not see the change.

**A `close-tab` its Neovim checks is answered at the tab's teardown.** `TabCloseGate.closeForCommand` runs Close Tab's check and reports `.closed`, `.closing` or `.kept`. On `.closing` the close arrives later through a drained `close_tab`, so the view holds the command and answers it in `teardown()`, after a snapshot unless the app is terminating, since a snapshot mid-quit would write a tree that shrinks one view at a time. A tab that stays open answers `refused`, as does a Close Window refused through `closeGroup`.

**`new-window` and `new-tab` raise what they open**, as a directory request raises the view its Open Folder lands on. `new-tab` with no `--window` opens in the stacking order's first window, as New Window reads it, and with no window at all opens a window.

**A `new-` command of another machine lands after its broker answers.** `performRemoteCommand` runs the broker step on a global queue, since it can wait on `ssh` up to its connect timeout, and `landRemoteCommand` attaches the tab on the main thread and answers. Later items of `openQueue` may run meanwhile, so such a command can land after an open or a command that arrived behind it, and a named window closed meanwhile answers `not-found`.

**`focus-tab --no-focus-window` sets its group's `selectedWindow`**, which selects the tab and raises nothing. That the front window keeps the keyboard across it is unmeasured: a sandboxed probe ran with the app inactive, whose key and main windows stay `nil`.

## New windows

[§7](../specs/application-state.md#7-new-windows-and-tabs) is the rule, and `AppDelegate.newWindowPlacement(stored:)` its macOS half.

**The active window is the stacking order's first, never the key window**, as §2 defines it. [`StateSeam.newWindowFrame`](../crates/wolf-macos/Sources/WolfKeyMap/Persistence/StateSeam.swift) takes its size through `normalFrame`, so a zoomed or full-screen window lends its earlier size, and starts the cascade from the top-left of its live frame, so the new window cascades from where that window is on screen.

Only the new window moves, as `NSWindow.cascade(fromTopLeft:size:)` says. Every window `build()` orders front opens standalone, with automatic tabbing off for that first order-front, whatever the system's "Prefer tabs when opening documents" says, and the coordinator joins the tab groups itself with `addTabbedWindow(_:ordered:)`. A placed window would otherwise join a full-screen window's group and open full screen, and with "Prefer tabs" at Always AppKit may merge a launch's restored windows into one group, which no worker here can measure.
