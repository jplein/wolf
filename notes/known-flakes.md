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
- Rate, again: `no_quit_command_notifies_close_window` and `ex_wqa_writes_every_modified_buffer_then_closes_tab` failed at 13.6 s and 13.7 s under a whole `cargo nextest run --locked -p wolf-core --no-fail-fast` in git-file-list task 2 on 2026-12-18, a task whose change reaches no code the binary runs, their messages not kept. The binary alone then passed 47 of 47, and so did the Linux gate's run.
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

## `file_search_rescan`: the watcher cases

- Target: `//crates/wolf-core:file_search_rescan`, macOS, which `crates/wolf-core/BUILD.bazel` marks `flaky = True`: `external_create_appears`, `external_delete_disappears`, `ignored_churn_leaves_version_unchanged`, `external_modify_of_listed_file_leaves_version_unchanged`, `gitignore_edit_refilters_listing` and `rename_into_ignored_dir_disappears`.
- Signature: `poll_watcher_until` panics after `WATCHER_TIMEOUT` waiting for a change only the watcher surfaces, as `fresh.md to appear after an external create`, or for `sentinel.md to appear through the watcher`, followed by the verdict of the case's `WatchControl` in `crates/wolf-core/tests/common/mod.rs`. The verdict names an FSEvents stall when a control watch started beside the session's saw no event either, and says wolf lost the change when it saw one.
- Signature in `prime`: `external_modify_of_listed_file_leaves_version_unchanged` can also fail after `prove_watcher_live`'s poll has passed, at the assertion ``precondition: an edit under `.git` must reach no rescan``, with the session's version one past the one `prime` read before emptying `.git/info/exclude`; a guess, not measured: a seed write reached the session's watch late, as a forced rescan.
- Tally: it failed in 7 tasks from 2026-12-13 to 2026-12-16, none of which touched the tests or the file search, alone as well as under a gate's `bazel test //...`, and on the host outside any worker. The longest stall seen lasted about 40 minutes, on 2026-12-16.
- Tally, again: it failed 3 of 3 attempts under a macOS gate's `bazel test //...` in the relist-cost task on 2026-12-19, a task whose change reaches the file search only through `debug` events no test subscribes to. Each failed case of the attempt shown carried the control's verdict of an FSEvents stall. The gate began within minutes of the task's probe generating and deleting repositories of 251,204 and 500,204 files on the same volume, and the next gate run passed.
- Tally, a third time: `external_create_appears`, `external_delete_disappears`, `gitignore_edit_refilters_listing` and `external_modify_of_listed_file_leaves_version_unchanged` failed under a macOS gate's `bazel test //...` in list-updates task 1 on 2026-12-20, and again in a run beside `file_search_git` right after, with no large repository generated before either. That task's change reaches `rescan_session`, but each failed case carried the control's verdict of an FSEvents stall, which says a watch running no wolf code saw no event either. The task's next macOS gate passed.
- Tally, a fourth time: Bazel marked the target `FLAKY` in list-updates task 2 on 2026-12-20, under a macOS run where `external_create_appears`, `external_modify_of_listed_file_leaves_version_unchanged`, `external_delete_disappears` and `gitignore_edit_refilters_listing` failed, and under a macOS gate's `bazel test //...`, where `external_create_appears`, `ignored_churn_leaves_version_unchanged` and `rename_into_ignored_dir_disappears` did. Each passed on its retry, and each failed case carried the control's verdict of an FSEvents stall, though the change reaches `rescan_session`.
- Tally, a fifth time: `external_modify_of_listed_file_leaves_version_unchanged` failed with the control's verdict of an FSEvents stall under a macOS `bazel test //crates/wolf-core/...` in list-updates task 3 on 2026-12-20, beside `file_search_git`, and passed on its retry; that task's change reaches `rescan_session`, and its macOS gate passed.
- Tally, a sixth time: Bazel marked the target `FLAKY` twice in list-updates task 4 on 2026-12-20, under macOS runs of the file-search targets, once with `external_create_appears`, `external_modify_of_listed_file_leaves_version_unchanged`, `external_delete_disappears` and `ignored_churn_leaves_version_unchanged` failed, and once with `gitignore_edit_refilters_listing` in place of `ignored_churn_leaves_version_unchanged`. Each passed on its retry, and each failed case carried the control's verdict of an FSEvents stall, though the change reaches `rescan_session` and the watcher thread.
- Tally, a seventh time: Bazel marked the target `FLAKY` under a macOS gate's `bazel test //...` in drag-and-scroll task 1 on 2026-12-22, whose change reaches neither the tests nor the file search, with `external_create_appears` and `gitignore_edit_refilters_listing` failed. Each failed case carried the control's verdict of an FSEvents stall, and the next gate run passed.
- Tally, an eighth time: Bazel marked the target `FLAKY` under a macOS run of the implementation gate in clamp-and-ghost task 1 on 2026-12-23, a task whose change reaches neither the tests nor the file search, with `external_delete_disappears`, `external_modify_of_listed_file_leaves_version_unchanged`, `gitignore_edit_refilters_listing` and `ignored_churn_leaves_version_unchanged` failed, their verdicts not recorded.
- Tally, a ninth time: Bazel marked it `FLAKY` under a later run of that gate in the same task, where `external_create_appears`, `gitignore_edit_refilters_listing` and `rename_into_ignored_dir_disappears` failed with the control's verdict of an FSEvents stall, and the next gate run passed.
- Tally, a tenth time: Bazel marked the target `FLAKY, failed in 2 out of 3` under a macOS run of the implementation gate's command in clamp-and-ghost task 5 on 2026-12-23, a task whose change reaches only the Markdown renderer, with `external_create_appears`, `external_delete_disappears`, `external_modify_of_listed_file_leaves_version_unchanged`, `gitignore_edit_refilters_listing`, `ignored_churn_leaves_version_unchanged` and `rename_into_ignored_dir_disappears` failed, their verdicts not recorded. The gate's next run passed.
- Cause, measured on the macOS worker on 2026-12-16 by Swift programs with no wolf code, which create the stream notify 8.2.0 creates, with latency `0.0` and `kFSEventStreamCreateFlagNoDefer`:
  - FSEvents delivers in batches across the host. While another process wrote 2,000-file trees elsewhere, it held single events for up to 18.8 s, out of order; with no added load, a create took up to 8.8 s to arrive.
  - While another process created and deleted files in a loop elsewhere on the volume, a stream started before the loop got no event for any file written during it, not even a minute after the loop ended, and no `MustScanSubDirs` or dropped flag. A latency of `1.0` s without `kFSEventStreamCreateFlagNoDefer` fared the same, but for the loop's last write.
  - A stream started after such a loop got its file's event in 0.6 s, while streams started before it never got theirs, written at the same moment. Two streams started together had the same fate for each of 20 writes, so the control watch starts beside the session's rather than at the timeout.
