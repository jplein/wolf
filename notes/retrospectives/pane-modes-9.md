# Retrospective: the GNOME header bar's pane mode group (pane-modes task 9)

Last verified at commit `9eddd0add5af797b9970d9c9863a5f3630831139`.

Task 9 of the pane-modes request, `c02-mode-toolbar-gnome`, put an `adw::ToggleGroup` of Edit, Edit in Place and Preview at the end of GNOME's header bar, left of the primary menu. It also added the person's shapes as symbolic icons in `resources/icons/toolbar/`, installed by `flake.nix`, and GNOME's sentences in `specs/window-toolbar.md`. `coder-2` landed the code and tests in `a77a92ef`, `technical-writer-1` the documents in `f8f22b11`, and the notes pass `12ce8dbe` and `9eddd0ad`.

The flow took one round trip: `coder-1` returned `rejected` on plan 1's PT4, and `architect-2` wrote plan 2. Every gate passed on both workers on its first run, in both rounds (measured: the eight gate logs). Review 1 approved with three notes, and the notes pass fixed all three.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $25.55 | 193   | 61.9    |
| `test-writer-1`      | $8.75  | 93    | 34.5    |
| `coder-1`            | $1.69  | 33    | 13.0    |
| `architect-2`        | $4.26  | 47    | 12.4    |
| `test-writer-2`      | $0.60  | 11    | 1.9     |
| `coder-2`            | $2.52  | 40    | 23.0    |
| `technical-writer-1` | $3.05  | 54    | 5.4     |
| `reviewer-1`         | $7.15  | 52    | 7.0     |
| `test-writer-3`      | $0.33  | 7     | 0.5     |
| `coder-3`            | $0.40  | 12    | 2.3     |
| `technical-writer-2` | $0.42  | 11    | 1.0     |
| Total                | $54.72 | 553   | 162.9   |

## What went well

- **`regina on linux` let the architect measure GTK before planning.** Plan 1's M2, M3 and M5 came from C probes against the flake's GTK 4.22.4 and libadwaita 1.9.3 under `cage`. They held in the app: `coder-1`'s run put the group at x `1006..1119` against M5's `1006..1120`, and the disabled group's colours matched M2's shape. M3 also found that GTK's parser for named icons fills a stroked path, which decided the outlined preview icon before any code was written.
- **The sidebar toggles were a model the plan could copy.** `crates/wolf-gnome/src/sidebar/sidebar_toggles.rs` already claims each press in the capture phase and never connects to `active`, so the new `PaneModeToggles` took that pattern whole (D3, D4). Review 1 §1 found `pane_mode_ui.rs` byte-identical to plan 1's coder block, and the block applied unchanged.
- **A shared vocabulary made the pure table cheap.** `pane_mode_ui.rs`'s PS1 to PS8 take `PaneModeToolbarSeamTests.swift`'s cases and ids, and `crates/wolf-macos/Tests/README.md` lists the pair under "Cases shared with wolf-gnome". `coder-1` ran the table at `10 passed` on the first try.
- **The packaging tests had a pattern to copy.** `icons_dir` follows `init_lua_path`'s branches, and PI3 joins `INSTALLED_ICONS_RELATIVE` as test 1 of `crates/wolf-gnome/tests/packaged_layout.rs` joins `INSTALLED_INIT_LUA_RELATIVE`. The Linux gate's `package-layout` step ran PI3 with no wiring of its own (measured: `implementation-1.linux.log`).
- **The smoke README's OCR rule saved a rejection.** Plan 1 told `test-writer-1` to return `rejected` if P0 lacked `pmquince`, and tesseract read it as `pmgquince` (its runs 4 and 5). The rule in `crates/wolf-gnome/tests/smoke_headless/README.md`, "When a drawn word misreads, a smoke asserts another word or a fragment that reads", let it switch to `quince` and go on.
- **`tools/nvim-probe.sh --wolf` measured the dispute in one command each.** `coder-1` found the `scrolloff` gap with one probe, and `architect-2`'s M9 measured both step orders through `init.lua`'s own helpers in one more. That kept the round trip to $4.86.
- **The previous report's recommendation for this task was carried.** [pane-modes-8](pane-modes-8.md) recommendation 3 asked that task 9 read preview-ness from the windows report and hold over a report of another buffer; plan 1 D1 does both.

## What did not go well

