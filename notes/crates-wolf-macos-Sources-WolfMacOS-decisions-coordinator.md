# wolf-macos/Sources/WolfMacOS decisions: the coordinator

Last verified at commit `3a62e0a429331b259be6cf829d920fdd22556c56`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern the coordinator.

## Closing a tab asks its Neovim

A user's close of a tab must not drop unsaved changes, and only the tab's own Neovim knows of them. The tab's close button closes the tab's `NSWindow` and calls nothing of Wolf's, so the check lives in `windowShouldClose(_:)`, decided by [`CloseTabSeam`](../crates/wolf-macos/Sources/WolfKeyMap/README.md#closetabseamswift), and Close Tab dispatches `performClose(_:)` to reach it. An unconfirmed close of a live tab answers no and asks the tab's Neovim through `request_close_tab`, which runs `:qa`'s check. The tab is raised first, so a background tab's E37 or E162 shows in its own toast.

A drained `close_tab` is Neovim's own verdict, since Neovim sends it only once its check has passed or a `!` forced the quit. So the drain dispatches it confirmed, through `CloseTabSeam.Confirmation`, and the window closes without asking again. The confirmation lasts for that close only and clears once it returns, whether or not the window closed, so a close AppKit declines leaves the tab's next close asking. The menu and the palette reach the same `CommandDispatcher` arm unconfirmed, so they ask, and each command keeps one implementation ([§6](../specs/command-lifecycle.md#6-dispatch--crateswolf-macossourceswolfmacoscommanddispatcherswift)).

AppKit declines a drained close unasked while the window's close button is disabled: `performClose(_:)` then neither asks the delegate nor closes, which `TabCloseGateTests` asserts as its premise. An attached sheet disables the button, by a third-party measurement no worker here can repeat, and Open File and Open Folder attach one, so a `close_tab` drained while one is up leaves the tab open. [`TabCloseGate`](../crates/wolf-macos/Sources/WolfMacOS/README.md#tabclosegateswift) holds the confirmation apart from the window controller, so a test drives that path.

A dead or stalled Neovim, a tab with no core, or an ask with no answer within core's RPC timeout closes unchecked, and the tab's teardown kills its Neovim rather than quitting it with `qa!`, which a Neovim that was only busy would obey once free. A wedged tab must stay closable, and its swap files, which the kill leaves, keep its edits recoverable ([§8](../specs/architecture.md#8-the-captive-neovim-is-hermetic-pinned-and-markdown-only)). A stalled Neovim is not asked at all, since a call has already outlasted the timeout and asking again would stall the UI for another.

A Neovim that waits on the user, on a half-typed command or at a prompt, answers `.waiting` at once, unasked, and the window stays open: the raised tab shows what its Neovim waits on. A drained `close_tab`, Neovim's own verdict, a `!` included, clears the unchecked mark, so that tab's Neovim quits with `qa!` rather than being killed.

A close after the user has confirmed termination, `isTerminating`, is never refused. In a tab group of several windows the check runs only once [the group's own close](#closing-a-window-and-quitting-ask-every-tab) is told apart from one tab's.

## Closing a window and quitting ask every tab

[§9](../specs/application-state.md#9-closing-a-window-and-quitting) gives what Close Window, a tab group's red close button and Quit refuse on, and in what order they ask. Each asks every tab it would close through the silent `request_unsaved`, and [`WindowCloseSeam`](../crates/wolf-macos/Sources/WolfKeyMap/README.md#windowcloseseamswift) decides, a wedged tab counting as clean [as for Close Tab](#closing-a-tab-asks-its-neovim); Quit takes the groups by the coordinator's `StackingOrder`. Only the tab chosen is then raised and asked to echo, through `showUnsaved()`, because an echoing ask would echo in every unsaved tab, background ones included.

A tab whose Neovim waits on the user refuses as an unsaved one does, raised without an echo, since core answers its `show_unsaved` with `false` at once, unsent. `unsavedAnswer()` marks an unreachable tab, so its teardown kills its Neovim; Close Window and Quit ask every tab they close, so the mark is fresh when it closes.

Close Window runs `AppDelegate.closeWindow(_:)` over the window's tab group, because each tab is its own `NSWindow` and closing the key window closes one tab. After the check it closes the group with `close()`, which calls no `windowShouldClose(_:)`, so Close Tab's check cannot refuse a window the path has checked. One loop closes the group in one runloop turn, so the [close burst](#state-is-a-tree-and-the-front-end-owns-every-write) commits the tree read at its first close.

AppKit sends `windowShouldClose(_:)` to every window of a tab group when its red button is clicked, and to one window for a tab's own close button or `performClose(_:)`. Ghostty's `macos/Sources/Helpers/TabGroupCloseCoordinator.swift` relies on the same, and no automated test here can measure it. So a window of a group of several answers no and files the request with the coordinator's `CloseScopeSeam`, which waits `WindowCloseSeam.closeScopeSettle`, Ghostty's debounce, for the rest of the group.

When every window of the group asked, it takes Close Window's path. Otherwise each window that asked takes Close Tab's check through `closeTabChecked()`, so a group tab's own close is asked one settle later. A one-tab window keeps Close Tab's synchronous check: for one tab the two checks agree, and that path needs no settle.

Quit's check is `applicationShouldTerminate(_:)`, which the Dock's Quit, a logout and a shutdown reach too, so a refusal stops them at Wolf as in a macOS document app. A refusal raises the tab, deminiaturizing its window and selecting the tab, and answers `.terminateCancel`. A terminate after the last window closed finds no live view and answers `.terminateNow`, since that window's own close was checked.

## State is a tree, and the front-end owns every write

The coordinator walks its live windows and tabs and submits the whole tree, the window state of [application-state.md](../specs/application-state.md), through [`WindowStateCodec`](../crates/wolf-macos/Sources/WolfKeyMap/Persistence/README.md#windowstatecodecswift), restored at launch before the windows show. Core mirrors no working directory into a store.

The stacking order is the coordinator's own [`StackingOrder`](../crates/wolf-macos/Sources/WolfKeyMap/Persistence/README.md#stackingorderswift), never asked of AppKit. A tab moves to the front when its window becomes main, the edge tab focus follows, so a picker panel taking key moves nothing. A minimize marks the window's whole tab group, which AppKit minimizes as one.

Every Alive render-wake pass, which a burst of core wakes shares, requests a commit, beside the other triggers. Opening, splitting or closing a pane fires nothing else, and a force quit or crash skips the terminate commit, so without it those files are lost.

**Each view contributes only a tab it can read whole, and otherwise its cache**, as [§4](../specs/application-state.md#4-saving) requires. Leaves are read by window handle from `previews` and `win_buffers`, and a view whose cwd or any leaf is not yet reported contributes its last tab, which starts as the restored one. Two restored views never gather and go on contributing their seed. One whose rebuild failed shows a fallback pane rather than its saved split. One restored to the empty state because its saved folder was missing keeps that folder until the user opens another, so remounting a volume brings the session back.

**Closing the last window is quitting, so it commits the tree with that window in it.** The app terminates after its last window closes, and a commit after the close would find no live view. The commit writes the tree as it stood at the first close of that runloop turn, because the tabs that close in one turn close their windows in turn, and by the last close the earlier tabs are torn down. Only tabs that close without waiting on their Neovim close in one turn: a group closed by [Close Window's path](#closing-a-window-and-quitting-ask-every-tab), confirmed tabs, and tabs whose Neovim is not asked or gives no answer.

A tab whose Neovim is asked closes on its own drained `close_tab`, in a turn of its own, so it ends its burst alone and drops, and a later close of the last tab keeps only that tab. Any other close commits without the closing view, and a close during termination commits nothing over the terminate commit. A walk with no live view or no window commits nothing at all, because it would erase the session.

Saved tabs that no view took at launch, because their core failed to start, are never retried in that session. They are carried into every commit, under their window's saved frame, active tab and minimized flag, so the next launch tries them again.

**At quit, the window state is on disk before any Neovim exits**, in the order [§4](../specs/application-state.md#cursor-and-scroll-capture) gives, through `SessionSeam.terminate` once [Quit's check](#closing-a-window-and-quitting-ask-every-tab) passes. `wolf_ffi_app_state_flush` blocks on the writer, because `WolfCoreHandle::shutdown` does not flush the store, so nothing else orders the two.

The passive launch working directory is deliberately not written and not recorded in the recent-directories list, which is what keeps Open Recent clean. Each folder tab rebuilds `FfiAppTab.restored()`, in which a missing file is an empty pane and a zoom on it is dropped, while its cache keeps the tab as saved.

The windows come back frontmost first: assembly orders them back to front, each with its selected tab in front of its group, then minimizes the minimized ones and makes the first other one key. Only then does the launch seed the stacking order from them, because each restored `build()` makes its window key in creation order, and those focus changes would reorder it.

## The per-tab extras

[§2](../specs/application-state.md#2-the-state-model) gives what a tab saves beyond its layout. The drawer is no layout leaf, so a focus on it is the tab's `focused` reference and its zoom is `SavedDrawer.zoomed`, never a leaf mark.

**Cursors and scroll are captured, never read at write time.** `PaneContainerView.paneViews` keeps each leaf's last capture, and the gather writes it. Captures run at [§4's moments](../specs/application-state.md#cursor-and-scroll-capture) only: `setActivePane` captures the pane it leaves while that pane is still bound, `refreshTabFocus` the tab the main window leaves, `closeCommit` every live tab of the closing group before the burst reads, and the quit every tab. No capture schedules a commit itself: the focus change rides a render wake and a tab switch reorders the stacking, which schedule one, and a close and the quit commit explicitly.

A capture overwrites a leaf only with what it read, never with nothing, as `captureViewport` says, and the launch restore seeds `paneViews` from the saved leaves, so a write before the first capture keeps them. `window_cursor` asks Neovim rather than reading the snapshot's viewport mirror, which carries no column and lags Neovim by a flush that a quit right after a keystroke would lose.

**A saved scroll waits for the page.** `rebuildLayout` records each restored preview's fraction, which `previewDidFinishLoad` applies at the first finished load, ahead of a reload restore, which it drops. A queued fragment drops it instead, since a fragment jump is explicit navigation. The live source cursor is recorded as followed, so the follow coalescer does not scroll over the restore.

**A restored open drawer opens after the rebuild, and a zoom waits for Neovim.** The rebuild leaves Neovim on the zoomed leaf, else the focused one ([why](wolf-core/layout-and-state.md#the-persisted-zoom-mark)). With an open drawer, the restore then calls `try_toggle_terminal()` and, for a focused pane, `focus_win`, which core's ordered input channel queues behind the open. The open's `DrawerOpen` intent unzooms, so the zoom and focus wait in `pendingDrawerRestore` until the drawer binds: a drawer zoom applies there, the open having left Neovim on the drawer, and a pane zoom once Neovim's current window is that pane. A drawer whose shell cannot start restores as if saved closed, since no bind would release the zoom and focus, which every file open waits on.

That ordering holds because `wolf_toggle_terminal`'s split reports the drawer current before it emits `drawer_open`. Once the intent is drained, the active window is the drawer or the queued focus target, never an earlier pane, so no stale report unzooms the restore.

**The sidebar schedules its own writes.** A mode switch, a toggle click and Return wake no core, so `SidebarContainerView.onChange` schedules the snapshot. A toggle click runs no search. The saved query is the field's text, and a restore runs it only for a `search` sidebar with a non-empty query, while a `tree` sidebar keeps its query and toggles unrun.

## Opening a folder

[§6](../specs/application-state.md#6-opening-a-folder) is the rule. File > Open Folder…, the empty state's button, File > Open Recent and the palette's Open Recent row all reach `AppDelegate.openFolder(_:from:)` with the key window's view, `nil` when no Wolf window is key. It canonicalizes the path and asks [`OpenFolderSeam`](../crates/wolf-macos/Sources/WolfKeyMap/Persistence/README.md#openfolderseamswift) for the step over every live tab's directory. A focus's `raise()` deminiaturizes a minimized window first, since ordering it front alone leaves it in the Dock.

**A fill replaces the empty tab; it never chdirs it.** Core's cwd moves only when Neovim reports `DirChanged`, so a rebuild racing a chdir would start the drawer's shell and a terminal leaf whose saved directory is gone in the old directory. A snapshot between the chdir and the rebuild would also write a one-pane tab over the folder's project state. So a new tab on the folder, its Neovim started there, joins the empty tab's group with `addTabbedWindow(_:ordered: .above)` and becomes key, and only then does the empty window close.

The new tab opens first because closing the last window quits; when its core fails to start, the empty tab stays and nothing else happens. The close waits a runloop turn, since the dialog calls in from that window's own sheet completion.

A tab Open Folder opens is a folder tab whatever `StateSeam.launchDecision` would say of the folder, because opening a folder is an explicit act, as a typed `:cd /` is. Only a fill and a new window read the project state, which marks it used.

**A fill of New Tab's tab takes the sidebar its origin showed.** `makeNewTab(from:)` reads `key.sidebarVisible` at once, since the origin may close or change before a folder opens, and `fill(_:from:)` hands it to the folder's tab for `OpenFolderSeam.sidebarVisible`. It lives in memory only, so no other empty tab carries one. A typed `:cd` ignores it: `didOpenFolder()` reveals the sidebar.

Every Open Folder, a focus included, records the folder through `record_recent_dir` on the core of the tab that lands on it. That tab's Neovim starts in the folder, and core never records a launch directory.

The palette lists every recent directory, the invoking tab's own included, whose row focuses that tab harmlessly. An Open Recent row for a folder open elsewhere focuses §4's tab, which can be a background tab, while a Switch to Window row raises a window as it stands.

## Opening files from outside Wolf

[The `wolf` command and opening files](../specs/cli-and-file-open.md) is the rule. Core resolves each request and chooses its pane; the coordinator routes it through [`FileOpenSeam`](../crates/wolf-macos/Sources/WolfKeyMap/README.md#fileopenseamswift) and acts on the choice.

**The listener binds before the restore, and requests wait for its end.** `applicationDidFinishLaunching` binds the open channel before the launch restore, so a `wolf` that launched the app connects as soon as it can. `handleOpenRequests()` keeps each request in `openQueue` until the restore, or a fresh run's empty window, is in place, so a cold launch restores the session first ([§2](../specs/cli-and-file-open.md#when-wolf-is-not-running)). Quitting stops the listener first, so no `wolf` hands a request to an app that is quitting.

**The socket and Finder share one queue.** `application(_:open:)` resolves each URL as a request with no `WOLF_TAB_ID` ([§7](../specs/cli-and-file-open.md#7-finder-and-gnome-files)) and appends it to `openQueue`, so both sources take one path in arrival order. AppKit can deliver the URLs of a launch from Finder before `applicationDidFinishLaunching`, and the queue holds them through the restore.

**A file's project opens through Open Folder in full.** A file with no live named tab goes to `openFolder(_:from:)` on its project directory `P`, then into the tab that lands. When `P` is open, that is [Opening a folder](#opening-a-folder)'s focus by §4's rule, which is exactly [§5.1](../specs/cli-and-file-open.md#51-choosing-the-tab) step 3, and otherwise a fill or a new window. Like any Open Folder, it records `P` in the recent directories.

**A folder tab counts as on its launch directory until Neovim reports one.** `persistedCwd` falls back to `TabCore.launchCwd` through `OpenFolderSeam.liveDirectory`. Without it, two files of one new project opened together, as Finder does for a multi-selection, would open the project twice, because the first file's new tab has not reported its cwd when the second routes.

**A file sent to an empty tab opens there.** When `WOLF_TAB_ID` names an empty tab, whose drawer can run a shell, §5.1 rule 1 still holds. `WolfWindowController.openFile` hides the empty state so the file shows, and the tab stays empty, with no folder.

**A file waits for the view to be ready.** `PaneContainerView.openFile` queues the path until a first pane is bound and no layout rebuild, drawer restore or terminal restore is pending, since each would replace the pane the file lands in. An open placed before the rebuild chooses over the startup window, so it misses a restored pane already on the file. Its `:edit` is queued input, which the blocking rebuild runs ahead of, so it lands in whichever pane the rebuild focuses. A crash-restart keeps the queue.

**Rule 4's split binds its own pane.** `open_split_left` answers the new window and emits no `Split` intent ([why](wolf-core/opening-files.md#opening-files-from-outside-wolf)), so the view binds it and `PaneTree.splitRootLeft` makes its leaf the root's first child. With the drawer open, Neovim's own layout then differs from the view's, which is harmless because the view owns the geometry.

## New windows

[§7](../specs/application-state.md#7-new-windows-and-tabs) is the rule, and `AppDelegate.newWindowPlacement(stored:)` its macOS half.

**The active window is the stacking order's first, never the key window**, as §2 defines it. [`StateSeam.newWindowFrame`](../crates/wolf-macos/Sources/WolfKeyMap/Persistence/README.md#stateseamswift) takes its size through `normalFrame`, so a zoomed or full-screen window lends its earlier size, and starts the cascade from the top-left of its live frame, so the new window cascades from where that window is on screen.

Only the new window moves, and a placed window opens standalone, as `NSWindow.cascade(fromTopLeft:size:)` and `build()` say.
