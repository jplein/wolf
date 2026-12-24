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

## `terminal_list`: `the_running_program_query_follows_the_foreground_job`

- Target: `//crates/wolf-core:terminal_list`, macOS.
- Signature: the poll in `crates/wolf-core/tests/common/mod.rs` panics with ``timed out after 10s waiting for the list to report no program running once ^C ended `sleep` and the shell is back at its prompt; last observed: Some(true)``.
- Rate: it failed once under a macOS gate's `bazel test //...` in the relist-cost task on 2026-12-19, a task whose change reaches neither the test nor the terminal code, and passed in the next gate run.
- Cause: unknown. A guess, not measured: the gate's load, beside the file-search cases' FSEvents stall in the same run, delayed the shell's return to its prompt past the wait.

## `many_cores`: watcher threads past the settle

- Target: `//crates/wolf-core:many_cores`, macOS: `many_cores_return_threads_descriptors_and_children_to_baseline`.
- Signature: the threads did not return to the baseline within `SETTLE_TIMEOUT`, with an excess of 18, every one of them a `notify-rs fsevents loop` or a `wolf-fs-watch` thread.
- Rate: it failed once under a macOS gate's `bazel test //...` in list-updates task 1 on 2026-12-20, beside `file_search_rescan`'s FSEvents stall, and once under a macOS `bazel test //crates/wolf-core/...` in list-updates task 3 on 2026-12-20, with an excess of 1 and three unnamed threads; each time it passed alone right after.
- Rate under load: on 2026-12-24, in flakes-and-followups task 2, `bazel test --lockfile_mode=error --symlink_prefix=/ --runs_per_test=20 --local_test_jobs=8 --flaky_test_attempts=1 --test_output=errors --test_summary=short` of `//crates/wolf-core:file_search_rescan`, `//crates/wolf-core:file_search_git` and `//crates/wolf-core:many_cores` gave it 0 failures in 20 runs on the tree that task started from, and 0 in 20 on that task's change. Its runs and `file_search_rescan`'s ended within about two minutes, so for most of each run the load was `file_search_git`'s alone.
- Cause: unknown; it did not recur under that load. The run on the starting tree carried `eprintln!` lines at each stage of the registry's threads; whether a line from a thread other than the test's lands in a failing case's captured output is not established.
- An inference, not measured: in each recorded `file_search_rescan` failure beside an FSEvents stall, the case reached its poll's timeout and printed a second watch's verdict, so that watch's start, and its drop at the case's end, returned while the stall held. So a stall need not hold FSEvents' start or stop calls, and what held these threads is unknown ([what the watcher thread waits on](wolf-core/fsevents.md#what-the-watcher-thread-waits-on)). A guess, not measured: under the stall, the threads' FSEvents calls ended late.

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
