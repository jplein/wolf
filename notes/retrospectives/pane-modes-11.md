# Retrospective: the GNOME header bar's preview theme control (pane-modes task 11)

Last verified at commit `e2eb9d84592abe5c588fbc81d3a01e72bff92570`.

Task 11 of the pane-modes request, `d02-theme-toolbar-gnome`, put a `gtk::DropDown` of preview themes in GNOME's header bar, left of the pane mode group. The shell sets it from the selected tab's active pane, and it is enabled only while that pane hosts a page. The title strip's theme label, its two modules and its tests were deleted. `coder-2` landed the code and tests in `3e9ba917` and `technical-writer-1` the documents in `6991f254`, and `coder-3` and `technical-writer-2` the fix of review 1 in `55152c41` and `e2eb9d84`.

The flow took three round trips: a `rejected` from `test-writer-1` on plan 1's D5, a `rejected` from `coder-1` on B4's band, and review 1's rejection on F1 and F2. Every gate passed on both workers on its first run, in both rounds (measured: the eight gate logs). Review 2 approved with no notes to fix, so no notes pass ran, and no check state had a gate to skip.

| Invocation           | Cost    | Turns | Minutes |
| -------------------- | ------- | ----- | ------- |
| `architect-1`        | $42.17  | 307   | 62.8    |
| `test-writer-1`      | $2.85   | 39    | 9.5     |
| `architect-2`        | $7.01   | 84    | 19.0    |
| `test-writer-2`      | $0.97   | 21    | 3.7     |
| `coder-1`            | $2.31   | 36    | 8.8     |
| `architect-3`        | $3.75   | 58    | 8.2     |
| `test-writer-3`      | $0.50   | 11    | 1.4     |
| `coder-2`            | $2.18   | 36    | 17.8    |
| `technical-writer-1` | $1.58   | 34    | 2.8     |
| `reviewer-1`         | $17.09  | 73    | 11.5    |
| `architect-4`        | $11.18  | 108   | 26.1    |
| `test-writer-4`      | $0.81   | 14    | 3.0     |
| `coder-3`            | $1.80   | 34    | 11.3    |
| `technical-writer-2` | $1.17   | 19    | 1.5     |
| `reviewer-2`         | $12.90  | 46    | 7.8     |
| Total                | $108.27 | 920   | 195.2   |

## What went well

- **The test writer's run against the coder's block caught D5 before any code was written.** Plan 1 §8 had `test-writer-1` apply the coder block in its Linux snapshot alone, as the task's standing rule on a plan with a coder diff allows. Its TC failed at TC3 and GT1 at W, and its diagnostic captures showed the focus ring on the primary menu's button (measured: its report, runs 3 and 5). The dispute arrived with the cause, and that round cost $7.98.
- **Every block applied as drafted.** Plans 1 to 4 each carried their owners' changes as diffs, checked in a scratch tree with the pinned rustfmt, `doc_lint --root`, `falsifier_text_check.sh` and `wolf_gnome_wording_check.sh`. Review 1 §1 and review 2 §1 found the tree to match the blocks, and the two writers cost $1.58 and $1.17 (measured: their `result` records).
- **The gates had nothing left to find.** Both gates ran once a round, and each exited 0 on macOS and Linux (measured: `implementation-1` and `-2`, `documentation-1` and `-2`, both workers). The deleted note `notes/wolf-gnome/the-preview-theme-label.md` and its decisions section left no link for `doc-anchor`, since plan 1 gave its writer the sweep.
- **The macOS seam's cases ported in one vocabulary.** `tests/preview_theme_ui.rs` takes `PreviewThemeToolbarSeamTests.swift`'s cases, and TS1 and TS2 passed on `test-writer-1`'s first run (its run 1). This is the pattern [pane-modes-9](pane-modes-9.md) found for the group.
- **A recorded probe was reused across architects.** `architect-4`'s M9 was `architect-2`'s probe with three handlers added, which review 1 pointed it to, and it settled F1's mechanism in one probe run (plan 4 §3). Regina's per-invocation command records, not the repository, made that cheap.
- **The previous report's recommendation on the enable rule was carried.** [pane-modes-10](pane-modes-10.md) recommendation 4 asked that GNOME's control enable from the snapshot's preview and in-place rows, and plan 1 D2 does.