- In wolf's watcher: in a run of `external_create_appears` under such a loop, no event at all reached it before the poll timed out, and the control's verdict named an FSEvents stall. Run alone, the create's events reached it within about 2 s and the case passed.
- Not the cause: the temp root, since a directory under `TMPDIR` and one under Bazel's output base lagged alike, and notify's `FSEventsPurgeEventsForDeviceUpToEventId` on a stream's stop, which returns false for a user other than root. No wait covers a dropped event, and notify's kqueue backend would hold an open descriptor for each watched file and directory.

## `terminal_list`: `the_running_program_query_follows_the_foreground_job`

- Target: `//crates/wolf-core:terminal_list`, macOS.
- Signature: the poll in `crates/wolf-core/tests/common/mod.rs` panics with ``timed out after 10s waiting for the list to report no program running once ^C ended `sleep` and the shell is back at its prompt; last observed: Some(true)``.
- Rate: it failed once under a macOS gate's `bazel test //...` in the relist-cost task on 2026-12-19, a task whose change reaches neither the test nor the terminal code, and passed in the next gate run.
- Cause: unknown. A guess, not measured: the gate's load, beside the file-search cases' FSEvents stall in the same run, delayed the shell's return to its prompt past the wait.

## `file_search_git`: the repository-state re-list cases

