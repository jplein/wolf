# wolf-macos/Tests/WolfMacOSTests

XCTest coverage of what [`WolfMacOS`](../../Sources/WolfMacOS/README.md) views draw and do, in windows that are never shown. Most tests build a production view or window, over a real core and the staged Neovim when it needs one, then render it offscreen and sample its pixels, or drive it and read the state it leaves. Others read the menu `AppMenu.install(target:)` builds, drive a `TabCore` under a recording `TabCoreView`, record a window's calls, or decode search rows with no view. AppKit's responder, menu, toolbar and mouse paths are called directly, since AppKit routes no event offscreen.

```sh
bazel test //crates/wolf-macos:WolfMacOSTests
```

## What the tests cover

Each file's header comment and its tests' doc comments say what it covers. Together they cover:

- **Rendering:** the offscreen renderer itself; an editor pane's rows, cursor and repaint marking; a terminal pane's cells, cursor and colours; the statusbar strip's and the titlebar's colours under the vendored Lighthouse, and the titlebar's appearance; the symbols font cascade; the characters drawn in place of the font; and the strikethrough's place and thickness read from the default face's OS/2 table, and its place through the lowercase letters in an editor pane and a terminal pane.
- **Panes:** Split, Zoom Pane and Close Pane; a divider drag and a click reaching core's layout, and the pane area the view reports to core; a pane drag's move, fill, ghost, click, Escape and held wheel, and the presses core refuses; Preview and Edit in Another Pane; the terminal drawer's toggle, resize and last editor pane; Show Terminal and New Terminal into the active pane or the drawer; focus moves in and out of a terminal pane, and its terminals' restore after a restart; and the panes beside a terminal view.
- **Scrollbars:** a thumb drag in an editor and a terminal pane and a track press in an editor pane, which reach Neovim and the session as no mouse event, the pointer over a strip showing an overlay bar, and a wake that changes only a window's rows repainting its pane.
- **Previews:** a preview web view's margins and column cap, its background and the curtain over it before its first load, its [trust](../../../../specs/preview-trust.md) rules, its image scheme handler and its place below the overlays, the menus' key equivalents while it is first responder, the [stylesheet's rules](../../../../specs/markdown-stylesheet.md#tests) in its loaded page, and an edit's patch of that page: what it keeps, its result against core's body, and the typing path after two loads straddled.
- **Tabs and windows:** tab cores starting, closing and restarting, a tab on a session server inside the app closing once its session ends, tab IDs and the window IDs of tab groups, Close Tab's gate, the Close Tab and Close Window dispatch, new-window placement, and the application and File menus' items and the View menu's terminal items, the overlay of a tab whose reconnect met a session of another version, and that session's restart prompt: each of its buttons, and its window closing before or while it asks.
- **State and opening:** the launch restore of a tab and its extras, and the saved views it seeds, the orphans a launch carries and drops, Open Folder's read, the viewport capture, and requests from the real `wolf` routed into a live tab.
- **The sidebar:** its toolbar control, the file tree's rows and a search's decoded rows.
- **Overlays:** the overlay list's selection kept in view, its keys, Enter on the current list, and the row it selects on open; the file picker's icons, resolved only for the rows the list shows; and the terminal picker's rows, that it opens nothing on a tab with no terminal, and Kill Terminal's hang-up.
- **Input and toasts:** text inserted with no keystroke, the refusal toast, the toast's `NormalFloat` background, the toast hiding when the drawer opens, and an empty tab's empty state: below its toast, its folder symbol, text and buttons, stacked and centered at one width, each button calling its own callback, and neither button taking focus or Return.

## What renders under `bazel test`

The macOS worker has no GUI session and no screen, so XCUITest, which needs a display session, is unavailable. AppKit still works offscreen: a window that is never ordered front lays out its views, and `cacheDisplay(in:to:)` renders their glyphs with no window server. A test can set the window's first responder and call a responder's or the main menu's `performKeyEquivalent(with:)` itself, but AppKit routes no event there, and real focus is not reachable.

Offscreen differs from a shown window where the tests have met it:

- **No screen.** `NSScreen.screens` is empty, so `cascadeTopLeft(from:)` squeezes a window to 1 pt wide with its top-left at (0, 0) and answers (29, −29). `setFrame(_:display:)` and `setFrameTopLeftPoint(_:)` keep what they are given.
- **No key window.** AppKit makes no window key, so a window reports key only through `OffscreenWindow.reportsKey`, which sends no key notification, and a table never emphasizes its selection by itself.
- **A capture draws the whole view, whatever was invalidated, and a layer-backed view's own `needsDisplay` stays true** in a window never ordered front, so a test reads invalidation through its layer's `needsDisplay()`.
- **A change reaches a capture only after `displayIfNeeded()`**, which `OffscreenRenderer` runs before every capture.
- **A page loads, but no window shows it.** Under the worker's `seatbelt-webkit` Seatbelt profile, a preview's `WKWebView` loads its page and answers a script a test runs in it, as [`PreviewStylesheetDomTests`](PreviewStylesheetDomTests.swift) does. Its window is never shown, and no input reaches the page through the window server.
- **No write in the per-user temporary directory.** `FileManager.default.temporaryDirectory` resolves to `/var/folders/…/T` on the worker, and its Seatbelt profile denies the test a write there.

An `OffscreenRenderer`'s own window is pinned to Aqua, while a capture of a view in a production `MainWindow` follows the appearance that window inherits. Captures are taken at the host's backing scale, and the accent resolves through the window's appearance. Only the worker's path, at backing scale 1 with a blue accent, gates; a desktop Mac with Retina, dark mode or another accent is untested.

## Fixtures

A helper file holds no `XCTestCase` subclass and asserts nothing, though one fails the calling test when it cannot stage what the test needs. Each helper's doc comments carry its API.

- `OffscreenRenderer` hosts a view in an `OffscreenWindow` pinned to Aqua, renders it and samples what it drew in sRGB. Its `capture(_:)` renders a view in any window, such as a production `MainWindow`.
- `LiveCore` starts a real core over the staged Neovim, in a session server inside the test process. On first use it prepares the process's environment once: fresh state and config directories, `SHELL=/bin/sh`, the pinned `rg`, and the app's fonts registered.
- `TerminalViewFixture` hosts a `PaneContainerView` over a `LiveCore` with its first pane bound, and drives it with keys, mouse events, `:edit` and render wakes. `PreviewViewFixture` makes a preview of a Markdown source its active pane, waits for its page and runs a script in it, and `MainWindowFixture` puts a container and a real sidebar in a production `MainWindow`.
- `TerminalPaneFixture`, in `TerminalPaneRenderTests.swift`, hosts a container whose current window shows one terminal session, running the command a test passes, and other test files reuse it.
- `SavedTabLeaves.swift` reads the leaves of the tab a live core last saved, which is how a test checks what a tab's panes hold. `attachSavedTab` gives the core a tab ID first, as `TabCore` does for every tab.
- `LighthouseColours` reads the vendored Lighthouse's expected colours from its pinned `colors/lighthouse.lua`, and `stageLighthouse()` stages it beside a copy of `init.lua`.

## Adding a test file

A new file goes directly in this directory, by [the suites' rule](../README.md#adding-a-test-file). A file-scope function belongs in a helper file, and no test file defines a helper file's function again; [`shared-helpers`](../../../../tools/lint/README.md#shared_helpers) fails either. Beyond that:

- A test's own files go in a `LiveCore.scratchDirectory()`, under `TEST_TMPDIR`, never in `FileManager.default.temporaryDirectory`; [`macos-test-tmpdir`](../../../../tools/lint/README.md#macos_test_tmpdir) enforces it. Bazel's exec root, above `TEST_TMPDIR`, links the checkout's `.git`, so every scratch directory is inside a repository; a test that needs a known repository root makes a `.git` in its own directory, as M2 in `PreviewAssetHandlerTests.swift` does.
- A test that starts a core shuts it down at its end, as `defer { fixture.shutdown() }`.
- A staged tree or tool is `data` on the target, with the `WOLF_TEST_*` variable naming it in its `env`. A test reads it through `LiveCore.runfile(_:)`, and fails, naming the variable, when it does not resolve; it never skips.
- A failure message that starts `premise:` says something the test rests on did not hold, such as a setup step, the environment, or the comparison's power to tell the outcomes apart, never that the behaviour under test is wrong.
- A test that reads a preview's page waits for it through `PreviewViewFixture.waitForPage()`, and no other test depends on a page. A test compares colours in sRGB, through `colorDistance(_:_:)`, and the accent as `controlAccentColor` resolved at run time, never a literal.
- A state that must hold, such as a restored focus or zoom, or a move that must change nothing, is sampled at every wake of a settle, not once ([why](ExtrasRestoreTests.swift)).
- A test that sets process-wide state, such as an environment variable or `NSApp.appearance`, puts it back before it ends. It sets an environment variable after `LiveCore` has prepared the environment, and while no core runs ([why](LiveCore.swift)).
- `WolfWindowController` cannot be built offscreen, since its `build()` needs a started `TabCore` and orders its window front. A test enters at the `MainWindow`, `PaneContainerView` or `TabCore` member it forwards to, or stands a recording `TabCoreView` in for it.

## What only a person checks

What needs a delivered event, a key window or a screen reaches no test here, and a loaded page reaches only the stylesheet's, the background's and the patch's tests, so these are a person's checks ([why](../../../../notes/crates-wolf-macos-Tests-decisions.md#testing-posture)):

- **Delivered events:** `WolfWindowController`'s forwards, the palette's rows, and `CommandDispatcher`'s arms but `.closeTab`'s and `.closeWindow`'s, which the tests call past, though [the app-launch smoke](../README.md#what-the-tests-cover) drives some; the emoji picker and dictation; the tab-switch and window-close captures and the sidebar's change writes; and AppKit's hit-testing and cursor rects over the drawer's edge.
- **A key window:** the titlebar's active and inactive title colours; and the terminal pickers' focus: their search field taking typing, opened from a menu or the palette, and Esc or a choice leaving the active pane focused, with keys reaching the shell a choice showed; and Rename Terminal's name sheet, its field holding the current name and taking typing, from a terminal pane and from the Rename picker.
- **A loaded page:** a preview's scroll capture and its saved scroll's restore; a relative image shown through `PreviewAssetHandler`, and a `file:` image and a symlink out of the project not shown; typing in a long document with images, math and highlighted code, unhighlighted here, with no flicker, and a dark and light flip that recolours code blocks; a link to another Markdown file, an anchor, an `https` link and a refused `ssh:` link; and that the app's user scripts run in the loaded page.
- **A screen:** AppKit's own cascade offset and its clamping of a new window to a real screen; the terminal pickers' panel painting above the panes, a preview's web view included; the command line, toast and crash overlay drawing above a preview; and a preview's background beside the editor's under Lighthouse light and dark, before its first load and past its page's edges.
- **A pane drag:** a drag through the window, from a title strip and with Command over a terminal and over a preview's page, which reaches `PreviewWebView` only through AppKit's hit test; Escape during it, and a right or middle press held off; the fill's look and its `systemBlue` at `PaneDragSeam.overlayOpacity` over an editor, a terminal and a preview pane; the ghost's look in light and dark appearance over an editor, a terminal and a preview pane, from a strip drag and a Command drag; and a drop on each of a pane's four edges.
- **The scrollbar:** the thumb keeping its size while soft-wrapped lines scroll by; a thumb drag through the window in an editor and a terminal pane, the document following and the thumb staying under the pointer; a track click under each "Click in the scroll bar to" setting; and, under "Show scroll bars: When scrolling", the bar showing as the pointer reaches the strip at a pane's right edge and fading once it leaves.
- **Sessions:** every path through a daemon's session, the overlays when it is lost or the reconnect gives up, and Start Again, the session picker, End Session's alert, launch reattaching or cold-starting each tab, Open Folder onto a running, a saved and a new session, and the windows a launch restores under "Prefer tabs: Always".

  A tab of another machine over a real `ssh`: Open Remote Folder and its refusals, its title, Window menu and Open Recent rows, in the menu and the palette, its typed Open File, a local file never landing in it, its reconnect and give-up with the link down, its relaunch, and End Session; and a launch whose only tabs are on a machine that is down, which shows the empty state and names the machine.

- **A session of another version:** its restart at launch, from each route and by the reconnect, and its prompt on a display, clicked or with its window closed under it, which [PC10](../../../../notes/crates-wolf-core-src-session-decisions-spikes.md#pc10-a-session-of-another-version-on-macos) lists.
- **Two clients of one session:** what one paints while the other drives, the claim on focus and on input, a divider drag and its echo, and what stays each one's own, which [PC8](../../../../notes/crates-wolf-core-src-session-decisions-spikes.md#pc8-two-clients-of-one-session-on-macos) lists.
- **The rest:** the file picker's Finder icons, which the tests resolve through a stand-in; search seeding and the search field's focus, which touch private `SearchView` state; Open Folder's focus, fill and new window; `AppDelegate`'s queue and the controller's raise for an open from outside Wolf; and, after a restart, `TabCore.respawnNeovim`'s hand-off to a real container.
