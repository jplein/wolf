# Retrospective: the macOS window toolbar's pane mode group (pane-modes task 8)

Last verified at commit `aca3a93be78ab32c4c690f83f6bf7cac905e15af`.

Task 8 of the pane-modes request, `c01-mode-toolbar-macos`, put a three-segment control, Edit, Edit in Place and Preview, at the trailing end of the macOS window toolbar, and wrote `specs/window-toolbar.md`. `coder-1` landed the code, the six icons, the specs and the test writer's tests in `1bcf11db`, and `technical-writer-1` the documents in `aca3a93b`.

The flow ran straight through, with no round trip: one plan, one test writer, one coder, one writer and one approving review. Both gates passed on both workers on their first run (measured: the four gate logs). Review 1 returned `passed` with three notes for this report, so no notes pass ran, no owner was invoked for one, and no `check-implementation-notes`, `check-implementation-notes-last` or `check-documentation-notes` state was reached.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $29.80 | 237   | 67.7    |
| `test-writer-1`      | $1.29  | 25    | 2.8     |
| `coder-1`            | $2.76  | 42    | 20.3    |
| `technical-writer-1` | $1.40  | 22    | 2.3     |
| `reviewer-1`         | $4.65  | 66    | 9.6     |
| Total                | $39.90 | 392   | 102.7   |

## What went well

- **`tools/plan-diff.sh` carried every edit again.** Plan 1 held a block for each of the three owners, each applied with `extract … | git apply` at exit 0, and review 1 §1 found the commits equal to the blocks by `diff -r` but for one `@MainActor` and one bumped `Last verified` line. The three owners cost $5.45 together, as in [pane-modes-1](pane-modes-1.md) to [pane-modes-7](pane-modes-7.md).
  - The test writer used the blocks too: it compiled its tests against the coder's block in a scratch copy and caught three main-actor warnings before the coder ran (measured: `test-writer-1`'s report).
- **The toolbar could be tested live, offscreen.** `MainWindowFixture` builds a `MainWindow` over a real core without showing it, and `SidebarToolbarSeam` gave the pure seam a model to copy. So `PaneModeToolbarTests` drives every switch by click, the drawer, a terminal and a refusal over a live Neovim, its ten tests in about 6.6 s (measured: plan 1 M6). Both Swift test targets glob their directories (`crates/wolf-macos/BUILD.bazel:266` and `:272`), so neither new test file needed wiring.
- **The bundle check took a new resource in one step.** `bundle_layout_test.sh` gained check (af) over the six files, and B1a's red, the tree left out of `:Wolf`'s `resources`, failed it with the missing file's path (measured: plan 1 M5 and `coder-1`'s report). A test reaches the same files through `WOLF_TEST_TOOLBAR_ICONS_DIR`, so no picture stands in for them anywhere.
- **The premises were measured with the repository's probe.** `tools/nvim-probe.sh --wolf` measured in two calls the order of Neovim's current-file and windows reports and what a renamed hidden buffer does to the report (plan 1 M1 and M2). Those readings decided D2 and D3, and PT7 rests on M2.

## What did not go well

