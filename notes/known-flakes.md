# Known flakes

Last verified at commit `a8f203f8f152b0bde6dc446e215af21921ed9bf9`.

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
- Signature: the test's assertion that the cage Close Tab batch scenario did not exit with one of its own codes fails; which code it exited with was not recorded.
- Rate: it failed once under a whole `cargo test --locked -p wolf-gnome --no-fail-fast` in version-restart task 3 on 2026-12-12, a task whose change reaches the scenario only through cell painting, which none of its assertions reads. It then passed 3 of 3 runs alone, and the Linux gate's `test` step after it.
- Cause: unknown. A guess, not measured: the whole crate's load delayed the scenario's timer-driven tab-bar clicks, as for `commands` above.

## `file_search_rescan`: the watcher cases

- Target: `//crates/wolf-core:file_search_rescan`, macOS, which `crates/wolf-core/BUILD.bazel` marks `flaky = True`: `external_create_appears`, `external_delete_disappears`, `ignored_churn_leaves_version_unchanged`, `external_modify_of_listed_file_leaves_version_unchanged`, `gitignore_edit_refilters_listing` and `rename_into_ignored_dir_disappears`.
- Signature: `poll_watcher_until` panics after `WATCHER_TIMEOUT` waiting for a change only the watcher surfaces, as `fresh.md to appear after an external create`, or for `sentinel.md to appear through the watcher`, followed by the verdict of the case's `WatchControl` in `crates/wolf-core/tests/common/mod.rs`. The verdict names an FSEvents stall when a control watch started beside the session's saw no event either, and says wolf lost the change when it saw one.
- Signature in `prime`: `external_modify_of_listed_file_leaves_version_unchanged` can also fail after `prove_watcher_live`'s poll has passed, at the assertion ``precondition: an edit under `.git` must reach no rescan``, with the session's version one past the one `prime` read before emptying `.git/info/exclude`; a guess, not measured: a seed write reached the session's watch late, as a forced rescan.
- Tally: it failed in tasks from 2026-12-13 to 2026-12-20, none of which touched the tests or the file search, alone as well as under a gate's `bazel test //...`, and on the host outside any worker. The longest stall seen lasted about 40 minutes, on 2026-12-16.
- Latest: it failed in the coder's runs of the macOS implementation gate in edit-in-place tasks 6, 10 and 11 and unit-window tasks 4, 6, 8 and 10, from 2026-12-18 to 2026-12-20, and Bazel's retry passed it each time. Tasks 6 and 10 and unit-window tasks 4 and 6 failed at `file_search_rescan.rs:265`, task 10 and unit-window tasks 4 and 6 four watcher cases at once, each with the control's verdict naming an FSEvents stall.
- Unit-window task 10 also saw it in a coder's `bazel test` of `//crates/wolf-core/...` on 2026-12-20: `external_create_appears`, `external_delete_disappears`, `gitignore_edit_refilters_listing` and `external_modify_of_listed_file_leaves_version_unchanged` failed at `file_search_rescan.rs:265`, and Bazel's retry passed it.
- In-place-rest task 2 saw it on 2026-12-20 in a coder's `bazel test //crates/wolf-core/...` runs with `session_server` run 10 times, and Bazel's retry passed it each time: `external_create_appears`, `external_delete_disappears`, `gitignore_edit_refilters_listing` and `external_modify_of_listed_file_leaves_version_unchanged` failed at `file_search_rescan.rs:265`, with the control's verdict naming an FSEvents stall.
- It also failed in that task's coder's run of the macOS implementation gate, with `external_create_appears`, `external_delete_disappears`, `external_modify_of_listed_file_leaves_version_unchanged` and `ignored_churn_leaves_version_unchanged`, and Bazel's retry passed it.
- In-place-rest task 6 saw it on 2026-12-20 in the coder's run of the macOS implementation gate, where Bazel's third attempt passed it. Attempt 1 failed `external_create_appears`, `external_modify_of_listed_file_leaves_version_unchanged` and `rename_into_ignored_dir_disappears` at `file_search_rescan.rs:265`, each with the control's verdict naming an FSEvents stall; attempt 2 failed `external_modify_of_listed_file_leaves_version_unchanged` with the signature in `prime`, the version 4 where `prime` read 3.
- In-place-rest task 11 saw it on 2026-12-21, in a coder's `bazel test //crates/wolf-core/... //crates/wolf-ffi/...`, where it failed 2 of 3 attempts and passed the third, and in the next coder's run of the macOS implementation gate, where Bazel's retry passed it. The gate's attempt 1 failed `external_create_appears`, `external_delete_disappears`, `external_modify_of_listed_file_leaves_version_unchanged` and `gitignore_edit_refilters_listing` at `file_search_rescan.rs:265`, each with the control's verdict naming an FSEvents stall.
- In-place-rest task 13 saw it on 2026-12-22 in a coder's `bazel test //crates/wolf-core/... //crates/wolf-ffi/...`, failing `external_create_appears`, `external_delete_disappears`, `external_modify_of_listed_file_leaves_version_unchanged` and `gitignore_edit_refilters_listing`, and in that coder's run of the macOS implementation gate, and Bazel's retry passed it each time. Neither run recorded a failure line or the control's verdict, and the gate's run no case.
- In-place-rest task 21 saw it on 2026-12-22 in a coder's `bazel test //crates/wolf-core/... //crates/wolf-ffi/...`, where Bazel marked it `FLAKY` and its retry passed it. The run recorded no case, failure line or control's verdict.
- In-place-rest task 30 saw it on 2026-12-23 in the coder's first run of the macOS implementation gate, where Bazel marked it `FLAKY` and its retry passed it. Attempt 1 failed `external_create_appears`, `external_delete_disappears`, `external_modify_of_listed_file_leaves_version_unchanged`, `gitignore_edit_refilters_listing` and `rename_into_ignored_dir_disappears`; the run recorded no failure line or control's verdict.
- Unrecorded messages: edit-in-place task 11 failed `external_create_appears`, `gitignore_edit_refilters_listing` and `ignored_churn_leaves_version_unchanged`, and unit-window task 8 `external_create_appears`, `external_delete_disappears` and `gitignore_edit_refilters_listing`. Unit-window task 10 recorded no case for its gate run, and no control's verdict for its `bazel test`; in-place-rest task 2 no verdict for its gate run, and in-place-rest task 11 no case for its `bazel test`.
- Cause, measured on the macOS worker on 2026-12-16 by Swift programs with no wolf code, which create the stream notify 8.2.0 creates, with latency `0.0` and `kFSEventStreamCreateFlagNoDefer`:
  - FSEvents delivers in batches across the host. While another process wrote 2,000-file trees elsewhere, it held single events for up to 18.8 s, out of order; with no added load, a create took up to 8.8 s to arrive.
  - While another process created and deleted files in a loop elsewhere on the volume, a stream started before the loop got no event for any file written during it, not even a minute after the loop ended, and no `MustScanSubDirs` or dropped flag. A latency of `1.0` s without `kFSEventStreamCreateFlagNoDefer` fared the same, but for the loop's last write.
  - A stream started after such a loop got its file's event in 0.6 s, while streams started before it never got theirs, written at the same moment. Two streams started together had the same fate for each of 20 writes, so the control watch starts beside the session's rather than at the timeout.
