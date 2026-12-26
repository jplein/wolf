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
- Signature, again: the MRU assertion at `crates/wolf-ffi/tests/buffer_picker.rs:132` fails with `the most-recently-used listed buffer (buffer_b.md) must sort to index 0: ["buffer_a.md", "buffer_b.md", "Untitled.md", "buffer_c.md"]`, A ahead of B, as `ranked`'s `bufnr` tie-break orders buffers of equal `lastused`.
- Rate: it failed once under `cargo test --locked --no-fail-fast -p wolf-ffi -p wolf-gnome` in session-c task 2 on 2026-12-10, a task that touched neither the test nor the buffer picker, then passed 10 of 10 runs of its binary alone.
- Rate, again: the MRU signature failed once, at 1.247 s, under the Linux implementation gate in link-face task 2 on 2026-12-25, a task that touched neither the test nor the buffer picker. It then failed 1 of 10 runs of the test alone with no other load, at 1.23 s, each passing run taking 1.36 s to 1.39 s.
- Rate, a third time: the MRU signature failed once, at 1.231 s, under the Linux implementation gate's `cargo nextest run` in raw-cmdline task 13 on 2026-12-26, a task that touched neither the test nor the buffer picker. The gate's next run, on the same tree, passed.
- Rate under load: it passed in the runs of 2026-12-24 under `editorconfig` above.
- Rate on the merged tree: on 2026-12-26, in raw-cmdline task 15, it failed 1 of 5 whole-suite runs under `restore` above, and 2 of 20 under `cargo nextest run --locked --workspace --no-fail-fast --stress-count 20 --success-output final -E 'binary_id(wolf-ffi::buffer_picker) & test(=buffer_picker_lists_switches_and_restores_view)'` beside the loop under `restore` above.
- Each of those failures was the MRU signature, at `buffer_picker.rs:132` with the message above: at 1.228 s in the second whole-suite run, and at 1.233 s and 1.230 s in the stress run's iterations 11 and 14, in a task that changed no file.
- Cause: unknown for the timeout, as for `editorconfig` above. A guess, not measured, for the MRU signature: since its failing runs end about 130 ms sooner, the test's 1100 ms sleep between `:e` of A and of B sometimes leaves both in one second of `lastused`.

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
- Rate on Linux: it failed 0 of 5 whole-suite runs, 0 of 20 under the WebKitGTK command above, and 0 of 20 alone under `cargo nextest run --locked --workspace --no-fail-fast --stress-count 20 --success-output final -E 'binary_id(wolf-gnome::smoke_headless) & test(=preview_dom::page_calls_cost_alike_in_a_long_document_under_cage)'`, whose worst reading was `typed` at 0.800 of its bound.
- It failed once on Linux, `fewer` reading 8.78, 1.098 of its bound, in the loop's partial whole-suite run beside `edit_in_place_incsearch`'s first stress run above.
- Cause: unknown.

## `WolfMacOSTests`: a patch cost script that does not settle

- Target: `//crates/wolf-macos:WolfMacOSTests`, macOS: `PreviewStylesheetDomTests/testAPatchCostsAFractionOfASwap`.
- Signature: `evaluateInPage` in `PreviewViewFixture.swift` fails with "premise: the script did not settle within 30.0 s" at `PreviewStylesheetDomTests.swift:418`, through `assertCallCheck("patch-cost")`, after the page has finished loading. The test case fails in 31.0 s to 32.4 s.
- Rate: it failed once in the coder's first run of the macOS implementation gate in raw-cmdline task 16 on 2026-12-26. That task gave the page's web view a non-persistent website data store and journaled its loads.
- Alone, in that task, it failed 2 of 80 runs with the signature in four rounds of this command, and 1 of 80 in four more with `ensurePreviewWebView`'s store set to `.default()`, the rounds alternating, at 1-minute load averages from 2.86 to 26.00:

  ```sh
  bazel test --keep_going --color=no --curses=no --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 '--test_filter=^PreviewStylesheetDomTests/testAPatchCostsAFractionOfASwap$' //crates/wolf-macos:WolfMacOSTests
  ```

- In the `.default()` rounds two more runs failed, at 61.5 s and 61.8 s, as a page that does not finish loading, which the non-persistent store removes ([why](crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Preview.swift.md#a-pages-data-store)). The passing runs took 19.7 s to 26.5 s on the non-persistent store and 19.7 s to 27.1 s on `.default()`.
- Cause: unknown. Not measured: whether the script runs past `PreviewViewFixture.pageTimeout` under load or never settles, since `evaluateInPage` reads nothing of the page when it does not settle.
