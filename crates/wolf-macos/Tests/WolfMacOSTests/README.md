# wolf-macos/Tests/WolfMacOSTests

XCTest coverage of what [`WolfMacOS`](../../Sources/WolfMacOS/README.md) views draw and do, in windows that are never shown.

```sh
bazel test //crates/wolf-macos:WolfMacOSTests
```

## What the tests cover

Each file's header comment and its tests' doc comments say what it covers. Together they cover:

- **Rendering:** the offscreen renderer; panes' cells, cursor and colours; the statusbar and the titlebar; the symbols font cascade, the characters drawn in place of the font and the strikethrough.
- **Panes:** the layout commands, Toggle Edit in Place, a divider drag and a click reaching core's layout, a pane drag and the presses that arm none, the pane area, the terminal drawer and terminal panes.
- **Scrollbars:** a thumb drag and a track press, which reach Neovim and the session as no mouse event, an overlay bar under the pointer, and a wake that changes only a window's rows repainting its pane.
- **Previews:** a preview web view's layout, background, [trust](../../../../specs/preview-trust.md) rules, image scheme handler and place below the overlays, the keys and the pager they run, a link, a drag's selection and the hit test over a clicked preview, the menus' key equivalents over it, and the typing path.
- **The preview's page:** the [stylesheet's rules](../../../../specs/markdown-stylesheet.md#tests), what they cost a body's [swap](../../../../specs/markdown-stylesheet.md#selector-cost), the [parts](../../../../specs/markdown-stylesheet.md#parts) a body stands in, and the [active range](../../../../specs/edit-in-place-page.md#active-range)'s page logic in its loaded page, what its calls cost and its cell's probe.
- **A page's waits:** what a wait reports of a page that does not finish loading and of a script that does not settle within its bound, and the website data store a page's web view is built on.
- **Preview themes:** a page's reload by a theme command; its theme label, which a long file name gives way to, and the label's menu; and Manuscript on the editor's cells.
- **The edit-in-place page:** its text, colours, theme, width, coming and going, grid, scrolling, command gates and clicks; and its frames: the slot, a retarget, edits and reloads, a selection, completion, the search matches, a search line's landing range, a `:` line shown whole, a substitute previewed in the active range's rows, and its view against Vim's scroll commands.
- **Tabs and windows:** tab cores' lives, a tab on a session server or of another version, tab and window IDs, closing, new-window placement and the menus' items.
- **State and opening:** the launch restore, Open Folder's read, the viewport capture, and requests from the real `wolf`.
- **The sidebar and overlays:** the toolbar control, file tree and search rows; the overlay list; and the pickers.
- **Input and toasts:** text inserted with no keystroke, the toasts, and the empty state.

What the code does that no test here observes is in [What is still unproven](../../../../notes/crates/wolf-macos/Tests/WolfMacOSTests/what-is-still-unproven.md). Add to it when a test leaves a gap.

## What renders under `bazel test`

The macOS worker has no GUI session and no screen, so XCUITest is unavailable. AppKit still works offscreen: a window that is never ordered front lays out its views, and `cacheDisplay(in:to:)` renders their glyphs with no window server.

AppKit routes no event there, though. Such a window has no window number, so `NSApp.sendEvent(_:)` delivers no event a test makes, and the window's own `sendEvent(_:)` hands a key event to its first responder but drops a mouse event. A test therefore types through the window's `sendEvent(_:)`, and calls its menu, toolbar and mouse paths directly: a responder's or the main menu's `performKeyEquivalent(with:)`, a toolbar control's action or a view's mouse handler itself.

Offscreen differs from a shown window where the tests have met it:

- **No screen.** `NSScreen.screens` is empty, so `cascadeTopLeft(from:)` squeezes a window to 1 pt wide with its top-left at (0, 0) and answers (29, −29). `setFrame(_:display:)` and `setFrameTopLeftPoint(_:)` keep what they are given.
- **No key window.** AppKit makes no window key, so a window reports key only through `OffscreenWindow.reportsKey`, and a table never emphasizes its selection by itself.
- **A capture draws the whole view, whatever was invalidated, and a layer-backed view's own `needsDisplay` stays true** in a window never ordered front, so a test reads invalidation through its layer's `needsDisplay()`.
- **A change reaches a capture only after `displayIfNeeded()`**, which `OffscreenRenderer` runs before every capture.
- **A page loads, but no window shows it.** Under the worker's `seatbelt-webkit` profile, a page's `WKWebView` loads it and runs a test's script, and no input reaches it from the window server. There `scrollTo` fires no `scroll` event and no animation frame runs, so a test that needs the event dispatches it, and holds too if the engine's own, which comes [outside a worker](EditInPlaceScrollTests.swift), came first. A test hovers an element with a `leftMouseDragged` at it through `mouseDragged(with:)`, as a synthetic `mouseMoved` never reaches the page.
- **No write in the per-user temporary directory.** `FileManager.default.temporaryDirectory` resolves to `/var/folders/…/T` on the worker, and its Seatbelt profile denies the test a write there.

## Fixtures

A helper file holds no `XCTestCase` subclass and asserts nothing, though one fails the calling test when it cannot stage what the test needs. Each helper file's header comment says what it gives a test, and `TerminalPaneFixture`, a container showing one terminal session, is in `TerminalPaneRenderTests.swift`.

A wait of `EditInPlaceViewFixture` for a frame or a slot can return before the present it brings, so a test that acts on the page first runs render wakes through its `settle()`.

## Adding a test file

A new file goes directly in this directory, by [the suites' rule](../README.md#adding-a-test-file). A file-scope function belongs in a helper file, and no test file defines a helper file's function again; [`shared-helpers`](../../../../tools/lint/README.md#shared_helpers) fails either. Beyond that:

- A test's own files go in a `LiveCore.scratchDirectory()`, under `TEST_TMPDIR`, never in `FileManager.default.temporaryDirectory`; [`macos-test-tmpdir`](../../../../tools/lint/README.md#macos_test_tmpdir) enforces it. Bazel's exec root, above `TEST_TMPDIR`, links the checkout's `.git`, so every scratch directory is inside a repository; a test that needs a known repository root makes a `.git` in its own directory.
- A test that starts a core shuts it down at its end, as `defer { fixture.shutdown() }`.
- A staged tree or tool is `data` on the target, with the `WOLF_TEST_*` variable naming it in its `env`. A test reads it through `LiveCore.runfile(_:)`, and fails, naming the variable, when it does not resolve; it never skips.
- A failure message that starts `premise:` says something the test rests on did not hold, such as a setup step, the environment, or the comparison's power to tell the outcomes apart, never that the behaviour under test is wrong.
- A test that reads a page waits for it through its fixture's `waitForPage()`, unless the load is what it asserts, and no other test depends on a page. A test reads an edit-in-place page's rendered text through `EditInPlaceViewFixture.renderedText`, never the whole body's. A test compares colours in sRGB, through `colorDistance(_:_:)`, and the accent as `controlAccentColor` resolved at run time, never a literal.
- A test runs a script in a page through `PreviewViewFixture.evaluateInPage` or `runInPage`. Past its bound, `pageTimeout` unless the test gives another, the helper waits as long again, then reports whether the script settled and when, and what the web view held at both moments. A script that needs longer gets a bound of its own, a constant beside `pageTimeout` whose doc comment links the times measured against it, as `patchCostTimeout` does. A script that settles past a third of `pageTimeout` prints its time in the test's log.
- A state that must hold, such as a restored focus or zoom, or a move that must change nothing, is sampled at every wake of a settle, not once ([why](ExtrasRestoreTests.swift)).
- A test class whose doc comment links a spec section links there every section whose rule its tests assert, and a test method's doc comment links none.
- A test that sets process-wide state, such as an environment variable, `NSApp.appearance`, the edit-in-place setting or the default theme, which every core of the process reads from one `wolf.sqlite`, puts it back before it ends. It sets an environment variable after `LiveCore` has prepared the environment, and while no core runs ([why](LiveCore.swift)).
- `WolfWindowController` cannot be built offscreen, since its `build()` needs a started `TabCore` and orders its window front. A test enters at the `MainWindow`, `PaneContainerView` or `TabCore` member it forwards to, or stands a recording `TabCoreView` in for it.

## What only a person checks

What needs a delivered event, a key window or a screen reaches no test here, and a loaded page reaches only the stylesheet's, the background's, the typing path's, the theme's, the wait reports', the edit-in-place page's and the clicked preview's tests, so these are a person's checks ([why](../../../../notes/crates-wolf-macos-Tests-decisions.md#testing-posture)):

- **Delivered events:** `WolfWindowController`'s forwards, the palette's rows, and `CommandDispatcher`'s arms but `.closeTab`'s and `.closeWindow`'s, which the tests call past, though [the app-launch smoke](../README.md#what-the-tests-cover) drives some; the emoji picker and dictation; the tab-switch and window-close captures and the sidebar's change writes; and AppKit's hit-testing and cursor rects over the drawer's edge.
- **A clicked preview:** on a laptop's own trackpad and keyboard, a click on a link and on text, also with the sidebar holding the keys; then `:e `, `<Right>` and, beside an editor, `<C-w>h` and `a b c` reaching Neovim while the page stays put; a drag's selection drawn as selected, and ⌘C pasting it; ⌘W and ⌘P; and the wheel and trackpad scrolling it, also in a preview opened after another.
- **A key window:** the titlebar's active and inactive title colours; and the terminal pickers' focus: their search field taking typing, opened from a menu or the palette, and Esc or a choice leaving the active pane focused, with keys reaching the shell a choice showed; and Rename Terminal's name sheet, its field holding the current name and taking typing, from a terminal pane and from the Rename picker.
- **A loaded page:** a preview's scroll capture and its saved scroll's restore; a relative image shown through `PreviewAssetHandler`, and a `file:` image and a symlink out of the project not shown; typing in a long document with images, math and highlighted code, unhighlighted here, with no flicker, and a dark and light flip that recolours code blocks; an anchor, an `https` link and a refused `ssh:` link; and that the app's user scripts run in the loaded page.
- **A screen:** AppKit's own cascade offset and its clamping of a new window to a real screen; the terminal pickers' panel painting above the panes, a preview's web view included; the command line, toast and crash overlay drawing above a preview; and a preview's background beside the editor's under Lighthouse light and dark, before its first load and past its page's edges; and a preview's links under Lighthouse in each theme, light and dark, after a `:colorscheme`, and under a real pointer.
- **A theme label:** its look beside the file name in light and dark appearance; its menu on a display, and Escape or a click elsewhere closing it; a theme chosen from it, which a new page then takes while an existing one keeps its own; and a Manuscript page's text against an editor pane's grid.
- **A pane drag:** a drag through the window, from a title strip and with Command over a terminal and over a preview's page, which reaches `PreviewWebView` only through AppKit's hit test; Escape during it, and a right or middle press held off; the fill's look and its `systemBlue` at `PaneDragSeam.overlayOpacity` over an editor, a terminal and a preview pane; the ghost's look in light and dark appearance over an editor, a terminal and a preview pane, from a strip drag and a Command drag; and a drop on each of a pane's four edges.
- **The scrollbar:** the thumb keeping its size while soft-wrapped lines scroll by; a thumb drag through the window in an editor and a terminal pane, the document following and the thumb staying under the pointer; a track click under each "Click in the scroll bar to" setting; and, under "Show scroll bars: When scrolling", the bar showing as the pointer reaches the strip at a pane's right edge and fading once it leaves.
- **Sessions:** every path through a daemon's session, the overlays when it is lost or the reconnect gives up, and Start Again, the session picker, End Session's alert, launch reattaching or cold-starting each tab, Open Folder onto a running, a saved and a new session, and the windows a launch restores under "Prefer tabs: Always".

  A tab of another machine over a real `ssh`: Open Remote Folder and its refusals, its title, Window menu and Open Recent rows, in the menu and the palette, its typed Open File, a local file never landing in it, its reconnect and give-up with the link down, its relaunch, and End Session; and a launch whose only tabs are on a machine that is down, which shows the empty state and names the machine.

- **A session of another version:** its restart at launch, from each route and by the reconnect, and its prompt on a display, clicked or with its window closed under it, which [PC10](../../../../notes/crates-wolf-core-src-session-decisions-spikes.md#pc10-a-session-of-another-version-on-macos) lists.
- **Two clients of one session:** what one paints while the other drives, the claim on focus and on input, a divider drag and its echo, and what stays each one's own, which [PC8](../../../../notes/crates-wolf-core-src-session-decisions-spikes.md#pc8-two-clients-of-one-session-on-macos) lists.
- **A page**, in the order a person walks [an edit-in-place one](../../../../notes/crates/wolf-macos/Tests/WolfMacOSTests/the-edit-in-place-walk.md), from toggling to clicking, and [a preview](../../../../notes/crates/wolf-macos/Tests/WolfMacOSTests/the-preview-walk.md), from its keys to the text of its raw markup.
- **The rest:** the file picker's Finder icons, which the tests resolve through a stand-in; search seeding and the search field's focus, which touch private `SearchView` state; Open Folder's focus, fill and new window; `AppDelegate`'s queue and the controller's raise for an open from outside Wolf; and, after a restart, `TabCore.respawnNeovim`'s hand-off to a real container.
