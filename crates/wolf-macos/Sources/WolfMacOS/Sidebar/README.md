# wolf-macos/Sources/WolfMacOS/Sidebar

The sidebar's two panels, the file tree and the content search, the view that shows one of them at a time, and the wake bridges that refresh each. The directory compiles into the [`WolfMacOS`](../README.md) module, not a module of its own.

The pure decisions these views act on are in [`WolfKeyMap/Sidebar/`](../../WolfKeyMap/Sidebar/README.md), and their refresh coalescing is [`PickerRefreshCoalescer`](../../WolfKeyMap/README.md#pickerrefreshcoalescerswift). [`WolfMacOSTests`](../../../Tests/WolfMacOSTests/README.md) covers `FileTreeView`'s rows and `SearchRows`' decoding.

## Files

#### `FileTreeView.swift`

Purpose: The file-tree sidebar: an `NSOutlineView` driven by a long-lived `FfiFileSearch`, rooted at a synthetic cwd node.

**Public API**

- `start()` / `close()` — open and drop the tree-search session.
- `refresh()` is immediate; `scheduleRefresh()` coalesces traversal batches to about one reload per frame.
- `onRenderWake()` — re-roots on a cwd change, then accents and reveals what the active pane shows.
- `setSidebarVisible(_:)` — relays the split item's `isCollapsed` KVO; refresh defers while collapsed.

**Decisions**

- `onRenderWake()`, `reroot(to:)`'s only caller, re-roots when `handle.cwd()` differs from its root: Neovim's cwd is the one authority. wolf-gnome's settle-point re-root ([`shell.rs`](../../../../wolf-gnome/src/README.md#shellrs)) is an accepted divergence.
- `TreeCellView` marks what the active pane shows with a [`SidebarRowStyle`](../../WolfKeyMap/Sidebar/README.md#sidebarrowstyleswift) label color, never the selection tint.
- `applyLabelColor()` re-sets the label's string, an apparent no-op: after an emphasized click AppKit ignores `textColor`, leaving the formerly current row accented. `WolfMacOSTests` fails without it.

#### `SearchRows.swift`

Purpose: Decodes one version of core's search projection, the columns of [`FfiSearchProjection`](../../../../wolf-ffi/src/README.md#content-search), into `SearchView`'s rows and its notice.

**Public API**

- `SearchProjectionColumns` — the projection's columns under camel-case names. `FfiSearchProjectionRef` conforms; a test wraps it to count reads.
- `SearchRows.build(from:)` — reads each column exactly once, so a version costs a fixed number of bridge calls however many rows it has.

**Decisions**

- The conformance copies each vector through `as_ptr()` and `len()` inside `withExtendedLifetime`. Iterating a `RustVec` makes a bridge call per element, and without the lifetime extension Swift may release the vector before `Array` has copied it.
- Columns whose lengths or offsets disagree yield no rows and the notice, because decoding them would trap on an index and abort the app.

#### `SearchView.swift`

Purpose: The sidebar content-search panel — a query field and three toggles above an `NSOutlineView` of ripgrep-backed results, grouped as matched files with their matching lines beneath. The rows are core's capped projection, decoded by [`SearchRows`](#searchrowsswift), and a label under the toggles shows core's notice when they do not hold every match. Line windowing, the byte-to-UTF-16 span mapping, and the char budget live in wolf-core's `search_tree` and the `WolfKeyMap` seams, not here.

**Public API**

- `init(handle:paneContainer:)`, `seedToggles()`, `focusSearchField()`, `setSidebarVisible(_:)`, `scheduleRefresh()`, `refresh()`, `close()`.
- `query`, `caseSensitive`, `useRegex`, `allFiles`, `searchedQuery`, `restore(…)` — the panel the window state saves and restores. `onChange` reports Return and toggle clicks, which wake no core.
- `SearchFileItem` / `SearchLineItem` — the outline's row models. `absPath` is the identity `NSOutlineView` keys expansion and selection on.

**Decisions**

- Searching is wired to the field's action (Return), and `controlTextDidChange` and the toggles deliberately run nothing, because each run spawns an rg subprocess. Assigning `search` replaces the session, which cancels the previous subprocess.
- Activating a line row opens through [`PaneContainerView.openPickedFile`](../README.md#panecontainerviewfileopenswift) at the match's line and column. A preview has no cursor, so they reach nvim only when the file is edited.
- The notice label shares a vertical `NSStackView` with the toggles, because a hidden arranged view is detached with its spacing, so an empty notice leaves no gap.

#### `SearchWakeBridge.swift`

Purpose: Installs the process-global content-search wake so each streamed ripgrep batch reaches the `SearchView` of the tab whose core fired. Same thunk shape as [`TreeWakeBridge`](#treewakebridgeswift).

**Public API**

- `install()` — called once at launch.

**Decisions**

- The wake asks for a coalesced refresh, which an idle panel no-ops on its own version gate.

#### `SidebarContainerView.swift`

Purpose: The sidebar body — `FileTreeView` or `SearchView`, one shown at a time, chosen by the toolbar's sidebar control in [`MainWindow.swift`](../README.md#mainwindowswift). Adopted directly as the sidebar's hosted view.

**Public API**

- `init(tree:search:)`, plus `tree` and `search` so the controller can reach either child.
- `mode`, `setMode(_:)`, and `setSidebarVisible(_:)`, which is where the split item's `isCollapsed` KVO is relayed.
- `onChange` — fired by a mode change and relayed from `search.onChange`, so the controller can schedule a state write.

**Decisions**

- Both children stay in the view hierarchy and the inactive one is hidden, so switching modes preserves each panel's state.
- `setSidebarVisible` passes `visible && mode == …` down, so the inactive child's refresh gate stays closed and it does no work while off-screen.
- Both children are pinned to the top of the safe area, not of the view, which keeps them clear of the transparent full-size-content titlebar.

**Gotchas**

- `setMode(_:)` only swaps which child is shown. Seeding the search toggles and focusing its field is the caller's job: `MainWindow.showSidebar(panel:)` focuses, and the toolbar control's action also seeds.

#### `TreeWakeBridge.swift`

Purpose: Registers the file-tree traversal wake with the Rust core at launch and routes each wake to the sidebar of the tab whose core fired it.

Shared `*WakeBridge` shape: core fires the registered `extern "C"` callback carrying its core's token on whichever thread made the change, the main thread included ([why](../../../../../notes/wolf-ffi-decisions.md#the-wake-is-a-registered-c-function-pointer-not-extern-swift)); the thunk always hops to the main thread asynchronously, resolves the token through `WindowRegistry`, and calls one method on the resulting `TabCore`.

**Public API**

- `install()` — call once per process, at launch.

**Decisions**

- The thunk closure captures nothing but the global `WindowRegistry`. That is what lets it convert to a `@convention(c)` function pointer; capturing any per-window state breaks the conversion outright.
- The tree is asked for a coalesced refresh, so a large directory's batch wakes collapse to at most one reload per frame.

**Gotchas**

- A wake arriving after a tree has closed is harmless — the refresh is a no-op when closed.