## What did not go well

Rework was $40.09 of $108.27: $7.98, $4.25 and $27.86 for the three round trips below. All three are premises about the app that the architect could not run, since its definition allows no `cargo` command that compiles on Linux (measured: `architect-1`'s system prompt). It measured GTK through a hand-built C probe and reasoned about the rest.

- **First round trip: the C probe was not the app (measured: plan 2 §2).** Plan 1's M3 found that an unfocusable dropdown button hands the keys back to the focused entry. The probe's `GtkMenuButton` had no menu, so GTK made it insensitive and skipped it, while the app's menu button took the keys (M7). `architect-2` and `test-writer-2` cost $7.98 and 22.7 minutes.
  - `architect-1` built the header bar by hand in C "laid out as `window.rs` builds it", across five probe versions and ten `regina on linux` runs (measured: its transcript). Nothing in the repository builds the app's own header bar for a probe, which is the GTK side of [flakes-and-followups-7](flakes-and-followups-7.md) recommendation 1, come up again.
- **Second round trip: B4's band was reasoned, not measured (measured: `coder-1`'s dispute, plan 3 M8).** Plan 1 §6 marked B4's band and the middle-click as "reasoned, not measured", yet its test writer's runs (§8 step 1) left out `titlebar_tabs`. The control narrowed the in-header tabs, the first tab's title inked x 498..562 inside the band, and B4 read 0.729. `architect-3` and `test-writer-3` cost $4.25 and 9.6 minutes.
- **Third round trip: a re-choice of the shown theme ran no Set Theme (review 1 F1 and F2).** Plan 1 ran the choice from `notify::selected` and told a set from a choice by a flag (its D4), though its own M1 printed that a set to the held position notifies nothing. No probe chose the row already selected (review 1, note 4). `architect-4`, `test-writer-4`, `coder-3`, `technical-writer-2` and `reviewer-2` cost $27.86 and 49.7 minutes.
  - The task file's item 3 says that "a dropdown set from the pane raises the same signal as a person's choice" and asks how the two are told apart. That this framing led plan 1 to one signal and a flag is a guess.
  - `specs/window-toolbar.md` says "A choice runs Set Theme on the active pane", and no sentence of it says that picking the checked theme is a choice. `PreviewThemeToolbarTests.swift` has no re-choice either (measured: `grep` for a re-choice there finds none), so macOS's behaviour comes from `NSPopUpButton` alone.
- **F2: every header widget moves a summed constant in the band smokes (measured: `git log -S` and review 1 §4).** `TB_HEADER_BUTTON_CLEARANCE_PX` in `smoke_headless/titlebar.rs` is a hand sum of the end group's widths, written out in its doc. Task 9 moved it from 240 to 320 (`a77a92ef`) and this task from 320 to 460, each time narrowing the header band three smokes read, and neither had a falsifier row until plan 4's HD4a, HL4a and HE7a.
  - Plan 3's `HT_TAB_TITLE_CLEARANCE_PX` in `titlebar_tabs.rs` is a second such constant, fixed from one capture of this layout. The next widget in the end group narrows the tabs again.
- **The reviewer's system prompt was 550 KB and 622 KB, 95% of it the list of agent commands (measured: `reviewer-1` and `reviewer-2`'s system prompts).** `reviewer-1`'s first turn wrote 507,785 tokens to the cache, where `coder-3`'s wrote 20,243, and the two reviews cost $29.99. Most of the listing is base64: the gzipped coder block in each of `test-writer-1`'s five and `test-writer-2`'s three commands, the C probes, and `coder-1`'s 52 KB request.
  - This is [pane-modes-9](pane-modes-9.md) recommendation 4 and [fixes-3-2](fixes-3-2.md) recommendation 5, come up again at three times the size; [pane-modes-10](pane-modes-10.md)'s reviewer cost $6.56. How much of the $29.99 the listing caused is a guess, though at about 500,000 tokens a turn it is most of every turn's context.
