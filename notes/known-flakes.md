# Known flakes

Last verified at commit `832ce9bd249f5e317aa5bb053690e4f51fe61b10`.

The tests that still fail intermittently, with what is known of each; an entry leaves this file when its flake is fixed.

## `terminal_session`: `an_unreleased_render_hold_ends_at_the_maximum`

- Target: `//crates/wolf-core:terminal_session`, macOS.
- Signature: the test's assertion that the held text is published at least 0.9 of `TERMINAL_RENDER_HOLD_MAX` after `pre` fails, saying "the hold is ignored or ends early". The failing run measured 753.673875 ms.
- Rate: 1 of 20 under the whole binary on 2026-11-27, with `--runs_per_test=20` and up to 8 runs in parallel. On 2026-12-07, with `--runs_per_test=100` and up to 8 runs in parallel, it failed 0 of 100 with no `RUST_TEST_THREADS` and 0 of 100 under `NVIM_TEST_THREADS`, so whether the thread cap affects it is unmeasured.
- Cause: unknown. The test measures from `pre_seen`, the instant it saw `pre`, and assumes the hold began about 0.2 s later. A late sight of `pre`, or an early start of the hold, would put the publication under the 0.9 s floor without the hold ending early; this is unmeasured.

## `restore`: `three_tabs_survive_a_relaunch_under_cage`

- Target: `cargo test -p wolf-gnome --test smoke_headless`, Linux.
- Signature: run 1's tab 2 saves `tbravo.md` and not `tcharlie.md`.
- Rate: it failed once in a Linux gate in [round-3-11](retrospectives/round-3-11.md), then passed 5 of 5 runs alone. On 2026-11-27 it failed 0 of 20 with `pick_initial_window`'s lowest-grid fallback and 0 of 20 without it, 4 test processes at a time.
- Cause: unknown. round-3-11's lead, a first pane binding the previous tab's window after `:tabnew`, cannot occur here: each GNOME tab runs its own Neovim, and no `wolf-gnome` code opens a Neovim tabpage.

## `editorconfig`: `a_text_file_is_still_trimmed_on_save`

- Target: `cargo test -p wolf-core --test editorconfig`, Linux.
- Signature: `probe_values` (`crates/wolf-core/tests/common/mod.rs`) times out after `FLUSH_TIMEOUT` waiting for the test's one probe, `&filetype`, with `notes.txt` the active window's buffer at the timeout.
- Rate: it failed once under a whole `cargo test --workspace --no-fail-fast` on 2026-12-07, in a task that touched neither the test nor the code it runs, then passed 3 of 3 runs alone and the Linux gate's `test` step after it.
- Cause: unknown. A guess, not measured: the whole workspace's load slowed Neovim's answer past `FLUSH_TIMEOUT`.

## `paint_golden`: a crash before any test reports

- Target: `cargo test -p wolf-gnome --test paint_golden`, Linux.
- Signature: the test binary dies with `signal: 11, SIGSEGV` before any of its tests reports.
- Rate: it failed once in a Linux gate in [review-2-13](retrospectives/review-2-13.md). The binary then failed 0 of 2,360 runs alone, and the whole Linux gate passed once after it.
- Cause: unknown. A `SIGSEGV` gives no Rust backtrace, and none was taken; review-2-13 records a guess, fontconfig's first initialisation on parallel test threads.

## `TerminalPaneFlowTests`: `testFocusMovesInAndOutOfATerminalPaneAndASplitMakesANewSession`

- Target: `//crates/wolf-macos:WolfMacOSTests`, macOS.
- Signature: the assertion "`<C-w>l` in the editor must focus the terminal pane's window 0 and its session 1" fails with active window 1002 and active terminal 1, after 15.2 s, once the wait for focus runs out `TerminalViewFixture.timeout`.
- Rate: it failed once under a parallel `bazel test //crates/wolf-core/... //crates/wolf-ffi/... //crates/wolf-macos:WolfKeyMapTests //crates/wolf-macos:WolfMacOSTests` in session-f task 1 on 2026-12-09, then passed 3 of 3 runs alone with `--test_filter=TerminalPaneFlowTests --runs_per_test=3`, and the gate's `bazel test //...` after it. That task changed window and tab IDs, which the test's `LiveCore` does not reach.
- Cause: unknown. The window 0 in the message is `terminalWin`, which `fixture.window(showing:)` gives when no window of `handle.windows()` shows the session yet, and no active window is 0, so the wait could not succeed. A guess, not measured: under load, the split was shown and focused before the core's windows named its buffer, and a wait for `window(showing:)` to be non-zero would close it.