- **The plan was three quarters of the cost.** `architect-1` spent $29.80 of $39.90 in 68 minutes, of which about 11 were tool calls (measured: the gaps between its tool calls and their results in its transcript). The rest went to drafting and checking a 129,588-byte plan that carries the whole change as diffs. That drafting is what made the four later invocations cost $10.10 together, so this names no cause in the repository, as [pane-modes-7](pane-modes-7.md) named none for its plan.
- **The same runs were made twice on the same code.**
  - `WolfMacOSTests` ran whole three times on the change: in `architect-1`'s scratch tree (546.1 s, plan 1 M6), in `coder-1`'s run of the implementation gate's command (545.2 s), and in Regina's gate. `coder-1`'s run is the task's standing rule "The coder runs the suite whole before the first falsifier", made for a plan whose code had never run whole; here it had (measured: plan 1 M6, `coder-1`'s report).
  - All 38 falsifiers were run red by `architect-1` and again by `coder-1`, each with a driver script of its own (`run2.sh` in the architect's scratch directory, an unnamed one in the coder's). The coder's two polls, the gate and the reds, took 580 s and 240 s of its 20 minutes (measured: its transcript). The architect's runs paid for themselves: PT1d's first run was green, and plan 1 M4 fixed it before handing on.
- **The View menu and the toolbar read preview-ness two ways.** `MenuValidationReads.isPreviewActive` is `handle.is_preview_active()`, Neovim's current buffer (`crates/wolf-macos/Sources/WolfMacOS/WolfWindowController.swift:1097`), and the toolbar reads `activePaneIsPreview`, core's `previews()`. Plan 1 D2 chose the second because M1 measured the first naming a new preview's scratch as no preview until the windows report lands. So for that moment the menu's gates and the toolbar can disagree; that a person sees it is a guess.
  - [pane-modes-6](pane-modes-6.md) recommendation 3 built `MenuValidationReads` expecting tasks 8 and 9 to reuse it, and plan 1 found it unusable for this reason. Task 10's theme control, "enabled in a Preview or an Edit in place pane", is a third reader of the same kind.
- **`WolfWindowController` still cannot be built offscreen.** Its new call to `refreshPaneModeToolbar(since:)` in `onRenderWake()` is checked by reading only (plan 1 "Not tested"; review 1 §3), and the trial's test had a private stand-in of the controller for the same reason. This is [split-frames-4](split-frames-4.md) recommendation 5 again.
- **Full READMEs took their room from other sentences again.** `crates/wolf-macos/Tests/WolfMacOSTests/README.md` went from 14,993 to 14,983 bytes by cutting a clause about `TerminalPaneFixture`, and `crates/wolf-macos/Sources/WolfMacOS/README.md` stayed at 16,017 by shortening two phrases (measured: `technical-writer-1`'s byte table). [pane-modes-7](pane-modes-7.md) recommendation 3, which asked for room before this task, was not carried, and task 10 must describe its toolbar tests in the same file.
- **The coder's report was 111,920 bytes.** Each of its 38 falsifier sections quotes two failure lines that open with Bazel's 200-character sandbox path, and `reviewer-1` read the report in three parts (measured: its transcript). How much of the reviewer's $4.65 that cost is a guess.
- **Review 1's three notes, unfixed since no notes pass ran:**
  - `resources/icons/README.md`, "Source of truth and constraints", names a Figma project as the source of the icons, and its first sentence covers `toolbar/`. Nothing says where the toolbar artwork came from; `technical-writer-1`'s report raised the same point. Only the person can answer it.
  - `specs/window-toolbar.md` says the group "never shows a kind the pane is not in", but D3's hold keeps the last reading while Neovim's report names another buffer, so a full pass during a click on another pane can show the previous pane's kind for a moment. Whether the spec allows that moment is a design decision.
  - Unmeasured: the item has no `menuFormRepresentation` (no source under `crates/wolf-macos/Sources/` sets one), so in a narrow window the toolbar's overflow entry "Pane Mode" likely does nothing. The sidebar control's item has the same shape.

## Recommendations

1. **Give macOS one read of the active pane's kind.** Have `WolfWindowController.isPreviewActive` read the pane container's `activePaneIsPreview`, or have the View menu's gates take `PaneModeToolbarSeam.reading(_:since:now:)`, so the menu and the toolbar cannot disagree (D2, M1). Have task 10's theme control enable from the same reading rather than a fourth read.
2. **Let a coder whose tree is the plan's measured tree skip what the plan ran.** In the standing rules task files carry, or in `.claude/skills/regina/agents/coder.md`, say that a coder whose tree equals the plan's scratch tree by `diff -r` cites the plan's whole run and its reds instead of running them again, and that Regina's gate is the whole run. Here it would have saved about 14 of `coder-1`'s 20 minutes (measured: its two polls).
3. **For the person who writes the later task files.**
   - Task 9 builds the GNOME group against the same spec: have it read preview-ness from the windows report and hold over a report of another buffer, as D2 and D3 do, so the front-ends agree.
   - A task that opens `specs/window-toolbar.md` says whether the group may show the previous pane's kind while a focus change is in flight (review 1, note 2).
   - Ask the person where the toolbar artwork came from, for `resources/icons/README.md` (review 1, note 1), and have them try the narrow window's overflow entry; if it is dead, a task gives both toolbar controls a `menuFormRepresentation` (note 3).
4. **Repeat recommendations, in the order to do them.**
   - Make room in the macOS tests README before task 10: [pane-modes-7](pane-modes-7.md) recommendation 3, with 17 bytes left.
   - Ship one falsifier driver under `tools/`: [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1, here written twice in one task. Have it print a failure line with the sandbox path cut, which would shrink a coder's report.
   - Weigh a controller that builds offscreen: [split-frames-4](split-frames-4.md) recommendation 5.

### Decisions this task made

Plan 1's decisions, in full, as `coder-1`'s report repeats them:

- **D1. What the control reads.** The active pane, the drawer and whether the pane edits in place come from the layout the pane container last read; whether it shows a terminal from the container's `activeTerminal`; whether its window shows a preview from core's `previews()` (`PaneContainerView.activePaneIsPreview`); whether the buffer is Markdown from Neovim's current-file report (`is_markdown_active()`). None is a request to core.
  - `PaneContainerView.paneModeReads` gathers them and `PaneModeToolbarSeam.reading(_:since:now:)` decides: no pane, the drawer or a terminal disable the control; a preview selects Preview; an edit pane selects Edit in Place or Edit by its mode when its buffer is Markdown, and disables the control on any other buffer. An empty tab's `Untitled.md` is Markdown (M1).
- **D2. Preview-ness is the window's, not the current buffer's.** The trial read `is_preview_active()`, Neovim's current buffer; this reads `previews()`, the windows report the pane model itself syncs from. With the trial's read, Edit in Place from a Preview reads Edit for as long as the current-file report has landed and the windows report has not (M1's order), a kind the pane is not in. A person sees no difference once the pane settles.
- **D3. The control holds when its reads describe no one moment.** It keeps what it shows, and changes nothing, when the snapshot's generation moved between the read before the wake's sync and the end of the reads, and when Neovim's current-file report is not of the buffer the active pane's window shows (a focus request in flight, a renamed buffer, M1's first report of a new preview).
  - Each hold ends at the next full wake. A person sees the control keep the old kind for the moment a focus or a preview's change is in flight, where the trial could show Edit or nothing selected.
- **D4. A click puts the control back on the pane's kind first.** The `.selectOne` tracking selects the clicked segment before the action; the action selects the pane's kind again, runs the switch, then shows what a render wake reads back. While the change is on its way the control shows the kind the pane had, and the clicked one at the wake that brings it.
  - Edit in Place from a plain pane and Edit from a pane in place change the layout before the click returns, so for them the reading straight after the click is the clicked kind, unless a snapshot write lands during the click's own wake, which holds the control until the next.
  - The trial showed the clicked segment at once; here, for a click on Preview or a click from Preview, the old segment stays lit until Neovim's report, a few milliseconds after the click (unmeasured on a display).
- **D5. No timer.** A click whose command changes nothing reads the pane's kind back at once, as above.
- **D6. A click runs the pane container's command method, not `CommandDispatcher`.** `MainWindow.paneModeToolbarAction(_:)` calls `PaneContainerView.switchPaneMode(to:)`, which calls `editSource()`, `editInPlace()` or `openPreview()`, the methods the View menu's items reach through `CommandDispatcher.dispatch` and the controller's one-line forwards.
  - `specs/command-lifecycle.md` §6 names the dispatcher's three entry points and the task does not open it, so the toolbar is not made a fourth; the sidebar's toolbar control acts on `MainWindow` the same way. `MainWindow` already holds the container it is built around, so no delegate to the controller is added, and a test drives the real path. A person sees no difference from the View menu.
- **D7. The control refuses first responder.** `refusesFirstResponder = true`, so no click moves the keys out of the pane (M4: an enabled segmented control accepts first responder by default). The trial did not set it.
- **D8. The icons.** Each segment draws a 20 pt image, `PaneModeIcons.side`, the trial's size, whose drawing handler draws the light file in a light appearance and the dark file in a dark one each time it is drawn (M3).
  - The files go into a `toolbar/` tree that `:Wolf` bundles at `Contents/Resources/toolbar/` (M5); a test points `PaneModeIcons.directory` at the tree Bazel stages. Without a file the segment shows its command's title as text, with no picture in its place, and `bundle_layout_test` fails the bundle.
- **D9. Names.** Each segment's tooltip and its image's accessibility description are its command's registry title, `PaneModeToolbarSeam.title(for:)`, which the tests compare with the palette's rows; the item's label and palette label are "Pane Mode", the trial's.
- **D10. The order stays in `MainWindow`.** `HistorySeam.itemIdentifiers` keeps its four items and only its doc comment changes; `MainWindow.toolbarItemIdentifiers` appends `.flexibleSpace` and the control. `testItemIdentifiersFollowTheLockedToolbarOrder` does not change.
- **The orchestrator's choices this task touches, as given:** a click runs the command of that name on the active pane, and a click on the selected one does nothing; each button's tooltip is its command's title; the light icons are the same shapes filled `#2E2E2E`; an empty tab counts as Markdown; nothing waits on a timer; a missing icon fails the build's check, and no other picture stands in for it in the app.

### What a person must look at on a display

On the Mac, in light and dark appearance:

- The group's place at the toolbar's trailing edge and its size beside the window title, in a narrow window too, where AppKit may move it to the overflow menu under "Pane Mode", and whether that menu entry does anything (review 1, note 3).
- A real click on each segment: the clicked kind lit once the pane changes (D4), the old one for a moment on a click to or from Preview, and the keys still in the pane, also with "Keyboard navigation" on in System Settings (D7).
- The icons: the light files on a light toolbar and the dark on a dark one, a change of the system appearance redrawing them, a highlighted selected segment, and dimmed icons while disabled.
- Disabled with nothing lit over a terminal pane, the drawer and a text file, and enabled on Edit in an empty tab.
- The control following a key that changes the pane, such as `:e` of another file, a click on another pane, and a restored tab.
- VoiceOver reading each segment's command title.
