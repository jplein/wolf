# Retrospective: the macOS toolbar's preview theme control (pane-modes task 10)

Last verified at commit `f450ae73cc8e9ccccf4dd80cd85657de0cd7575f`.

Task 10 of the pane-modes request, `d01-theme-toolbar-macos`, added a pop-up of preview themes to the macOS window toolbar, left of the pane mode group, enabled only while the active pane's window hosts a page. Core's pane model gained a copy of the default theme, published as `PaneLayout::default_theme` and `FfiPaneLayout::default_theme()`, with `PROTOCOL_VERSION` at 39. The theme label on a page's title strip, its code and its tests were deleted. `coder-3` landed the code and tests in `8fe05185` and `technical-writer-1` the documents in `f450ae73`.

The flow took two round trips, both a `rejected` from a coder on plan 1's falsifiers: `coder-1` on TT2f and TT2i, and `coder-2` on TT2j. Each gate ran once and passed on both workers (measured: the four gate logs). Review 1 approved with three notes for this report and none for an owner, so no notes pass ran.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $24.06 | 225   | 45.5    |
| `test-writer-1`      | $2.80  | 44    | 4.4     |
| `coder-1`            | $3.20  | 62    | 27.7    |
| `architect-2`        | $2.17  | 33    | 4.3     |
| `test-writer-2`      | $0.36  | 11    | 0.9     |
| `coder-2`            | $1.75  | 33    | 8.1     |
| `architect-3`        | $2.85  | 45    | 6.6     |
| `test-writer-3`      | $0.45  | 15    | 1.1     |
| `coder-3`            | $1.37  | 30    | 16.4    |
| `technical-writer-1` | $1.65  | 29    | 2.7     |
| `reviewer-1`         | $6.56  | 66    | 7.9     |
| Total                | $47.22 | 593   | 125.6   |

## What went well