## `commands`: timeouts under a whole-crate run

- Target: `cargo test -p wolf-core --test commands`, Linux.
- Signature: a timeout. `no_quit_command_notifies_close_window` failed so in session-c task 2, its message not recorded; in session-c task 6 more of its tests failed in one run, each on a 10 s timeout, their names not recorded.
- Rate: `no_quit_command_notifies_close_window` failed once under a whole `cargo test --locked --no-fail-fast -p wolf-core` in session-c task 2 on 2026-12-10, then its binary passed 3 of 3 runs alone; that test calls neither close request that task gates on liveness. Those failed once under a fail-fast `cargo test -p wolf-core -p wolf-ffi` in session-c task 6 on 2026-12-10, a task whose change reaches the binary's code only in which ID a core's terminals carry; the binary alone then passed 43 of 43, and so did the whole rerun.
- Cause: unknown. A guess, not measured: the whole crate's load slowed Neovim's answer past the tests' waits, as for `editorconfig` above.

## `buffer_picker`: `buffer_picker_lists_switches_and_restores_view`

- Target: `cargo test -p wolf-ffi --test buffer_picker`, Linux.
- Signature: the poll in `crates/wolf-ffi/tests/common/mod.rs` panics with `timed out after 10s waiting for the active pane to show buffer_c.md; the last read was "buffer_a.md"`.
- Rate: it failed once under `cargo test --locked --no-fail-fast -p wolf-ffi -p wolf-gnome` in session-c task 2 on 2026-12-10, a task that touched neither the test nor the buffer picker, then passed 10 of 10 runs of its binary alone.
- Cause: unknown. A guess, not measured: the two crates' load at once delayed the switch past the wait.

## `drawer_last_pane`: `x_beside_the_drawer_writes_and_closes_the_tab` and `zz_beside_the_drawer_writes_and_closes_the_tab`

- Target: `cargo test -p wolf-core --test drawer_last_pane`, Linux.
- Signature: `quit_beside_the_drawer`'s assertion that the quit drains `Command::CloseTab` fails with `left: (false, "1") right: (true, "1")`; the failing binary ran 24.58 s.
- Rate: they failed once under a fail-fast `cargo test --locked -p wolf-core` in session-c task 3 on 2026-12-10, a task that touched neither the tests nor a quit beside the drawer, then one run of the binary alone passed, 31 of 31, and every wolf-core binary passed under `--no-fail-fast`.
- Cause: unknown. A guess, not measured: the whole crate's load delayed the drained `CloseTab` past the test's wait, as for `commands` above.

## `close_tab`: `a_drained_close_tab_closes_the_tab_that_queued_it_under_cage`

- Target: `cargo test -p wolf-gnome --test smoke_headless`, Linux.
- Signature: the assertion at `close_tab.rs:652` that the cage Close Tab batch scenario did not exit with one of its own codes fails; which code it exited with was not recorded.
- Rate: it failed once under a whole `cargo test --locked -p wolf-gnome --no-fail-fast` in version-restart task 3 on 2026-12-12, a task whose change reaches the scenario only through cell painting, which none of its assertions reads. It then passed 3 of 3 runs alone, and the Linux gate's `test` step after it.
- Cause: unknown. A guess, not measured: the whole crate's load delayed the scenario's timer-driven tab-bar clicks, as for `commands` above.

## `file_search_publish`: `steady_churn_still_rescans_within_the_max_wait`, `burst_inside_the_debounce_window_walks_once` and `published_tree_indexes_the_published_entries`

