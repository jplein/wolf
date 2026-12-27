# Known flakes

Last verified at commit `07fc8788736cbddd48933a99056f218f414ed3b1`.

The tests that still fail intermittently, and the timing checks whose worst reading came within a third of their bound, with what is known of each; an entry leaves this file when its flake is fixed.

## `restore`: `three_tabs_survive_a_relaunch_under_cage`

- Target: `cargo test -p wolf-gnome --test smoke_headless`, Linux.
- Signature: run 1's tab 2 saves `tbravo.md` and not `tcharlie.md`.
- Rate: it failed once in a Linux gate in [round-3-11](retrospectives/round-3-11.md), then passed 5 of 5 runs alone. On 2026-11-27 it failed 0 of 20 with `pick_initial_window`'s lowest-grid fallback and 0 of 20 without it, 4 test processes at a time.
- Rate under load: on 2026-12-24, in flakes-and-followups task 5, it passed 20 of 20 on the tree that task started from and 20 of 20 on its change, under `cargo nextest run --locked -p wolf-gnome --test smoke_headless --no-fail-fast --stress-count 10`, its `-E` selecting it with the `close_tab` batch smoke and `terminal_colours`' smoke, beside a loop of the gate's `cargo nextest run --locked --workspace --no-fail-fast`. It passed too in each of those whole-suite runs that reached its summary.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, it failed 0 of 5 whole-suite runs of `cargo nextest run --locked --workspace --no-fail-fast --success-output final`, each in a `TMPDIR` of its own after a `sync`. It failed 0 of 20 under two runs of `cargo nextest run --locked --workspace --no-fail-fast --stress-count 10 --success-output final -E 'binary_id(wolf-gnome::smoke_headless) & test(=restore::three_tabs_survive_a_relaunch_under_cage)'`, beside a loop of the gate's `cargo nextest run --locked --workspace --no-fail-fast`, each in a `TMPDIR` of its own.
- Cause: unknown. round-3-11's lead, a first pane binding the previous tab's window after `:tabnew`, cannot occur here: each GNOME tab runs its own Neovim, and no `wolf-gnome` code opens a Neovim tabpage. Reading the code finds no other path to two tabs saving one fixture: tab IDs are random, `shell.rs`'s `new_tab` plans an empty tab at home and takes nothing from the selected tab, and `:cd` inside Neovim reads no project state ([§6](../specs/application-state.md#6-opening-a-folder)).
- On failure, assertion 1's messages on the tab count, on a tab's file name and on a tab with no single named pane, the signature's among them, quote `wolf_gnome_tabs_run1_swaps.txt`: the swap files each of run 1's Neovims held before its quit, one `<pid> <swap file>` per line. In a run whose Neovims loaded their fixtures, each holds two, its fixture's and an `Untitled*.md` one.

## `editorconfig`: `a_text_file_is_still_trimmed_on_save`

