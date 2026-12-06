# wolf-gnome/tests/smoke_headless

The `smoke_headless` test binary, with [`main.rs`](#mainrs) as its crate root. It holds the smokes that launch the built app under `cage`, and the compositor-free guards over them. The crate's other tests, and what is deliberately not smoked, are in [`tests/README.md`](../README.md); what no test proves is in [What is still unproven](../../../../notes/crates/wolf-gnome/tests/what-is-still-unproven.md); why the smokes run this way is in [The headless smoke test](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#the-headless-smoke-test).

## Files

#### `main.rs`

**Covers**

- The binary's shared harness. Its smokes launch the built application under `cage` and assert on OCR, pixels, readbacks, files or the exit status. Its helpers, `RESIZE_OUTPUT_FRAGMENT`, the prelude's `quit_app` and `smoke_strip_layout`, the pane strip's layout as the app measures it, among them, carry the [Smoke conventions](#smoke-conventions).
- The harness guards: `cage` spawns only through `cage_command`, cages are isolated, slots bound concurrency, launches wait for readiness, the appearance pin holds, the column cap cannot bind at the OCR geometry, and no two scenario exit bands overlap.

**Decisions**

- `CAGE_SLOTS` is per process, so a cage smoke belongs in this binary, where the slot bound counts it.

**Gotchas**

- `--exact` takes `<module>::<name>`, as in `editor::window_renders_typed_text_under_cage`; the guards here keep bare names.
- Every `*_under_cage` test is a cage smoke and every other test a compositor-free guard; `passed` counts both.
- The source-scanning guards read the crate's test sources at run time: a `cage` spawned under `tests/` outside `cage_command` fails `cage_is_only_spawned_through_the_isolating_helper`, and a declared module left unread fails every source-scanning guard.
- A failing smoke keeps its runtime directory, with its captures and `cage.log`, and prints its path and the log's tail, whose length [Diagnosing a smoke](#diagnosing-a-smoke) sets.
- Spell checking is off in every smoke, so OCR reads glyphs not undercurls; see `seed_smoke_spell_override`.

#### `close_pane.rs`

The Close Pane smoke, as its module doc describes: Ctrl+Shift+W on a modified last pane keeps both Neovims and leaves E37 in its `:messages`. It clicks nothing, because keys reach the selected tab after a restore, a premise exit 191 checks.

#### `close_tab.rs`

The Close Tab smokes, whose scenarios the module doc gives. The no-answer smoke makes its Neovim's `_G.wolf_close_tab` answer no boolean, so the ask gets `NoAnswer`, and has that Neovim name its swap file, which must outlast the app's exit, since an unchecked close kills Neovim rather than sending `qa!`. The drain smoke tells the queuing tab's close from the new tab's by the queuing tab's Neovim pid, since either close leaves two Neovims.

The close button's x is `CT_CLOSE_BUTTON_INSET_PX` left of the output's right edge, and a background tab shows its button only while hovered. Exit 184 or 185 can mean the click missed the close button, and then the inset is what to fix, not the code.

#### `close_window.rs`

The Close Window and Quit smokes, whose scenarios the module doc gives, with the background second tab modified. `quit_asks_every_window_under_cage` opens window 2 from the palette, and a readback of its buffer's name proves the keys reach it; `:WolfCloseWindow` there shows that Close Window asks only its own tabs.

#### `compose.rs`

Input-method smokes: composed text reaching Neovim, and a control chord typed while a compose sequence is pending.

#### `config.rs`

Configuration smokes: `wolf-config.yaml`'s font size and appearance reaching the grid and Neovim, and the column cap with the full-width toggle.

#### `drawer_divider.rs`

The drawer divider's smokes, whose scenarios the module doc gives, dragging through [Pointer injection](#pointer-injection). They read back Neovim's window heights and the drawer shell's `stty size`, and no assertion reads a pixel. The shrink-and-grow smoke checks that the shrink's clamp to the editor's floor was not taken for a drag.

#### `editor.rs`

Editor smokes: typed text, the file and buffer pickers, the empty state, a new untitled buffer, the command palette, Enter typed inside the overlays' search delay, navigation history, completion, messages and the confirm prompt, the clipboard, and saving, Save As's pinned buffer included. The search-delay smoke never empties an entry, since GTK emits `search-changed` at once for an empty one. The multi-line message smoke also reads the toast's box from the capture's pixels: as wide as its widest line's cells, a wide character paying two, plus the padding on both sides, and no wider.

#### `extras.rs`

The per-tab and per-pane extras' smokes, whose subjects the module doc gives, each over the saved state frozen at its capture moments. `preview_scroll_survives_a_close_and_relaunch_under_cage` wheels the restored page further, so its quit must save the restored scroll plus that wheel, and a restored scroll never applied does not pass.

Each smoke's legs require their evidence through `Evidence::require`, which also fails a run that exited non-zero once all of its evidence exists, so a quit that hangs or crashes after the last readback fails.

#### `file_open.rs`

The `wolf` command's smokes, as the module doc describes. They fail when the `wolf` beside the app binary is absent ([Building and testing](../../../../build.md#building-and-testing)). `wolf D` from the empty state fills the empty current tab, and `wolf FILE` lands by each [§5.2](../../../../specs/cli-and-file-open.md#52-choosing-the-pane) rule, one tab per rule.

A terminal pane's shell sees its tab's `WOLF_TAB_ID`, distinct per tab, and its `wolf` lands in that tab through the whole-tab split; a stale ID goes to the file's project. With no app running, `wolf FILE` launches the app beside it, which restores both planted windows, adds none for the command's directory, and places the file after the restore. A restored open drawer whose shell cannot start holds back neither readiness nor a later `wolf FILE`. That smoke exports `SHELL` naming no file on a line of its own before a bare `"$WOLF_BIN" &`, since `every_launch_waits_for_readiness_before_its_first_input` recognises a launch only in that form.

`wolf --wait` serves `git commit` typed into a tab's terminal, committing the typed message on `:wq`, and one from outside Wolf, which `:cq` aborts with no commit. `:wq` on a tab's last pane, which closes that tab alone, still exits the waiting `wolf` `0`.

#### `fixture_guards.rs`

The guards behind the fixture-naming rule in [Smoke conventions](#smoke-conventions). A smoke that OCRs a capture registers each term it asserts on in `ASSERTED_OCR_TERMS`, which the guards check every fixture against.

`RELAUNCH_FIXTURE_NAMES`, built with `fixture_rows!` from the consts themselves, lists every fixture and readback a smoke that owns an `ASSERTED_OCR_TERMS` row puts in its cwd, because the tree sidebar draws each by name. A smoke that OCRs nothing registers nothing in either table, and one that OCRs only another smoke's terms keeps the rows it has, unchecked. `EXEMPT_FIXTURE_NAMES` holds the fixtures named for their own smoke's term that `write_relaunch_fixtures` writes, each under its exemption in `restore_fixture_names_cannot_satisfy_their_own_assertions`.

`main.rs`'s `write_relaunch_fixtures` checks each name it writes through `assert_fixture_registered`, so a missing row fails that smoke before its cage starts. A fixture written any other way is not checked.

#### `frame_stats.rs`

The frame-time instrument's smokes, each typing bursts with `WOLF_FRAME_STATS` armed and reading the report file the application appends to. The first covers the live typing path. The second types command-line bursts, which change the pane's paint sample at most at `:` and `Escape` but redraw the command-line strip on every keystroke, and then the one pane must have drawn on fewer than half the frames the strip drew, so a pane queued on every wake fails it.

#### `geometry_log.rs`

The geometry-log smoke: two launches in one cage. The first, with `WOLF_GEOMETRY_LOG` removed, must log nothing. The second, with it on, must log lines that parse, no two consecutive ones identical, and the last before the app is idle must put the overlay at `OVERLAY_ORIGIN_X_EXPECTED`, `OVERLAY_ORIGIN_Y_EXPECTED` over the rest of the output. So a layout change that moves the pane area fails here, with the new bounds in its message.

#### `header_bar.rs`

The header bar's contents smoke: one keyboard-only launch, so no pointer hover reaches the capture, and one capture before any key. The header band's columns are read as ink against the bar's own background, the dominant colour of the span the titlebar smokes read as one flat fill. The run of ink holding the Search toggle's centre must start where the group follows Back/Forward, within half an image button, and nothing may lie right of it, so the start holds Back/Forward and the group alone, as the macOS toolbar does. Then `Ctrl+Shift+O`, a query and Enter must open the fixture, read back as Neovim's buffer name.

#### `ink.rs`

The ink mask the symbols tests measure glyphs with: which pixels of a window are ink, and the two measures between masks. [`symbols_fallback.rs`](../README.md#symbols_fallbackrs) compiles this file through `#[path]`, so the smoke and the pixel test read glyphs the same way.

**Decisions**

- A match is the one-pixel-tolerant `ink_distance`, a difference the exact `ink_xor`: the hex box sits inside U+F07B's solid ink, where a tolerant measure reads the two as near.
- Both panic on masks of different sizes. `Mask::of` asserts nothing, so each caller checks its own premises.

#### `lighthouse.rs`

Not a smoke: it re-exports [wolf-test-support's Lighthouse oracle](../../../wolf-test-support/src/README.md#lighthousers), read in the test process only, which is why the packaged smokes scrub its variable from the cage. Its `stage_init_lua` stages the checkout's `init.lua` beside a copy of the pinned colorscheme, for a smoke that runs the real Lighthouse.

#### `new_tab.rs`

The New Tab smokes, as the module doc describes. New Tab's empty tab has a live Neovim at `HOME`, the empty-state page, no sidebar, and `wolf` in its bar entry and in the header once it is the window's only tab.

No Ex command is typed before a capture in the tab it shows, since the cmdline strip would draw the runtime dir's path.

#### `open_folder.rs`

Open Folder and New Window smokes, as the module doc describes. The [§7](../../../../specs/application-state.md#7-new-windows-and-tabs) smokes plant a launch window at a size neither the default nor the output's; under `cage` it is maximized, so New Window also proves a maximized window lends its normal size.

#### `packaged.rs`

The `#[ignore]`d packaged smokes, which drive the store binary `nix build .#wolf-gnome` installs, scrubbing every devShell export the artifact supplies itself: a clean OCR launch, an A/B against the checkout binary over the two vendored Lua trees, a preview pane, and a terminal pane whose shell gets `TERM=xterm-ghostty` and the package's `TERMINFO`, with `infocmp -x xterm-ghostty` succeeding there. The A/B reads Lighthouse's colours through [`lighthouse.rs`](#lighthousers). The Linux gate's `package-smokes` step and `./tools/wolf-package-smoke.sh` both run them, selecting them with the filter `packaged::`.

#### `panes.rs`

Pane and layout smokes: splits, focus moves, closing panes, `:q` and `:qa`, the per-pane status bar, and native tabs, where each tab must run a Neovim process of its own, New Tab's must not start in the selected tab's directory, and closing one must shut that Neovim down. A file saved in one tab must reload in another when it is selected, through the focus trigger's `:checktime` alone.

Of two tabs, `:q` on one's last pane and `:qa` in a split one must close that tab alone, leaving the window and the other tab's Neovim. In a one-tab window `:qa` closes the window, through `tabs_ui::close_outcome`'s last-tab arm.

#### `pointer.rs`

Pointer smokes, driven through [Pointer injection](#pointer-injection) and read back from Neovim: click, drag, wheel scroll, click-then-close keyboard focus, and a divider drag across a relayout.

#### `preview.rs`

Markdown preview smokes: opening a preview and returning to the source, a link click that also makes the preview it repoints active, a click in a preview's page, or in its top padding gutter, making it active, read from Neovim's current window and from the strips' pixels, an unsaved buffer, the configured appearance, a view created after launch, Ctrl+Shift+P and Ctrl+Shift+W still firing after a click in the preview, and Preview and Edit in Another Pane reusing the other pane, where a press from a lone pane splits. Its guard keeps the smokes' burst delay below the coalescer's trailing delay.

#### `preview_margins.rs`

The preview's content-width smoke, read from raw pixels and the frozen window state, with no OCR. One launch at `FULLWIDTH_SMOKE_FONT_PT`, where the cap binds, previews a code block above several viewports of one-line paragraphs in a lone pane. The page's background must span the pane below the strip with the code block on the capped grid rect, `:WolfFullWidth` must widen the block to the pane less its padding, and a second toggle must bring it back. A wheel over the left side margin must then scroll the page, read from the saved preview scroll; every failed assertion is reported by its ID.

#### `preview_render.rs`

Preview rendering smokes read from raw pixels: fenced-code highlighting, the code block's background in each configured appearance, the baseline grid under inline code and the baseline below h3, h4 and h6 headings, and the file picker drawn over a live preview, with guards on the thresholds those pixel readings use.

#### `preview_trust.rs`

The preview-trust smokes, read from raw pixels, the cage log and the frozen window state, with no OCR ([Preview trust](../../../../specs/preview-trust.md)). `hostile_preview_runs_no_script_and_keeps_its_document_under_cage` previews a document whose script and `onerror` attribute each paint a box, whose linked stylesheet file paints another, and which aims a timed scripted navigation and a meta refresh at a page of a third colour. No marker colour may show, the page's background must span the pane, and a wheel over the page must still save a scroll, so the app's scroll report runs on it; every failed assertion is reported by its ID.

The markers paint boxes, not the page, so the background check judges the navigation alone. The policy and markup-off each stop the script alone, so the script check reddens only with both removed ([why](../../../../notes/crates/wolf-gnome/tests/what-is-still-unproven.md)).

`refused_preview_link_says_why_in_the_toast_under_cage` clicks an `ssh:` link with a real pointer. LR1 finds `SCHEME_REFUSAL` in the cage log, so the click landed and was refused, and LR2 finds its `refusal_message` in a `:messages` readback, so core echoed why. No smoke clicks a link the launcher takes: under `cage` it does nothing observable, and on a developer's host it would open their browser.

#### `recovery.rs`

Recovery smokes: a crashed Neovim restarted with its file, a stalled one raising the stall overlay, the crash overlay's Restart button recovering a Neovim whose respawns keep failing once core's `AUTO_RESTART_LIMIT` has stopped the automatic attempts, and a background tab's Neovim killed while another tab is selected, which must restart that tab alone with its file while the other tab's Neovim lives on and the window keeps both tabs.

#### `refusals.rs`

The refusal smoke, one launch over a fixture made read-only before the app starts: Ctrl+Shift+S on it, then `:WolfEdit` on its edit pane. RF1 finds the write's `E45` in a `:messages` readback, so core echoed Neovim's error answer, and RF2 a cage-log line holding both `nvim_command failed` and `E45`, so core's `tracing` warning reached stderr. RF3 finds `edit_press`'s refusal in the readback, so the front-end's refusal reached the toast. Nothing is OCRed, and a process that may write the fixture anyway, such as root's, fails a precondition rather than an assertion.

#### `restore.rs`

Session-restore smokes, each two launches in one cage, the second reading what the first saved: the pane layout, a lone file, tabs, each restored with a Neovim of its own that holds its own file, dragged divider weights, and two windows, saved in stacking order with their tabs, active tabs and a zoom, and restored with the frontmost in front on its saved active tab.

Two more launch once: over a stale `state.json` and `state.json.tmp`, which must be gone once the app is ready, with nothing of them restored; and over a planted state of three windows, which the save at the quit must list in the planted order.

#### `scrub_lists.rs`

The packaged smokes' scrub lists, the devShell exports removed from a packaged launch. [`flake_exports.rs`](../README.md#flake_exportsrs) compiles this file through `#[path]`, so its guard reads the lists the packaged smokes use; which list takes which export is in the [`flake.nix` notes](../../../../notes/flake.nix.md#shellhook-exports).

#### `search_toggles.rs`

The search panel's toggle smokes, one each for case, regex, an invalid regex such as `foo(bar`, which must show rg's error and then be found literally with regex off, and all files. The module doc gives how they read the band, why their estimated click targets are safe, and the restored-panel smoke.

#### `sidebar.rs`

Sidebar and search smokes: the file tree, the project-search panel and its chord, Escape stopping a search a fake `rg` keeps streaming, read from the fake's log, the sidebar toggle, a typed `:cd` re-rooting the sidebar, an Open Recent row from a folder tab opening a fresh window on a folder with no project state, and the window title.

#### `sidebar_toggles.rs`

The header bar's toggle-group smokes. One clicks the toggles through [Pointer injection](#pointer-injection) to switch, hide and show the sidebar, a Search click putting typed keys in the field; the other moves the group with Ctrl+Shift+B, Ctrl+Shift+F and `:WolfSidebarShowProject`. The sidebar's state is OCR of the sidebar band, and the group's is the raw pixels of the header bar's start, compared between captures of one run, so neither smoke navigates after its first capture.

The click targets are derived from libadwaita 1.9.3's header metrics, not from a probe, which is safe only because a click that misses the group moves no sidebar and fails.

#### `split_commands.rs`

The split-command smokes: from an editor, a terminal and a preview pane, the palette's Split Vertical and then, in the new pane, Split Horizontal must save a root of `vertical[pane, horizontal[pane, pane]]` whose every pane is of the first pane's kind. A saved pane carries no session id, so a new session is wolf-core's `split_commands.rs` question, and so is the drawer, whose split the front-end drops.

#### `symbols.rs`

The symbols-face smoke: one launch at the smoke config shows `M` and the icons U+F07B, U+E0A0 and U+F401 in an editor buffer, set through `nr2char`, and in a `:terminal` whose shell prints them. In each `grim` capture, `M` must match DejaVu Sans Mono alone, every icon the symbols face alone and not the hex box, and U+F401 must differ from DejaVu Sans Mono alone. Its masks and measures are [`ink.rs`](#inkrs)'s. The references are painted in the test process through `wolf_gnome::paint`, on the surface kind each pane paints on, and the preconditions hold the grid origin and the cell to the values the pointer smokes use.

#### `tab_bar.rs`

The tab bar smoke: one launch restores a planted window of two tabs on sibling directories under the smoke's `HOME`, so neither is the other's prefix. Both tabs hide the sidebar, whose root row would also draw the selected tab's directory, so only the bar and the header draw one. The header draws the selected tab's, so each OCR read is of a background tab's bar entry: tab 0's after its own `:cd`, and tab 1's after a `:cd` it runs in the background, which must replace its old title.

#### `tab_move.rs`

The tab-move smoke, as the module doc describes: a tab moved into a new window, back onto its first window's bar and onto a third window's keeps its Neovim, its unsaved line, its drawer's shell, its preview's ink and its `WOLF_TAB_ID`, and the window it empties closes. No move is a pointer drag, since under `cage` a refused Wayland drop is an error and libadwaita returns the tab to its bar. Each runs through libadwaita's `transfer_page`, after an emitted `create-window` for a new window, behind the `app.` action `WOLF_SMOKE_TAB_MOVE` arms, which `gdbus` activates.

The app starts in `HOME`, so the restore plans no folder window for the cwd. M1 and M5 count the app's windows at `/org/wolf/Wolf/window` over D-Bus, because GTK can leave an emptied window's focus widget on the moved tab's strip, so keys typed into a window that failed to close still reach the tab.

#### `terminal.rs`

Terminal smokes: the terminal drawer, terminals across a Neovim restart, terminal panes beside Neovim panes, typed keys reaching a pane's shell, Ctrl+`` ` `` from an editor focusing the open drawer, which a second Ctrl+`` ` `` then hides, Ctrl+`` ` `` hiding a showing message toast as it opens the drawer, and Ctrl+Shift+W closing the drawer with its session kept and a terminal split with its session hung up. Two more cover the tab's last pane beside the drawer: `:bd` in the only editor pane keeping it, current, on the earlier file, and able to take focus again after the drawer has had it; and a file the picker or a search result opens while the drawer is focused landing in an editor pane, the search result at its line, with the drawer kept.

#### `terminal_colours.rs`

The terminal-colours smoke: two launches of the checkout binary in one cage, over a staged `init.lua` beside a copy of the vendored Lighthouse, with `appearance` set to `dark` then `light`. In each, a pane's 16 ANSI background cells must paint Lighthouse's colours for that background, read through [`lighthouse.rs`](#lighthousers), and every run prints a table of expected and measured colours. The cells' pixel rects are derived from the pane geometry, with no pixel literal.

#### `terminal_terminfo.rs`

The terminfo smoke: the checkout binary, given `WOLF_TERMINFO_DIR` from the devShell's `WOLF_TEST_TERMINFO_DIR` and decoy `TERM` and `TERMINFO`, opens a pane by typed `:terminal` whose shell reports `TERM=xterm-ghostty` and that `TERMINFO`. It proves that `window.rs` hands core the directory; core's choice is wolf-core's `terminal_terminfo.rs`. Its shell script, scenario and readback are shared with the packaged terminfo smoke.

#### `titlebar.rs`

The titlebar smokes, one per Lighthouse background, whose claims the module doc gives, with `appearance` forced while `ADW_DEBUG_COLOR_SCHEME` makes the desktop prefer the other. One launch takes four captures: focused, after `:set background`, after a runtime `WolfTitlebar`, and in backdrop with GTK's in-process save dialog up, so the smoke exports `GDK_DEBUG=no-portals`.

The dialog is the route to backdrop, since no launch starts inactive under `cage`. A precondition proves the dimming: the title's contrast over `WolfTitlebar` must reach a floor while focused, and be at most a share of it in backdrop.

The empty-view smoke samples the view's two side bands under `appearance: dark`, and an OCR precondition proves the view is up.

#### `titlebar_tabs.rs`

The `gtk-titlebar-style` smokes, as the module doc describes. Under `tabs` the probe click must find the one-tab pane origin with two tabs open, and the second tab must leave the header's shade row at its one-tab row plus `TABS_HEADER_GROWTH_PX`, so a header that grew fails; a middle-click on the second tab's header entry closes it. `titlebar_pins_parse_to_their_styles` is a compositor-free guard that the shared config and each pinned one parse to their style with the smoke font kept.

#### `tree_reveal.rs`

The sidebar launch-reveal smoke, over the generated folder the module doc describes. Capture A must read the six rows directly above the current file and its own row, and capture B, after a created file makes the watcher rebuild the tree, them and the new row. The scenario sends no key and no pointer event, so nothing but the reveal scrolls the list. `reveal_fixture_puts_its_rows_directly_above_the_current_file` guards the rows' order under `wolf_core::tree::children_of` without a compositor.

#### `zoom_pane.rs`

The Zoom Pane smokes, whose claims the module doc gives, over `vertical[A, horizontal[B, C]]` above the drawer with both dividers dragged. A focus move must land on the pane it names in the unzoomed layout. `a_zoomed_pane_survives_relaunch_under_cage` asserts run 1's save before run 2, so a lost save is told apart from an ignored restore.

Every observable is a Neovim `winwidth` or `winheight` readback, the grid size or the save, never a pixel.

## Smoke conventions

The cage slots and private runtime directories, the per-cage session bus that activates nothing, the pinned GTK settings, the single-shell-command shape, and the single environment helper are in [the headless smokes' decisions](../../../../notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#the-headless-smoke-test).

**A launch with no saved state starts on `<cwd>/Untitled.md`, with the sidebar on its Files page.** The `VimEnter` [naming](../../../../specs/init-lua-contract.md#wolf_name_untitled_currentextra_collision) names the buffer `Untitled.md` and gives it a Markdown filetype, so a name readback before any `:e` is `Untitled.md`, never empty; compare it against `wolf_gnome::save_ui::UNTITLED_SAVE_NAME`. The [sidebar](../../src/sidebar/README.md#sidebarrs) builds on its Files page, so a smoke shows the Search page with Ctrl+Shift+F, as `search_toggles.rs`'s `st_field` does, before it clicks inside it.

**A fixture must not be named after the term its smoke asserts on.** The sidebar renders every file in the working directory by name and nvim's `:e` echoes the filename, so a fixture carrying the asserted word satisfies the assertion whether or not the feature did anything — a permanent silent pass, not a flake. Fixture names and asserted terms are therefore deliberately unlike: a heading lives only in a file's content. The exceptions are the smokes whose subject is a tree row, such as the sidebar-population and launch-reveal smokes, where the rendered row is the feature under test; [`fixture_guards.rs`](#fixture_guardsrs) lists each such term.

That rule has mechanical guards, because the fixture and the assertion it can disarm sit in different files: one over the sidebar filler names, one over the temp working directory's fixed path components, which the header bar renders as page text, and one over the smoke-owned relaunch fixtures.

`restore_fixture_names_cannot_satisfy_their_own_assertions` reaches past names to the fixture bodies an assertion's line, column or rendered text is derived from, and to the crossed pairs behind every exemption, in which neither member may carry the other's term. Each guard's tables are built from the assertion constants rather than retyped, so they cannot drift, and every term is checked lowercase because the OCR output is lowercased before comparison.

**A fixture must not sit where something other than the feature would answer for it.** The preview-link smoke's source and target live in a subdirectory, not at the project root, because the captive Neovim resolves a relative path against its working directory: with both at the root, a missing base URI resolves the raw href to the same file the correct base does, and the smoke stays green with the feature reverted. Moving either fixture back to the root silently disarms it, which is why a guard asserts the subdirectory.

**A red-run demonstration is a deliverable, not a formality.** A check can be aimed at the right property and still look somewhere the defect cannot appear: a press-and-release at two different cells enters visual mode by itself, so a drag assertion needs a round trip whose press and release are at the same cell to discriminate drag events at all; a wrapper that refuses to exec is never named `nvim`, so a child-name scan cannot see an uncapped retry loop; and a centered button spans the same midpoint whatever width it requests, so a center-derived click point is blind to a width regression. Only running the revert exposes any of them.

**A scenario ends at its first failed readback, so a red is measured, never predicted.** A scenario exits as soon as a readback it waits for fails to appear, and the Rust side stops at its first failing assertion, so an edit aimed at one leg can go red at an earlier one. A leg table therefore names each row's ID, assertion and kind, and nothing a run decides. The disabling edit and its red belong to the plan and the coder's report, keyed by the row's ID, because in the source both go stale on the next change.

[`falsifier-text`](../../../../tools/lint/README.md#falsifier_text) fails a banned leg-table header cell under `tests/`, and a falsifier record label in any test source or `src/` file.

Exact readings stay out of a leg table for the same reason: a smoke that compares a reading against a constant prints it on a `<smoke> readings:` line before the assertion that reads it. A floor or ceiling keeps its argument in its constant's doc.

**Frozen evidence is asserted before the exit status.** A frozen file that tells one cause from another is read before `status.success()`, guarded on its existence, because a later failure also exits non-zero and the status assertion would hide the file. `restore.rs`'s `three_tabs_survive_a_relaunch_under_cage` reads run 1's frozen copy first, since a save that drops tabs also exits 24.

**Run 2 reads the restored state live.** A relaunch smoke reads what it restored from Neovim or the page, as `extras.rs`'s `pane_cursors_are_captured_and_restored_under_cage` reads `line('w0')` in run 2. The save run 2 writes is never enough alone, because a view still waiting to apply [keeps its seed](../../../../notes/wolf-gnome/application-state.md#restoring-the-extras).

**Exit codes carry meaning, and folding two causes into one code destroys evidence.** A process that vanishes because the main loop panicked looks exactly like one that shut down cleanly, so "exited non-zero" gets its own code rather than joining "still alive"; likewise "the app died with its Neovim", "not exactly one live child", and "the killed child never left the process table" are each distinct.

A scenario's band is declared in `main.rs`'s `exit_bands!` table, which `exit_bands_do_not_overlap` guards.

**A scenario whose quit only ends its run calls `quit_app "<label>"`**, whose doc comment in `main.rs` gives what it clears and its exit codes. A one-window app's Quit commits the tree its last window's close would, so a relaunch smoke may use it.

**A smoke closes a tab by its close button or a middle-click only once the tab is unmodified.** The close asks the tab's Neovim, which refuses while any of its buffers is modified, so `panes.rs`'s native-tabs smoke and `titlebar_tabs.rs`'s `tabs_join_the_header_bar_from_the_second_tab_under_cage` type `:set nomodified` in the closing tab first.

**A message smoke may press no key after the one that produced the message.** Any `Key`, `Mouse` or `Scroll` is dismissing input for a non-prompt toast in `wolf_core`, and so are the drawer toggle, a focus move into a terminal pane and input to one, so a stray keystroke or chord between the command and the capture clears the surface the smoke exists to read. The completion popup has the same shape for a different reason: the next key closes it.

**A focus chord is an intent, so a smoke clicks a pane before typing into it.** `<C-w>h/j/k/l` reach the shell as a `FocusDir` [intent](../../../wolf-core/src/layout.rs) that it applies on a later wake, so a key typed straight after the chord can reach the pane it leaves. A click's `focus_win` rides the ordered input channel ahead of the keys that follow it, as in `restore.rs`'s divider relaunch smoke, which clicks and then types `0`.

**No scenario sends input before `wait_ready`.** The environment helper prepends one shell prelude to every scenario and sets `WOLF_READY_FILE`, and the prelude ends by priming the seat's keyboard with a key-free `wtype ""` before the scenario's first command can map a window ([The readiness file](../../../../notes/crates-wolf-gnome-src-decisions.md#the-readiness-file) says why). After each launch the scenario calls `wait_ready "$app_pid" <died-code> "<label>"`, which returns once the file holds that pid, written when the app's windows accept keystrokes. A dead app exits with the scenario's own died-early code, and a launch that never gets ready exits 40 after 30 s; the app's `wolf-ready:` stderr lines then name the condition it was stuck on.

There is no fixed launch budget before `wait_ready` and no delivery margin after it: a key lost past readiness is a missing condition that a margin would hide. A sleep that waits for something else may still follow it, as `TREE_SETTLE` does for the sidebar's file search, and `SETTLE` is the settle between steps. `every_launch_waits_for_readiness_before_its_first_input` checks the launch side only, and nothing mechanical keeps a margin out after the call.

**A hung smoke does not fail, it hangs.** A scenario's trailing `wait "$app_pid"` carries no timeout, so a wedged run holds its cage slot indefinitely and the binary never finishes. The other smokes keep running on the remaining slots, though at `WOLF_SMOKE_JOBS=1` everything waits behind the hang. Libtest's `has been running for over 60 seconds` line is a hint rather than proof: it also names a smoke that is only waiting for a slot, or one that is slow under load.

**A failure that appears only when the cages run together is most likely load, not isolation.** Each cage has its own runtime directory, Wayland socket and session bus; what the cages share on purpose is the shader cache in `XDG_CACHE_HOME`, the fontconfig cache and the X11 display numbers. Reproduce it with [`WOLF_SMOKE_JOBS=1`](../../../../build.md#building-and-testing) first, then under load, and read the kept runtime directory before touching a settle.

**A smoke that can reach a native `gtk::FileDialog` must export `GDK_DEBUG=no-portals`.** Whenever the app reaches a session bus GTK takes the desktop-portal route, and `cage` implements no `zxdg_exporter_v2` to export a window handle through, so the request goes to whichever portal that bus offers. Each cage's bus is private and activates no portal, and the export keeps GTK's in-process chooser, the one the smokes were measured against, without resting on that; if the isolation ever regresses, it is what stops a modal file dialog opening on the developer's own desktop and hanging the smoke.

`no-portals` forces GTK's in-process fallback, which was measured to present under `cage` and to answer its callback. It is per-smoke scenario environment and never production behaviour, and it belongs on every smoke whose red path could open a dialog, as well as on every smoke whose green path does.

**A palette-driven smoke depends on a ranking it cannot see, and one such dependency is live.** No query separates `Preview` from `Preview in Browser` and `Preview in Another Pane`, and a command MRU carrying `preview_in_browser` would put that row first, so Enter would hand the document to a browser. The preview smokes are safe only because each run gets a fresh `WOLF_STATE_DIR` and none of them ever activates that command; `palette::tests::palette_rows_for_the_preview_smoke_rank_the_named_command_first` says why and asserts the inversion.

The other two preview queries carry no such dependency: `prvan` and `ednap` each match exactly one title in the whole registry, so they rest on uniqueness rather than on a ranking. Every smoke needing the preview beside its source types `prvan`, because plain Preview binds into the active pane and from a one-pane window would leave no editor half for a control band to sample.

**Every smoke launches in a fresh temp working directory, and the rendered page must be identical on every run, not merely dense**, for the reasons `make_temp_cwd` and `SIDEBAR_FILLER_COUNT` give.

**The block cursor corrupts the cell it covers, and the default page-segmentation mode reads nothing here.** A new scenario parks the cursor off the asserted row with a normal-mode `o` then Escape, because the inverted block turns the glyph beneath it into noise, and keeps the sparse-text segmentation the helpers pass, because the default mode reads nothing at all on the light-on-dark grid.

**When a drawn word misreads, a smoke asserts another word, or a fragment of one, that reads.** `CONFIRM_OCR_OPTIONS` (`ancel`) and `ST_OCR_RG_EXITED` (`exited`) do so; a smoke never adds a reader or restyles the text. Measure a term on a kept capture or band crop with `tesseract <png> stdout --psm 11`, the reader's own command, in the `regina on linux` command that ran the smoke. A `pango-view` render is no measure: it reads the search status's `failed:` intact, where the sidebar's capture reads `faile` on every run.

**A terminal marker must not share a row with the shell prompt.** Resizing a pane, whether by a drawer opening below it or a split halving it, makes readline redraw its prompt row from column 0 and clear it, erasing a marker printed there. End the marker's line, as `; echo` does, so it sits on a row of its own.

**A colour claim needs pixels, not OCR.** `tesseract` cannot tell light-on-dark from dark-on-light, so no OCR assertion is evidence about a colour whatever its page says. A colour smoke decodes its own `grim` capture with `cairo::ImageSurface::create_from_png`.

Its sample band must be derived from the pane-area constants rather than hardcoded, and must be paired with a control band in the counterpart pane. Without the control, a coincidence between the editor's own background and the theme's would satisfy the assertion.

**No pointer smoke hardcodes a pixel inside a pane.** The cell size is measured through the same metrics path, font size and line height the app is launched with, one probe click establishes the origin, and every later target is expressed as a delta from it. The header bar's [toggle group](#sidebar_togglesrs) and the search panel's [toggles](#search_togglesrs) are the exceptions, clicked at targets built from libadwaita's metrics, which their smokes' entries say is safe there. The derived pane origin is checked as a loud, self-checking precondition whose failure message names the candidate causes in order.

What a green run establishes is band membership, not equality: the derived origin need only land within `PANE_ORIGIN_TOLERANCE_PX` plus one cell, a band wider than a cell, so it cannot tell a stale constant from a current one. `PANE_ORIGIN_X_EXPECTED` and `PANE_ORIGIN_Y_EXPECTED` are bit-identical to an origin derived from a solo pointer-smoke run: its persisted probe readback from the smoke's temp working directory, crossed with a cell measured through the same `CellMetrics::for_font` path the app uses. Any change that could move a pane's chrome owes that derivation by hand, not a green tick.

**Two origins exist and neither may be derived from the other.** A probe click reports a Neovim cell, so what it establishes is the text grid's corner; the crash overlay is anchored to the pane area's corner, which is measured its own way and carries its own provenance. The per-pane chrome is the gap between them, and a click derived from the wrong one lands a whole statusbar strip and padding low — outside the button it was aimed at. Re-deriving the geometry after the run does not catch that: the re-derivation recomputes from the same anchor and moves with it, so both sides stay self-consistent while the click misses, which is the vacuity shape the red-run paragraph above collects.

A divider handle is pressed at a modelled position when it belongs to a single `gtk::Paned` whose span is known: anchored at the pane area's corner, `OVERLAY_ORIGIN_X_EXPECTED` or `OVERLAY_ORIGIN_Y_EXPECTED`, with each child floored at `editor_inset::min_pane_size` and the handle at a known fraction of the span. `zoom_pane.rs`'s `tree_handle_x` and `terminal.rs`'s `drawer_strip_edges`, which `drawer_divider.rs` uses, model it so. The press lands because GTK's grab area reaches several pixels either side of the one-pixel separator Adwaita draws. Such a smoke's drag precondition names a missed press as the first cause in its failure message.

The [`pointer.rs`](#pointerrs) divider smokes bisect instead. Their model starts from `PANE_ORIGIN_X_EXPECTED`, the text grid's corner rather than the pane area's, and cannot see each handle's width along a chain of dividers, as the comment above `BISECT_SEED_MARGIN_PX` says; so the positions it derives are seeds only, and the smoke bisects clicks against the window Neovim reports as current. Before each probe it clicks at the current low bound, because a click that lands on the handle changes no window: without that reset the outcome reads as whichever pane the previous probe focused, and the search converges on the wrong side.

**A smoke resizes the window only by resizing the output, and injects no pointer event after it.** `cage` maximizes every parentless toplevel to the output layout, on map and on every layout change, so nothing gives the window a size of its own; `main.rs`'s `RESIZE_OUTPUT_FRAGMENT` sets a custom mode on the headless output with `wlr-randr` and waits for the listing to call it current. Every pixel model above, and the pointer helper's extents, hold at the launch size only, so a press after a resize lands on whatever is there instead.

**Under `ext_multigrid`, a width readback must use `winwidth()`.** Resizing a grid changes the window's grid width, which `winwidth()` reports, and leaves its layout width, which `nvim_win_get_width()` reports, untouched. A readback built on the latter is blind to a divider drag, and it drifts on its own across a relaunch.

**`winnr` order is not screen order.** `init.lua`'s `do_split` keeps Neovim's default split sides, so a split's new window comes first in `winnr` order, left of or above its origin in Neovim's layout, while `PaneTree::split` draws the new pane right of or below its origin. So a smoke measures `<C-w>w`'s target rather than deriving it from the screen.

**`&lines` depends on the drawer.** At one window size, a readback with the drawer closed need not match one with it open, so a smoke compares the outer grid only between readbacks in the same drawer state. `drawer_divider.rs` compares its open-drawer readbacks with G, not L.

**An Ex command that an autocommand runs fires autocommands of its own only under `++nested`.** A `:cd` in a `FocusLost` autocommand without `++nested` fires no `DirChanged`, so `wolf_cwd` never reports it. A cwd readback proves that Wolf heard the change only when a `DirChanged` autocommand writes it.

**Where the smokes' durable state and configuration go is asserted, not assumed.** The environment helper redirects both directories, and the relaunch smoke checks each in the same four parts: that the test process has no such variable of its own, that the smoke's own directory holds the file, that neither home-derived fallback directory does, and that the developer's real file is byte-identical across the run — including the normal case where it does not exist and must still not exist afterwards, which carries the most weight for the config, since `load_or_create` creates the file it does not find.

**Every smoke is given its own seeded `WOLF_CONFIG_DIR`**, for the reasons `smoke_config_dir` and `write_smoke_config` give, the pinned `appearance` included. It carries no `gtk-titlebar-style`, so a two-tab smoke keeps the one-tab pane origin, `PANE_ORIGIN_Y_EXPECTED`, which [`titlebar_tabs.rs`](#titlebar_tabsrs) checks, unless it pins `native` through `titlebar_pinned_config_dir`, as it must when it clicks or reads the tab bar's own row or a size that includes it. Under `native` its pane area starts at `OVERLAY_ORIGIN_Y_EXPECTED + TAB_BAR_HEIGHT_EXPECTED`.

## Diagnosing a smoke

**Readings lines.** `-- --nocapture` shows each smoke's `<smoke> readings:` lines on a green run, so a reading needs neither a red run nor a kept capture. When a code-block smoke's run count is wrong, its failure also lists each row's exact-colour hits against the majority threshold.

**`WOLF_SMOKE_CAGE_LOG_LINES`** sets how much of a failing smoke's `cage.log` is printed. Unset, it is `CAGE_LOG_TAIL_LINES`; it also takes a whole number of at least 1, or `all`. An unusable value fails each cage smoke as it starts, and `cage_log_tail_lines_follow_their_variable` guards the parse.

**A kept runtime directory does not outlive its `regina on linux` command.** It sits under the command's `TMPDIR`, a `/tmp/nix-shell.*` inside a container that ends with the command ([why](../../../../notes/gates.sh.md#temporary-directory)). Read the captures and `cage.log` in the same command that ran the smoke.

**`WOLF_GEOMETRY_LOG=1`** in the test's environment reaches every cage's app, and each smoke then prints its cage log's `wolf-geometry:` lines as it ends, green or red. The line format is [`window.rs`](../../src/README.md#windowrs)'s.

**`capture_row_hits`** reads a kept capture through `decode_capture`, the decoder every pixel smoke uses, so no scratch PNG decoder is needed. With `WOLF_CAPTURE_PNG` naming a capture at the pinned output size, `WOLF_CAPTURE_COLOUR` a colour as `rrggbb`, and optionally `WOLF_CAPTURE_RECT` a half-open `x0,y0,x1,y1`, it prints that colour's per-row hits. Without them, the guard checks the reader against a capture it paints itself.

```sh
WOLF_CAPTURE_PNG=<capture.png> WOLF_CAPTURE_COLOUR=252525 \
  nix develop --command cargo test -p wolf-gnome --test smoke_headless -- --exact capture_row_hits --nocapture
```

## Pointer injection

Real pointer events reach the GTK controllers through [`wolf-pointer-inject`](../../../../tools/wolf-pointer-inject/README.md), this repo's own long-lived virtual-pointer client, built by `flake.nix`. Its README owns the reasons it must be long-lived, why the off-the-shelf tools cannot work, and its command grammar; do not restate them here.

Every smoke that injects a pointer event uses it, among them the crash-overlay one, which needs a real click on the restart button, the preview-link one, whose click lands on a link WebKit drew, and the native-tabs one, which middle-clicks a tab. Each starts the helper inside `cage` before the app, so the seat already carries pointer capability when GTK binds, waits for its readiness line, and then drives it over a FIFO with a poll-for-ack protocol: an ack means the compositor has processed the event, not that the bytes left a buffer.

The scenarios hold the FIFO's write end open on a dedicated descriptor for their whole lifetime, since each write would otherwise close it and hand the helper a spurious end of file, and a trapped cleanup kills the helper before the app so shutdown never races an event.

**In-gesture commands are paced, and the pacing is load-bearing.** Neovim's mouse API transports only the button code through the typeahead while the position rides on globals the handler overwrites, so three calls landing a fraction of a millisecond apart all resolve at the last position. If a drag smoke flakes, raise the pacing interval; never touch an assertion.

One diagnostic trap is worth writing down: libwayland's client-side debug output prints `interface#id.event` with a `#`, not `@`, so a grep for the wrong separator matches nothing and reads exactly like "no events were delivered".