- Target: `//crates/wolf-core:file_search_git`, macOS: `git_add_of_an_ignored_file_lists_it`, `git_rm_cached_of_an_ignored_file_unlists_it`, `an_info_exclude_edit_relists`, `a_gitignore_above_the_root_relists` and `a_checkout_lists_the_other_branchs_files`, each in process or `_through_server`.
- Signature: `poll_listing` panics with `timed out after 10s waiting for …`, a re-listing after the case's `git add -f` or `git rm --cached` of an ignored file, its `info/exclude` edit, its edit of a `.gitignore` above the root or its checkout of another branch, as `excluded.md to be unlisted`.
- Rate: `git_add_of_an_ignored_file_lists_it` and `git_rm_cached_of_an_ignored_file_unlists_it_through_server` failed in the second of two runs of the binary in git-file-list task 2 on 2026-12-18, before that task touched `src/`; it had added content-search cases to the file and changed neither case. Both passed in the first run, and in every run of the binary after it on both platforms, the macOS gate's included.
- Rate, again: `an_info_exclude_edit_relists` and its `_through_server` case failed under a macOS gate's `bazel test //...` in list-updates task 1 on 2026-12-20, beside `file_search_rescan`'s FSEvents stall. The binary alone right after failed in `git_add_of_an_ignored_file_lists_it` and its `_through_server` case, and a third beside `file_search_rescan` passed while that one failed with the stall's verdict. The exclude cases then passed 10 of 10 runs alone, the binary 3 of 3 on Linux, and the next macOS gate passed.
- Rate, a third time: in list-updates task 3 on 2026-12-20, whose change reaches `rescan_session`, `git_add_of_an_ignored_file_lists_it`, its `_through_server` case and `git_rm_cached_of_an_ignored_file_unlists_it_through_server` failed under a macOS `bazel test //crates/wolf-core/...`, and the `git_add` cases again in the binary alone.
- Rate, against the landed code: in that task, with `--runs_per_test` and `--local_test_jobs=1`, the binary failed 1 of 3 and 2 of 5 runs on that change, and 0 of 3 and 1 of 5 on the landed code before it, each failure in `a_gitignore_above_the_root_relists` and `a_checkout_lists_the_other_branchs_files` with their `_through_server` cases, with the same messages. `git_add_of_an_ignored_file_lists_it` alone passed 5 of 5, and the task's macOS gate passed.
- Rate, a fourth time: in list-updates task 4 on 2026-12-20, `git_add_of_an_ignored_file_lists_it` and its `_through_server` case failed under a macOS run of the file-search targets, beside `file_search_rescan`'s FSEvents stall. The binary then passed 3 of 3 runs with `--runs_per_test=3 --local_test_jobs=1`, 26 of 26 cases on Linux, and the task's macOS gate passed. That task's change reaches the watcher thread, which runs the repository-state poll, but on macOS it only keeps the reconcile pass that made a watch live.
- Rate, a fifth time: `git_add_of_an_ignored_file_lists_it` failed under a macOS gate's `bazel test //...` in drag-and-scroll task 1 on 2026-12-22, beside `file_search_rescan`'s FSEvents stall, with `timed out after 10s waiting for new.log to be listed once ``git add -f`` tracked it`. That task's change reaches neither the test nor the file search, and the next gate run passed.
- Rate, a sixth time: `a_checkout_lists_the_other_branchs_files_through_server` failed under a macOS run of the implementation gate's command in clamp-and-ghost task 1 on 2026-12-23, beside `file_search_rescan`'s flake, with `timed out after 10s waiting for other.log to be listed once the checkout of ``other`` tracked it`. That task's change reaches neither the test nor the file search, and a later macOS gate run in it passed.
- Cause: unknown. A guess, not measured: the load of the other run, or of the content-search cases sharing the binary, delayed the repository-state poll's rescan past `RESCAN_TIMEOUT`.
- Cause beside an FSEvents stall: list-updates task 1 changed the rescan these cases wait on, but in code both platforms share, and Linux passed. A guess, not measured: the `wolf-fs-watch` thread, which also runs the repository-state poll, sat in an FSEvents call, and the poll did not run.

