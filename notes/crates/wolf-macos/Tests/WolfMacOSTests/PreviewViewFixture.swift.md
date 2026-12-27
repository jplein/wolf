# `crates/wolf-macos/Tests/WolfMacOSTests/PreviewViewFixture.swift`

Last verified at commit `a2695595d8f177a13588f62d513355e56ee4d71a`.

## The patch cost script's bound

`patchCostTimeout` bounds the script of `patch_metrics::cost_script()`, which settled in every run measured: 15.950 s to 16.155 s alone, 15.956 s in a whole-target run, and 17.811 s to 69.000 s under `--runs_per_test=20` at Bazel's default jobs. A run past 30 s is the slow mode of [its known flake](../../../../known-flakes.md#wolfmacostests-a-patch-cost-check-that-a-slow-page-fails), which then fails the check. Under `pageTimeout` and its further wait a run past 60 s would read as a stall, so under a bound of its own the check judges a slow run, whose `moved` reading names the slow mode.

Its value, 90 s, is 1.3 times the worst time measured, 69.000 s at load 25.93 → 24.43. Under the heaviest load measured, up to 38.76, the worst was 24.704 s. A passing run waits no longer under it than under `pageTimeout`, since the wait ends when the script settles.

Each time is the `runInPage:` line a run writes to its `test.log`. The runs under load are the known flake's commands. These, in the dev shell, gave the time alone, at load 2.39 → 1.62, and the whole-target run's, at load 15.29 → 1.31:

```sh
bazel test --keep_going --color=no --curses=no --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=5 --local_test_jobs=1 '--test_filter=^PreviewStylesheetDomTests/testAPatchCostsAFractionOfASwap$' //crates/wolf-macos:WolfMacOSTests
bazel test --keep_going --color=no --curses=no --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results //crates/wolf-macos:WolfMacOSTests
```

## The call metrics scripts' bound

`callMetricsTimeout` bounds the scripts of `call_metrics::cost_script()` and `call_metrics::swap_script()`, which `testPageCallsCostAlikeInALongDocument` and `testASwapAfterTheCallsCostsWhatOneBeforeDoes` run. With `active_range.rs` written from commit `938f7c10`, whose page logic walks the body at each call, the swap script settled 32.629 s to 33.930 s after its call, past `pageTimeout`'s 30 s. So under `pageTimeout` that failure would read as a script that did not settle, and not as the check's line. The cost script settled there in 24.874 s.

Sound, the cost script settled in 10.690 s to 13.299 s in 20 runs at once, at load 1.71 → 26.73, and in 10.915 s to 11.183 s in 20 runs one test at a time, at load 18.22 → 2.19. The swap test's cases took 7.355 s to 10.630 s and 6.520 s to 6.629 s in the same runs: a script that settles within a third of `pageTimeout` writes no `runInPage:` line, so its case's time stands for it.

Its value, 90 s, is 2.65 times the worst time measured, the swap script's 33.930 s. A passing run waits no longer under it than under `pageTimeout`, since the wait ends when the script settles. The sound runs were the first two commands, in the dev shell, and the runs with `active_range.rs` written from `git show 938f7c10:crates/wolf-core/src/markdown/active_range.rs`, and restored after, the last two, at load 1.63 → 1.75 and 1.83 → 1.24:

```sh
bazel test --keep_going --color=no --curses=no --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 '--test_filter=^PreviewStylesheetDomTests/(testASwapCostsInProportionToItsBody|testASwapCostsInProportionToItsBodyInModern|testASwapCostsInProportionToItsBodyInManuscript|testTheLongDocumentLaysOutWithPartsAsWithNone|testAChangeNearTheTopCostsAFractionOfALayout|testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes|testAPatchCostsAFractionOfASwap)$' //crates/wolf-macos:WolfMacOSTests
bazel test --keep_going --color=no --curses=no --show_progress_rate_limit=30 --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 --local_test_jobs=1 '--test_filter=^PreviewStylesheetDomTests/(testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes)$' //crates/wolf-macos:WolfMacOSTests
bazel test --color=no --curses=no --test_output=errors '--test_filter=^PreviewStylesheetDomTests/(testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes)$' //crates/wolf-macos:WolfMacOSTests
bazel test --color=no --curses=no --test_output=errors --nocache_test_results --runs_per_test=3 --local_test_jobs=1 '--test_filter=^PreviewStylesheetDomTests/testASwapAfterTheCallsCostsWhatOneBeforeDoes$' //crates/wolf-macos:WolfMacOSTests
```