- Target: `//crates/wolf-core:file_search_publish`, macOS.
- Signature: the poll at `file_search_publish.rs:194` panics with a timeout, for `steady_churn_still_rescans_within_the_max_wait` as `timed out after 5s waiting for doomed.md to leave the listing while churn.md is appended to every 50ms under a 200ms debounce; version 2, {"keeper.md", "churn.md", "doomed.md"}`.
- Rate: it failed once in a macOS implementation gate's `bazel test` step in source-fonts task 2 on 2026-12-13, beside 12 other test actions, in a task that touched neither the test nor the file search. It then passed 5 of 5 alone with `--runs_per_test=5`, and the gate's next run passed.
- Rate, again: they failed in a macOS implementation gate's `test` step in scene-tweaks on 2026-12-13, a task that touched neither the tests nor the file search, together with the `file_search_rescan` flake below. The target then passed 3 of 3 alone with `--runs_per_test=3`, and the gate's next run passed.
- Rate, in preview-dom on 2026-12-15, a task that touched neither the tests nor the file search: `steady_churn_still_rescans_within_the_max_wait` failed in the first of three macOS implementation gate runs that each failed on the `file_search_rescan` flake below. The two targets alone with `--nocache_test_results` then passed 1 of 4 runs, then 3 of 3 three minutes later, and the fourth gate run passed.
- Rate, in the same task's next macOS implementation gate: `steady_churn_still_rescans_within_the_max_wait` and `published_tree_indexes_the_published_entries` failed beside `file_search_rescan`. The target then passed alone with `--nocache_test_results`, and the gate's next run passed.
- Rate, in preview-dom task 3 on 2026-12-16, a task that touched neither the tests nor the file search: `published_tree_indexes_the_published_entries` and `burst_inside_the_debounce_window_walks_once` failed in the coder's first macOS implementation gate run, and `steady_churn_still_rescans_within_the_max_wait` and `burst_inside_the_debounce_window_walks_once` in the second, each beside `file_search_rescan`. Alone with `--nocache_test_results`, the target failed 3 runs and then passed 4, and the gate's third run passed.
- Rate, in preview-dom task 4 on 2026-12-16, a task that touched neither the tests nor the file search: `steady_churn_still_rescans_within_the_max_wait` and `published_tree_indexes_the_published_entries` failed in the coder's first macOS implementation gate run, and `published_tree_indexes_the_published_entries` in the second, each beside `file_search_rescan`. Alone with `--nocache_test_results`, the target failed 4 of 7 runs, once at `burst_inside_the_debounce_window_walks_once`'s own poll, `file_search_publish.rs:464`, and a copy of the landed tree failed `published_tree_indexes_the_published_entries` meanwhile. The gate's third run, about 13 minutes after its first, passed.
- Rate, in preview-colors on 2026-12-16, a task that touched neither the tests nor the file search: the target failed in the coder's macOS implementation gate run beside `file_search_rescan`, and failed again alone with `--nocache_test_results`, at the same poll.
- Rate, in the same task's third coder pass, whose change was a doc comment's rewrap: `steady_churn_still_rescans_within_the_max_wait`, `published_tree_indexes_the_published_entries` and `burst_inside_the_debounce_window_walks_once` failed in the coder's macOS implementation gate run beside `file_search_rescan`. Run with it and `--nocache_test_results`, the target failed 13 of 15 runs between about 09:31 and 10:04, mostly on `burst_inside_the_debounce_window_walks_once`, and passed the 16th at 10:08; the gate's next run passed.
- Cause: unknown. A guess, not measured: the load of the test actions beside it delayed the rescan past the 5 s wait, or the watcher's events stopped reaching the test for a while, as for `file_search_rescan` below.

## `file_search_rescan`: `external_create_appears`, `external_delete_disappears`, `external_modify_of_listed_file_leaves_version_unchanged`, `gitignore_edit_refilters_listing`, `ignored_churn_leaves_version_unchanged` and `rename_into_ignored_dir_disappears`