- Target: `cargo test -p wolf-core --test editorconfig`, Linux.
- Signature: `probe_values` (`crates/wolf-core/tests/common/mod.rs`) times out after `FLUSH_TIMEOUT` waiting for the test's one probe, `&filetype`, with `notes.txt` the active window's buffer at the timeout.
- Rate: it failed once under a whole `cargo test --workspace --no-fail-fast` on 2026-12-07, in a task that touched neither the test nor the code it runs, then passed 3 of 3 runs alone and the Linux gate's `test` step after it.
- Rate under load: on 2026-12-24, in flakes-and-followups task 4, every test of `wolf-core` and `wolf-ffi` passed in 3 runs of `cargo build --locked -p wolf-core -p wolf-ffi --all-targets && sync && cargo nextest run --locked -p wolf-core -p wolf-ffi --no-fail-fast`. Its binary's tests, with those of `commands`, `buffer_picker` and `drawer_last_pane`, also passed in 2 runs of `cargo nextest run` straight after a relinking build, with no `sync`.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, it failed 0 of 5 whole-suite runs under `restore` above, and 0 of 20 under `cargo nextest run --locked --workspace --no-fail-fast --stress-count 20 --success-output final -E 'binary_id(wolf-core::editorconfig) & test(=a_text_file_is_still_trimmed_on_save)'` beside the loop under `restore` above. Those 20 runs took 4 s, so they met only the loop's first 35 to 40 s, while it listed and started its first tests.
- Cause: unknown; it did not recur under that load. The lead is the writeback stall that [the Linux gates](gates.sh.md#linux-gates) measured after a relink, since each recorded failure came under a `cargo test` or `cargo nextest run` outside the gate, which builds and then tests with no `sync` between. On that day the worker's `vm.dirty_bytes` was 1 GiB, and after a relink with no `sync` a file create, chmod and unlink in `TMPDIR`, timed every 0.2 s for 90 s, took at most 20 ms, so no such stall occurred.

## `commands`: timeouts under a whole-crate run

- Target: `cargo test -p wolf-core --test commands`, Linux.
- Signature: a timeout. `no_quit_command_notifies_close_window` failed so in session-c task 2, its message not recorded; in session-c task 6 more of its tests failed in one run, each on a 10 s timeout, their names not recorded.
- Rate: `no_quit_command_notifies_close_window` failed once under a whole `cargo test --locked --no-fail-fast -p wolf-core` in session-c task 2 on 2026-12-10, then its binary passed 3 of 3 runs alone; that test calls neither close request that task gates on liveness. Those failed once under a fail-fast `cargo test -p wolf-core -p wolf-ffi` in session-c task 6 on 2026-12-10, a task whose change reaches the binary's code only in which ID a core's terminals carry; the binary alone then passed 43 of 43, and so did the whole rerun.
- Rate, again: `no_quit_command_notifies_close_window` and `ex_wqa_writes_every_modified_buffer_then_closes_tab` failed at 13.6 s and 13.7 s under a whole `cargo nextest run --locked -p wolf-core --no-fail-fast` in git-file-list task 2 on 2026-12-18, a task whose change reaches no code the binary runs, their messages not kept. The binary alone then passed 47 of 47, and so did the Linux gate's run.
- Rate under load: none of its tests failed in the runs of 2026-12-24 under `editorconfig` above.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, none of its tests failed in 5 whole-suite runs under `restore` above, nor in 20 runs of the binary under two runs of `cargo nextest run --locked --workspace --no-fail-fast --stress-count 10 --success-output final -E 'binary_id(wolf-core::commands)'` beside the loop under `restore` above.
- Cause: unknown, as for `editorconfig` above. After a relink, [the Linux gates](gates.sh.md#linux-gates) measured this binary and `drawer_last_pane` run together failing 5 of 10 times, and 0 of 10 with `sync` first.

## `buffer_picker`: `buffer_picker_lists_switches_and_restores_view`

- Target: `cargo test -p wolf-ffi --test buffer_picker`, Linux.
- Signature: the poll in `crates/wolf-ffi/tests/common/mod.rs` panics with `timed out after 10s waiting for the active pane to show buffer_c.md; the last read was "buffer_a.md"`.
- Rate: it failed once under `cargo test --locked --no-fail-fast -p wolf-ffi -p wolf-gnome` in session-c task 2 on 2026-12-10, a task that touched neither the test nor the buffer picker, then passed 10 of 10 runs of its binary alone.
- Rate under load: it passed in the runs of 2026-12-24 under `editorconfig` above.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, it did not time out in 5 whole-suite runs under `restore` above, nor in 20 runs of `cargo nextest run --locked --workspace --no-fail-fast --stress-count 20 --success-output final -E 'binary_id(wolf-ffi::buffer_picker) & test(=buffer_picker_lists_switches_and_restores_view)'` beside the loop under `restore` above. Its failures there were the buffer picker's order, a signature that the use stamp of raw-cmdline task 17 fixed.
- Rate after the use stamp: on 2026-12-26, in raw-cmdline task 17, it passed 60 of 60 runs of that filterset under `cargo nextest run --locked --workspace --no-fail-fast --stress-count 60 --success-output final -E` alone, and 60 of 60 twice beside a loop of `cargo nextest run --locked --workspace --no-fail-fast`, which they met from 180 s to 196 s and from 90 s to 107 s into its run, at a load average of about 3 to 4. None timed out.
- Cause: unknown, as for `editorconfig` above.

## `drawer_last_pane`: `x_beside_the_drawer_writes_and_closes_the_tab` and `zz_beside_the_drawer_writes_and_closes_the_tab`

- Target: `cargo test -p wolf-core --test drawer_last_pane`, Linux.
- Signature: `quit_beside_the_drawer`'s assertion that the quit drains `Command::CloseTab` fails with `left: (false, "1") right: (true, "1")`; the failing binary ran 24.58 s.
- Rate: they failed once under a fail-fast `cargo test --locked -p wolf-core` in session-c task 3 on 2026-12-10, a task that touched neither the tests nor a quit beside the drawer, then one run of the binary alone passed, 31 of 31, and every wolf-core binary passed under `--no-fail-fast`.
- Rate under load: neither test failed in the runs of 2026-12-24 under `editorconfig` above.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, neither test failed in 5 whole-suite runs under `restore` above, nor in 20 runs of each under `cargo nextest run --locked --workspace --no-fail-fast --stress-count 20 --success-output final -E 'binary_id(wolf-core::drawer_last_pane) & (test(=x_beside_the_drawer_writes_and_closes_the_tab) | test(=zz_beside_the_drawer_writes_and_closes_the_tab))'` beside the loop under `restore` above. Those runs took 7 s, so they met only the loop's first 35 to 40 s.
- Cause: unknown, as for `commands` above.

## `many_cores`: watcher threads past the settle

- Target: `//crates/wolf-core:many_cores`, macOS: `many_cores_return_threads_descriptors_and_children_to_baseline`.
- Signature: the threads did not return to the baseline within `SETTLE_TIMEOUT`, with an excess of 18, every one of them a `notify-rs fsevents loop` or a `wolf-fs-watch` thread.
- Rate: it failed once under a macOS gate's `bazel test //...` in list-updates task 1 on 2026-12-20, beside `file_search_rescan`'s FSEvents stall, and once under a macOS `bazel test //crates/wolf-core/...` in list-updates task 3 on 2026-12-20, with an excess of 1 and three unnamed threads; each time it passed alone right after.
- Rate under load: on 2026-12-24, in flakes-and-followups task 2, `bazel test --lockfile_mode=error --symlink_prefix=/ --runs_per_test=20 --local_test_jobs=8 --flaky_test_attempts=1 --test_output=errors --test_summary=short` of `//crates/wolf-core:file_search_rescan`, `//crates/wolf-core:file_search_git` and `//crates/wolf-core:many_cores` gave it 0 failures in 20 runs on the tree that task started from, and 0 in 20 on that task's change. Its runs and `file_search_rescan`'s ended within about two minutes, so for most of each run the load was `file_search_git`'s alone.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, it failed 0 of 5 whole-suite runs of `bazel test --keep_going --color=no --curses=no --show_progress_rate_limit=30 --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results //...`, and 0 of 20 in a sixth such run with `'--runs_per_test=//crates/wolf-core:(many_cores|terminal_show|close_waiting)$@20'` before `//...`.
- Cause: unknown; it did not recur under that load. The run on the starting tree carried `eprintln!` lines at each stage of the registry's threads; whether a line from a thread other than the test's lands in a failing case's captured output is not established.
- An inference, not measured: in each recorded `file_search_rescan` failure beside an FSEvents stall, the case reached its poll's timeout and printed a second watch's verdict, so that watch's start, and its drop at the case's end, returned while the stall held. So a stall need not hold FSEvents' start or stop calls, and what held these threads is unknown ([what the watcher thread waits on](wolf-core/fsevents.md#what-the-watcher-thread-waits-on)). A guess, not measured: under the stall, the threads' FSEvents calls ended late.

## `terminal_colours`: `terminal_pane_paints_lighthouses_ansi_colours_under_cage`

- Target: `cargo nextest run --locked --workspace` under the Linux gate, `wolf-gnome::smoke_headless`.
- Signature: the scenario exits 22 after run 2's `wolf-ready`, and the cage log's last line is `wolf-gnome terminal-colours smoke: readback file …/wolf_gnome_tc_theme_light.txt never appeared (or stayed empty).`
- Rate: it failed once, after 24.455 s, under the Linux implementation gate in preview-themes task 9 on 2026-12-24, a task whose change reaches the scenario only through the `preview_theme` table its startup connection to `wolf.sqlite` opens and the Preview Theme commands GNOME installs as actions. It then passed 10 of 10 runs alone, each in about 4.8 s, and the Linux gate's next run.
- Rate under load: in the runs of 2026-12-24 under `restore` above, it passed 20 of 20 on the tree that task started from and 20 of 20 on its change, each in about 5 s, and in each whole-suite run that reached its summary.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, it failed 0 of 5 whole-suite runs under `restore` above, and 0 of 20 under `cargo nextest run --locked --workspace --no-fail-fast --stress-count 20 --success-output final -E 'binary_id(wolf-gnome::smoke_headless) & test(=terminal_colours::terminal_pane_paints_lighthouses_ansi_colours_under_cage)'` beside the loop under `restore` above.
- Cause: unknown. An inference from the recorded run's timing, not measured: its wait for the light readback ran out `wait_file`'s `FILE_TRIES` tries of `WAIT_INTERVAL`, at least 20 s, so its other steps took at most about 4.5 s, against about 4.8 s for a whole passing run alone. Those steps ran at an unloaded pace, which tells against load delaying the readback, and suggests that the readback's keys or its command failed outright.
- On failure, a readback wait that runs out prints the screen's `tesseract` words to the cage log on one line, `the screen reads: …`, beside the failure line in the log's tail.

## `terminal_show`: `showing_a_terminal_with_the_drawer_active_puts_it_in_the_drawer`

- Target: `//crates/wolf-core:terminal_show`, macOS.
- Signature: the poll in `crates/wolf-core/tests/common/mod.rs` panics with `timed out after 10s waiting for the split terminal's window to be current; last observed: None`.
- Rate: it failed once in the coder's first run of the macOS implementation gate in raw-cmdline task 2 on 2026-12-24, a task that touched neither terminals nor the drawer, then passed alone with `--nocache_test_results` and in the gate's second run with the tree unchanged.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, it failed 0 of 5 whole-suite runs under `many_cores` above, and 0 of 20 in that entry's sixth run.
- Rate on the merged tree, alone: it failed 0 of 20 under `bazel test --keep_going --color=no --curses=no --show_progress_rate_limit=30 --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 --local_test_jobs=1 //crates/wolf-core:terminal_show --test_arg=--exact --test_arg=showing_a_terminal_with_the_drawer_active_puts_it_in_the_drawer`, each run's `test.log` showing `1 passed`.
- Cause: unknown. A guess, not measured: the gate's load delayed the split past the wait, as for `commands` above.

## `edit_in_place_incsearch`: a typed command line that changes nothing

- Target: `cargo nextest run` of `wolf-core::edit_in_place_incsearch`, Linux.
- Signature: a case times out after `FLUSH_TIMEOUT` at its first wait after it types a `/` or `:` line, its last observation what stood before the line. A wait on the frame, `waiting for window 1000's frame of buffer 2 to …`, last observes a frame that does not say whole and holds the range's rows; a wait on `watch_lines`' autocommand, `waiting for the autocommand to write …/line.txt …`, last observes `[]`.
- Cases waiting on the frame: `a_nested_line_neither_ends_nor_starts_the_whole_state`, `a_preview_that_wraps_a_line_grows_the_frames_rows`, `a_typed_pattern_draws_neovims_incremental_match_with_no_refit`, `a_visual_search_lands_once_on_the_selections_range`, `a_window_shown_whole_takes_no_slice_and_sends_no_refit`, `escape_lands_back_on_the_range_the_line_opened_from`, `return_lands_a_substitute_on_its_last_changed_line_with_its_row` and `return_lands_on_the_matchs_unit_with_the_row_the_window_drew_it_on`.
- Cases waiting on the autocommand: `every_line_from_the_page_reads_the_users_options`, `with_incsearch_off_a_search_line_changes_nothing` and `with_neither_option_a_colon_line_turns_nothing`.
- Rate: they failed together in the Linux implementation gate of raw-cmdline task 9 on 2026-12-25, a task whose change reaches none of the code they run, then the binary passed 10 of 10 runs alone under `cargo nextest run`, and the Linux gate's `test` step after it.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, none of its cases failed in 5 whole-suite runs under `restore` above, nor in 20 runs of the binary under two runs of `cargo nextest run --locked --workspace --no-fail-fast --stress-count 10 --success-output final -E 'binary_id(wolf-core::edit_in_place_incsearch)'` beside the loop under `restore` above.
- Rate on the merged tree, alone: none failed in 20 runs of the binary under the same command with `--stress-count 20` and no loop beside it.
- Cause: unknown. In the failing run the binary's first cases to finish passed, and of those that finished from `a_nested_line_neither_ends_nor_starts_the_whole_state` on, only `a_visual_substitute_turns_only_past_the_active_range` and `a_colon_line_that_previews_nothing_never_turns` passed, each reading a typed `:` line through `line_read`. The tests of other binaries that finished among them passed.

## `call_metrics::cost_check`: page calls near their bounds in `BOUNDS`

- Target: `//crates/wolf-macos:WolfMacOSTests`, macOS: `PreviewStylesheetDomTests/testPageCallsCostAlikeInALongDocument`; and `cargo nextest run` of `wolf-gnome::smoke_headless`, Linux: `preview_dom::page_calls_cost_alike_in_a_long_document_under_cage`.
- Signature: `cost_check` in `crates/wolf-core/src/markdown/call_metrics.rs` fails the reading with `a call past its bound does work in proportion to the document's length (specs/edit-in-place-page.md#active-range): …; every call: …`, each call as `` `<call>` <long> ms against <short> ms, <ratio> of <bound> ``. `assertCallCheck`'s `XCTAssertTrue` reports it at `PreviewStylesheetDomTests.swift:363`, and `assert_call_check` panics with it at `preview_dom.rs:1102`, after `WebKitGTK's page logic breaks the call check: `.
- Worst readings on WebKit, on 2026-12-26 in raw-cmdline task 15, a task that changed no file: in the 5 whole-suite runs and the sixth under `many_cores` above, `view` read a ratio of 1.510, 0.755 of its bound in `BOUNDS`, and no other call came within a third of its bound.
- In 20 runs under this command, `view` read 2.850, 1.425 of its bound, and `paint` 2.255, 1.128, both in the run that failed, where `hit-slot` read 0.889 of its bound and `typed` 0.688. In the other 19, `view` read at worst 0.730 of its bound and `fewer` 0.676:

  ```sh
  bazel test --keep_going --color=no --curses=no --show_progress_rate_limit=30 --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 --local_test_jobs=1 '--test_filter=^PreviewStylesheetDomTests/(testASwapCostsInProportionToItsBody|testASwapCostsInProportionToItsBodyInModern|testASwapCostsInProportionToItsBodyInManuscript|testAChangeNearTheTopCostsAFractionOfALayout|testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes|testAPatchCostsAFractionOfASwap)$' //crates/wolf-macos:WolfMacOSTests
  ```

- Worst readings on WebKitGTK: in the 5 whole-suite runs under `restore` above, `before` read 5.23, 0.951 of its bound, and within a third too were `fewer` at 0.845 of its bound, `landing` 0.838, `typed` 0.824, `cycle` 0.744, `after` 0.727 and `turns` 0.726.
- In 20 runs one test at a time, under three runs of this command with `--stress-count` 7, 7 and 6, `typed` read 3.94, 0.788 of its bound, and within a third too were `fewer` at 0.750, `before` 0.744, `landing` 0.744, `cycle` 0.738, `after` 0.727 and `turns` 0.671:

  ```sh
  cargo nextest run --locked --workspace --no-fail-fast --stress-count 7 --success-output final --test-threads 1 -E 'binary_id(wolf-gnome::smoke_headless) & (test(=preview_dom::a_swap_costs_in_proportion_to_its_body_under_cage) | test(=preview_dom::a_swap_costs_in_proportion_to_its_body_in_modern_under_cage) | test(=preview_dom::a_swap_costs_in_proportion_to_its_body_in_manuscript_under_cage) | test(=preview_dom::a_change_near_the_top_costs_a_fraction_of_a_layout_under_cage) | test(=preview_dom::page_calls_cost_alike_in_a_long_document_under_cage) | test(=preview_dom::a_swap_after_the_calls_costs_what_one_before_does_under_cage) | test(=preview_dom::a_patch_costs_a_fraction_of_a_swap_under_cage))'
  ```

- Rate on macOS: it failed 0 of 5 whole-suite runs and the sixth, and 1 of 20 under the WebKit command above, with `view` and `paint` past their bounds. In that run the short body's times read several times those of the other runs: `view` 0.625 ms where the first whole-suite run read 0.024 ms.
- On 2026-12-26 in raw-cmdline task 18, a task that changed neither the check nor its script, it failed 4 of 20 runs of the long-document checks at once, at load 25.93 → 24.43, under the long-document checks' command in [the patch cost entry](#wolfmacostests-a-patch-cost-check-that-a-slow-page-fails). Past their bounds were `typed` at 5.45 against 5 and `before` at 6.27 against 5.5 in one run, `before` at 5.64 against 5.5, `after` at 6.64 against 5.5, and `fewer` at 9.29 against 8.
- Rate on Linux: it failed 0 of 5 whole-suite runs, 0 of 20 under the WebKitGTK command above, and 0 of 20 alone under `cargo nextest run --locked --workspace --no-fail-fast --stress-count 20 --success-output final -E 'binary_id(wolf-gnome::smoke_headless) & test(=preview_dom::page_calls_cost_alike_in_a_long_document_under_cage)'`, whose worst reading was `typed` at 0.800 of its bound.
- It failed once on Linux, `fewer` reading 8.78, 1.098 of its bound, in the loop's partial whole-suite run beside `edit_in_place_incsearch`'s first stress run above.
- Cause: unknown.

## `WolfMacOSTests`: a patch cost check that a slow page fails

- Target: `//crates/wolf-macos:WolfMacOSTests`, macOS: `PreviewStylesheetDomTests/testAPatchCostsAFractionOfASwap`.
- Signature: `assertCallCheck("patch-cost")`'s `XCTAssertTrue` fails at `PreviewStylesheetDomTests.swift:418` with "a patch costs more than 0.25 of a swap of the same body", naming `moved`, measured at 0.743 to 0.829 of 0.25. Before it, the test's log reads `runInPage: a script settled in <t> s, past a third of pageTimeout, within its bound of 90.0 s`, with `<t>` measured at 53.117 to 69.000. The test case fails in 54.5 s to 70.8 s.
- Rate: it failed once in the coder's first run of the macOS implementation gate in raw-cmdline task 16 on 2026-12-26. That task gave the page's web view a non-persistent website data store and journaled its loads.
- Alone, in that task, it failed 2 of 80 runs as "premise: the script did not settle within 30.0 s" in four rounds of this command, and 1 of 80 in four more with `ensurePreviewWebView`'s store set to `.default()`, the rounds alternating, at 1-minute load averages from 2.86 to 26.00:

  ```sh
  bazel test --keep_going --color=no --curses=no --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 '--test_filter=^PreviewStylesheetDomTests/testAPatchCostsAFractionOfASwap$' //crates/wolf-macos:WolfMacOSTests
  ```

- In the `.default()` rounds two more runs failed, at 61.5 s and 61.8 s, as a page that does not finish loading, which the non-persistent store removes ([why](crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Preview.swift.md#a-pages-data-store)). The passing runs took 19.7 s to 26.5 s on the non-persistent store and 19.7 s to 27.1 s on `.default()`.
- Rate under `PreviewViewFixture.patchCostTimeout`, on 2026-12-26 in raw-cmdline task 18: it failed 3 of 160 runs in eight rounds of the command above, at round loads from 1.62 to 38.76, the failing rounds at 34.14 → 24.20 and 24.20 → 19.33. It failed 2 of 120 in six more rounds, at round loads from 1.36 to 31.47, the failing rounds at 29.76 → 20.74 and 20.74 → 15.23.
- In the same task it failed 1 of 20 runs of the long-document checks at once, at load 25.93 → 24.43, under this command, and it passed every run alone and a whole-target run ([commands](crates/wolf-macos/Tests/WolfMacOSTests/PreviewViewFixture.swift.md#the-patch-cost-scripts-bound)):

  ```sh
  bazel test --keep_going --color=no --curses=no --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 '--test_filter=^PreviewStylesheetDomTests/(testASwapCostsInProportionToItsBody|testASwapCostsInProportionToItsBodyInModern|testASwapCostsInProportionToItsBodyInManuscript|testTheLongDocumentLaysOutWithPartsAsWithNone|testAChangeNearTheTopCostsAFractionOfALayout|testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes|testAPatchCostsAFractionOfASwap)$' //crates/wolf-macos:WolfMacOSTests
  ```

- The script's time: every run whose script took past 30 s failed, each past 50 s, and every other run passed. A passing run's script took 17.811 s to 24.856 s under these commands.
- The slow runs' readings: `moved`'s patch reads 338 to 461 ms and painting again 501 to 643 ms, where a run of the test alone, at load 1.41, read 22 ms and 21 ms. The swaps of `replaced` and `moved` read 411 to 598 ms, against 360 ms and 361 ms alone, so the patch slows about 15 to 21 times and the swap at most 1.7 times. In the six rounds, a passing run read `moved`'s patch at 0.047 to 0.085 of its swap.
- Ruled out, a stall: every run settled within `patchCostTimeout`. The page logic's own clock: it reads none and sets no timer, so a patch does the same work for the same body in every run, as this printed nothing:

  ```sh
  grep -n -e 'performance\.now' -e 'Date\.now' -e 'new Date' -e 'setTimeout' -e 'requestIdleCallback' -e 'requestAnimationFrame' -e 'setInterval' -e 'Date(' -e 'queueMicrotask' -e 'performance\.' crates/wolf-core/src/markdown/active_range.rs
  ```

- Ruled out, JavaScriptCore's just-in-time compiler off and a collector that runs all the time: in the web-view probe alone, the script read `moved` at 21 ms against a swap of 355 ms plain, 32 against 361 with `__XPC_JSC_useJIT=false`, and 42 against 369 with `__XPC_JSC_collectContinuously=true`, none near 0.25. With the compiler off, painting again read 105 ms against 20 ms plain, so the option reaches the content process. These commands, from the repository root, gave the readings:

  ```sh
  p=$(mktemp -d "${TMPDIR:-/tmp}/cost.XXXXXX")
  cat >"$p/main.swift" <<'EOF'
  // Writes wolf-ffi's call check script NAME, or with "fixture" the DOM fixture NAME, to OUT.
  import Foundation
  import WolfFFI

  let args = CommandLine.arguments
  let text =
    args.count > 3 && args[3] == "fixture"
    ? wolf_ffi_dom_fixture(args[1]).toString() : wolf_ffi_calls_script(args[1]).toString()
  try! text.write(toFile: args[2], atomically: true, encoding: .utf8)
  EOF
  nix develop --command bazel build --symlink_prefix=/ --lockfile_mode=error //crates/wolf-ffi:wolf_ffi_staticlib
  lib="$(nix develop --command bazel info --lockfile_mode=error execution_root)/$(nix develop --command bazel cquery --symlink_prefix=/ --lockfile_mode=error --output=files //crates/wolf-ffi:wolf_ffi_staticlib)"
  xcrun swiftc -module-cache-path "$p/mc" -I crates/wolf-ffi/generated crates/wolf-ffi/generated/SwiftBridgeCore.swift crates/wolf-ffi/generated/wolf-ffi.swift "$p/main.swift" "$lib" -framework Foundation -framework Security -framework SystemConfiguration -o "$p/dump"
  "$p/dump" patch-cost "$p/cost.js" && "$p/dump" paragraphs "$p/paragraphs.md" fixture
  nix develop --command tools/webview-probe.sh --markdown "$p/paragraphs.md" --js-file "$p/cost.js"
  __XPC_JSC_useJIT=false nix develop --command tools/webview-probe.sh --markdown "$p/paragraphs.md" --js-file "$p/cost.js"
  __XPC_JSC_collectContinuously=true nix develop --command tools/webview-probe.sh --markdown "$p/paragraphs.md" --js-file "$p/cost.js"
  ```

- Ruled out, a content process that waits, runs at a low priority or on efficiency cores, and memory pressure: beside the 120 runs above, a monitor read each content process's `proc_pid_rusage`. A slow run's process used CPU for its whole life, 53.30 s in 53.10 s and 53.84 s in 53.70 s, 99.3% of it at user-interactive QoS and 99.5% on performance cores. It used 2.3 and 2.4 times its round's median CPU, where the median ran about 69% on performance cores. `kern.memorystatus_vm_pressure_level` read 1 in every sample and `kern.memorystatus_level` at least 89.
- The monitor, with `$s` a scratch directory and `$d` one per round, compiled as `xcrun swiftc -module-cache-path "$s/mc" "$s/mon.swift" -o "$s/mon"`, ran as `"$s/mon" "$d/stop" >"$d/mon.txt" &` beside each round, with `(while [ ! -f "$d/stop" ]; do printf '%s %s\n' "$(sysctl -n kern.memorystatus_vm_pressure_level)" "$(sysctl -n kern.memorystatus_level)"; sleep 1; done) >"$d/mem.txt" &`, and `touch "$d/stop"` after the round. `$s/mon.swift`:

  ```swift
  // Samples each WebKit WebContent process's rusage until the file STOP exists, then prints, for each
  // one first seen within 2 s of its start, its life and the CPU, P-core CPU and QoS times it used.
  import Darwin
  import Foundation

  let stop = CommandLine.arguments[1]
  var timebase = mach_timebase_info_data_t()
  mach_timebase_info(&timebase)
  func secs(_ t: UInt64) -> Double { Double(t) * Double(timebase.numer) / Double(timebase.denom) / 1e9 }
  struct Use { var age, cpu, p, bg, util, def, uin, ui: Double }
  func use(_ pid: Int32) -> Use? {
    var r = rusage_info_v6()
    let ok = withUnsafeMutablePointer(to: &r) {
      $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V6, $0) }
    }
    guard ok == 0 else { return nil }
    return Use(
      age: secs(mach_absolute_time() - r.ri_proc_start_abstime), cpu: secs(r.ri_user_time + r.ri_system_time),
      p: secs(r.ri_user_ptime + r.ri_system_ptime), bg: secs(r.ri_cpu_time_qos_background),
      util: secs(r.ri_cpu_time_qos_utility), def: secs(r.ri_cpu_time_qos_default),
      uin: secs(r.ri_cpu_time_qos_user_initiated), ui: secs(r.ri_cpu_time_qos_user_interactive))
  }
  var first: [Int32: Use] = [:]
  var last: [Int32: Use] = [:]
  while !FileManager.default.fileExists(atPath: stop) {
    var pids = [Int32](repeating: 0, count: 8192)
    let n = proc_listallpids(&pids, Int32(pids.count * MemoryLayout<Int32>.size))
    for pid in pids.prefix(Int(n)) where pid > 0 {
      var name = [CChar](repeating: 0, count: 256)
      proc_name(pid, &name, 256)
      guard String(cString: name).hasPrefix("com.apple.WebKit.WebContent"), let u = use(pid) else { continue }
      if first[pid] == nil { first[pid] = u }
      last[pid] = u
    }
    usleep(250_000)
  }
  for (pid, u) in last.sorted(by: { $0.key < $1.key }) where first[pid]!.age < 2 {
    print(String(
      format: "%d life %.1f cpu %.2f pcore %.2f ecore %.2f ui %.2f uin %.2f def %.2f util %.2f bg %.2f",
      pid, u.age, u.cpu, u.p, u.cpu - u.p, u.ui, u.uin, u.def, u.util, u.bg))
  }
  ```

- Cause: unknown. A slow run's content process works, at full priority on performance cores, and uses more than twice the CPU of the others for the same page logic, so the slow mode is the content process's. A lead, not measured: a collector thread starved while the page's main thread waits on it, which `__XPC_JSC_useConcurrentGC=false` under the first command above would test, and which a process that works rather than waits makes less likely.
- The [`call_metrics::cost_check` entry](#call_metricscost_check-page-calls-near-their-bounds-in-bounds)'s failing macOS run read the short body's calls at several times their usual time, a likeness that no run has tied to this one.
- A person's check: what a slow run's main thread works on. Under Seatbelt, `/usr/bin/sample <pid> 1 -mayDie` of a content process prints "sample cannot examine process <pid> (com.apple.WebKit.WebContent) because you do not have appropriate privileges to examine it". A person with `sudo`, outside Seatbelt, can run the first command above and `sample` or `spindump` the content process of a run whose script passes 30 s.
