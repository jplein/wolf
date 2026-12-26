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
- **Previews:** a preview web view's layout, background, [trust](../../../../specs/preview-trust.md) rules, image scheme handler and place below the overlays, the menus' key equivalents over it, and an edit's patch of its page.
- **The preview's page:** the [stylesheet's rules](../../../../specs/markdown-stylesheet.md#tests), what they cost a body's [swap](../../../../specs/markdown-stylesheet.md#selector-cost), the [parts](../../../../specs/markdown-stylesheet.md#parts) a body stands in, and the [active range](../../../../specs/edit-in-place-page.md#active-range)'s page logic in its loaded page, what its calls cost and its cell's probe.
- **Preview themes:** a preview's reload by a theme command; its theme label, which a long file name gives way to, and the label's menu; and Manuscript on the editor's cells.
- **The edit-in-place page:** its text, colours, width, coming and going, grid, scrolling, command gates and clicks; and its frames: the slot, a retarget, edits and reloads, a selection, completion, the search matches, a search or `:` line shown whole, a substitute previewed in the active range's rows, and its view against Vim's scroll commands.
- **Tabs and windows:** tab cores' lives, a tab on a session server or of another version, tab and window IDs, closing, new-window placement and the menus' items.
- **State and opening:** the launch restore, Open Folder's read, the viewport capture, and requests from the real `wolf`.
- **The sidebar and overlays:** the toolbar control, file tree and search rows; the overlay list; and the pickers.
- **Input and toasts:** text inserted with no keystroke, the toasts, and the empty state.

What the code does that no test here observes is in [What is still unproven](../../../../notes/crates/wolf-macos/Tests/WolfMacOSTests/what-is-still-unproven.md). Add to it when a test leaves a gap.

## What renders under `bazel test`

The macOS worker has no GUI session and no screen, so XCUITest, which needs a display session, is unavailable. AppKit still works offscreen: a window that is never ordered front lays out its views, and `cacheDisplay(in:to:)` renders their glyphs with no window server. AppKit routes no event there, though, so a test calls its responder, menu, toolbar and mouse paths directly: it sets the window's first responder and calls a responder's or the main menu's `performKeyEquivalent(with:)`, a toolbar control's action or a view's mouse handler itself. Real focus is not reachable.

Offscreen differs from a shown window where the tests have met it:

- **No screen.** `NSScreen.screens` is empty, so `cascadeTopLeft(from:)` squeezes a window to 1 pt wide with its top-left at (0, 0) and answers (29, −29). `setFrame(_:display:)` and `setFrameTopLeftPoint(_:)` keep what they are given.
- **No key window.** AppKit makes no window key, so a window reports key only through `OffscreenWindow.reportsKey`, and a table never emphasizes its selection by itself.
- **A capture draws the whole view, whatever was invalidated, and a layer-backed view's own `needsDisplay` stays true** in a window never ordered front, so a test reads invalidation through its layer's `needsDisplay()`.
- **A change reaches a capture only after `displayIfNeeded()`**, which `OffscreenRenderer` runs before every capture.
- **A page loads, but no window shows it.** Under the worker's `seatbelt-webkit` Seatbelt profile, a page's `WKWebView` loads it and answers a test's script, and no input reaches the page through the window server. `window.scrollTo` moves its `scrollY` but fires no `scroll` event and runs no animation frame, so a test that scrolls a page dispatches one itself. A test puts the pointer over an element by sending the web view a `leftMouseDragged` at it through `mouseDragged(with:)`, since a synthetic `mouseMoved` never reaches the page.
- **No write in the per-user temporary directory.** `FileManager.default.temporaryDirectory` resolves to `/var/folders/…/T` on the worker, and its Seatbelt profile denies the test a write there.

## Fixtures

A helper file holds no `XCTestCase` subclass and asserts nothing, though one fails the calling test when it cannot stage what the test needs.

- `OffscreenRenderer` renders a view in its Aqua `OffscreenWindow`, or through `capture(_:)` in any window, and samples what it drew in sRGB.
- `LiveCore` starts a real core over the staged Neovim, in a session server inside the test process, and prepares the process's environment once.
- `TerminalViewFixture` hosts and drives a `PaneContainerView` over a `LiveCore`, `PreviewViewFixture` makes a preview its active pane and runs scripts in its page, and `MainWindowFixture` puts a container and a real sidebar in a production `MainWindow`.
- `EditInPlaceViewFixture` does what `PreviewViewFixture` does for an edit pane that edits in place, and puts back the setting it found. A wait for a frame or a slot can return before the present it brings, so a test that acts on the page first runs render wakes through its `settle()`.
- `TerminalPaneFixture`, in `TerminalPaneRenderTests.swift`, hosts a container showing one terminal session.
- `LighthouseColours` reads the vendored Lighthouse's expected colours from its pinned `colors/lighthouse.lua`, and `stageLighthouse()` stages it beside a copy of `init.lua`.

## Adding a test file

A new file goes directly in this directory, by [the suites' rule](../README.md#adding-a-test-file). A file-scope function belongs in a helper file, and no test file defines a helper file's function again; [`shared-helpers`](../../../../tools/lint/README.md#shared_helpers) fails either. Beyond that:

- A test's own files go in a `LiveCore.scratchDirectory()`, under `TEST_TMPDIR`, never in `FileManager.default.temporaryDirectory`; [`macos-test-tmpdir`](../../../../tools/lint/README.md#macos_test_tmpdir) enforces it. Bazel's exec root, above `TEST_TMPDIR`, links the checkout's `.git`, so every scratch directory is inside a repository; a test that needs a known repository root makes a `.git` in its own directory.
- A test that starts a core shuts it down at its end, as `defer { fixture.shutdown() }`.
- A staged tree or tool is `data` on the target, with the `WOLF_TEST_*` variable naming it in its `env`. A test reads it through `LiveCore.runfile(_:)`, and fails, naming the variable, when it does not resolve; it never skips.
- A failure message that starts `premise:` says something the test rests on did not hold, such as a setup step, the environment, or the comparison's power to tell the outcomes apart, never that the behaviour under test is wrong.
- A test that reads a page waits for it through its fixture's `waitForPage()`, unless the load is what it asserts, and no other test depends on a page. A test reads an edit-in-place page's rendered text through `EditInPlaceViewFixture.renderedText`, never the whole body's. A test compares colours in sRGB, through `colorDistance(_:_:)`, and the accent as `controlAccentColor` resolved at run time, never a literal.
- A state that must hold, such as a restored focus or zoom, or a move that must change nothing, is sampled at every wake of a settle, not once ([why](ExtrasRestoreTests.swift)).
- A test class whose doc comment links a spec section links there every section whose rule its tests assert, and a test method's doc comment links none.
- A test that sets process-wide state, such as an environment variable, `NSApp.appearance` or the edit-in-place setting, which every core of the process reads from one `wolf.sqlite`, puts it back before it ends. It sets an environment variable after `LiveCore` has prepared the environment, and while no core runs ([why](LiveCore.swift)).
- `WolfWindowController` cannot be built offscreen, since its `build()` needs a started `TabCore` and orders its window front. A test enters at the `MainWindow`, `PaneContainerView` or `TabCore` member it forwards to, or stands a recording `TabCoreView` in for it.

## What only a person checks

What needs a delivered event, a key window or a screen reaches no test here, and a loaded page reaches only the stylesheet's, the background's, the patch's, the theme's and the edit-in-place page's tests, so these are a person's checks ([why](../../../../notes/crates-wolf-macos-Tests-decisions.md#testing-posture)):

- **Delivered events:** `WolfWindowController`'s forwards, the palette's rows, and `CommandDispatcher`'s arms but `.closeTab`'s and `.closeWindow`'s, which the tests call past, though [the app-launch smoke](../README.md#what-the-tests-cover) drives some; the emoji picker and dictation; the tab-switch and window-close captures and the sidebar's change writes; and AppKit's hit-testing and cursor rects over the drawer's edge.
- **A key window:** the titlebar's active and inactive title colours; and the terminal pickers' focus: their search field taking typing, opened from a menu or the palette, and Esc or a choice leaving the active pane focused, with keys reaching the shell a choice showed; and Rename Terminal's name sheet, its field holding the current name and taking typing, from a terminal pane and from the Rename picker.
- **A loaded page:** a preview's scroll capture and its saved scroll's restore; a relative image shown through `PreviewAssetHandler`, and a `file:` image and a symlink out of the project not shown; typing in a long document with images, math and highlighted code, unhighlighted here, with no flicker, and a dark and light flip that recolours code blocks; a link to another Markdown file, an anchor, an `https` link and a refused `ssh:` link; and that the app's user scripts run in the loaded page.
- **A screen:** AppKit's own cascade offset and its clamping of a new window to a real screen; the terminal pickers' panel painting above the panes, a preview's web view included; the command line, toast and crash overlay drawing above a preview; and a preview's background beside the editor's under Lighthouse light and dark, before its first load and past its page's edges; and a preview's links under Lighthouse in each theme, light and dark, after a `:colorscheme`, and under a real pointer.
- **A preview's theme label:** its look beside the file name in light and dark appearance; its menu on a display, and Escape or a click elsewhere closing it; a theme chosen from it, which a new preview then takes while an existing one keeps its own; and a Manuscript page's text against an editor pane's grid.
- **A pane drag:** a drag through the window, from a title strip and with Command over a terminal and over a preview's page, which reaches `PreviewWebView` only through AppKit's hit test; Escape during it, and a right or middle press held off; the fill's look and its `systemBlue` at `PaneDragSeam.overlayOpacity` over an editor, a terminal and a preview pane; the ghost's look in light and dark appearance over an editor, a terminal and a preview pane, from a strip drag and a Command drag; and a drop on each of a pane's four edges.
- **The scrollbar:** the thumb keeping its size while soft-wrapped lines scroll by; a thumb drag through the window in an editor and a terminal pane, the document following and the thumb staying under the pointer; a track click under each "Click in the scroll bar to" setting; and, under "Show scroll bars: When scrolling", the bar showing as the pointer reaches the strip at a pane's right edge and fading once it leaves.
- **Sessions:** every path through a daemon's session, the overlays when it is lost or the reconnect gives up, and Start Again, the session picker, End Session's alert, launch reattaching or cold-starting each tab, Open Folder onto a running, a saved and a new session, and the windows a launch restores under "Prefer tabs: Always".

  A tab of another machine over a real `ssh`: Open Remote Folder and its refusals, its title, Window menu and Open Recent rows, in the menu and the palette, its typed Open File, a local file never landing in it, its reconnect and give-up with the link down, its relaunch, and End Session; and a launch whose only tabs are on a machine that is down, which shows the empty state and names the machine.

- **A session of another version:** its restart at launch, from each route and by the reconnect, and its prompt on a display, clicked or with its window closed under it, which [PC10](../../../../notes/crates-wolf-core-src-session-decisions-spikes.md#pc10-a-session-of-another-version-on-macos) lists.
- **Two clients of one session:** what one paints while the other drives, the claim on focus and on input, a divider drag and its echo, and what stays each one's own, which [PC8](../../../../notes/crates-wolf-core-src-session-decisions-spikes.md#pc8-two-clients-of-one-session-on-macos) lists.
- **The edit-in-place page**, in the order a person walks it:
  - toggling: the page shown on a Markdown file and the grid on toggling back or on another file, the pane keeping the focus; Toggle Edit in Place's checkmark in the real View menu as it opens, following the key tab's active edit pane and the setting; and its toast, an empty tab's above its empty state;
  - typing: in insert and normal mode, changing the page at core's cadence and feeling immediate, with nothing flashing at the slot; the command line and a toast above the page; the completion popup following a trackpad scroll of the page; and a real window's key change reaching `windowKeyChanged()`;
  - a long document of their own: typing in a paragraph, splitting one, joining two and deleting one each showing at once, the page not jumping when a body arrives, and a selection made in rendered text outside the edited block surviving a pause in typing;
  - moving through blocks: holding `j` and `k` through them feeling immediate;
  - scrolling a tall block: a wheel and a trackpad, momentum included, scrolling the page and a tall code block smoothly, never changing the active range, with empty rows at most briefly at an edge;
  - the scroll commands: holding `Ctrl-E` scrolling smoothly, and `Ctrl-U` moving about half a page;
  - a Visual selection: extending one by holding `j`, and holding `k` after `ggVG` on a long document, feeling immediate;
  - searching: a match on the rendered text reading as the same highlight as one in the raw rows, in light and dark, and the matches of `/word` and `<CR>` with `'hlsearch'` set highlighted on the rendered text, and still after a typed edit brings a new body;
  - a search line: on a long document, typing `/` and a pattern feeling immediate, the turn to the window shown whole and back to the page not reading as a jump, and the cursor's line standing where [A search command line](../../../../specs/edit-in-place.md#a-search-command-line) puts it as the line opens;
  - a `:` line: `:s` on the cursor's line previewing where the line stands, `:%s` turning to the window shown whole and back without reading as a jump, and the slot growing or shrinking by a row as a preview wraps a line, as [A preview's rows](../../../../specs/edit-in-place.md#a-previews-rows) says;
  - clicking: a click focusing the pane, with keys after it editing the buffer; a click on rendered text, even a shaky one, putting the cursor at or beside the character, the text staying put; in the rows, a double click selecting a word, a drag selecting in Neovim and no page text, even past the slot, and the text pointer; a drag on rendered text selecting for Copy; an `https` link and an anchor followed; and Option-click editing a link, not following it.
- **The rest:** the file picker's Finder icons, which the tests resolve through a stand-in; search seeding and the search field's focus, which touch private `SearchView` state; Open Folder's focus, fill and new window; `AppDelegate`'s queue and the controller's raise for an open from outside Wolf; and, after a restart, `TabCore.respawnNeovim`'s hand-off to a real container.