- Target: `//crates/wolf-core:file_search_rescan`, macOS.
- Signature: the poll at `file_search_rescan.rs:250` panics after `RESCAN_TIMEOUT`, as `timed out after 10s waiting for: fresh.md to appear after an external create (a timeout means no watch is live on the root, or its create event never reached the registry); entries=["existing.md"]`. `ignored_churn_leaves_version_unchanged` fails at the same poll waiting for `sentinel.md to appear through the watcher (is the watch live?)`.
- Rate: they failed in a macOS implementation gate's `test` step in scene-tweaks on 2026-12-13, a task that touched neither the tests nor the file search. The target alone with `--runs_per_test=3` then failed 3 of 3, on `external_create_appears` and `external_delete_disappears`. Minutes later it passed with `--nocache_test_results` on a copy of the base tree, on a copy of the task's tree and in the repository, and the gate's next run passed; on Linux it passed.
- Rate, in preview-dom on 2026-12-15, a task that touched neither the tests nor the file search: they failed in three macOS implementation gate runs in a row, `ignored_churn_leaves_version_unchanged` in the first, `external_create_appears` and `gitignore_edit_refilters_listing` in the second, and `external_create_appears` and `external_delete_disappears` in the third. The target then passed 3 of 3 alone four times, alternating a copy of the base tree and the task's tree, and the fourth gate run passed.
- Rate, in the same task's next macOS implementation gate: `external_create_appears` and `gitignore_edit_refilters_listing` failed, and failed again alone with `--nocache_test_results`. The target alone passed on its next run, and so did the gate's.
- Rate, in the same task's notes pass, whose change was doc comments only: `gitignore_edit_refilters_listing` and `ignored_churn_leaves_version_unchanged` failed in two macOS implementation gate runs in a row, the first waiting for ``hide.md to disappear after `.gitignore` gained a rule for it``. The target then passed alone with `--nocache_test_results`, and the gate's third run passed.
- Rate, in preview-dom task 2 on 2026-12-15, a task that touched neither the tests nor the file search: `external_delete_disappears`, `external_modify_of_listed_file_leaves_version_unchanged`, `gitignore_edit_refilters_listing` and `ignored_churn_leaves_version_unchanged` failed in the coder's first macOS implementation gate run. The target then passed alone with `--nocache_test_results`, and the gate's next run passed.
- Rate, in preview-dom task 3 on 2026-12-16, a task that touched neither the tests nor the file search: every test of this entry but `gitignore_edit_refilters_listing` failed in the coder's second macOS implementation gate run, and every one but `external_create_appears` in the first. Alone with `--nocache_test_results`, the target failed 7 runs in a row, mostly on `external_create_appears`, and passed the eighth. A copy of the landed tree failed the same way meanwhile. The gate's third run, about 45 minutes after its first, passed.
- Rate, in preview-dom task 4 on 2026-12-16, a task that touched neither the tests nor the file search: every test of this entry failed in the coder's first macOS implementation gate run, and `external_create_appears` and `gitignore_edit_refilters_listing` in the second. Alone with `--nocache_test_results`, the target failed 7 runs in a row over about 8 minutes, a copy of the landed tree failed `external_create_appears` meanwhile, and the next run passed, as did the gate's third run straight after.
- Rate, in preview-dom task 5 on 2026-12-16, a task that touched neither the tests nor the file search: `external_create_appears`, `external_modify_of_listed_file_leaves_version_unchanged`, `external_delete_disappears` and `gitignore_edit_refilters_listing` failed in the coder's first macOS implementation gate run, each timing out after 10 s. The target then passed alone, and so did the gate's next run.
- Rate, in preview-colors on 2026-12-16, a task that touched neither the tests nor the file search: the target failed in the coder's first macOS implementation gate run beside `file_search_publish`, and failed again alone with `--nocache_test_results`, at the same poll.
- Rate, in the same task's next macOS implementation gate run: `external_delete_disappears`, `external_modify_of_listed_file_leaves_version_unchanged`, `gitignore_edit_refilters_listing` and `ignored_churn_leaves_version_unchanged` failed. Alone with `--nocache_test_results`, the target then failed `rename_into_ignored_dir_disappears` at the same poll and passed the next 3 runs, 30 s apart, and the gate's next run passed.
- Rate, in the same task's third coder pass, whose change was a doc comment's rewrap: `external_modify_of_listed_file_leaves_version_unchanged`, `external_delete_disappears` and `rename_into_ignored_dir_disappears` failed in the coder's macOS implementation gate run, the delete waiting for `doomed.md to disappear after an external delete`. Run with `file_search_publish` and `--nocache_test_results`, the target failed 14 of 15 runs between about 09:31 and 10:04, mostly on `external_create_appears`, and passed the 16th at 10:08; the gate's next run passed.
- Cause: unknown. A guess, not measured: FSEvents stopped delivering the watcher's events on the worker for several minutes.