- **Every owner's change came as a diff it could apply.** Plan 1 carried a coder, a test-writer and a technical-writer block, drafted in a scratch tree and checked there with rustfmt, `xcrun swift-format lint --strict`, prettier and `doc_lint --root` (its M2 to M4). Each block applied with `tools/plan-diff.sh extract … | git apply` at the first try, and review 1 §1 found the tree byte-identical to the three plans. `test-writer-1` cost $2.80 and `technical-writer-1` $1.65 in 2.7 minutes (measured: their `result` records).
- **The gates had nothing left to find.** The implementation gate and the documentation gate each ran once and exited 0 on both workers. The swept rename of the theme-label decisions part left no broken link for `doc-anchor`, which ran only at the documentation gate (measured: `documentation-1.log`).
- **The Swift test targets need no wiring.** Both new test files sit directly under directories whose `swift_test` targets glob `*.swift` (`crates/wolf-macos/BUILD.bazel`, review 1 §3), so neither the plan nor the test writer had a wiring step.
- **One live XCTest method runs in seconds once the target is built.** TT2 under `--test_filter` took about 2.4 s per run (measured: `coder-3`'s report), so `coder-1` ran 35 Swift falsifiers from one script and `coder-3` ran TT2g and TT2j four times each with `--runs_per_test=4`. That is what let both disputes arrive with measured replacements, which `architect-2` and `architect-3` accepted without measuring again.
- **A scratch AppKit program measured the control before the design rested on it.** Plan 1's M1 built `NSPopUpButton` with `xcrun swiftc` on the worker and read its width, checkmarks, disabled title, first-responder default and `sendAction` while disabled. Every behaviour TT1 and TT2 assert on from it held in `coder-1`'s green run.

## What did not go well

- **First round trip: TT2f edited one of two copies of the same derivation (measured: `coder-1`'s dispute 1).** `PaneContainerView+Preview.swift` builds the `PreviewLoad` map twice, in `syncPreviewWebViews` to decide whether to request a reload and in `reloadDirtyPreviews` to make the load. The two share a shape and a comment. Plan 1's TT2f edited the first, TT2 read `lastPreviewLoads`, which the second writes, and TT2 stayed green.
  - The task's standing rules already said that a falsifier takes away everything that holds its behaviour, and the duplication is what hid the second holder: `coder-1`'s "What made the task harder" says the two maps "share a shape and a comment, which makes that easy to miss".
  - The same round carried TT2i's dispute: TT2's message after the action sent while disabled named only TT2h's cause, and TT2i, core taking that choice, tripped it first. Plan 1 had predicted TT2i would trip the settle instead (its note on TT2i). Nothing in the repository invited that wrong prediction.
  - The round cost `architect-2`, `test-writer-2` and `coder-2`: $4.28 and 13.3 minutes.
- **Second round trip: two reads of whether a pane shows a page lag each other by a wake (measured: `coder-2`'s runs).** TT2j enabled the control from the layout's `inPlace`, which drops a pane as soon as `editSource()` returns, while core's snapshot keeps the window in `in_place` until Neovim's next report. So in 2 of 4 runs TT2 reached "disabled" while the page still showed, and core rightly took the choice that plan 2's message said it would not. TT2g had the mirror gap and passed its step on the stale preview in 1 of 4 runs.
  - The macOS front-end has several such reads: `activePaneEditsInPlace` from the layout, `activePaneIsPreview` from `previews()`, `pageKinds` from `hostedPages()` and the group's `PaneModeToolbarSeam.reading`. No document says which one follows which, and plan 1's TT2 took the control's own state as each step's footing.
  - Plan 3 fixed it with a private `requirePage` premise in `PreviewThemeToolbarTests.swift`, a wait on `pageKinds` of the kind that `EditInPlaceActiveRangeTests.swift`, `EditInPlaceThemeTests.swift` and `PreviewViewFixture.swift` each already write for themselves. That a shared helper and a stated convention would have had plan 1 put the premises in from the start is a guess.
  - The round cost `architect-3`, `test-writer-3` and `coder-3`: $4.67 and 24.1 minutes. With the first, rework was $8.95 of $47.22.
- **Plan 1's falsifiers were all read, none run.** Of its 46 IDs, TT2f stayed green, TT2i and later TT2j contradicted a message, and six more tripped another step than "Should trip" says: SP1a, TT1d, TT1f, TT2b, ET1a and ET5b (measured: `coder-1`'s report). [pane-modes-9](pane-modes-9.md) found six of 44 such cells, so this is the second task running.
- **The plan was again half the cost.** `architect-1` spent $24.06 of $47.22 in 45.5 minutes and wrote a 183,565-byte plan, most of it the three diffs. As [pane-modes-9](pane-modes-9.md) says, that drafting is what kept every other owner cheap, so this names no cause in the repository.
- **The falsifier driver was written three more times.** `coder-1` wrote `swrun.sh` and `gen.sh`, `coder-2` a `run.sh`, and `coder-3` a `run.sh` and a `gen.sh`, each replacing a quoted line, running one test and restoring by checksum (measured: their transcripts). Each coder also rewrote its report whole, 117 KB to 124 KB, `coder-2` and `coder-3` carrying 36 entries over unchanged. This is [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1, come up again.
- **The landed test can leak a stored default (review 1, note 3).** `PreviewThemeToolbarFixture.shutdown()` puts Traditional back only through the active pane, and Set Theme does nothing for a pane that shows no page. So a TT2 or TT3 that fails after a choice can leave Modern or Manuscript stored and fail later tests in `WolfMacOSTests` that read the default.
- **`coder-1`'s report shortened "Decisions this task made" (review 1, note 2).** The task's "Done means" asks for the list in full; D2's, for one, lost that it declines [pane-modes-8](pane-modes-8.md) recommendation 1. The list is repeated in full below.
- **`specs/window-toolbar.md`'s "Tests" names only the group's files (review 1, note 1).** The task did not open that sentence, so neither the coder nor the writer added `PreviewThemeToolbarSeamTests.swift` and `PreviewThemeToolbarTests.swift`.
- **The macOS tests README has 14 bytes left.** `crates/wolf-macos/Tests/WolfMacOSTests/README.md` went from 14,983 to 14,986 bytes, so [pane-modes-7](pane-modes-7.md) recommendation 3 is still open, and `crates/wolf-gnome/tests/README.md`, at 14,978, has the 22 bytes [pane-modes-9](pane-modes-9.md) recommendation 5 named before task 11.

## Recommendations

1. **Derive the preview's `PreviewLoad` map once.** In `crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Preview.swift`, have `syncPreviewWebViews` and `reloadDirtyPreviews` call one function that builds the map from `hostedPages()` and `published.paneThemes`. Then one edit breaks both the reload request and the load, and TT2f's first edit would have gone red. It would have spared the TT2f half of the first round trip's $4.28.
2. **Give the macOS live tests one wait on a window's page, and say when a step needs it.** Move `requirePage` from `PreviewThemeToolbarTests.swift` into the shared fixture code beside `PreviewViewFixture.swift`'s `pageLoadReport`, and have `EditInPlaceActiveRangeTests.swift` and `EditInPlaceThemeTests.swift` use it. In `crates/wolf-macos/Tests/WolfMacOSTests/README.md`, beside the `premise:` convention, say that a step that rests on what a window hosts waits on `pageKinds` first, never on a control's state.
   - In `notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md`, say that the layout's `inPlace` changes when the command returns and `pageKinds` at the wake after core's snapshot, as `coder-2` measured. Plan 1 would then have had both premises, and the second round trip's $4.67 is what that would have saved (a guess).
3. **Restore the stored default in `PreviewThemeToolbarFixture.shutdown()` through `PreviewThemeStore`**, or through a pane known to show a page, as review 1 note 3 asks, so a failed TT2 or TT3 cannot spread failures to later tests in the target.
4. **For the person who writes the later task files.**
   - Task 11, `d02-theme-toolbar-gnome`, opens `specs/window-toolbar.md`: have it name both front-ends' theme control tests in "Tests" (review 1, note 1).
   - Have task 11 enable GNOME's control from the snapshot's preview and in-place rows, as macOS's D2 does, not from the layout's in-place set: TT2j measured that the layout leads core's Set Theme by a wake. A later round that takes up [pane-modes-8](pane-modes-8.md) recommendation 1 should keep that exception for the theme control.
5. **Repeat recommendations, in the order to do them.**
   - Make room in `crates/wolf-gnome/tests/README.md` before task 11: [pane-modes-9](pane-modes-9.md) recommendation 5, still 22 bytes left; and in the macOS tests README, [pane-modes-7](pane-modes-7.md) recommendation 3, now 14.
   - Ship one falsifier driver under `tools/`: [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1, written three times in this task. Have the coder's report cite the earlier report's entries by ID instead of copying them.

### Decisions this task made

Plan 1's decisions, in full; plans 2 and 3 add none.

- **D1. The copy is read once per model and follows every read.** `ask_default_theme` asks for a read while the copy is `None`, as well as for an unthemed page, so the first sync of a tab reads it; `theme_new_pages` sets the copy after it themes the new pages; Set Theme sets it with the pane's theme. A Neovim restart keeps it. A person sees the stored default on a disabled control from the first wake.
- **D2. Enabled from the pages the last wake hosted, not from the pane mode group's reading.** `previewThemeState` passes `showsPage: pageKinds[activeWin] != nil`: the windows `syncPreviewWebViews` found in core's `previews()` and `in_place()` rows, which are the windows core's Set Theme acts on. The group's `PaneModeToolbarSeam.reading` would also enable it over an Edit in place pane whose page has not come yet, and holds over a focus in flight.
  - This declines [pane-modes-8](pane-modes-8.md) recommendation 1 for this control, for that reason. A person may see the control enabled a wake after the group shows Edit in Place, once the page comes, and following a click on another pane at once where the group holds.
- **D3. A choice goes to the container, with no delegate to the controller.** `MainWindow.previewThemeToolbarAction(_:)` calls `PaneContainerView.chooseActivePaneTheme(_:)`, which runs `pane_set_theme` and `applyLayout()`, as the label's menu did, and then sets the control from `previewThemeState`. A person sees no difference.
- **D4. Through a session server the control shows the old theme until the choice's layout comes.** Every tab's core in the app is a served client, whose layout takes the new theme a `state` after the op returns, so straight after a choice the control shows the pane's theme as the layout then holds it, the old one, for that moment. The trial did the same.
- **D5. No front-end guard on an action sent while disabled.** Core's Set Theme does nothing for a pane that shows no page, so the action asks core, which changes nothing, and the control is then set from the pane. A click on a disabled control reaches no action, and a direct `sendAction` does, which is how TT2 sends one. A person sees no difference.
- **D6. The control is an `NSPopUpButton`, not a pull-down,** with the `.toolbar` bezel, `autoenablesItems = false` and `refusesFirstResponder = true`, which the trial did not set. Its tooltip, on the button and the item, is "Preview theme"; the item's label and palette label are "Preview Theme", the trial's. Its width is AppKit's, its widest item's. A person with "Keyboard navigation" on sees a click leave the keys in the pane, where the trial's control could take them.
- **D7. The menu is rebuilt only when core's list differs,** compared by name and title, and the shown item is selected by its represented name. With no layout read yet the control holds no item and is disabled, at its empty width, until the first wake fills it.
- **D8. A page's title strip is an edit pane's:** the file name takes the whole text span, and a press anywhere on the strip is the strip's, arming a pane drag as on any pane. `PanePaintKey` drops the theme.
- **D9. The edit-in-place theme tests choose through the control's path.** `EditInPlaceViewFixture` has no toolbar, so ET1, ET2, ET5 and ET6 call `chooseActivePaneTheme(_:)` and read `previewThemeState`; `PreviewThemeToolbarTests` covers the control in a real `MainWindow`.
- **D10. No test pins the strip's lack of a label.** The label's code and its tests are deleted, so nothing draws or hits it; a person looks at the strip.
- **The orchestrator's choices this task touches, as given:** a disabled control still shows a theme's name, dimmed, the active pane's or the default it would take; themes are each pane's own, and a choice sets the active pane's and makes it the default; an Edit in place pane whose file is not Markdown shows no page and disables the control; with the keyboard in an Edit pane beside a Preview pane the control is disabled; and the default a disabled control shows is the one this tab's core last read, right again once the control is enabled.

### What a person must look at on a display

On the Mac, in light and dark appearance:

- The control's look and width beside the pane mode group, enabled and dimmed, and whether its width changes when the theme does; the moment a new window shows it empty and narrower before the first wake (D7).
- A real click opening its menu under it, the shown theme checked, Escape or a click elsewhere closing it, a theme chosen loading the page in it, and the keys staying in the pane, also with "Keyboard navigation" on (D6); the old theme showing for a moment after a choice (D4).
- Disabled over an Edit pane on Markdown, a text file in place, a terminal, the drawer and an empty tab; enabled over a Preview and an Edit in place pane; disabled with the keys in an Edit pane beside a Preview; following a click on another pane.
- A theme chosen in another tab showing here only once this tab's core reads the default again, as when a pane first shows a page.
- A page's title strip: its file name runs to the strip's end, with no theme name or chevron, and a press there arms a pane drag.
- A narrow window, where AppKit may move the control into the overflow menu under "Preview Theme", and whether that entry does anything: neither toolbar item has a `menuFormRepresentation`.
- VoiceOver reading the control and its tooltip.