- **The falsifier driver was written again.** `coder-2` wrote `fz.py` and sent it base64 in each Linux command, and `coder-3` decoded it out of `coder-2`'s request to reuse it (review 1 note 3, review 2 note 4, measured: their transcripts). Captures under `/tmp` in a Linux snapshot are gone by the next `regina on linux` command, so each read its panics back from `target/fz/`. This is [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1, come up again.
- **The plan was again the largest cost.** `architect-1` spent $42.17 of $108.27 and wrote a 250,614-byte plan, against 96,562 bytes in task 9 and 183,565 in task 10. Every later architect and both reviewers read it, and plans 2 to 4 refer to it by section. [pane-modes-10](pane-modes-10.md) names no cause in the repository for this, and neither does this report, but the trend is three tasks long.
- **D11 has no test (review 2, note 1).** Every test selects and activates the same row, so a handler that read `activate`'s position in place of the list's selection would pass. A TD leg that runs `list.activate-item 0` alone while Manuscript is shown, expecting `manuscript`, would hold it.
- **A colour in plan 4 §3 was never measured (review 2, note 2).** Plan 4 gave Lighthouse's light `Normal` as `#f6f6f6`, citing `preview_appearance.rs`, whose `LIVE_NORMAL_BG` doc calls `#f6f6f6` "Lighthouse's light one" and then "neither appearance's `Normal`". HL4a's red read `#f1f1f1`. That the doc's wording misled the plan is a guess, and it cost nothing.
- **`notes/feat-list.md`'s row "Toolbar Edit / Edit in Place / Preview group" still has Linux `[ ]` (review 1 note 1, review 2 note 3).** Task 9 built the group on GNOME, and this task's instructions opened the file only where it lists the theme's label.
- **A recommendation for this task was not in its instructions.** [pane-modes-10](pane-modes-10.md) recommendation 4 asked that task 11 have `specs/window-toolbar.md`'s "Tests" name both front-ends' theme control tests. The task file opened only the control's section, so plan 1 D10 left "Tests" naming the group's files alone, as it still does. This is a miss of the task file, for the person who writes them.
- **The GNOME test README has 16 bytes left.** `crates/wolf-gnome/tests/README.md` went from 14,978 to 14,984 bytes and `crates/wolf-gnome/src/README.md` to 14,903 (plan 2 §7). [pane-modes-9](pane-modes-9.md) recommendation 5 is still open.

## Recommendations