- **One round trip, on a gap in `runtime/nvim/init.lua` older than this task.** PT reads Neovim's in-place list through the window's `&l:scrolloff`, `0` while listed and `-1` after. `coder-1`'s PT read `0 0 pmdoc.md` at N3, an Edit pane, after Edit in Place, Preview and Edit (measured: its readings and its probe).
  - The cause, measured by M8 and M9 of plan 2: `_G.wolf_set_in_place` gives the window back its value through `vim.wo[win][0]`, which writes the slot of the buffer the window shows. On that path it shows the preview's scratch, so `pmdoc.md` keeps its `0`.
  - `specs/edit-in-place.md` says a window "takes back its own when it leaves the list", so `init.lua` falls short of a spec. No test covers that path: W5, `scrolloff_is_zero_while_listed_and_its_own_after`, takes `turn_plain` on the buffer the window was listed on.
  - Plan 1's M6 measured the readback with a direct list change and no buffer switch, which is why the plan missed it (measured: M6's command against M9's). The rework was `architect-2` and `test-writer-2`, $4.86 and 14 minutes; `coder-1`'s green runs stood and `coder-2` cited them.
- **The gap is still in the tree.** Plan 2 D12 reordered PT so no click goes from Edit in Place straight to Preview, and recorded the gap in `notes/runtime-nvim-decisions-edit-in-place.md#the-refit`. Review 1's first note for this report names it for a task of its own, and no test covers the path (measured: `coder-2`'s "Not exercised").
- **The plan was again about half the cost.** `architect-1` spent $25.55 of $54.72 in 62 minutes, of which 8.9 were tool calls (measured: the gaps between its tool calls and their results). The rest went to drafting a 96,562-byte plan that carries the coder's change as a diff. As in [pane-modes-8](pane-modes-8.md), that drafting is what kept the coder cheap, so this names no cause in the repository.
- **`test-writer-1` cost $8.75, against $1.29 in task 8.** Plan 1 gave it a block for `titlebar.rs` alone, so it wrote about 1,600 lines of tests from the plan's prose, compiled against a stub module it sent in each of its eleven Linux commands. Two of its clippy findings, `E0599` on `adw::Toggle::name()` and `cloned_ref_to_slice_refs`, were in code no plan run had compiled, and the OCR misread cost two more PT runs (measured: its report). That a block of tests in plan 1 would have cost less overall is a guess.
- **The falsifier driver was written again.** `coder-2` wrote a Python `fz.py` that replaces one quoted whole line, runs the test and restores by checksum, and sent it base64-encoded in each of eight `regina on linux` calls (measured: its report, "How the falsifiers ran"). This is [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1, come up again.
- **Falsifiers that starve PT's readbacks ran near the command limit.** `test-writer-1` made a missing readback not end PT's scenario (its departure 2), so under PT0b and PT2b every later readback waits out its timeout, 160 to 180 s against PT's 34 s. One batch of five PT reds took 458 s of the 600 a `regina on linux` command gets (measured: `coder-2`'s transcript and report).
- **The reviewer's system prompt was 198 KB, 175 KB of it the list of agent commands.** Each of `test-writer-1`'s eleven requests carries the stub module whole, and `architect-1`'s carry its C probes as base64 (measured: `reviewer-1`'s system prompt). This is [fixes-3-2](fixes-3-2.md) recommendation 5, come up again; how much of `reviewer-1`'s $7.15 it cost is a guess.
- **Six of plan 1's 44 "first assertion it should trip" cells were wrong.** PS2a to PS2c, PS4a, PS8b and PG2b each tripped an earlier case of the named test, since the test writer chose each loop's order after the plan was written (measured: `coder-2`'s report). Each cost a reading, and none was a dispute, so this recommends nothing.
- **Two READMEs are left with almost no room.** `crates/wolf-gnome/tests/README.md` is at 14,978 bytes and `crates/wolf-gnome/src/README.md` at 14,932, against 15,000. `technical-writer-1` dropped a link from its new gap bullet to fit the first (measured: its byte table), and task 11, `d02-theme-toolbar-gnome`, describes its tests in the same file.
- **A task-file premise was wrong.** The instructions say the header bar's text colour "follows the colours the header bar takes from Neovim". `technical-writer-1` found that `notes/wolf-gnome/window-structure.md` has the bars' foreground as libadwaita's, for the scheme `appearance.rs` resolves, and left the clause out (measured: its report). It cost nothing here.

### The notes pass

Review 1 listed three notes to fix, one per owner, and the pass fixed all three. `test-writer-3` cost $0.33, `coder-3` $0.40 and `technical-writer-2` $0.42, $1.15 in all; no owner was invoked with no note. `check-implementation-notes` and `check-documentation-notes` skipped neither gate, since `technical-writer-2` was sent by `gate-implementation-notes` and this report by `gate-documentation-notes`.

- **Note 1, the comment on `fixture_guards.rs`'s `],` line.** The table is inside `fixture_rows!`, which rustfmt leaves alone, so nothing placed the comment (measured: `test-writer-3`'s report). Nothing else in the repository invited it, and this recommends nothing.
- **Note 2, "as that command's menu item does" in `specs/window-toolbar.md`.** Task 8 wrote the sentence for macOS, and plan 1's list of the spec's GNOME edits did not sweep it, though the task file says GNOME has no menu item for these commands. That task 8's macOS-first wording invited it is a guess.
- **Note 3, `resources/icons/README.md` reading as if the symbolic files enter the macOS bundle.** It was the writer's wording beside a new paragraph, and nothing in the repository invited it.

