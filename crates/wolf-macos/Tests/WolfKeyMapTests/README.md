# wolf-macos/Tests/WolfKeyMapTests

XCTest coverage of the pure [`WolfKeyMap`](../../Sources/WolfKeyMap/README.md) seam. These run headlessly, with no window server:

```sh
bazel test //crates/wolf-macos:WolfKeyMapTests
```

**Adding a test file means editing `srcs`.** That target's `srcs` is a hand-maintained list, not a glob, and it is the sole source of truth — there is no `cargo`-style fallback that would pick the file up anyway. A `*Tests.swift` file missing from `srcs` never compiles into the test binary and never runs, silently. XCTest does auto-discover the `test…` methods inside a file that is already listed; the gap is only at the file level.

Note that the nearby `swift_format_srcs` glob feeds lint and format only, not test execution, so a new file can look picked up while still being unrun.

## Files

#### `AppearanceSeamTests.swift`

**Covers**

- `AppearanceMode`'s raw values and `init?(rawValue:)`, keeping the Swift enum in lockstep with `mod appearance` in `crates/wolf-ffi/src/lib.rs` and `wolf_core::config::Appearance`.
- `forcedDark` and `resolvesDark(systemDark:)` for each mode on a dark and a light OS, including an OS in light mode under `appearance: dark`, which must resolve dark.
- A window inheriting the forced appearance is covered by [`TitlebarColourTests.swift`](../WolfMacOSTests/README.md#titlebarcolourtestsswift); the `effectiveAppearance` KVO of `auto` stays manual-smoke.

**Gotchas**

- The out-of-range probe is the first unused discriminant. Adding a case without bumping it turns that case's decode into a silently passing nil assertion.

#### `CellMetricsMathTests.swift`

**Covers**

- `CellMetricsMath.cellHeight` and `.baseline`: that a positive line-height percentage drives cell height from the font size alone (the ascent/descent/leading arguments are ignored on that path), that a non-positive or non-finite percentage falls back to the font's natural line height, that a degenerate result floors at exactly one point, and that the baseline splits the leftover space evenly above and below the glyph box.

**Gotchas**

- This is the only headless slice of the cell-metrics work — font registration and CTFont family resolution need a live font and stay manual-smoke, so a new case must be expressible as plain `Double` inputs, with an exact-valued result to assert against the tight `eps`.

#### `CloseTabSeamTests.swift`

**Covers**

- `CloseTabSeam.shouldClose`, table-driven over a modified, an unmodified and an unanswered live tab, a dead and a stalled Neovim, and a confirmed close: each row's answer and how many times the `ask` closure runs, which is never for a confirmed close or a Neovim that is not `.alive`.
- `CloseTabAnswer`'s raw values `0`, `1` and `2` against `mod close_tab_answer`, and `3` decoding to `nil`.

#### `CmdlineSeamTests.swift`

**Covers**

- `CmdlineSeam.composedLine`, `.caretPrefix`, and `.bytePrefix`, table-driven over exact `String`s rather than measured text widths, so no CoreText or `FfiCmdline` is involved.
- The prompt-only row exists because of a real bug: a `confirm()` answer line arrives with an empty `firstc` and `text`, and the band must paint the prompt instead of going blank.

**Gotchas**

- `bytePrefix` counts UTF-8 bytes, not characters. The multi-byte rows land on clean boundaries deliberately; a fixture that splits a scalar decodes lossily.

#### `CommandInstallSeamTests.swift`

**Covers** — `CommandInstallSeam` in a fresh directory under `TEST_TMPDIR` standing in for `/usr/local/bin`. Install creates the link, re-points a link to another `Wolf.app`'s binary, and reports this bundle's own link as already installed; it refuses a foreign link and a regular file and leaves both. Uninstall removes Wolf's link and nothing else, its destination included, and leaves a foreign link and a file. In a `0555` directory, install and uninstall each hand one script to the privileged runner, whose bundled path holds a space, `'` and `"`; a failed script reports `failed`; and a missing directory is made by the script before the link.

**Gotchas**

- The runner is a recorder that decodes the AppleScript string literal and runs the command under `/bin/sh` as the test's user, after unlocking the directory, so a real shell checks the quoting.
- The locked-directory cases fail as a premise when run as root, who can write in a `0555` directory.

#### `CommandSeamTests.swift`

**Covers**

- Every discriminant below `wolf_ffi_command_count()` decodes to the case whose id `wolf_ffi_command_kind` maps back to that discriminant. So a core command with no Swift case fails, whether its arm is missing or decodes it to another command's case.
- The count itself and `.max` decode to `nil`.
- Each of `CommandKind.allCases` decodes from the `wolf_ffi_command_kind` of the id its name gives by the [naming rule](../../Sources/WolfKeyMap/README.md#commandseamswift), which catches a moved arm or a moved `command_kind` constant.

**Gotchas**

- The file calls the bridge's free functions, so it reads the linked Rust registry and `command_kind`, and has no hand-typed count or probe to bump when a command is appended. A kind of `255` in a failure means no core id matches the case's name.

#### `CwdTitleSeamTests.swift`

**Covers**

- `CwdTitleSeam.displayTitle(cwd:home:)`: abbreviation of the home prefix to `~`, a cwd outside home returned verbatim, empty and all-whitespace cwd collapsing to `""`, an empty `home` disabling abbreviation, and one trailing slash on `home` normalizing away.

**Gotchas**

- `home` is always injected, never read from the environment, which is what keeps the cases deterministic.
- The prefix-collision case (`/Users/janet/x` against home `/Users/jane`) is the one that pins segment-boundary matching; a naive substring-prefix implementation passes every other case.

#### `DividerDragSeamTests.swift`

**Covers**

- `DividerDragSeam.clampedLeftFraction(...)`: a mid-span pointer passing through as the raw fraction, each side clamping to its minimum grid size plus that side's pixel overhead (columns for a vertical divider, rows for a horizontal one), and a pair too small to hold both minima collapsing to the midpoint instead of an inverted range.

**Gotchas**

- Assertions convert the returned fraction back into pixel extents and compare those against min-cells-plus-overhead, deliberately pinning the observable contract rather than the seam's internal epsilon. Keep new cases in that form.

#### `DividerHitTestTests.swift`

**Covers**

- `DividerHitTest.hit(_:point:tolerance:)`: perpendicular distance to the divider line, rejection of a point that is on the line's axis but past the ends of its span, nearest-wins near a vertical/horizontal intersection, and `nil` for an empty list.

**Gotchas**

- Dividers are hand-built through `PaneTree.Divider`'s memberwise init rather than produced by `PaneTree.dividers(width:height:)`, which pins picking in isolation but means only `orientation` and `lineRect` carry meaning in these fixtures — `pairStart`, `pairSpan`, `before`, `after`, and `fraction` are placeholders. A case that depends on those needs real values.

#### `DrawerFocusSeamTests.swift`

**Covers**

- `DrawerFocusSeam.bottomMostLeaf` (greatest `y + h`, ties breaking to smallest `x` then smallest `PaneId`, `nil` on empty) and `drawerUpTarget` (the MRU editor pane when it is still a live leaf, the bottom-most leaf when it is `nil` or stale).

**Gotchas**

- Rects use a top-left origin, so bottom-most is the largest `y + h`. An AppKit-flipped fixture would invert every expectation here.
- The drawer stays outside `PaneTree` to preserve its parity with wolf-gnome, so there is no tree neighbour to assert against — fixtures are plain `(PaneId, Rect)` lists. The `applyFocus` glue that calls the seam is manual-smoke.

#### `DrawerLayoutTests.swift`

**Covers**

- `DrawerLayout`: the pinned `defaultWeight`, the no-drawer case (editor fills the pane area, `drawerRect` is `nil`), the drawer as a full-width strip sitting directly below the editor, and the invariant that `editorHeight + drawerHeight` tile the pane area exactly.
- The `minPaneHeight` floor on both sides, the cap at the pane area when the floor exceeds it, and the collapse to `(0, 0)` on a non-finite weight, floor or pane-area height or a non-positive pane area.
- `draggedWeight`: the share below the pointer, held at the drawer's and the editor's minimum, `nil` in an area too short for both and on a non-finite input. A dragged share scales with a pane-area resize, and a shorter area clamps it at the editor's floor.
- `restoredWeight`: a share strictly inside `(0, 1)` is kept, and a non-finite, zero, one or out-of-range share gives `defaultWeight`.

**Gotchas**

- Two pane-area heights are fixed deliberately — one divisible by three, one not — because the only thing distinguishing them is the rounding in `drawerHeight`. A new case should state which side it exercises.
- The floor and the non-finite collapse are separate tests because they fail differently: a dropped finite check shows NaN or infinite heights, while a NaN floor is silently dropped by `max`.

#### `EditorInsetTests.swift`

**Covers** — `EditorInset`, the per-pane text-grid inset arithmetic. Pins the padding constant, one exact `gridRect` for a representative pane, the additive invariants tying `gridRect` back to the pane and statusbar dimensions, the clamp edges, and the collapse of `gridRect` and `textLeftInset` to zero on a non-finite input.

**Gotchas** — only `gridRect.w` and `gridRect.h` clamp to a non-negative floor; the `x` / `y` origins are fixed offsets and stay unclamped, and one case asserts that explicitly for a pane shorter than its own statusbar, so a "clamp everything" simplification fails here. New cases should reuse the file's `eps` / `approx` / `assertRectEqual` helpers.

#### `FileOpenSeamTests.swift`

**Covers** — `FileOpenSeam.route`: an activate carrying the frontmost window's active tab, with a window's most recent tab standing in when none is selected; a directory with a live `WOLF_TAB_ID` using that tab as current, and with a stale one the frontmost active tab; a file with a live ID going to that tab whatever its project, and with a stale one to its project. Both stale forms are covered, an unmapped ID and one mapped to a tab in no window. A file in an open subdirectory of a repository made under `TEST_TMPDIR` gets that subdirectory as its project. `choosePane` over a terminal-only layout, a focused editor pane, a zoomed pane and a zoomed drawer, a preview beside a terminal, and an editor already on the file.

**Gotchas** — every live window list is passed out of stacking order and tab ids never equal a tab index, so only the stacking puts the answer right. Routes and placements are compared through `describe`, so no conformance is assumed. The lookups run through wolf-ffi's builder scratch, never the store, so the file needs no `StateDirFence`.

#### `FontSizeSeamTests.swift`

**Covers** — `FontSizeSeam`: the `clamped` / `increased` / `decreased` point-size arithmetic behind the View menu font commands, plus the bound and step constants, with each clamp boundary asserted from just inside and from exactly at the bound.

**Gotchas** — the seam is `Double -> Double`, so even the integral expectations are asserted with an accuracy epsilon. Font-size reset is not part of the seam (the controller restores its own stored launch default), so there is deliberately no case for it.

#### `FrameStatsTests.swift`

**Covers** — `FrameStats`, the frame-time aggregation seam: bucket raw values and labels, env parsing for the enable and interval variables, the truncating integer mean, nearest-rank percentiles, the ring-bounded percentile window against exact unbounded count / sum / max, the wakes-per-keystroke ratio, `reset`, the saturating `delta`, and a byte-exact `format` table.

**Gotchas** — `format` is pinned to a byte-exact expected string, so any change to a label, a column width, or the row ordering means updating that fixture; labels must also stay unique and fit the label column, since the ordering test scans forward and a duplicate would pass silently. The `pane.*` buckets are not a partition — summing them double-counts — and that nesting is a call-site property checked by manual capture, not here. `testSummarizeOfUntouchedStatsIsEmpty` stands in for `FrameMetrics`'s private idle-suppression flag, which is otherwise manual-smoke only.

#### `GlyphStyleTests.swift`

**Covers** — `GlyphStyleResolver.resolve(flags:fg:special:)`: face selection from the bold and italic bits, a straight underline from the underline bit and a wave from the undercurl bit, the wave winning when both are set, strikethrough drawn in `fg`, and, for either underline kind, the color taken from `special` and falling back to `fg` when it is unset.

**Gotchas** — the style-flag bit positions are copied here from `mod flag` in `crates/wolf-ffi/src/lib.rs`, which is the source of truth; a new bit has to be added in both places. `FfiColor` is compared component-wise, since it is not assumed `Equatable`.

#### `HistorySeamTests.swift`

**Covers** — `HistorySeam.rows(displays:indices:currentFlags:)` zipping the three parallel FFI arrays: order preserved verbatim, the shortest array truncating, negative indices dropped, and at most one `isCurrent` with the first winning. Also pins `itemIdentifiers`' locked toolbar order and the identifier / symbol constants.

**Gotchas** — indices are stack slots handed straight back to `history_jump`, so they are never renumbered and index 0 is a real slot rather than a sentinel. The negative-index rule and the one-checkmark rule are asserted independently and deliberately leave their interaction unpinned; do not add a case that fixes it.

#### `KeyCompositionTests.swift`

**Covers** — `KeyComposition.routesThroughComposer(keyCode:ctrl:meta:optionAsAlt:)`, true only for a plain non-named keyCode with no ctrl or meta while option-as-option is active, and `charEvents(for:)`, which emits one modifier-free Char event per Unicode scalar with C0 / DEL filtered. Cross-checks `WolfKeyMap.isNamedKey(keyCode:)` on the named-key cases.

**Gotchas** — only the routing decision is testable here; the Carbon `UCKeyTranslate` composition itself (`KeyComposer`, in the WolfMacOS module) is not, and the composed-scalar delivery to Neovim is covered by the real-nvim `//crates/wolf-ffi:unicode_key` test instead.

#### `KeyMapTests.swift`

**Covers** — `WolfKeyMap.translate(...)` driven by the scalar fields an `NSView.keyDown(_:)` pulls off an `NSEvent`. Pins the Shift contract (a `Char` carries the already-shifted glyph with `shift == false`; only named keys keep a true `shift`), that ctrl / alt / meta combos take the lowercased glyph from `charactersIgnoringModifiers`, and that bare modifiers and unmodified control characters yield nil.

**Gotchas** — the `Kind` discriminants and `kVK_*` codes are local copies that must stay in lockstep with the Rust `FfiKeyEvent` and `wolf-core/src/input.rs`; note that Backspace is `kVK_Delete` and forward-delete is `kVK_ForwardDelete`, which are easy to transpose. `assertKey` compares field by field because the generated `FfiKeyEvent` is not `Equatable`.

#### `LivenessSeamTests.swift`

**Covers** — `LivenessSeam.decision(liveness:autoRestartAttempts:)`: the whole decision table at zero and one attempts; the cap, which refuses a second automatic attempt and switches the overlay to `crashed(retrying: false)`; the drain in every liveness state; that only a dead core with its attempt unspent auto-restarts; that only an alive core renders or persists, whatever the count; and that `NvimLiveness`'s raw values match `wolf-ffi`'s `mod liveness`. Also `LivenessSeam.restoreSteps(for:launchCwd:)`: a tab whose cwd moved from its launch directory is re-rooted there first, one still at it or with an empty cwd is not, and the active file opens last, once, even when the captured files lack it.

It also covers `terminalRestore(splits:drawerOpen:live:)`: live splits once, ascending, dead ones skipped, then `.drawer` last and only when it was open.

**Gotchas** — the cases list the liveness states by hand, so a new `NvimLiveness` case must be added here deliberately. The overlay painting ahead of the automatic respawn is not observable headlessly, and is manual-smoke; [`TabCoreTests`](../WolfMacOSTests/README.md#tabcoretestsswift) drives the rest of `TabCore.onWake` and the respawn's reopen against a real Neovim.

#### `OpenFolderSeamTests.swift`

**Covers** — `OpenFolderSeam.step`: a tab on the directory focused by id, in a background tab of a back window and with no current tab; of two windows whose selected tab is on it, the frontmost by stacking; of two background tabs on it, the more recent. With none on it, an empty current tab fills, and a current tab with a directory, or no current tab, opens a new window. `canonicalDirectory` resolving a symlink, keeping `/private/tmp`, and returning a missing path as given. `fillFrame` applying an on-screen stored frame to a lone tab only. `liveDirectory` answering the launch directory for a folder tab with no reported cwd, the reported cwd once there is one, and `""` without a folder.

`sidebarVisible` taking the captured value with no stored one, a stored value winning over a captured one, and showing with neither.

**Gotchas** — the live windows are passed out of stacking order, and tab ids never equal a tab index, so only the stacking puts the answer right and an index answer names no tab. The lookup runs through wolf-ffi's builder scratch, never the store, so the file needs no `StateDirFence`. Capturing the origin's sidebar in `makeNewTab(from:)`, carrying it through a fill and applying it in `build()` are manual-smoke.

#### `OtherPaneSeamTests.swift`

**Covers** — `OtherPaneSeam.target(active:prefer:tree:width:height:)` over hand-built `PaneTree`s: a single leaf splits on both sides, the preferred-side geometric neighbor wins when it resolves, a missing neighbor falls back to the DFS-adjacent leaf with wrap (edge panes wrap; a vertical stack with no lateral neighbor still finds the other pane), a 2×2 grid resolves the cross-axis-overlap neighbor rather than the diagonal, and a non-leaf active pane — the drawer case, a fresh `PaneId` — yields `nil`.

**Gotchas** — fixtures reuse `PaneTreeTests`' vocabulary (explicit pane ids, the same non-square 100×40 bounds) so width and height math stay distinguishable; the AppKit glue that maps a `Target` to a window handle (`PaneContainerView.otherPaneTarget`) is covered by [`OtherPaneFlowTests.swift`](../WolfMacOSTests/README.md#otherpaneflowtestsswift), and the nvim-side bind by the real-nvim `//crates/wolf-ffi:other_pane` test. wolf-gnome's [`tests/other_pane_seam.rs`](../../../wolf-gnome/tests/README.md#other_pane_seamrs) mirrors these cases one for one, so a case added here belongs there too.

#### `PaletteSeamTests.swift`

**Covers** — `PaletteSeam.isPaletteTrigger(charactersIgnoringModifiers:command:)`, the case-insensitive Command+P chord, and `PaletteSeam.PaletteRowKind(ffi:)`, which decodes the FFI row-kind discriminant and must stay in lockstep with wolf-ffi's `mod palette_row_kind`.

**Gotchas** — `isPaletteTrigger` is dormant: Command+P is a menu key-equivalent that preempts `keyDown`, so nothing in the app calls it. The predicate and its test exist for symmetry with `PickerSeam`'s Command+O, and the wrong-letter case is there specifically to catch confusing the two chords.

#### `PaneGeometryTests.swift`

**Covers** — `PaneGeometry`: `cols` / `rows` derived from the cell size with a one-cell floor, `cellAt` mapping and clamping (including subtracting a non-zero pane origin), and the `maxCols` cap, which narrows and horizontally centers `gridRect` while leaving rows untouched.

**Gotchas** — the fixture cell is deliberately non-square so column math and row math cannot be mistaken for each other, and the `maxCols` fixture is a copy of `PaneContainerView`'s hardcoded cap that has to be kept in step with it. `cellAt` clamps rather than returning nil, so margin and out-of-bounds points land on the nearest edge cell.

#### `PaneLayoutCodecTests.swift`

**Covers** — the `PaneLayoutCodec` / `SavedPaneNode` bridge: `encode` (leaf ids to buffer paths, an unmapped leaf to the empty path, preview and terminal marking, and the zoom mark on the zoomed leaf alone, none for the drawer's id), `zoomedLeafIndex` as the depth-first index of the first marked leaf, `encode` putting each view on its leaf, the `postOrderTokens` / `decodeTokens` round-trip over leaf, two-child, n-ary and perpendicular-nested trees, a zoomed leaf and leaf views, `isEmptyLeaf` whatever a leaf's view, and `PaneTree.rebuilt(from:firstLeafId:)`.

**Gotchas** — a preview leaf's `path` is its source Markdown file, and `isEmptyLeaf` is false for an empty-path preview or terminal leaf because the leaf's kind has to survive persistence.

#### `PaneModeSeamTests.swift`

**Covers**

- `PaneModeSeam.mode(activeWin:previewWins:)`: an active window in `previewWins` is preview mode; one absent from it is edit mode; `activeWin == 0` is edit mode even with previews live elsewhere; an empty set is edit mode; and a preview in a different pane leaves the active pane in edit mode, because the decision keys on the active pane's own window.

**Gotchas**

- Scalar inputs only. The `activePaneIsPreview` glue in `PaneContainerView` and the picker and open-dialog routing that consume it are manual-smoke; the nvim-side behavior behind each route is covered by the real-nvim `//crates/wolf-ffi:preview` and `:edit` tests.

#### `PaneOcclusionTests.swift`

**Covers**

`PaneOcclusion.isFullyOccluded(gridRect:by:)` — the eight conditions that must all hold before the painter may skip a pane's grid draw and its `read_frame_for_grid` FFI call because a preview web view covers it. Fixtures are built from named geometry constants (a non-square rect at a non-zero origin, plus `overhang` / `shortfall` / `hairGap`) so an `x`/`y` or `w`/`h` confusion fails; new cases should reuse those rather than introduce literals.

**Gotchas**

- Containment tolerance is exactly `0.0`, and `testOccluderShortByAHairOnMaxXEdge` exists to pin it: an epsilon would leave the grid unpainted mid-live-resize instead of repainting the moment geometry drifts ([why](../../../../notes/crates/wolf-macos/Sources/WolfKeyMap/PaneOcclusion.swift.md#why-the-tolerance-is-zero)).
- Every flag case uses a frame that fully contains the grid rect, so a `false` result can only be attributed to the flag under test. The control assertion at the end of `testContainingOccluderWithASingleDisqualifyingFlagPaints` is what proves that.

#### `PaneTreeTests.swift`

**Covers**

`PaneTree` topology and geometry: construction, split (a same-orientation split inserts a flat sibling after the target; a perpendicular one nests), remove with collapse and same-orientation merge, `neighbor` in all four directions, stable DFS ordering of `leaves()` and `paneRects()`, the `Orientation(ffi:)` / `FocusDir(ffi:)` discriminant table shared with `wolf-ffi`, and `splitRootLeft`, which puts the new pane first: beside a lone leaf, around a horizontal root, and flat in a vertical root at equal weights. Weight bookkeeping and the divider surface belong in `PaneTreeWeightsTests.swift`, not here.

**Gotchas**

- The suite, `splitRootLeft`'s macOS-only cases aside, is a 1:1 port of the tests in `crates/wolf-gnome/src/layout.rs` — same pane ids, same 100x40 bounds, same helper names. Keep new cases in that vocabulary so the two suites stay diffable.
- A split re-equalizes the row, so unequal weights cannot be produced by splitting. A case needing an unequal precondition builds it with a `setPairFraction` drag, as `testRemoveProportionallyRenormalizesRow` does.

#### `PaneTreeWeightsTests.swift`

**Covers**

The macOS-only weight layer on top of `PaneTree`'s ported topology: `setPairFraction(path:boundary:leftFraction:)` (moves weight between only the two adjacent children, clamps at both extremes so neither pane collapses, leaves a perpendicular nesting alone, no-ops on an invalid path or boundary) and `dividers(width:height:)` (one entry per interior boundary, with orientation, `lineRect`, `pairStart` / `pairSpan`, `before` / `after` and `fraction`).

A divider-span property runs over six tree configurations, flat and nested, each at two bounds, one of them non-integral: each divider's `pairSpan` is the summed extent `paneRects` gives its two children, its `pairStart` is the first child's start, and two children of equal weight get equal extents. Each shape first asserts its divider count, so a loop over no dividers cannot pass.

It also pins the two policies that pull in opposite directions: a same-orientation split re-equalizes the whole row, while a remove renormalizes survivors proportionally so dragged relative sizes survive.

**Gotchas**

- A divider's `lineRect` is zero-thickness on its own axis (zero-width for a vertical divider, zero-height for a horizontal one); the pair extent is carried by `pairStart` / `pairSpan`, so assert on those.
- Since splits re-equalize, any unequal starting weights in a new case must come from a `setPairFraction` call.
- The divider-span expectations come from `paneRects`, a separate recursion, and never from the formula `collectDividers` uses. wolf-gnome's divider round trip stayed green while both of its functions shared one wrong denominator, so agreement between two functions is not evidence that the quantity is right.

#### `PaneZoomTests.swift`

**Covers** — every `PaneZoom` rule, one decision per test: a toggle zooming the active pane, the drawer included, and unzooming when zoomed; a lone pane staying unzoomed; a split, a drawer open and a file opened from outside Wolf unzooming; only the zoomed pane's close unzooming; the frozen dividers and drawer edge; Toggle Terminal unzooming unless the drawer is zoomed, with the drawer closed, open and hidden, or zoomed; the other-pane target; a focus move to another pane unzooming, and one with no target keeping the zoom; a restore zooming only a restored pane with something to hide; and `visibleRects` over two pane areas, unzoomed, and with a zoomed id that is gone.

The focus cases compose `focusOrigin`, `DrawerFocusSeam.focusTarget` and `.focusMove` as the container does, over a plus-shaped tree above a drawer: a target in each direction, the down-into-drawer and drawer-up bridges, and moves with no target from an edge pane and from the drawer.

**Gotchas** — `visibleRects` results are compared as their id and rect arrays apart, since a tuple is not `Equatable`. The container's glue is [`ZoomPaneTests.swift`](../WolfMacOSTests/README.md#zoompanetestsswift)'s.

#### `PickerPanelSeamTests.swift`

**Covers**

`PickerPanelSeam.frame(...)`, the arithmetic that places the floating picker top-center over its parent window's content, expressed in content space with a top-left origin. Pins that only the sizes clamp — `w` to the content width, `h` to the content remaining below the margin — while `x` centers with a floor at zero and `y` is the fixed `topMargin` echoed straight through, along with the exact-fit boundary and the never-negative sweep.

**Gotchas**

- `y` stays at `topMargin` even when the content is shorter than the margin; only `h` collapses to zero in that case. A case that "fixes" this by clamping `y` would break the shared convention with `EditorInset`.

#### `PickerRefreshCoalescerTests.swift`

**Covers**

`PickerRefreshCoalescer`: a burst of `request()` calls arms exactly one trailing fire, the fire clears the scheduled flag so a later wake reschedules and runs again (the final complete snapshot is never dropped), and `refreshInterval` stays inside the ~30–60fps band.

**Gotchas**

- No timer or run loop is involved. The injected `schedule` closure captures the pending work instead of arming anything, so a new case drives the "timer fired" edge by invoking the captured closure by hand.

#### `PickerSeamTests.swift`

**Covers**

The three pure file-picker seams, each as a table of cases: `isPickerTrigger` (the chord predicate), `nextSelection` (clamped list navigation with no wrap, `nil` on an empty list), and `restoredIndex` (selection restore across streaming result batches). Add a row to the relevant table rather than a new test method.

**Gotchas**

- `isPickerTrigger` matches Command+O, the platform convention for "open". Both front-ends agree on the letter; they differ only in modifier, since wolf-gnome must use Ctrl+Shift. A case asserts that Command+"p" is false, pinning the letter against drift.
- `nextSelection` and `restoredIndex` are exact ports of `crates/wolf-gnome/src/picker.rs` and are meant to stay case-for-case in step with it.

#### `PreviewCopySeamTests.swift`

**Covers**

- `PreviewCopySeam.decodeSelectionMessage` as a table: copyable text, whitespace preserved verbatim, the empty and whitespace-only clears, and the four malformed shapes (wrong value type, missing key, non-dictionary, `nil`) that must leave the cache alone.
- The `copySource` matrix and `Selection.isCopyable`, including that a copyable preview selection beats visual mode while a non-copyable one does not mask it, plus a sweep asserting `isCopyEnabled(…) == (copySource(…) != .none)` over the whole matrix.
- The terminal source: a terminal selection beats visual mode, an empty one copies nothing even in visual mode, and `nil` keeps the editor rules.
- The emitted JavaScript: the handler it posts to, the `t` key the decoder requires, the `selectionchange` / capture-phase `mouseup` / `keyup` listeners, the rAF throttle, the collapsed early-out, the `try` / `catch` wrapper, the document-start push, and a custom handler name.

**Gotchas**

- Scalar and string inputs only. A live selection, the `NSPasteboard` write and a real ⌘C cannot be automated and stay manual-smoke.
- The handler name is asserted to differ from `PreviewSeam.clickFocusHandlerName` and `PreviewScrollSeam.stateHandlerName`, because all three share one `WKUserContentController` and a duplicate silently replaces a handler.
- Assertions on the generated source pin the argument text, not just a substring: `contains("true")` alone is satisfied by the script's own `pending = true`.

#### `PreviewLinkSeamTests.swift`

**Covers**

`PreviewLinkSeam.classify(url:sourcePath:)` across every branch — a non-`file` scheme goes to the browser, a same-file fragment scrolls, and a cross-file link previews with or without its fragment — plus the detail that a same-file link with no fragment previews the file rather than scrolling. Path comparison runs through `standardizedFileURL`, so `/a/./x.md` and `/a/x.md` are the same file. It also pins that `scrollIntoViewJS(fragmentId:)` JSON-escapes the id before interpolating it.

#### `PreviewScrollSeamTests.swift`

**Covers**

- `PreviewScrollSeam`'s anchor arithmetic (`anchorColumn`, `anchorIds` and their dedup at column zero), the edge-threshold band including its inclusive boundaries and the short-viewport cap, `winsNeedingScroll`, `splitDocument`'s first-open / last-close scan and the shapes it refuses, and the ordered rules of `captureDecision`, `updateStrategy` and `loadCommitOutcome`.
- The synthesized JavaScript: that each tuning constant's rendered value appears in the generated source, and that `inPlaceUpdateJS`'s free identifiers are exactly `inPlaceUpdateArgumentNames`.
- The saved scroll: `scrollFraction`'s clamps, `scrollFractionJS`'s argument and guarded re-applies, the state script's posted `m`, and `__wolfScrollFraction` scrolling through `moveTo`.
- The state script's three `__wolfUserScrolled = false` sites, the document-start one and one inside each of `__wolfRestore` and `__wolfScrollFraction`, and none in `__wolfUpdate`'s region, which must keep a user's scroll.

**Gotchas**

- No AppKit, no `WKWebView`, no Neovim. The saved-scroll tests run the generated script in a JavaScriptCore `JSContext` over a stub `window` and `document`; the rest match strings. The on-screen scrolling and the `PaneContainerView` wiring are compile-and-manual-smoke only.
- `markerColumnStride` is asserted equal to the literal `100` that `wolf_core::markdown::MARKER_COLUMN_STRIDE` also carries. Neither side reads the other, so this catches Swift-side drift only; a Rust-side change fails nothing here.

#### `PreviewSeamTests.swift`

**Covers**

The `PreviewSeam` reload gate plus the click-to-focus surface. `winsNeedingReload(current:loaded:)` is the per-preview-window reload gate, covered for first bind, source change, tick advance, an unchanged no-op, independent windows, and windows dropped from `current`; the click-to-focus cases pin the handler name and that the generated script registers a capture-phase `mousedown` posting to it.

**Gotchas**

- The gate keys on `(sourceBufnr, sourceTick)` rather than the tick alone because two freshly opened files can share a tick; `testSourceBufnrChangedSameTickNeedsReload` is the reused-preview-pane regression that forced it.
- Clearing `loaded` to `[:]` is the mechanism the appearance re-pull relies on to force every preview to re-render, so `testEmptyLoadedReloadsEveryCurrentWin` is load-bearing.
- The result order is dictionary iteration order and is not part of the contract — compare through `Set<Int64>`, never array equality.

#### `PreviewWidthSeamTests.swift`

**Covers**

`PreviewWidthSeam`: a capped style's content box is `PaneGeometry`'s capped grid rect, lone or split, either side of the cap; a full-width one pads alone; `styledDocument` styles `<html>` alone, leaving the head byte-identical; `placement` insets only the edges bordering a divider.

**Gotchas** — no page loads under `bazel test`, so the box is `contentBox`'s CSS model.

#### `RestoreSeamTests.swift`

**Covers**

`RestoreSeam.plan(windows:home:isDirectory:)`: tabs on one directory, in one window or across windows, each plan a tab of their own at that directory; an empty-state or since-deleted tab launches at `home` with no folder; and every tab keeps its `(groupIndex, positionInGroup, cwd, sidebarVisible)` placement plus its `layout`, verbatim. `selectedPosition` selects the saved active position when it restored, else the first restored one, and nothing when none did.

**Gotchas**

- `isDirectory` is injected and the tests pass a set lookup; that is what keeps the seam free of `FileManager`. A new case must list its real directories in that set, including `home`.
- A since-deleted directory plans at `home` but its `PlannedTab.cwd` retains the original saved string — `launchCwd` and the retained field differ on purpose.

#### `ScrollAccumulatorTests.swift`

**Covers**

`ScrollAccumulator.consume(deltaY:cellHeight:)`: sub-cell deltas accumulate rather than round away, the signed remainder carries between calls, a direction change crosses back through the remainder to yield a negative step, and a non-finite `deltaY` or a non-finite or non-positive `cellHeight` returns zero with the carry untouched. It also pins the overflowed carry zeroed, the ±256 saturation in O(1), and the carry dropped by a clamped call.

**Gotchas**

- `testNaNDeltaDoesNotPoisonLaterScrolling` reproduces the bug a user sees, but removing the delta guard or the remainder guard alone leaves it green, because each covers for the other. The single-guard falsifiers are the cases beside it.
- A hang in `testEnormousDeltaSaturatesAt256` means the step count is computed by a loop: one `1e300` delta would iterate about 1e300 times.

#### `ScrollbarGeometryTests.swift`

**Covers**

- `ScrollbarGeometry`'s projection at the top and the middle of a buffer and in a right-hand split, the thumb's floor and end clamp for a tiny viewport at the buffer's end, and the thumb clamped to its track in a pane shorter than the floor.
- That the track covers no glyph: it lies between the grid's right edge and the pane's, for two literal panes and across a sweep of pane widths built with `EditorInset`, after asserting that `inset + thickness` fits in `EditorInset.padding`.
- A table of inputs that must give `nil`: an empty buffer, nothing visible, a malformed viewport with `botline < topline`, a buffer that fits, a track 0 tall, a pane too narrow for the bar, and a non-finite rect.

**Gotchas**

- The base cases use literal rects rather than ones built with `EditorInset`, so a bug in another seam cannot move the inputs. Only the width sweep goes through `EditorInset`.
- Dropping the widen-before-subtract makes the `botline < topline` row trap, which crashes the test binary rather than failing one test.

#### `SearchBudgetSeamTests.swift`

**Covers**: `SearchBudgetSeam.charBudget` — the floor-then-multiply arithmetic over exact and fractional divisions, the `lines` factor at values other than its default of 2, and the degenerate guard where a zero or negative `charAdvance` still yields a budget of at least `lines` instead of 0 or a divide-by-zero. New rows go in the private `BudgetCase` table with the expected count worked out longhand.

#### `SearchHighlightSeamTests.swift`

**Covers**: `SearchHighlightSeam.spans` — that the result partitions the whole string into ordered, contiguous, non-overlapping, gap-filling spans with `bold` set exactly on the match ranges, and that Rust byte offsets land on the right UTF-16 offsets (an accented BMP scalar is one unit, an emoji is a surrogate pair worth two).

**Gotchas**: `assertPartition` checks the partition property from a text plus a set of expected-bold UTF-16 indices, which is all a new case needs. It deliberately does not pin the span _count_, so an implementation that merges adjacent bold ranges and one that keeps them separate both pass; only the full-cover and empty-range cases assert a count.

#### `SearchToggleSeamTests.swift`

**Covers**: the three seeds for the sidebar search panel's toggle buttons — `initialCaseSensitive` is the inverse of nvim's `:ignorecase`, `defaultUseRegex` is on, and `defaultAllFiles` is off (Markdown-only).

#### `SessionSeamTests.swift`

**Covers** — the [`SessionSeam`](../../Sources/WolfKeyMap/Persistence/README.md#sessionseamswift) write-side decisions: the three close answers; `terminate`'s order; that a walk with no live view or no window commits nothing; `gatherTab` resolving file, preview, terminal and unnamed leaves with their weights, a lone terminal pane persisting, an empty-state lone pane persisting no layout, the zoom of a leaf or of the drawer, the focus, drawer, views and sidebar, only the sidebar for an empty-state view, and refusal on an unreported or missing leaf or a folder view's empty cwd; `contribution` keeping or replacing the cache, never gathering behind a shut gate; both `mayGather` gates; and `orphanedSlots` in saved order.

Of `windowState`: live windows in stacking order, each keeping its contributing tabs with their recency, an active tab that contributes nothing falling back to the most recently focused one, a window with none dropped, and a non-minimized orphan ahead of a minimized live window.

Of `CloseBurst`: a tab group closed in one turn keeps the tree read once, at its first close, a tab closed alone stays dropped once its burst's end has run, and a terminating close reads, commits and schedules nothing.

**Gotchas** — the seed and live fixtures differ in every field, so a surviving cache cannot pass on a live tab by coincidence. The burst tests run each end closure only when a test says the turn is over. The `WolfMacOS` glue that feeds these decisions — `TabCore.onWake`, `teardown`, `AppDelegate.closeBurst`, the live filter in `gatherTree` and `leafContents()` — is compile-verified and manual-smoke.

#### `ShortcutSeamTests.swift`

**Covers**: `ShortcutSeam.isNewWindowTrigger` as a table — Command plus `n` or `N` is a trigger (Command+Shift delivers the uppercase glyph in `charactersIgnoringModifiers`, so the match is case-insensitive), while a missing Command, the wrong letter, and an empty string are not.

**Gotchas**: nothing in the live app calls this seam — New Window is a ⇧⌘N menu item, and menu key equivalents preempt `keyDown` — so this test is the only thing exercising it. The wrong-letter row uses `o` on purpose, guarding against collision with the Command+O picker chord.

#### `SidebarMenuSeamTests.swift`

**Covers**: `SidebarMenuSeam.isChecked` across the cross product of `sidebarVisible` and `current` (`.tree` / `.search` / `nil`) against both menu items: only the active panel's entry is checked, a hidden sidebar checks nothing whatever `current` says, and a `nil` current checks nothing.

#### `SidebarRowStyleTests.swift`

**Covers**: `SidebarRowStyle.labelColor` across the cross product of `isCurrent` and `isEmphasized`: the current buffer is accented and every other row plain, and an emphasized selection overrides both. Plus `markedFile`: a preview source wins over the edited buffer, and a nil or empty one falls back to it.

#### `SidebarToolbarSeamTests.swift`

**Covers**: `SidebarToolbarSeam`'s selection across the cross product of `sidebarVisible` and `current` (`.tree` / `.search` / `nil`), the visible panel's segment while shown and none while hidden. The click rule: clicking the selected panel hides, clicking the other switches, and clicking either while hidden shows it. Also the segment order with `nil` for an out-of-range index, the symbols, the exact tooltips, and an identifier distinct from Back's and Forward's.

#### `StackingOrderTests.swift`

**Covers**: [`StackingOrder`](../../Sources/WolfKeyMap/Persistence/README.md#stackingorderswift) — a focused window moving to the front; a minimized window ordered behind one ranked below it, and taking its rank back when deminimized; the seed putting each window's active tab first, in seed order rather than input order, with a minimized seed window marked; `recency` listing focused tabs first and unfocused ones after; and a removed tab leaving the list.

#### `StateSeamTests.swift`

**Covers**: three tables and the [§7](../../../../specs/application-state.md#7-new-windows-and-tabs) cases. `normalFrame` keeps the previous normal frame while zoomed or full screen, and is nil with none. `restoredWindowFrame` accepts a frame intersecting any screen's visible frame (second display, partly past an edge) and returns nil for non-positive width or height (the unset sentinel), a fully offscreen frame, and an empty screen list. `launchDecision` returns `.folder` only for a restored path the injected `isDirectory` closure accepts, and `.emptyState(nvimCwd: home)` for empty, deleted, plain-file, and missing paths.

`newWindowFrame` applies a stored frame on a screen, and otherwise cascades at the active window's normal size, never a zoomed or full-screen one, from the top-left of its live frame; with no active window it answers `.system`.

**Gotchas**: `isDirectory` is a set lookup, so add a path to the row's `directories` set to make it a directory. Every `launchDecision` row also asserts the result is not the process working directory — a regression guard against polluting the recent-dirs MRU — so keep that when adding rows.

#### `StatusbarLayoutTests.swift`

**Covers**: `StatusbarLayout`'s vertical arithmetic. One test pins exact values for representative inputs at the 1.25 line factor; the rest assert structural invariants (positive heights, `primaryLineTop == verticalPadding`, the additive `secondaryLineTop`, a height tall enough for both lines) plus the zero-padding and 1pt-font edges, and the collapse of all five fields to zero on a non-finite or negative input.

**Gotchas**: `assertInvariants` is deliberately factor-independent, so a change to the line factor should fail only the exact-value assertions and leave the structural ones meaningful. Derive new expectations from `expectedLineHeight` rather than fresh literals.

#### `StatusbarTextSpanTests.swift`

**Covers**: `StatusbarTextSpan`'s horizontal arithmetic for both `PaneContentKind`s — left at `gridLeft` plus the clamped `paintOffsetX`, width the rest of the grid — across narrow, wide and exactly-at-the-cap panes, an absolute `gridLeft` for a right-hand split, and the degenerate inputs (zero or negative grid width, offset past the right edge, negative offset), with a universal invariant that the width stays non-negative and the span stays inside the grid.

**Gotchas**: both kinds produce identical spans and a test asserts that directly; the enum exists for the call sites, not for divergent math. A sweep across the cap threshold checks the editor branch against a longhand copy of the formula, so dropping `paintOffsetX` there — which would un-center every editor pane wider than the cap — fails loudly. Derive offsets for new cases from `expectedPaintOffsetX` rather than inventing numbers.

#### `StatusbarTextTests.swift`

**Covers**: `StatusbarText` against the rows of wolf-gnome's `statusbar_text_table` in `crates/wolf-gnome/src/statusbar_layout.rs`, comparing both packed colours and the bold flag exactly. A changed alpha, a blend toward black, ties rounded to even, or a weight that stops following `active` each fails a row.

**Decisions**: the rows are a copy. wolf-gnome's are literals in a `#[cfg(test)]` block only Cargo on Linux builds, and this target runs only under Bazel on macOS, with no data. Sharing a file would need a parser in each suite and a root-package export of a wolf-gnome path, to guard a table that changes only when the rule does.

**Gotchas**: the two tables change together. The active white-on-black secondary is exactly 178.5, which pins half-away-from-zero rounding, and the grey-background rows tell a blend toward the background from one toward black.

#### `TabFocusSeamTests.swift`

**Covers** — `TabFocusSeam`: a switch reports the previous tab's loss, then the next tab's gain; activating and resigning report one edge each; an unchanged tab, `nil` included, reports nothing; and an inactive app focuses no tab whatever its main window.

#### `TerminalCellStyleTests.swift`

**Covers** — `TerminalCellStyle.resolve`: set and unset colours, inverse, selection and both together, invisible text and spacer cells, faint alpha, each face, each underline kind, decorations in the resolved foreground, and blink ignored. Also `cursorColors` with the cursor colour set and unset, `cursorSpan`, and `cursorShape` focused and unfocused for each shape and an unknown value.

**Gotchas** — the `Flag`, `Underline`, `Width` and `TerminalCursorShape` values are asserted against literals copied from the `terminal_*` modules in `crates/wolf-ffi/src/lib.rs`, which is the source of truth; a new value has to be added in both places.

#### `TerminalDamageTests.swift`

**Covers** — `TerminalDamage`: nothing painted repaints every row, only newer rows repaint, an equal version repaints none, a changed or absent key forgets the painted version, and `cursorRows` for a moved, reshaped, unchanged, hidden or appearing cursor.

#### `TerminalGeometryTests.swift`

**Covers** — `TerminalGeometry.size` at scale 1 and 2, the 1-pixel floor and the count clamp; `pointerPixels` landing inside a column's pixels at scale 2 and clamping before the origin; and `sizer`'s preference of the active pane, then the previous sizer, then the lowest id.

#### `TerminalInputSeamTests.swift`

**Covers** — `TerminalInputSeam`: the `routesThroughInputContext` table over named keys, Ctrl, Cmd, option-as-alt and marked text; `committedText` for one ASCII scalar, other text, control scalars and empty text; and `focusReports` for no change, a gain, a move and a loss.

#### `TitlebarBackgroundTests.swift`

**Covers** — `TitlebarBackground(titlebar:normal:)`: a set `WolfTitlebar` beating a set or unset `Normal`, `Normal` used when `WolfTitlebar` is unset, and `.system` when neither is set.

**Gotchas** — every unset colour carries a non-zero `rgb` that no row expects, so code reading `rgb` without checking `set` fails rather than passing by coincidence.

#### `TreeChildrenMemoTests.swift`

**Covers**: `TreeChildrenMemo` — repeated lookups of one directory project exactly once, distinct directories project once each, `invalidate()` forces a recompute, and memoized output equals calling the projection directly.

**Gotchas**: the injected `project` closure bumps a counter and the assertions are on the exact count. That count is the point of the seam (`NSOutlineView` asks for one directory's children in a per-child storm), so a new case should assert a projection count, not just the returned array.

#### `TreeRefreshGateTests.swift`

**Covers**: both gates. Visibility — `requestRefresh` defers while hidden, the first `setVisible(true)` with deferred work catches up once and a second returns false, and a request while already visible proceeds. Version — `shouldReload` fires only when the version differs from the last one recorded, and `resetReloadTracking` clears that memory.

**Gotchas**: one test pins the interaction of the two: requests made while hidden must not advance reload tracking, so the version still reloads after the catch-up. That is what stops a hidden sidebar from silently consuming a snapshot it never rendered.

#### `WindowCloseSeamTests.swift`

**Covers**

- `WindowCloseSeam.tabUnsaved`, `closeWindow` and `quit`, table-driven over the rows of wolf-gnome's [`tab_close.rs`](../../../wolf-gnome/tests/README.md#tab_closers) but the confirmed one: each answer, how many times a tab is asked, and which tabs and windows are pulled, none after the first `.unsaved`.
- `UnsavedAnswer`'s raw values `0`, `1` and `2` against `mod unsaved_answer`, and `3` decoding to `nil`.
- `CloseScopeSeam`, over ends the test runs by hand: one window of a two-window group, asking twice, decides `.tab` once and only at the end; both windows, in either order, decide `.window` in the group's order; two groups in one batch decide apart; and a request after an end schedules a batch of its own.

#### `WindowStateRoundTripTests.swift`

**Covers**: the macOS save and restore of [application-state.md](../../../../specs/application-state.md) §4 and §5 over a real `wolf.sqlite`, through `SessionSeam.windowState`, `WindowStateCodec` and the bridge, with no window or Neovim. A quit is the terminate path's calls, and a relaunch the launch's pure steps followed by another quit. Two windows with several tabs come back in stacking order with their frames, active tabs and zoom, an empty tab without its layout; a minimized window comes back minimized and behind; and the project states of a directory open in two windows follow §4's rule, rule 2 by recency rather than tab order.

Every per-tab extra survives a quit and a relaunch: a focus on a pane or the drawer, a sidebar's mode, query and toggles, an open drawer's share and zoom, an edit pane's cursor and top line, and a preview's scroll; an empty tab keeps only its sidebar.

**Gotchas**: a private once-per-process fence points `WOLF_STATE_DIR` at a fresh directory before the process-wide store first opens, so every test calls it first, and a new test that touches the store belongs in this file. The store's rows outlive a test, so each test names its directories with a fresh `UUID()`. Every live window list is passed out of stacking order, so only the stacking can put it right.
