# `crates/wolf-macos/Tests/WolfMacOSTests/PreviewViewFixture.swift`

Last verified at commit `18a46e39f06fd6405987c6a6acbe0990d7904f01`.

## The patch cost script's bound

`patchCostTimeout` bounds the script of `patch_metrics::cost_script()`, which settled in every run measured: 15.950 s to 16.155 s alone, 15.956 s in a whole-target run, and 17.811 s to 69.000 s under `--runs_per_test=20` at Bazel's default jobs. A run past 30 s is the slow mode of [its known flake](../../../../known-flakes.md#wolfmacostests-a-patch-cost-check-that-a-slow-page-fails), which then fails the check. Under `pageTimeout` and its further wait a run past 60 s would read as a stall, so under a bound of its own the check judges a slow run, whose `moved` reading names the slow mode.

Its value, 90 s, is 1.3 times the worst time measured, 69.000 s at load 25.93 → 24.43. Under the heaviest load measured, up to 38.76, the worst was 24.704 s. A passing run waits no longer under it than under `pageTimeout`, since the wait ends when the script settles.

Each time is the `runInPage:` line a run writes to its `test.log`. The runs under load are the known flake's commands. These, in the dev shell, gave the time alone, at load 2.39 → 1.62, and the whole-target run's, at load 15.29 → 1.31:

```sh
bazel test --keep_going --color=no --curses=no --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=5 --local_test_jobs=1 '--test_filter=^PreviewStylesheetDomTests/testAPatchCostsAFractionOfASwap$' //crates/wolf-macos:WolfMacOSTests
bazel test --keep_going --color=no --curses=no --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results //crates/wolf-macos:WolfMacOSTests
```

## The call metrics scripts' bound