## Recommendations

1. **Mend `init.lua`'s `scrolloff` restore for a window that leaves the list on another buffer.** This is review 1's first note for this report and plan 2 D12. In `_G.wolf_set_in_place` of `runtime/nvim/init.lua`, keep the value per window and buffer and restore it when the window shows that buffer again, with a core test of Edit in Place, Preview and Edit beside W5 in `crates/wolf-core/tests/edit_in_place_frames.rs`. Then `specs/edit-in-place.md` holds on every path, PT's readback is a true witness on any step order, and a smoke can take the direct path that cost this task's round trip.
2. **Measure a smoke's readback along the smoke's own step order.** Add to the standing rules the task files carry: a premise that a readback tells one state from another is measured through `init.lua`'s helpers in the order the test takes, as plan 2's M9 did with `_G.wolf_open_preview` and `_G.wolf_edit_source`. Plan 1's M6 measured a direct list change; M9 took one command, and in `architect-1` it would have spared the $4.86 round trip.
3. **Ship one falsifier driver under `tools/`, with a Linux mode that budgets time.** This is [drag-and-scroll-5](drag-and-scroll-5.md) recommendation 1, come up again, with `coder-2`'s `fz.py` as one more start. Have it run each red in its own `regina on linux` call, or print each red's seconds, since a batch of five PT reds took 458 of 600 s here.
4. **Cut agent commands short in the reviewer's mechanics.** This is [fixes-3-2](fixes-3-2.md) recommendation 5, come up again: 175 KB of `reviewer-1`'s 198 KB system prompt was the listing, most of it eleven copies of one stub module and base64 probes. Quoting each command's first few hundred characters with its log path would keep the reviewer's prompt near the others' 35 KB.
5. **Make room in `crates/wolf-gnome/tests/README.md` before task 11.** It has 22 bytes left, and task 11 adds GNOME tests for the theme control. Cut what fails the two-question test of `CLAUDE.md` there and in `crates/wolf-gnome/src/README.md`, which has 68, as [pane-modes-7](pane-modes-7.md) recommendation 3 asked for the macOS tests README.
6. **Test the show at a tab switch on its own.** This is review 1's second note. `AppShell::apply_selected_tab`'s `show_pane_mode()` never decides alone what a test sees, since the selected tab's next wake shows the same mode. A test hook that makes that wake hold would let PB fail when the switch's show is removed, which no falsifier can do now (plan 1 §6, "Not tested").
7. **Check the symbolic icons as GTK draws them.** This is review 1's third note. PI1 in `crates/wolf-gnome/tests/pane_mode_icons.rs` renders with `rsvg-convert`, which draws strokes, while GTK fills them (plan 1 M3), so a stroke put back in a symbolic file passes PI1. Extend PI2's payload in `smoke_headless/pane_mode_toggles.rs`, which already loads the icons through GTK under `cage`, to render each and compare its alpha with the dark file's.
8. **For the person who writes the later task files.**
   - Task 11 opens `specs/window-toolbar.md` for GNOME's theme control: name the sentences task 10 wrote for macOS alone, as note 2 found one here.
   - Say the header bar's foreground is libadwaita's for the resolved scheme, not Neovim's, as `technical-writer-1` found.
   - Name D12's gap as a task of its own, recommendation 1.

### Decisions this task made

Plan 1's D1 to D11 and plan 2's D12, in full, as `coder-2`'s report repeats them:

- **D1. The group reads what macOS's reads, by the same rule.**
  - The active pane, the drawer and the pane's mode come from the layout the tab's pane view last read. Whether it shows a terminal comes from the pane view's terminal panes, whether its window shows a preview from the snapshot's `previews`, and whether its buffer is Markdown from `Snapshot::is_markdown_active`.
  - The group holds, changing nothing, when the snapshot's generation moved since the one read before the last full pass's sync, and when Neovim's current buffer is a preview scratch or not the buffer the active pane's window shows.
  - A person sees the group keep the old kind for the moment a focus or a preview change is in flight, as on macOS, and never a kind read off another window's buffer.
- **D2. Each tab keeps its own mode, and the one header bar shows the selected tab's.** Every wake of every tab reads that tab's mode, background tabs included, and keeps it on the tab. The group shows the selected tab's at each of its wakes and when a tab is selected, through `apply_selected_tab`. A window with no selected tab shows the group disabled.
- **D3. A click never selects.** A capture-phase gesture claims the press, so the toggle shows no pressed look and the group's own activation never runs. The shell runs the clicked toggle's command through `AppShell::dispatch_command`, as `:WolfEdit`, `:WolfEditInPlace` and `:WolfPreview` do, so a gate's refusal shows its toast. The selected toggle changes only when a wake reads the pane changed.
- **D4. The keys stay where they were.** The group is built `can_focus(false)`, and no press reaches its toggles, so a click moves no keyboard focus, the search field's included.
- **D5. The icons are the person's shapes as symbolic files of `resources/icons/toolbar/`.** The edit and edit-in-place files are their dark files' bytes, and the preview's file is the dark eye with its stroke written as a filled even-odd outline. GTK draws each in the header bar's text colour and dims it in a disabled group, and `pane_mode_icons.rs` keeps each one to its dark file's shapes.
- **D6. Where the icons are found**: `<exe dir>/../share/wolf/icons` when that is a directory, else the checkout's `resources/icons/toolbar/`. `flake.nix` installs the three files there.
- **D7. Names.** Each tooltip is its command's registry title, which libadwaita also gives the toggle's button as its accessible label. The icon names are `pane-mode-<kind>-symbolic`, and the toggles are named `edit`, `edit-in-place` and `preview`.
- **D8. Room.** The group stands left of the primary menu. It raises the header's minimum width from 391 to 511 px with one tab and from 422 to 542 px with the tab bar joined. As the window narrows, the title or the in-header tab bar gives way first, and no button narrows.
- **D9. An empty tab enables the group with Edit selected**, since its `Untitled.md` buffer is Markdown (measured: PB's Q1).
- **D10. A tab's wake reads the snapshot's generation before its sync, as macOS's does.** A snapshot write during the sync then holds the group and leaves the next wake a full pass. A person sees no difference.
- **D11. An assistive-technology activation of a pane mode toggle shows it selected while the pane keeps its kind, until the selected tab's next wake**, as the sidebar group's does. Pointer clicks never reach it.
- **D12. The `scrolloff` gap in `init.lua` stays as it is, recorded and named for a task of its own.**
  - Take an Edit in Place pane to Preview and then to Edit, by the group, the palette or the Ex commands. Its window then keeps `scrolloff` `0` on its buffer, where `specs/edit-in-place.md` has it take back its own.
  - A person who sets `scrolloff` in `init_user.lua` sees that pane keep no margin of lines around the cursor, and under `init.lua`'s global `0` nobody else sees a difference. PT reaches every toggle by a path that avoids the gap.
- **The orchestrator's choices this task touches:** a click runs the command of that name on the active pane, and a click on the selected one does nothing. Each tooltip is its command's title, an empty tab counts as Markdown, and there is one file of each icon, recoloured by GTK. The group stands left of the primary menu's button.

### What a person must look at on a display

On a GNOME desktop in light and dark appearance, with a dark and a light Neovim colorscheme:

- The group at the header bar's end, left of the main menu, under the desktop's own window controls. Its icons in the header bar's text colour, dimmed while disabled; the selected toggle's look; the eye's outline at 16 px.
- A real click on each toggle: no pressed look, the pane changing and the clicked toggle lighting once it has, and the keys still in the pane, or in the search field when focus was there.
- The tooltips on hover, and Orca reading each toggle's title.
- A window narrowed to its minimum: the title, or the joined tab bar, gives way first, and the window stops at about 511 px with one tab and 542 px with two under `tabs`.
- Disabled with none selected over a terminal pane, the drawer and a text file. Enabled on Edit in an empty tab, where a click changes the pane under the "no folder open" view.
- The group following `:e` of another file, a click on another pane, a restored tab and a tab switch, on a local and a remote tab.
- `./tools/wolf-package-smoke.sh` on a host with `/etc/fonts` and a graphics card, and the installed app showing its icons.