## `many_cores`: watcher threads past the settle

- Target: `//crates/wolf-core:many_cores`, macOS: `many_cores_return_threads_descriptors_and_children_to_baseline`.
- Signature: the threads did not return to the baseline within `SETTLE_TIMEOUT`, with an excess of 18, every one of them a `notify-rs fsevents loop` or a `wolf-fs-watch` thread.
- Rate: it failed once under a macOS gate's `bazel test //...` in list-updates task 1 on 2026-12-20, beside `file_search_rescan`'s FSEvents stall, then passed in a run alone right after, 10 of 10 runs alone with `--runs_per_test=10 --local_test_jobs=1`, 1 of 1 on Linux, and the task's next macOS gate. That task's change holds back nothing the threads wait on: the test's module doc says both end on the file-search registry's drop.
- Rate, again: it failed under a macOS `bazel test //crates/wolf-core/...` in list-updates task 3 on 2026-12-20, beside `file_search_git` and `file_search_rescan`, with an excess of 1 and three unnamed threads, and passed alone right after; that task's change starts no thread, and its macOS gate passed.
- Cause: unknown. A guess, not measured: under the stall, the threads' FSEvents calls ended late, and the threads outlived the wait.

## `session_server`: `a_bundled_server_runs_from_a_copy_that_outlives_its_replaced_bundle`

- Target: `//crates/wolf-core:session_server`, macOS.
- Signature: ``assertion `left == right` failed: two servers from one bundle must run from one copy under versions/; it holds ["s0/versions/…", "s0/versions/…"]``, `left: 2`, `right: 1`.
- Rate: it failed once under a macOS run of the implementation gate's command in list-updates task 4 on 2026-12-20, whose change reaches neither the test nor the bundle's copy, then passed 5 of 5 runs alone with `--runs_per_test=5`, and the gate's next run passed.
- Rate, again: it failed once under a macOS run of the implementation gate's command in clamp-and-ghost task 1 on 2026-12-23, with `s2` in place of `s0` in its message, beside `file_search_rescan`'s flake. That task's change reaches neither the test nor the bundle's copy, and the gate's next run passed.
- Rate, a third time: it failed once under a macOS run of the implementation gate's command in clamp-and-ghost task 5 on 2026-12-23, beside `file_search_rescan`'s flake, with the message the signature gives. That task's change reaches only the Markdown renderer, and the gate's next run passed.
- Cause: unknown. `fingerprint` in `crates/wolf-core/src/bin/wolf/versions.rs` names the copy by a hash of each bundle entry's size, inode, mtime and ctime, so two copies mean the bundle's entries differed between the two servers' starts. A guess, not measured: something on the host changed a bundle file's ctime, such as an extended attribute macOS adds.

## `terminal_colours`: `terminal_pane_paints_lighthouses_ansi_colours_under_cage`

- Target: `cargo nextest run --locked --workspace` under the Linux gate, `wolf-gnome::smoke_headless`.
- Signature: the scenario exits 22 after run 2's `wolf-ready`, and the cage log's last line is `wolf-gnome terminal-colours smoke: readback file …/wolf_gnome_tc_theme_light.txt never appeared (or stayed empty).`
- Rate: it failed once, after 24.455 s, under the Linux implementation gate in preview-themes task 9 on 2026-12-24, a task whose change reaches the scenario only through the `preview_theme` table its startup connection to `wolf.sqlite` opens and the Preview Theme commands GNOME installs as actions. It then passed 10 of 10 runs alone, each in about 4.8 s, and the Linux gate's next run.
- Cause: unknown. A guess, not measured: the rest of the suite, running beside it, delayed the light launch's readback past `wait_file`'s tries.