- In wolf's watcher: in a run of `external_create_appears` under such a loop, no event at all reached it before the poll timed out, and the control's verdict named an FSEvents stall. Run alone, the create's events reached it within about 2 s and the case passed.
- Not the cause: the temp root, since a directory under `TMPDIR` and one under Bazel's output base lagged alike, and notify's `FSEventsPurgeEventsForDeviceUpToEventId` on a stream's stop, which returns false for a user other than root. No wait covers a dropped event, and notify's kqueue backend would hold an open descriptor for each watched file and directory.

## `close_waiting`: `close_checks_wait_at_the_overwrite_prompt_through_server`

- Target: `//crates/wolf-core:close_waiting`, macOS.
- Signature: `assert_checks_wait`'s assertion at `close_waiting.rs:108` fails, `window_cursor(1000)` answering `Cursor { line: 1, col: 22 }` while `:write`'s overwrite prompt waits, where the cursor read before the wait was column 23.
- Rate: it failed once in the coder's run of the macOS implementation gate in edit-in-place task 3 on 2026-12-18, a task that touched neither the test nor the cursor reads, `:write` or the session server's snapshot, then passed 10 of 10 runs alone, with `--runs_per_test=10`, and the gate's next run.
- Cause: unknown. A guess, not measured: through a session client, `window_cursor` reads the client's replica, and `flushed_view` read it before a redraw that moved the cursor a column had folded there.

## `WolfMacOSTests`: an edit-in-place page that does not finish loading

