# wolf-macos/Sources/WolfKeyMap

The pure seam: Foundation plus the generated swift-bridge glue, with no AppKit. Everything here is a function of values, which is what makes it unit-testable with no window server — see the testing posture in [the tests' decisions](../../../../notes/crates-wolf-macos-Tests-decisions.md#testing-posture).

When you add behavior to this crate, the decision belongs here and the wiring belongs in [`WolfMacOS/`](../WolfMacOS/README.md). A decision left inside a view class is a decision with no test.

Coverage lives in [`Tests/WolfKeyMapTests/`](../../Tests/WolfKeyMapTests/README.md).

## Subdirectories

Each compiles into this module and has its own README with the entries for its files.

- [`Terminal/`](Terminal/README.md) — a terminal pane's cell styles, damage, sizing and input routing.
- [`Sidebar/`](Sidebar/README.md) — the file-tree and search panels, their View menu checkmarks and their toolbar control.
- [`Persistence/`](Persistence/README.md) — what the window state holds, in what order, how it restores, and Open Folder's step.
- [`Render/`](Render/README.md) — what a render wake repaints of an editor pane, how a grid row decodes into paint, and the per-core wake coalescing.

## Files

#### `AppearanceSeam.swift`

Purpose: `AppearanceMode`, the user's configured appearance (auto / dark / light) decoded from the FFI discriminant. Foundation only, no AppKit.

**Public API**

- `forcedDark` — the appearance the mode forces on the whole app, `true` for dark; `nil` under `auto`, which follows the OS.
- `resolvesDark(systemDark:)` — Wolf's resolved appearance, pushed to Neovim, and the one every window title draws in.

**Decisions**

- `resolvesDark` is `forcedDark ?? systemDark`, so Neovim's `background` and the title's appearance cannot diverge. A forced mode ignores the OS, so an OS in light mode under `appearance: dark` draws the dark-appearance title ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-titlebar)).

- The enum is `UInt8`-backed and its case order is the contract shared with `wolf-ffi`'s `mod appearance` and `wolf_core::config::Appearance`, so decoding is plain `AppearanceMode(rawValue:)`. Reordering the cases or dropping the raw type breaks the decode silently.

**Gotchas**

- The seam yields `nil` for an unknown discriminant; `AppDelegate.applyResolvedAppearance` is what turns that into the `.auto` fallback.

#### `CellMetricsMath.swift`

Purpose: Pure line-height and baseline math for the grid cell, split out of `CellMetrics` so it can be exercised without a live font. Every input is a `Double`; no AppKit, no CoreText.

**Public API**

- `cellHeight(fontSize:lineHeightPercent:ascent:descent:leading:)`, `minCellHeight` and `baseline(cellHeight:ascent:descent:)` — each with its formula on its doc comment. The font metrics matter only for a non-positive or non-finite percentage.

**Decisions**

- The percentage guard checks `isFinite` as well as `> 0`, because `+inf` passes a bare `> 0` and yields an infinite cell. The floor is one point, not zero, because a zero or NaN cell height traps the `Int` conversion in `PaneContainerView`'s global grid size. Neither guard changes an in-range result, and both are shared with wolf-gnome's [`cell_metrics_math.rs`](../../../wolf-gnome/src/README.md#cell_metrics_mathrs).

**Gotchas**

- `CellMetrics` supplies the line-height percentage from user config, so a config change moves both the cell height and the baseline together.

#### `CloseTabSeam.swift`

Purpose: Whether a tab's window closes at once or stays open while its Neovim is asked, as [`TabCloseGate`](../WolfMacOS/README.md#tabclosegateswift) decides it. The same rule as wolf-gnome's [`tabs_ui::close_page_now`](../../../wolf-gnome/src/README.md#tabs_uirs).

**Public API**

- `CloseTabAnswer` — its raw values are `wolf-ffi`'s `mod close_tab_answer` discriminants, kept by hand since Swift cannot import that module; an unknown one decodes to `nil`.
- `decision(confirmed:liveness:ask:)` — `.close` at once for a confirmed close, and `.closeUnchecked` for a Neovim that is not `.alive`. Otherwise `ask` runs once, and only `.noAnswer` closes, unchecked.
- `Confirmation` — `isConfirmed` holds only while `confirming(_:)` runs its close, whether or not the window closes, so a close AppKit declines leaves the tab's next close asking.

**Decisions**

- `.closing` keeps the window open too: Neovim has notified `close_tab`, and the window closes on that command's drain, confirmed, as after a `:q`, not on the answer.
- `.waiting` keeps it too: a Neovim that waits on the user was not asked, and the raised tab shows what it waits on.
- A dead or stalled Neovim, or one that gives no answer, closes unchecked, so a wedged tab stays closable. After `.closeUnchecked` the teardown kills its Neovim rather than send `qa!`, which a Neovim that was only busy would obey once free, deleting its swap files ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-tab-asks-its-neovim)).
- Neither `switch` has a `default`, so a new liveness or answer fails to compile until classified.

#### `CmdlineSeam.swift`

Purpose: Pure line-composition and caret-prefix math behind the macOS command-line overlay (`ext_cmdline`), taking scalar inputs only so it stays headlessly testable.

**Public API**

- `composedLine(prompt:firstc:text:)` — the full drawn line. `prompt` is non-empty only for `confirm()` / `input()`-style prompts; a normal `:` or `/` command line passes an empty prompt.
- `caretPrefix(prompt:firstc:text:byteCount:)` — the prefix whose measured width places the caret. The prompt width is included so the caret sits after the prompt, and `byteCount` honors the byte offset Neovim reports rather than a character index.
- `bytePrefix(of:byteCount:)` — the UTF-8 prefix of at most `byteCount` bytes, decoded lossily when the count splits a multi-byte scalar.

**Gotchas**

- `bytePrefix` is public because both `CmdlineView` and `PaneContainerView`'s `pumAnchorX` need it. Sharing one implementation is what keeps the completion popup anchored to the same column the caret is drawn at.

#### `CommandInstallSeam.swift`