1. **Let the architect build and run wolf-gnome on Linux.** In `.claude/skills/regina/agents/architect.md`, allow `cargo build` and `cargo test` with `CARGO_TARGET_DIR` under a `mktemp -d /tmp/p.XXXXXX` directory, which writes nothing in the workspace. Plan 1 could then have run its drafted TC, GT1 and `titlebar_tabs` against its own coder block, as `test-writer-1` and `coder-1` did. Both disputes were found by the first such run, so it would have saved $12.23, and a re-choice step would have been one more line (a guess).
2. **Say in `specs/window-toolbar.md` that choosing the theme the control shows is a choice.** One clause, that picking the checked theme runs Set Theme and makes it the default, and a re-choice step in `PreviewThemeToolbarTests.swift` beside GNOME's EB8. Plan 1 would then have had to measure a re-choice, and F1's $27.86 round trip is what that would have saved (a guess).
3. **Take the band smokes' header edge from the app, not from a summed constant.** Have the `WOLF_GEOMETRY_LOG` lines of `crates/wolf-gnome/src/window.rs` include the header's end group's x, and derive `tb_bands()` in `smoke_headless/titlebar.rs` and `ht_first_tab_band()` in `titlebar_tabs.rs` from it. Then a widget added to the end group changes no test constant and no assertion's reading, which cost review 1's F2 here and went unnoticed in task 9. Whether the log can name that edge cheaply is a guess.
4. **Cut agent commands short in the reviewer's mechanics, and let `regina on linux` take a file.** This is [pane-modes-9](pane-modes-9.md) recommendation 4 and [in-place-rest-4](in-place-rest-4.md) recommendation 4, come up again: 597 KB of `reviewer-2`'s 622 KB prompt was the listing. Quoting each command's first few hundred characters with its log path would bring the reviewer's first turn from about 500,000 tokens near the others' 25,000.
5. **Repeat recommendations, in the order to do them.**
   - Ship one falsifier driver under `tools/`, with a Linux mode that keeps its logs under `target/`: [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1, written again by `coder-2` and carried by hand into `coder-3`.
   - Make room in `crates/wolf-gnome/tests/README.md`: [pane-modes-9](pane-modes-9.md) recommendation 5, 16 bytes left.
6. **Small fixes for a cleanup round.**
   - Add the TD leg review 2 note 1 describes, so D11 has a falsifier.
   - Set Linux `[x]` on `notes/feat-list.md`'s group row.
   - Have `specs/window-toolbar.md`'s "Tests" name `PreviewThemeToolbarSeamTests.swift`, `PreviewThemeToolbarTests.swift`, `tests/preview_theme_ui.rs` and `smoke_headless/preview_theme.rs`, which is [pane-modes-10](pane-modes-10.md) recommendation 4's first bullet; the spec changes only in a task that names it.
   - Reword `LIVE_NORMAL_BG`'s doc in `smoke_headless/preview_appearance.rs` so it does not call `#f6f6f6` Lighthouse's.

### Decisions this task made

Plan 1 §3, with plan 2's D5 and plan 4's D4 in place of plan 1's, and plan 4's D11. Plan 3 made none.

- **D1. The control is a `gtk::DropDown`, its width the widest title's.** Its button shows the theme in a homogeneous `gtk::Stack` of every theme's title (M1), and its list keeps GTK's own rows, which put a check after the shown title (M2), where macOS puts a leading checkmark. A person sees the title in the header bar's bold button text, dimmed while disabled, and a list under it on a click.
- **D2. Enabled from the pages the pane view hosts, not from the layout's edit mode or the pane mode group.** `PaneHandle::preview_theme_state` reads the active pane's `page`, which `refresh_pane_state` sets from the snapshot's `previews` and `in_place` rows, the windows core's Set Theme acts on, as macOS's D2 does. A person may see the control enable a wake after the group shows Edit in Place, once the page comes.
- **D3. A choice runs `AppShell::set_preview_theme`, the Preview Theme commands' route.** That is `PaneOp::SetTheme` for the active pane through the pane view's `pane_op`, the op the strip's menu sent, then `tab.wake()`, whose full pass is the refresh the menu ran inline. The control is then set from the pane at the end of the wake that follows. A person sees the chosen title from the click on, and the pane's theme shows again at that wake.
- **D4. A choice is told from a set by its signal.** A choice runs from the `activate` of the dropdown's popup list, which a click on a row and Return raise for every row, the theme shown included, and which a set never raises (M9). `gtk::DropDown`'s `notify::selected` comes with a set and not with a choice of the row the dropdown holds, so nothing runs from it. A person who picks the checked theme runs Set Theme and makes that theme the default, as on macOS.
- **D5. The keys go back to the pane when the list closes.**
  - The open list takes the keys, so End and Return choose by key (M5). When it closes, by a choice, Escape or a click elsewhere, the shell gives the keys to the selected tab's command-line strip from the list's `closed`, through `PreviewThemeDropDown::connect_closed`, `AppShell::on_preview_theme_closed` and `focus_selected_strip`, as the title strip's menu did. Without that, GTK gives them to the primary menu's button (M7).
  - The dropdown's own button stays unfocusable, since GTK gives a focusable one the keys after Escape and after a choice (M3). The dropdown is not `can_focus(false)`, which would stop the list's key navigation (M3), and Tab does not reach the control.
  - A person sees no focus ring left on the control or on the primary menu's button. The keys are in the active pane after the list closes, even when they were in the sidebar before it opened, where on macOS they stay where they were.
- **D6. Room.** The header's minimum width grows by the control's width and a spacing, 141 px (M4): from task 9's 511 and 542 px to about 652 px with one tab and 683 px with the tab bar joined. The title, or the in-header tab bar, still gives way first. Since GTK centres the in-header tab bar between the wider side group, that bar narrows by twice 141 px at a given window width, to about 448 px at the 1280 px `cage` output.
- **D7. Before the first wake the control shows the first theme, disabled.** It is built over `PaneLayout::themes` with Traditional selected, where macOS's is empty until its first wake.
- **D8. The strip is an edit pane's again.** The file name runs the whole text span, a press anywhere on the strip is the strip's, and `PaneSample` drops the theme, so a theme change does not redraw a strip. No test pins the strip's lack of a label, as on macOS.
- **D9. The smokes open the list by a click and choose by End, End and Return** (M5). They read the theme the control shows by OCR and whether it is enabled by its look against the bar (M6), and TD tests the widget's own behaviour in a payload, as PI2 does the group's.
- **D10. `specs/window-toolbar.md`'s "Tests" is left as it is**, since the task opens the control's section alone. The tests are named in `crates/wolf-macos/Tests/README.md`'s pair list and `crates/wolf-gnome/tests/README.md`.
- **D11. The theme chosen is the one GTK shows.** The list opens with its first row focused whichever theme is shown, and Return there leaves GTK's dropdown on the theme it showed (M9 E). The choice reads the list's selected row, which GTK sets the dropdown to, so Set Theme runs with the theme the button shows. A person who opens the list and presses Return at once re-chooses the theme shown, which becomes the default.
- **The orchestrator's choices this task touches, as given.** A disabled control still shows a theme's name, dimmed, the active pane's or the default it would take. Themes are each pane's own, and a choice sets the active pane's and makes it the default. An Edit in place pane whose file is not Markdown shows no page and disables the control, and with the keyboard in an Edit pane beside a Preview pane the control is disabled. The control stands left of the group of task 9, and so left of the primary menu's button.

### What a person must look at on a display

On a GNOME desktop in light and dark appearance, with a dark and a light Neovim colorscheme:

- The control left of the pane mode group, its title in the header bar's text colour and dimmed while disabled, and its width the same for each theme. The moment a new window shows Traditional dimmed before its first wake (D7).
- A real click opening its list under it with the shown theme checked, a theme clicked in the list loading the page in it, and Escape or a click elsewhere closing the list. After each, the keys in the active pane, with no focus ring left on the control or on the primary menu's button (D5); and the first key in a list opened by the mouse only showing the list's focus (M5).
- With the keys in the sidebar's search field, using the control leaves them in the active pane (D5).
- Re-choosing the checked theme by a click on its row and by Return, after which a new preview takes that theme (D4).
- Opening the list by a click and pressing Return at once: the control keeps the theme it showed, and a new preview takes that theme (D11).
- Disabled over an Edit pane on Markdown, a text file in place, a terminal, the drawer and an empty tab; enabled over a Preview and an Edit in place pane; disabled with the keys in an Edit pane beside a Preview. Following a click on another pane, a command, `:e` of another file and a tab switch, on a local and a remote tab.
- The tooltip "Preview theme" on hover, and Orca reading the control.
- A window narrowed to its minimum, about 652 px with one tab and 683 px with the tab bar joined, the title or the tab bar giving way first; and the in-header tab bar's narrower tabs (D6).
- A page's title strip: its file name running to the strip's end, no theme name or chevron, and a press there arming a pane drag (D8).