- Target: `//crates/wolf-macos:WolfMacOSTests`, macOS: `EditInPlaceClickTests/testAPressOnThePanesStripSendsNeovimNothing`, `EditInPlaceScrollCommandTests/testZtPutsTheCursorsRowAtTheViewportsTop`, `PreviewActiveRangeDomTests/testEveryActiveRangeFixtureHoldsInThePreview`, `EditInPlaceActiveRangeTests/testMovingTheCursorIntoAnotherUnitRetargets` and `EditInPlaceScrollTests/testAKindChangeRoundTripNamesANewerBodyInThePagesView`.
- Signature: `waitForLoadedPage` in `PreviewViewFixture.swift` fails with "premise: the page in window 1000 did not finish loading within 30.0 s" before the test acts: through `EditInPlaceClickTests`' `loadedFixture()` at the click tests' `probe.md`, through `Fixture.loaded` at `EditInPlaceScrollCommandTests.swift:182`, and through `PreviewViewFixture.waitForPage` in `PreviewActiveRangeDomTests`' `testEveryActiveRangeFixtureHoldsInThePreview`.
- Rate: `EditInPlaceClickTests` failed once in the coder's first run of the macOS implementation gate in in-place-rest task 30 on 2026-12-23, then passed alone, 12 of 12 in its class, and in the gate's second run with the tree unchanged. That task reached the page only through `base.css` and `ACTIVE_RANGE_SCRIPT`, and the page holds no footnote.
- `EditInPlaceScrollCommandTests` failed once in the coder's first run of the macOS implementation gate in raw-cmdline task 2 on 2026-12-24, then passed alone with `--nocache_test_results`, 3 of 3 in its class, and in the gate's second run with the tree unchanged. That task changed `ACTIVE_RANGE_SCRIPT`, which the page runs, so its run is not clear of the change.
- `PreviewActiveRangeDomTests` failed once in a coder's run of its class with `PreviewStylesheetDomTests` and `EditInPlaceWholeTests` in raw-cmdline task 6 on 2026-12-24, then passed in the next coder's run of the same classes. That task changed `base.css`'s rules and the body every page loads, so its run is not clear of the change.
- `EditInPlaceActiveRangeTests` and `EditInPlaceScrollTests` failed together in the coder's first run of the macOS implementation gate in raw-cmdline task 9 on 2026-12-25, through `EditInPlaceViewFixture.loaded` at `EditInPlaceActiveRangeTests.swift:44` and its `waitForPage` at `EditInPlaceScrollTests.swift:823`. Each then passed alone with `--nocache_test_results`, and so did the gate's second run with the tree unchanged. That task added `patch()` to `ACTIVE_RANGE_SCRIPT`, which the page runs, so its run is not clear of the change.
- Cause: unknown. A guess, not measured: under the whole suite's load, the navigation failed or WebKit's content process started late.

## `terminal_show`: `showing_a_terminal_with_the_drawer_active_puts_it_in_the_drawer`

- Target: `//crates/wolf-core:terminal_show`, macOS.
- Signature: the poll in `crates/wolf-core/tests/common/mod.rs` panics with `timed out after 10s waiting for the split terminal's window to be current; last observed: None`.
- Rate: it failed once in the coder's first run of the macOS implementation gate in raw-cmdline task 2 on 2026-12-24, a task that touched neither terminals nor the drawer, then passed alone with `--nocache_test_results` and in the gate's second run with the tree unchanged.
- Cause: unknown. A guess, not measured: the gate's load delayed the split past the wait, as for `commands` above.

## `edit_in_place_incsearch`: a typed command line that changes nothing

- Target: `cargo nextest run` of `wolf-core::edit_in_place_incsearch`, Linux.
- Signature: a case times out after `FLUSH_TIMEOUT` at its first wait after it types a `/` or `:` line, its last observation what stood before the line. A wait on the frame, `waiting for window 1000's frame of buffer 2 to …`, last observes a frame that does not say whole and holds the range's rows; a wait on `watch_lines`' autocommand, `waiting for the autocommand to write …/line.txt …`, last observes `[]`.
- Cases waiting on the frame: `a_nested_line_neither_ends_nor_starts_the_whole_state`, `a_preview_that_wraps_a_line_grows_the_frames_rows`, `a_typed_pattern_draws_neovims_incremental_match_with_no_refit`, `a_visual_search_lands_once_on_the_selections_range`, `a_window_shown_whole_takes_no_slice_and_sends_no_refit`, `escape_lands_back_on_the_range_the_line_opened_from`, `return_lands_a_substitute_on_its_last_changed_line_with_its_row` and `return_lands_on_the_matchs_unit_with_the_row_the_window_drew_it_on`.
- Cases waiting on the autocommand: `every_line_from_the_page_reads_the_users_options`, `with_incsearch_off_a_search_line_changes_nothing` and `with_neither_option_a_colon_line_turns_nothing`.
- Rate: they failed together in the Linux implementation gate of raw-cmdline task 9 on 2026-12-25, a task whose change reaches none of the code they run, then the binary passed 10 of 10 runs alone under `cargo nextest run`, and the Linux gate's `test` step after it.
- Cause: unknown. In the failing run the binary's first cases to finish passed, and of those that finished from `a_nested_line_neither_ends_nor_starts_the_whole_state` on, only `a_visual_substitute_turns_only_past_the_active_range` and `a_colon_line_that_previews_nothing_never_turns` passed, each reading a typed `:` line through `line_read`. The tests of other binaries that finished among them passed.