Purpose: Install and Uninstall `wolf` Command ([§1](../../../../specs/cli-and-file-open.md#installing-it)): creates and removes the `/usr/local/bin/wolf` link to the bundled binary. Foundation only.

**Public API**

- `install(linkPath:bundled:runPrivileged:)`, `uninstall(linkPath:runPrivileged:) -> Outcome` — `runPrivileged` runs an AppleScript with administrator privileges and answers whether it succeeded. `Outcome.refused` and `.failed` carry a description for the alert.
- `bundledSuffix` — the end of every bundled binary's path, which marks a link as Wolf's.

**Decisions**

- Only a path with nothing at it, or a link to some `Wolf.app`'s binary, is touched ([why](../../../../notes/crates-wolf-macos-decisions.md#install-and-uninstall-touch-only-wolfs-link)), so a link from another bundle is re-pointed.
- The privileged script single-quotes each path for the shell, then escapes `\` and `"` for the AppleScript string literal, so a bundle path holding a space or a quote survives both.

#### `CommandSeam.swift`

Purpose: `CommandKind`, the typed form of a no-parameter, no-return user action, plus the guarded decode of its FFI discriminant. Foundation only, no AppKit or NSMenu.

**Public API**

- `CommandKind` — `CaseIterable`, one case per `wolf_core::Command` variant, each documented in place with the action it performs.
- `init?(ffi: UInt8)` — `nil` for any discriminant no case holds.

**Decisions**

- The arms of `init?(ffi:)` are the Swift side's record of each discriminant, which [`CommandSeamTests`](../../Tests/WolfKeyMapTests/README.md#commandseamtestsswift) checks over the FFI against the registry and `wolf-ffi`'s `mod command_kind`. This is a plain enum rather than a `RawRepresentable` one, so a new command needs a case and an arm, besides its Rust constant.
- Each case is named the lowerCamelCase of its registry id (`go_to_file` is `goToFile`). The test derives each case's id from its name to ask Rust for its discriminant, so a case named any other way fails there; `CaseIterable` is what lets it enumerate them.

**Gotchas**

- The byte arrives either in an `NSMenuItem.tag` (native menu path) or from a drained `FfiCommand.kind()` (nvim path). Both faces funnel through `CommandDispatcher`, so the decode is the single choke point for either route.

#### `CwdTitleSeam.swift`

Purpose: Computes the window/tab title text from a working-directory path, abbreviating the home prefix to `~` per the macOS convention.

**Public API**

- `displayTitle(cwd:home:)` — an empty or all-whitespace `cwd` returns `""`, leaving the caller to substitute an app-name fallback. A `cwd` outside `home` comes back verbatim as a full absolute path.

**Decisions**

- `home` is always injected: no implicit `$HOME`, no `FileManager`. That injection is what makes the seam deterministic and lets it live in the Foundation-only module.
- Abbreviation matches only on a full path-segment boundary, so `/Users/janet/x` is not abbreviated against home `/Users/jane`. One trailing `/` is stripped from `home` first, and an empty `home` disables abbreviation entirely.

**Gotchas**

- `AppDelegate.refreshTabTitles(forGroupOf:)` feeds it each tab's `persistedCwd`, so the title tracks `:cd` rather than the active file.

#### `DividerDragSeam.swift`

Purpose: Pure divider-drag math for the split-panes UI: maps a pointer position along the drag axis to a clamped left-child fraction for the two panes a divider governs.

**Public API**

- `clampedLeftFraction(...)` — clamps so neither side drops below its minimum grid size, counting the per-side pixel overhead (editor inset plus statusbar) that is unavailable to cells. A pair too small to hold both minima, or a non-positive `pairSpan`, falls back to the midpoint.

**Decisions**

- The clamp lives here rather than on `PaneTree` because it needs cell size and pixel spans, and `PaneTree` is deliberately pixel-free.
- `leadingOverhead` and `trailingOverhead` are separate parameters so an asymmetric layout can be clamped correctly, even though `PaneContainerView` currently passes one orientation-dependent value for both sides.

**Gotchas**

- `PaneContainerView.mouseDragged` supplies the `minPaneCols` / `minPaneRows` floors.

#### `DividerHitTest.swift`

Purpose: Picks the divider under a point from a pre-computed list of `PaneTree.Divider`s.

**Public API**

- `hit(_:point:tolerance:)` — the nearest divider whose zero-thickness line is within `tolerance` of the point and whose span contains the point, else `nil`. A point past the ends of a divider's line does not hit even when it lies on that line's axis.

**Decisions**

- Divider enumeration stays on `PaneTree` because it needs that type's private `Frame`, while picking lives here so it is pure over the public list and testable headlessly.

**Gotchas**

- `PaneContainerView.mouseDown` runs the hit test before the pane-forward loop and returns on a hit without `focus_win` or `send_mouse`, so grabbing a divider emits no stray nvim mouse event.

#### `DrawerFocusSeam.swift`

Purpose: Resolves the pane a `<C-w>` focus move reaches across the tree and the terminal drawer, including the editor pane `<C-w>k` from the drawer should focus. Reuses `Rect` / `PaneId` from `PaneTree.swift` and is `Double`-based, so it stays headlessly testable.

**Public API**

- `focusTarget(from:dir:tree:drawer:lastEditorPane:width:editorHeight:) -> PaneId?`, `bottomMostLeaf(_:)` and `drawerUpTarget(lastEditorPane:leaves:rects:)` — each with its rules on its doc comment. `editorHeight` is the drawer-reduced height.

**Decisions**

- The drawer is deliberately excluded from `PaneTree`, which preserves the tree's 1:1 parity with wolf-gnome's `layout.rs`. That exclusion is why drawer-origin focus cannot resolve through `PaneTree.neighbor` and needs this bridge.

**Gotchas**

- `PaneContainerView` updates `lastEditorPane` only when the newly active pane is a real editor leaf, never the drawer, so the MRU target can never point back at the drawer.

#### `DrawerLayout.swift`

Purpose: Pure geometry for the terminal drawer, the full-width strip below the editor tree.

**Public API**

- `init(paneAreaHeight:hasDrawer:weight:minPaneHeight:)`, `draggedWeight(pointerY:paneAreaHeight:minPaneHeight:) -> Double?`, `drawerRect(width:) -> Rect?` and `restoredWeight(_:) -> Double` — each with its rules on its doc comment.

**Decisions**

- The drawer stays outside `PaneTree` for wolf-gnome parity, hence a seam of its own.
- A drag replaces `defaultWeight`, and each pane's `ResizeGrid` then reconciles Neovim's windows with the dragged share, as for a tree divider.
- One floor holds both sides, because a third of a short window is a focusable strip showing no text. The too-short cap uses no `ClosedRange`, which would trap.

**Gotchas**

- Not a tree leaf, the drawer has no `PaneTree` divider, so `PaneContainerView` hit-tests its top edge at `editorHeight`, and no `PaneTree.neighbor`, which `DrawerFocusSeam` bridges.
- `PaneContainerView` holds the share and passes one pane's minimum height as the floor.

#### `EditorInset.swift`

Purpose: Pure arithmetic for the per-pane text-grid inset: the pane-local rectangle the grid paints into, and the horizontal inset the statusbar and cmdline text share.

**Public API**

- `padding` — the uniform inset. `MainWindow` grows its initial content size by twice it in each dimension, so the initial grid is exactly cols × rows.
- `init(paneWidth:paneHeight:statusbarHeight:padding:)` — derives `gridRect` and `textLeftInset`.

**Decisions**

- A non-finite input collapses `gridRect` and `textLeftInset` to zero because a non-finite value reaching `PaneGeometry` traps an `Int` conversion: a size at init, an origin in `cellAt`.
- `Double` and the `Rect` from `PaneTree.swift` rather than `CGFloat` / `CGRect`, keeping the seam out of CoreGraphics and headlessly testable.

**Gotchas**

- `textLeftInset` is the distance from the pane's left edge to the grid, not the statusbar text's origin. That origin also picks up the column-cap centering offset, which this seam knows nothing about; `StatusbarTextSpan` owns that step.

#### `FileOpenSeam.swift`

Purpose: Routes a request from the `wolf` command or Finder to Open Folder, to the tab its `WOLF_TAB_ID` names, or to its file's project ([§4, §5.1](../../../../specs/cli-and-file-open.md)), and decodes core's §5.2 pane choice for a tab.

**Public API**

- `Request(_:)` and `Request(owning:)`, which decode an `FfiOpenItem`; a `Request` dropped with its `wait` unhanded ends a `wolf --wait` with `1`.
- `route(_:windows:tabIds:stacking:) -> Route`, `currentTab(windows:stacking:)` and `choosePane(_:layout:focused:drawerZoomed:) -> PaneChoice` with its `Placement` — each with its rules on its doc comment.

**Decisions**

- A live named tab routes `.openFile` before any project is resolved, whatever project the file lies in and even for an empty tab, as §5.1 rule 1 has it ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#opening-files-from-outside-wolf)).

**Gotchas**

- `route` for a file and `choosePane` both feed the `WindowStateCodec` builder's scratch. `choosePane`'s feed pushes the tab's root even with directory `""`, which `submit` drops, since the choice ignores the directory.

#### `FontSizeSeam.swift`

Purpose: The pure step-and-clamp arithmetic behind the View menu's per-window font-size commands. `Double`-typed (the controller bridges to and from `CGFloat` at its call sites) and Foundation only, so it can be asserted headlessly to a tight accuracy.

**Public API**

- `clamped(_:)`, `increased(_:)`, `decreased(_:)`, plus the `minPointSize` / `maxPointSize` / `step` constants.

**Decisions**

- Reset is not in the seam. It restores the window's stored launch default, which this type cannot know; `WolfWindowController` owns it.
- The seam is arithmetic only — re-measuring `CellMetrics`, reflowing the grid and repainting are AppKit glue in the controller.

#### `FrameStats.swift`

Purpose: The pure half of the dev-only frame-time instrumentation — buckets, accumulation, percentiles, report formatting and `WOLF_FRAME_STATS` parsing. The clock, report timer and stderr writes live in `WolfMacOS/FrameMetrics.swift`.

**Public API**

- `FrameStatsBucket` — the instrumented regions on the keystroke-to-pixel path; `label` is the report-table name.

**Decisions**

- No internal locking, and documented main-thread-only. `FrameMetrics` owns the single instance and enforces that with a `#if DEBUG` `dispatchPrecondition` — kept out of this file so tests can drive the type off the main thread.

**Gotchas**

- `prev.html` covers both document-update paths — the `loadHTMLString` call and the `callAsyncJavaScript` issue — because both measure one thing: dispatching an update. It times only the synchronous dispatch, never the WebKit parse, layout or JavaScript the dispatch queues.

#### `GlyphStyle.swift`

Purpose: Resolves one cell's packed style-flag bits plus its foreground and special colors into a paint-ready `GlyphStyle` — the single mapping point the renderer and its unit tests share. Foundation only, so it needs no live font.

**Public API**

- `GlyphFace` — the concrete face a glyph is painted with.
- `GlyphUnderline` — `.straight` or `.wave`, the latter for Neovim's undercurl.
- `GlyphStyle` — the resolved face, the underline as a `GlyphUnderline?` (`nil` for none), the strikethrough flag, and the colors each is stroked in. Its memberwise init is public so the renderer can build a plain `.regular` style for the cursor glyph.
- `GlyphStyleResolver.resolve(flags:fg:special:)` — `flags` is a `mod flag` bitset, as `FfiGridRow.flags()` carries one per cell.

**Decisions**

- The flag-bit constants mirror `mod flag` in `crates/wolf-ffi/src/lib.rs`, which is the source of truth; they have to move in lock-step with it.
- Decorations carry their own colors because the renderer strokes them manually: `CTLineDraw` ignores AppKit decoration-color attributes, so routing them through CoreText attributes instead would silently drop them.
- With both the underline and undercurl bits set the wave wins, matching `glyph_decoration` in wolf-gnome's [`glyph_style.rs`](../../../wolf-gnome/src/README.md#glyph_stylers), so the two front-ends agree.
- `extension FfiColor: Equatable` lives here because swift-bridge emits no `Equatable` for transparent structs, and `GlyphStyle` needs one to synthesize its own.

#### `HistorySeam.swift`

Purpose: The pure decisions behind the per-pane navigation history — the History menu's rows, and the Back/Forward toolbar items' identifiers, symbols and ordering. Two concerns share one file because they share the identifier constants. Foundation only, so no `NSMenu` or `NSToolbar` is involved.

**Public API**

- `Row.index` is a stack index handed straight back to `history_jump`, not a row number.
- `rows(displays:indices:currentFlags:)` — zips the parallel arrays from `WolfCoreHandle.history_entries`, by the rules on its doc comment; on `[]` the caller substitutes `emptyPlaceholderTitle`.
- `itemIdentifiers(trackingSeparator:)` — the locked toolbar order, ending in [`SidebarToolbarSeam.identifier`](Sidebar/README.md#sidebartoolbarseamswift).

**Gotchas**

- Wolf holds no copy of the history. Core is the single source of truth and the rows are rebuilt from it on every `menuNeedsUpdate`.

#### `KeyComposition.swift`

Purpose: The two pure decisions bracketing the Carbon/`UCKeyTranslate` dead-key composer (`KeyComposer`, in the AppKit module) that backs option-as-option. Imports only Foundation and the generated `FfiKeyEvent`, so both are testable with scalar inputs — no `NSEvent`, no Carbon, no window.

**Public API**

- `routesThroughComposer(keyCode:ctrl:meta:optionAsAlt:)` and `charEvents(for:) -> [FfiKeyEvent]` — each with its rules on its doc comment. Everything not routed stays on the `WolfKeyMap.translate` path, and an empty `charEvents` result is a dead key still pending.

#### `KeyMap.swift`

Purpose: Pure key translation for the macOS front end — the fields an `NSView.keyDown(with:)` pulls off an `NSEvent` become an `FfiKeyEvent` for `WolfCoreHandle.send_key`. It imports only Foundation and the generated FFI struct, so it is testable with no window or event loop.

**Public API**

- `translate(keyCode:characters:charactersIgnoringModifiers:ctrl:shift:alt:meta:) -> FfiKeyEvent?` — `nil` means the press produces no input: a bare modifier key, or an unhandled control character.
- `isNamedKey(keyCode:) -> Bool` — the keys `translate` resolves from `keyCode` alone; `KeyComposition` uses it to keep those keys off the Option-composition path.

**Decisions**

- The Shift contract must match `wolf-core/src/input.rs`. Named keys keep the real `shift` flag so core can emit `<S-Tab>` / `<S-Left>`; printable characters instead carry the already-shifted glyph in `ch` with `shift = false`, because core ignores `shift` for `Key::Char` and would otherwise double-apply it.
- Named keys are recognized from `keyCode` before `characters` is consulted, since a named key's `characters` is usually a control scalar.
- Keypad Enter is Enter, as on GNOME, and `kVK_Help` is Insert, because AppKit delivers a PC keyboard's Insert key as `kVK_Help`. The Mac keypad has no Num Lock and always types digits, so no keypad key maps to a navigation key.

#### `LivenessSeam.swift`

Purpose: The crash/stall recovery rulebook: what a wake does by liveness and core's answer on an automatic restart, and the tab restore after a restart. A port of wolf-gnome's [`liveness_ui.rs`](../../../wolf-gnome/src/README.md#liveness_uirs); [`TabCore`](../WolfMacOS/README.md#tabcoreswift) acts on it.

**Public API**

- `NvimLiveness` — an unknown discriminant decodes to `nil`, which the caller reads as `.alive`.
- `decision(liveness:mayAutoRestart:)` — `overlay` (`.hidden`, `.crashed(retrying:)`, `.stalled`), `autoRestart`, `render`, `persist` and `drain`, by the table on its doc comment.
- `restoreSteps(for:launchCwd:)`, a `CapturedView`'s `RestoreStep`s (`.chdir`, `.open`), and `terminalRestore(splits:drawerOpen:live:)` ([order](../../../../specs/terminal-panes.md#when-neovim-dies)).

**Decisions**

- `drain` is true in every state: it is how a close or quit queued before a crash reaches the window.
- The seam takes core's answer, `may_auto_restart`, and keeps no count, since core keeps the restart limit for both platforms ([why](../../../../notes/wolf-core/threading.md#liveness-and-restart)).

#### `OtherPaneSeam.swift`

Purpose: Resolves which other pane receives an other-pane bind — Preview in Another Pane and Edit in Another Pane — as an existing pane or a fresh split. Foundation only, over `PaneTree` and scalar bounds; the split-and-bind mechanics belong to core and the Lua helpers.

**Public API**

- `Side`, `Target` (`.split`, `.existing(PaneId)`) and `target(active:prefer:tree:width:height:)`, whose ordered rules are on its doc comment.

**Decisions**

- A fallback target that is itself a preview is simply repointed under ordinary bind semantics.

#### `PaletteSeam.swift`

Purpose: The command palette's pure decision seam, the sibling of `PickerSeam`. Foundation only, so it is unit-testable headlessly.

**Public API**

- `PaletteRowKind: UInt8` with a guarded `init?(ffi:)` — decodes `wolf-ffi`'s `mod palette_row_kind`, returning `nil` for an out-of-range discriminant.
- `isPaletteTrigger(charactersIgnoringModifiers:command:) -> Bool` — the Command+P chord, matching the letter case-insensitively. Shift, ctrl and alt are neither required nor disqualifying.

**Decisions**

- `isPaletteTrigger` is dormant and unwired: Command+P is a menu key-equivalent that preempts `keyDown`, so the View-menu item is the real trigger and nothing in `PaneContainerView.keyDown` calls it. It is kept, and pinned by a test, so the palette chord has the same shape as the picker chord — do not delete it as dead code.
- The predicate reads `charactersIgnoringModifiers` because it is layout independent and, unlike when Ctrl is held, Command does not mangle it into a control scalar.

#### `PaneGeometry.swift`

Purpose: The per-pane pixel/cell coordinate seam — a grid rect positioned inside a pane rect, plus the derived grid dimensions and mapping. Every pixel-to-cell decision in `PaneContainerView` (mouse hit-testing, scroll, the paint offset) routes through it.

**Public API**

- `init(paneRect:cellWidth:cellHeight:maxCols:)` — `maxCols` caps the grid at that many columns and centers it horizontally in the pane, leaving equal side margins; a narrower pane is unaffected. Passing `nil` disables the cap so the grid fills the pane.
- `cellAt(x:y:) -> (row, col)` — takes a point in `paneRect`'s space and clamps into the grid, so a point in a side margin or past an edge resolves to the nearest edge cell instead of an out-of-range index.

**Decisions**

- `Double` rather than `CGFloat`, and `Rect` reused from `PaneTree.swift`, so the type pulls in no CoreGraphics and stays in the headless `WolfKeyMap` module.

**Gotchas**

- `paintOffsetX` is non-zero exactly when the cap centers the grid. The statusbar text span (via `StatusbarTextSpan`) and the occlusion test both add that same offset, so they must derive from one shared `PaneGeometry` or the pane's contents will disagree about where the left edge is. A preview page centres its content on that edge through CSS instead, which `PreviewWidthSeamTests` holds against this rect.

#### `PaneModeSeam.swift`

Purpose: The pure per-pane mode decision. A pane is in preview mode or edit mode, derived — never stored — from whether its nvim window appears in the `previews()` snapshot, and the mode decides whether a picker or open-dialog activation previews or edits its target. Foundation only.

**Public API**

- `PaneMode` — `.edit` or `.preview`.
- `mode(activeWin:previewWins:) -> PaneMode` — `.preview` iff `activeWin` is non-zero and in `previewWins`; `activeWin == 0`, no bound pane yet, is always `.edit`.

**Decisions**

- The mode is derived per call rather than stored, so a pane's mode can never go stale against the previews snapshot.
- A preview in a different pane leaves the active pane in edit mode: the decision keys on the active pane's own window, not on whether any preview exists.

**Gotchas**

- `PaneContainerView.activePaneIsPreview` supplies the live inputs. `PickerView` and `WolfWindowController` route activations through it — preview mode goes to `preview_buffer` / `preview_file`, falling back to a plain switch or open on `0`, which converts the pane to edit mode.

#### `PaneOcclusion.swift`

Purpose: The pure arithmetic behind the preview-web-view occlusion skip — may a pane's text grid paint be skipped because a `WKWebView` fully covers it? `PaneContainerView` samples the live web view into an `OccluderGeometry` at paint time and asks.

**Public API**

- `OccluderGeometry` — the headless sample, with a public memberwise init.
- `isFullyOccluded(gridRect:by:) -> Bool` — its ordered rules are on its doc comment.

**Decisions**

- The containment tolerance is exactly 0.0, and no epsilon may be introduced ([why](../../../../notes/crates/wolf-macos/Sources/WolfKeyMap/PaneOcclusion.swift.md#why-the-tolerance-is-zero)).

**Gotchas**

- Only the grid may be skipped for a covering web view. The statusbar strip sits outside `gridRect` and is never covered.

#### `PaneTree.swift`

Purpose: The n-ary pane-layout tree behind the macOS split-panes UI, matching Neovim's frame model — a port of `crates/wolf-gnome/src/layout.rs`. `PaneContainerView` paints each pane from `paneRects()` / `layout()` into one flat view, and drags interior dividers with `dividers()` / `setPairFraction(...)`.

**Public API**

- `splitRootLeft(_:)` is [§5.2](../../../../specs/cli-and-file-open.md#52-choosing-the-pane) rule 4's whole-tab split, the new leaf first. `rebuilt(from:firstLeafId:)` returns its leaf ids in `leaves()` order.
- `Divider` — `lineRect` is zero-thickness; `pairStart` / `pairSpan` cover only the two adjacent children it governs, the pair `setPairFraction` reweights.
- `Orientation` and `FocusDir` carry `init?(ffi:)` decoders for the `wolf-ffi` discriminant tables. `Rect`, `PaneId` and `PaneLayout` are reused by the other geometry seams in this module.

**Decisions**

- The topology contract stays 1:1 with `layout.rs`: a same-orientation split inserts a flat sibling after the target, a perpendicular split nests, remove never empties the tree, and `neighbor` requires strictly positive cross-axis overlap.
- Foundation only, `Double` never `CGFloat`, so the tree stays in the headless module.

**Gotchas**

- `setPairFraction` silently no-ops on a path or boundary that does not resolve, so re-read `dividers()` after any mutation rather than caching one.

#### `PaneZoom.swift`

Purpose: The rules of Zoom Pane: which pane a toggle or a restore zooms, which events unzoom, and what a zoom freezes or redirects. Foundation only, over `PaneId` and `Rect`.

**Public API**

- `zoomed(after:zoomed:active:panes:) -> PaneId?` over an `Event` such as `.focusMove(target:)`, `.toggleTerminal(drawer:)` or `.restore(_:)`; `panes` includes the open drawer.
- `focusOrigin(zoomed:from:)`, `freezesLayout(zoomed:)`, `otherPaneTarget(zoomed:drawer:)`, read in place of `OtherPaneSeam.target`, and `visibleRects(zoomed:rects:bounds:)` — each with its rule on its doc comment.

**Gotchas**

- `PaneContainerView` applies `.panesChanged` right after close detection, `.split` and `.drawerOpen` in the intents that add a pane, `.openFile` when core's choice for a file from outside Wolf unzooms, `.focusMove` from both `applyFocus` and Neovim's reported window, `.toggleTerminal` before every drawer toggle, `.restore` after a launch rebuild, and `.toggle` from Zoom Pane ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#zoom-pane)).

#### `PickerPanelSeam.swift`

Purpose: The pure positioning arithmetic for a floating picker panel over its owning window's content.

**Public API**

- `frame(parentContentWidth:parentContentHeight:panelWidth:panelHeight:topMargin:) -> Rect` — centered horizontally, pinned `topMargin` below the content top, with the sizes clamped so a panel larger than the content never overflows.

**Decisions**

- Following the `EditorInset` convention, only the sizes clamp: `x` is derived by centering and `y` is a fixed offset that is deliberately left unclamped.

**Gotchas**

- The result is in parent content space with a top-left origin. The AppKit glue (`PickerPanelHost`) converts it into a bottom-left screen frame for the child `NSPanel`.

#### `PickerRefreshCoalescer.swift`

Purpose: Collapses a burst of `request()` calls into a single trailing `perform()`, so a caller woken once per batch or per frame does its expensive work once per window rather than once per wake.

**Public API**

- `init(schedule:perform:)` — `schedule` arms the trailing fire (in production a `DispatchQueue.main.asyncAfter`) and `perform` is the work. Both are injected so the seam runs without a real run loop and tests can drive the timer edge by hand.
- `request()` — coalesces into the armed fire if one is pending.
- `cancelPending()` — clears the armed flag so the next `request()` re-arms. The already-armed closure still runs, so `perform` must tolerate firing after the caller has closed.

**Decisions**

- The fire clears the scheduled flag before calling `perform`, so a wake arriving during the work reschedules and the final, complete snapshot is never dropped.
- It is a throttle, not a debounce: a request never pushes the armed fire back, so a steady stream of wakes cannot starve `perform`.

**Gotchas**

- Despite the name the seam is generic and shared: the file picker, the sidebar file tree, the sidebar search panel, the preview reload path and the coordinator's state commit all own one.

#### `PickerSeam.swift`

Purpose: The pure decision functions behind the macOS file picker — trigger detection and list-selection arithmetic. The selection functions port `next_selection` and `restored_index` from wolf-gnome's `crates/wolf-gnome/src/overlays/picker.rs` with identical semantics. The trigger has no Rust counterpart, because wolf-gnome resolves the chord through its action table.

**Public API**

- `isPickerTrigger(charactersIgnoringModifiers:command:) -> Bool` — Command+O, chosen over a Ctrl chord as its doc comment says ([namespace](../../../../notes/wolf-gnome/the-accelerator-namespace.md)).
- `nextSelection(current:delta:nRows:) -> Int?`, `restoredIndex(resetToTop:prev:newLen:) -> Int?` — the selection after a move and after a refresh rebuild.

**Gotchas**

- `nextSelection` and `restoredIndex` also drive the command palette and the buffer picker, so a change here is not confined to the file picker.

#### `PreviewCopySeam.swift`

Purpose: The pure rules behind Copy from a Markdown preview pane — the selection push channel, its payload decoding, and which of Copy's three sources supplies the bytes. Foundation only.

**Public API**

- `Selection` with `isCopyable`, `decodeSelectionMessage(_:) -> SelectionMessage?` (`.selection`, `.cleared`), `CopySource` (`.previewSelection`, `.neovimVisual`, `.terminalSelection`, `.none`), `selectionHandlerName`, `selectionScriptJS(handlerName:)`, `copySource(previewSelection:isVisualMode:terminalSelection:)` and `isCopyEnabled(…)` — each with its rules on its doc comment.

**Decisions**

- The selected text rides in the push, so Copy stays synchronous ([why](../../../../notes/crates/wolf-macos/Sources/WolfKeyMap/PreviewCopySeam.swift.md#synchronous-copy)).

**Gotchas**

- The handler's teardown is in [WolfMacOS's decisions](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#how-a-preview-reaches-its-web-view).

#### `PreviewLinkSeam.swift`

Purpose: Classifies a link clicked in the Markdown preview web view, decides what becomes of a local file core declined to preview, both under [Preview trust §5](../../../../specs/preview-trust.md#5-following-a-clicked-link), and synthesizes the JavaScript that scrolls a fragment into view.

**Public API**

- `Action` — `.openInBrowser(URL)`, `.scrollToFragment(String)`, `.previewFile(path:fragment:)`, whose path is absolute, and `.refuse(String)`, a mid-sentence reason such as `schemeRefusal`.
- `classify(url:sourcePath:)` — `sourcePath` is the absolute path of the file the pane currently shows. Only a `launchSchemes` scheme opens externally. Paths compare through `standardizedFileURL.path`, so `/a/./x.md` matches `/a/x.md`.
- `refusalMessage(_:)` — the toast text for a `.refuse` payload.
- `declinedFile(exists:isRegularFile:prefix:) -> DeclinedFile` — `.openInEditor`, `.revealInFinder` or `.ignore`. `prefix` is the file's first `textSniffLength` bytes, empty for anything but a regular file.
- `scrollIntoViewJS(fragmentId:) -> String`.

**Decisions**

- A same-file `#anchor` becomes a JavaScript scroll rather than a native navigation, because the delegate cancels every navigation the container did not issue, a fragment step included ([Preview trust](../../../../specs/preview-trust.md#3-navigation)).
- `fragmentId` runs through a hand-written JSON escaper instead of `JSONEncoder`, which keeps the file within Foundation. It escapes `<` and `/` on top of the usual set, so an embedded `</script>` cannot break out of the JavaScript string literal.

**Gotchas**

- Every link-routing branch belongs here, and every admission of a non-link navigation is [`PreviewSeam.AppLoads`](#previewseamswift)'s. `PreviewNavigationDelegate` is deliberately thin glue that dispatches their answers; behavior added there is untestable.

#### `PreviewScrollSeam.swift`

Purpose: Every decision behind Markdown-preview scroll-sync — which marker a cursor anchors to, whether that anchor warrants scrolling, how a fresh render reaches the page — and a preview's saved scroll, with the JavaScript for each. Foundation only.

**Public API**

- `CursorPos` — `line` is 1-based, `0` meaning unknown; `col` a 0-based character column. `anchorColumn(_:)` and `anchorIds(line:col:)` give the id preference order the injected script mirrors.
- `edgeThreshold(viewportHeight:)` and `followDecision(anchorTop:viewportHeight:)` — the comfort band, inclusive at both ends, and where an anchor lands on leaving it.
- `winsNeedingScroll(current:applied:)`, `captureDecision(…)`, `splitDocument(_:)`, `updateStrategy(…)`, `loadCommitOutcome(remaining:pending:succeeded:)` — the per-window gates, each with its ordered rules on its doc comment.
- `stateHandlerName`, `stateScriptJS(handlerName:)`, `followJS(line:col:)`, `restoreJS(_:)`, `inPlaceUpdateArgumentNames`, `inPlaceUpdateJS()`, and `scrollFractionJS(_:)`, restoring what `scrollFraction(_:)` saves.

**Decisions**

- `__wolfScrollFraction` clears `__wolfUserScrolled`, as `__wolfRestore` does, re-opening the gate on its re-applies.
- The commit rules live here, not in `PaneContainerView`, for the reason the capture rules' doc comment gives.

**Gotchas**

- The handler's teardown is in [WolfMacOS's decisions](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#how-a-preview-reaches-its-web-view).

#### `PreviewSeam.swift`

Purpose: Which preview windows need their web view reloaded, which navigations a preview web view admits, and the click-to-focus script a preview pane injects.

**Public API**

- `PreviewLoad` — one preview window's `(sourceBufnr, sourceTick)` reload key.
- `winsNeedingReload(current:loaded:) -> [Int64]` — order is unspecified, and a window present in `loaded` but absent from `current`, a dropped preview, is never returned.
- `clickFocusHandlerName` and `clickFocusJS(handlerName:)`.
- `contentWorldName` — the private world every app script and handler of a preview lives in.
- `AppLoads`, with `issue(baseURL:)` and `admit(url:isOther:)` — one preview web view's loads WebKit has not yet asked about.

**Decisions**

- The reload gate keys on the source buffer number as well as the tick. Two freshly opened files can share a `changedtick`, so a tick-only gate leaves a reused preview pane rendering the file it was bound to before.
- `PreviewLoad` is a struct rather than a tuple so `Optional` inequality compiles, which is what lets the gate be one dictionary comparison.
- `clickFocusJS` registers `mousedown` in the capture phase. The hosting `WKWebView` swallows AppKit mouse events, so the container's `mouseDown` never fires over a preview pane, and capture stops an inner element that halts propagation from suppressing the focus notification.
- `AppLoads` admits each issued load once, and only an `.other` navigation to its exact URL ([Preview trust](../../../../specs/preview-trust.md#3-navigation)). A nil base is recorded as `about:blank`, measured on WebKitGTK and assumed on macOS.

#### `PreviewWidthSeam.swift`

Purpose: Where a Markdown preview's web view sits in its pane, and the inline style on the page's root element `<html>` that caps and centres the content inside it. [A preview's content width](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-previews-content-width) owns why the page caps rather than the frame. Foundation only.

**Public API**

- `Placement` (`frame`, `sideInset`, `bottomInset`), `placement(pane:area:statusbarHeight:dividerBand:)`, `rootStyle(maxCols:cellWidth:padding:placement:)`, `styledDocument(_:rootStyle:)` and `applyRootStyleJS(_:)` — each with its rules on its doc comment.

**Decisions**

- Nothing from `<head>` on is touched, so `PreviewScrollSeam.splitDocument` and `updateStrategy` keep reading the raw document and compare head lengths raw to raw.
- The script's literal goes through [`PreviewLinkSeam`](#previewlinkseamswift)'s JSON escaper, never raw interpolation.

#### `RefusalSeam.swift`

Purpose: When a refused or failed user action shows in the message toast, and the texts it shows, for [`PaneContainerView.refuse(_:)`](../WolfMacOS/README.md#panecontainerviewswift), under [§7](../../../../specs/architecture.md#7-ui-extensions-native-command-line--messages--completion-with-ext_multigrid-for-native-panes). Foundation only.

**Public API**

- `showsInToast(_:)` — `true` for `.alive` alone.
- One `static let` text per refusal, and `launchFailed(_:)` and `folderNotOpened(_:)` for the texts that name a URL or a path.

**Decisions**

- A stalled or dead Neovim shows no refusal: it is under its overlay, which already says why, and an echo queued to it would survive a restart and show out of context.

#### `ScrollAccumulator.swift`

Purpose: Accumulates the sub-cell `deltaY` values that trackpads and high-resolution wheels deliver into discrete whole-cell line steps, so the caller can forward a whole number of line-scroll events to Neovim.

**Public API**

- `consume(deltaY:cellHeight:) -> Int` — the signed count of cell boundaries newly crossed, with its guards and cap on its doc comment.
- `reset()` — clears the carry; the caller invokes it when the scroll target pane changes.

**Decisions**

- The step count is a truncating division, not a loop, because a loop would hang on a pathological delta. This and the non-finite carry's zeroing match wolf-gnome's [`mouse.rs`](../../../wolf-gnome/src/README.md#mousers).
- The seam is direction-agnostic: positive means the `+deltaY` direction and nothing more. Direction belongs to the single flip point in the AppKit caller, where `scrollingDeltaY` already reflects the system natural-scroll setting. A second flip here would double-invert it.

#### `ScrollbarGeometry.swift`

Purpose: The track and thumb rectangles of a pane's synthetic scrollbar, projected from its window's `win_viewport`. `PaneContainerView.drawScrollbars` fills them.

**Public API**

- `init?(paneRect:gridRect:topline:botline:linecount:)` — `gridRect` comes from `PaneContainerView.gridRect(ofPane:)`. The decisions the geometry rests on are on the type's doc comment.

**Gotchas**

- `PaneContainerView` keeps the `.legacy` track, the `.overlay` fade and the colours, because each reads AppKit state. wolf-gnome's [`scrollbar.rs`](../../../wolf-gnome/src/README.md#scrollbarrs) also measures its thumb from the pane's right edge, but with its own margin, `SCROLLBAR_MARGIN_PX` against `inset`, and a track the full grid height, where macOS insets it by `inset` at the top and bottom. It draws no track.

#### `ShortcutSeam.swift`

Purpose: The pure decision seam for the new-window chord, the sibling of `PickerSeam`. Foundation only, so it is unit-testable headlessly.

**Public API**

- `isNewWindowTrigger(charactersIgnoringModifiers:command:) -> Bool` — the Command+N chord, matching the letter case-insensitively. Shift, ctrl and alt are neither required nor disqualifying.

**Decisions**

- It reads `charactersIgnoringModifiers` because that is layout independent and, unlike when Ctrl is held, Command does not mangle it into a control scalar.

**Gotchas**

- Dormant and unwired: menu key equivalents preempt `keyDown`, and both chords are menu items (File > New is ⌘N, File > New Window is ⇧⌘N), so nothing in the app calls this. It is kept, and pinned by `ShortcutSeamTests`, so the window chord has the same shape as the picker chord — do not delete it as dead code.
- Because shift is not consulted, the predicate is true for ⇧⌘N as well as ⌘N. Wiring it into a `keyDown` path as-is would not distinguish New from New Window.

#### `StatusbarLayout.swift`

Purpose: The vertical layout math for a pane's statusbar strip — its total height plus the top offset and height of the primary (filename) and secondary (path) lines. Foundation only: no live font and no `NSString` drawing, so it is unit-testable headlessly.

**Public API**

- `init(primaryFontSize:secondaryFontSize:verticalPadding:lineGap:)` — the layout rules, and the collapse wolf-gnome's [`statusbar_layout.rs`](../../../wolf-gnome/src/README.md#statusbar_layoutrs) shares, are on the type's doc comment.

**Gotchas**

- This owns only the vertical math; the text's horizontal span is `StatusbarTextSpan`, and its colours and weight are `StatusbarText`. The span takes inputs disjoint from this one's — font sizes here, rect scalars and pane kind there — and neither should absorb the other.
- The strip's string drawing and truncation are AppKit glue in `PaneContainerView.paintStatusbar`, verified by manual smoke only. Its background fill is pixel-tested by [`StatusbarStripColourTests.swift`](../../Tests/WolfMacOSTests/README.md#statusbarstripcolourtestsswift).

#### `StatusbarText.swift`

Purpose: The colours and weight of a pane's statusbar text, the filename and path lines, for an active or an inactive pane. `PaneContainerView.paintStatusbar` draws the result.

**Public API**

- `init(fg:bg:active:)` — `fg` and `bg` are the editor's default colours, packed `0x00RRGGBB` after the caller's fallbacks. `primary` and `secondary` are opaque packed colours, already blended, and `primaryBold` is true exactly for the active pane.

**Decisions**

- The text colour and weight are the whole active/inactive treatment: an inactive pane dims both lines.
- Each line blends the foreground toward `bg`, the opaque strip fill, which is the pixel compositing would give, so the strip needs no alpha drawing.
- The alphas, the blend and its half-away-from-zero rounding are wolf-gnome's [`statusbar_text`](../../../wolf-gnome/src/README.md#statusbar_layoutrs), so both front-ends paint one theme's strip alike. The tests repeat its table; change the two together.
- The colours are the editor's, never the titlebar's, for the reason [One flat pane view](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#one-flat-pane-view-not-nested-split-views) gives.

#### `StatusbarTextSpan.swift`

Purpose: The horizontal sibling of `StatusbarLayout` — the absolute left edge and width of a pane's statusbar text, so the text aligns with whatever that pane paints. Foundation only (`Double`, no CoreGraphics), so it is unit-testable headlessly.

**Public API**

- `PaneContentKind` — which kind of content the pane paints, `.editor` or `.preview`.
- `init(gridLeft:gridWidth:paintOffsetX:kind:)`, giving `left` and `width` — `gridLeft` and `gridWidth` are the pane's absolute grid rect from `PaneContainerView.gridRect(ofPane:)`.

**Decisions**

- Both kinds compute the same span, as [`PreviewWidthSeam`](#previewwidthseamswift) centres a preview's content on the editor's capped grid rect. `kind` stays because it is the seam where the two would split again if the preview's placement diverged.

**Gotchas**

- The preview page's root style, this span, and the draw loop's occlusion test all rest on the same `geometry(for:fullWidth:)` cap applied to `gridRect(ofPane:)`, and must change together. The web view's frame is `PreviewWidthSeam.placement`'s, which contains that rect.

#### `TabFocusSeam.swift`

Purpose: Which tab is focused, and the focus edges a change reports to the tabs' Neovims. `AppDelegate.refreshTabFocus()` applies it.

**Public API**

- `focusedTab(appActive:mainTab:)` — `mainTab` while the app is active, else `nil`.
- `edges(from:to:)` — none when the two are equal, else the previous tab's loss, then the next tab's gain, each when present.

**Decisions**

- The rule reads the main window, not the key one: a picker panel takes key and cannot become main, so it changes no tab's focus ([why](../../../../notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#tab-focus-follows-the-main-window)).

#### `TitlebarBackground.swift`

Purpose: The window titlebar's background: a set `WolfTitlebar` background, else the `Normal` background the grid fills with, else the system colour. `PaneContainerView.applyTitlebarTheme` feeds it on every full pass and `MainWindow.applyTitlebarBackground(_:)` applies it.

**Public API**

- `init(titlebar:normal:)` — takes `theme_titlebar_bg()` and `WolfCoreHandle::default_bg()`. The `rgb` of an unset colour is never read.
- `.colour(UInt32)` is packed `0x00RRGGBB`, drawn in sRGB as the grid is; `.system` is the window's own colour, for when neither is known.

**Decisions**

- `WolfTitlebar` comes first because a colorscheme that defines it is asking for it. `Normal` comes next so a colorscheme that does not, such as Lighthouse, still gets a titlebar that matches the grid ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#the-titlebar)).

#### `WindowCloseSeam.swift`

Purpose: Close Window's and Quit's decisions over each tab's unsaved answer, and `CloseScopeSeam`, which tells a tab group's own close from one tab's. [`AppDelegate`](../WolfMacOS/README.md#appdelegateswift) carries them out. The same rule as wolf-gnome's [`tabs_ui::window_close` and `quit`](../../../wolf-gnome/src/README.md#tabs_uirs), with no confirmed input, since a confirmed macOS tab closes in `windowShouldClose` and never reaches the ask.

**Public API**

- `UnsavedAnswer` — its raw values are `wolf-ffi`'s `mod unsaved_answer` discriminants, kept by hand; an unknown one decodes to `nil`.
- `tabUnsaved(liveness:ask:)` — asks only an `.alive` Neovim, once; any other, and `.noAnswer`, is `.unreachable`, which counts as clean.
- `closeWindow(_:)` and `quit(_:)` — `.show` for the first `.unsaved` or `.waiting` tab, the windows in the order given, else `.closeAll` or `.quit`. They pull their sequences lazily and stop there, so no tab after it is asked.
- `CloseScopeSeam(schedule:decide:)` and `request(_:group:)` — the first request of a batch schedules its end, `closeScopeSettle` later in production. At the end each group decides `.window(group)` when every window of it asked, and otherwise `.tab(w)` for each window that did.

**Decisions**

- A wedged tab never keeps its window or the app open: its Neovim is killed, so its swap files keep its edits ([why](../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions-coordinator.md#closing-a-window-and-quitting-ask-every-tab)).
- The batch empties before any decision runs, so the closes a decision makes start a batch of their own.
