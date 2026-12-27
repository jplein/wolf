# wolf-core/src/markdown decisions: the page logic's costs

Last verified at commit `a2695595d8f177a13588f62d513355e56ee4d71a`.

A part of [the active range's decisions](crates-wolf-core-src-markdown-decisions-active-range.md#reading-through-the-parts): the readings behind the rule of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) that no function of the page logic but `swap()` walks the body, as `call_metrics.rs`' checks judge it, and how those checks take their readings.

Read on the workers [Typing in a long document](edit-in-place-measurements-typing.md#the-readings) names. "Before" is `active_range.rs` as commit `938f7c10` holds it, whose functions walk the body at each call, with the rest of the tree as `a2695595` holds it, and "after" is `a2695595` whole. The probes' scripts are in [the cost probes](crates-wolf-core-src-markdown-decisions-active-range-costs-probes.md), each run from the repository root.

## The cost check

Each row times one call in a real page of the long document and in one of a tenth of it, at the same fraction of the way down, and reads the long body's least run over the short's. Each has its own bound in `BOUNDS`, since a change's layout grows with the parts though the call reads only its own ([why](crates-wolf-core-src-markdown-decisions-active-range.md#reading-through-the-parts)).

The `past` row presents a range past the document's end, which no unit holds, so the call changes no node and reads what finding a range's parts costs, apart from the layout of a change. With only `apply()` walking the body, `const scope = null;` in place of its `partsOver` call, `past` read 9.69 in `WKWebView` and 9.38 in WebKitGTK, where the other rows that change the page read at most 6.12 and 5.89.

The columns before give one run's ratio, and those after the worst ratio over 20 runs alone, as a share of the row's bound:

| Row        | Bound | `WKWebView` before | WebKitGTK before | `WKWebView` after | WebKitGTK after |
| ---------- | ----- | ------------------ | ---------------- | ----------------- | --------------- |
| `typed`    | 5     | 7.89               | 7.30             | 0.613             | 0.764           |
| `view`     | 4     | 12.00              | 10.33            | 0.399             | 0.237           |
| `after`    | 5.5   | 7.84               | 7.11             | 0.645             | 0.744           |
| `before`   | 5.5   | 7.53               | 7.26             | 0.630             | 0.762           |
| `fewer`    | 8     | 7.68               | 7.51             | 0.686             | 0.750           |
| `cycle`    | 5.5   | 5.62               | 5.71             | 0.532             | 0.758           |
| `past`     | 2     | 8.42               | 7.80             | 0.400             | 0.410           |
| `turns`    | 3.5   | 3.48               | 3.52             | 0.627             | 0.651           |
| `landing`  | 4.5   | 6.60               | 6.38             | 0.632             | 0.702           |
| `paint`    | 4     | 11.68              | 9.40             | 0.276             | 0.258           |
| `hit-slot` | 2     | 0.95               | 1.00             | 0.550             | 0.530           |
| `hit-text` | 3.5   | 39.66              | 20.57            | 0.571             | 0.626           |

Before, `fewer` and `hit-slot` stood within their bounds on both engines, `turns` at its own, and every other row past its own. The runs before, and those with `const scope = null;`, the macOS filter narrowed for them to `testPageCallsCostAlikeInALongDocument`, were these commands, the first on macOS and the others on Linux in the dev shell, with `active_range.rs` written from `git show 938f7c10:crates/wolf-core/src/markdown/active_range.rs` for "before" and restored after:

```sh
nix develop --command bazel test --color=no --curses=no --test_output=errors '--test_filter=^PreviewStylesheetDomTests/(testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes)$' //crates/wolf-macos:WolfMacOSTests
cargo build --locked -p wolf-core --bin wolf
TMPDIR=$(mktemp -d /tmp/w.XXXXXX) cargo test --locked -p wolf-gnome --test smoke_headless -- --exact preview_dom::page_calls_cost_alike_in_a_long_document_under_cage --nocapture
TMPDIR=$(mktemp -d /tmp/w.XXXXXX) cargo test --locked -p wolf-gnome --test smoke_headless -- --exact preview_dom::a_swap_after_the_calls_costs_what_one_before_does_under_cage --nocapture
```

The runs after were these, the first on macOS at load 18.22 → 2.19, and the second twice on Linux in the dev shell, each in a `TMPDIR` of its own after `cargo build --locked --workspace --all-targets` and a `sync`, with their logs, and those of the runs 20 at once below, read by [the test logs' reader](crates-wolf-core-src-markdown-decisions-active-range-costs-probes.md#the-test-logs-reader):

```sh
nix develop --command bazel test --keep_going --color=no --curses=no --show_progress_rate_limit=30 --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 --local_test_jobs=1 '--test_filter=^PreviewStylesheetDomTests/(testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes)$' //crates/wolf-macos:WolfMacOSTests
cargo nextest run --locked --workspace --no-fail-fast --stress-count 10 --success-output final -E 'binary_id(wolf-gnome::smoke_headless) & (test(=preview_dom::page_calls_cost_alike_in_a_long_document_under_cage) | test(=preview_dom::a_swap_after_the_calls_costs_what_one_before_does_under_cage))'
```

## Why rounds

`cost_script` times a call that changes the page once in each of `RUNS` rounds of both bodies, and `cost_check` judges each body's least run, because a busy spell that meets one body's runs of a call and not the other's moves its ratio. With each call's runs in a row, the `cost.js` of `20f65ad6` read 5 of 144 readings past a bound, none in a slow page, under four runs of `sh par3.sh 12 thrice<k> "$p/cost.js"` at load 13.52 → 30.64.

Under three runs of `sh mix.sh fmix<k> 4 "$p/cost.js" "$p/cost_f3.js" "$p/cost_f5.js"`, at load 2.07 → 24.17, the runs in a row read 1 of 36 past, three rounds 1 of 36 and five rounds none, so `RUNS` is 5. `cost_f3.js` and `cost_f5.js` timed in rounds, with each call's loop kept as its first run found it, and differed in `RUNS` alone.

In the test, 20 at once under the first command of [the slow page](#a-slow-page)'s block, the runs in a row failed 5 of 20 at load 1.28 → 20.36, at worst `typed` 1.343 and `after` 1.108 of their bounds. The script as it stands failed none at load 1.71 → 26.73, at worst `typed` 0.996. The rounds steady a spell that meets one body's runs, not a load that lasts the whole script: in that `typed` reading every long-body run read 0.28 ms to 0.40 ms, against about 0.18 ms alone.

Every round of the calls that change the page comes before any read, since the reads of the page logic before make every later change dearer: under `install_old.js`, a draft that alternated rounds of changes and of reads took 17.4 s and 11.6 s for its second round's changes, against 1.5 s and 1.8 s for its first. A call's loop is kept from one round to the next, since a draft that found each loop anew in every round took 14.9 s alone, against 9.4 s for one that kept it.

A run that reads under `LEAST_MS` doubles its call's loop and runs again, in any round, so every counted run reads at least `LEAST_MS` but one at `MOST_CALLS` calls. A loop kept as a call's first run found it is as short as a busy spell at that run makes it, and each later run then reads a few ticks of `WKWebView`'s whole-millisecond clock.

With 20 pages at once under two runs of `sh once.sh mix<b> 10 "$p/cost_first.js" "$p/cost_redo.js"`, at load 2.02 → 12.37 → 16.13, every page of `cost_first.js` counted runs under 40 ms, 197 in all and 10 of them 11 ms to 18 ms. `cost_redo.js` doubled a kept loop 47 times, in 19 of its 20 pages, each after a run of 24 ms to 39 ms, and neither script read a call past its bound.

Such a loop fails the test: 20 at once under the first command of the slow page's block, at load 1.18 → 27.98, one run read the short body's `after` as `[0.5, 0.25, 0.5, 0.25, 0.25]` ms, a loop of 2 to 4 calls, and failed at 6.62 of 5.5 in a page that was not slow. Alone, at load 1.87 → 2.29, three probes of `cost_spell.js` read the short body's `past` as `[60, 0.0054, 0.0057, 0.0061, 0.0055]` and alike and passed, and three of `cost_spell_first.js` read `[60, 0, 0, 0, 0]`, which `cost_check` fails as reading 0 ms.

The doubling costs no time: alone, `cost_redo.js` took 11.3 s against 12.1 s to 12.7 s for `cost_first.js`, each probe run twice in turn, and every spell probe 10.8 s to 11.3 s. Under `install_old.js` the script as it stands took 26.3 s, against 27.0 s with each loop kept as its first run found it. `sum.py` read each batch over its glob, such as `"$p/mix[12]_cost_redo_*.txt"`.

## A slow page

A page whose content process runs slow for its whole life reads every call slower, the small reads most, and a reading is slow when the short body's least `view` reads past 0.1 ms. Under `sh par.sh 12 base12 "$p/cost.js"`, with the `cost.js` of `20f65ad6`, at load 2.27 → 7.13, 2 of 12 pages read that `view` at 0.625 ms and 0.656 ms against 0.023 ms to 0.025 ms. Their small reads took 15 to 70 times as long as the others', `hit-slot` 0.049 ms against 0.0011 ms, and their changes about twice.

A slow page stays slow in every run it makes: under `par3.sh` above one page was slow in all three of its runs, about 36 s for the three, and passed each at bounds of 2.0 for `view` and `paint`, at worst `typed` 0.877 of its bound. Under `mix.sh` above a page of `cost_f3.js` was slow in all three and passed each, at worst `view` 0.958 of 2.0. With `__XPC_JSC_useJIT=false` before the single probe's command, the short body's `view` read 0.078 ms, so the slow mode is not a page without its compiler.

In the test, one run of 20 under the second command below read the short body's `view` at 0.625 ms, against 0.024 ms in a whole-suite run, and failed with `view` at 2.850 and `paint` at 2.255 against bounds of 2.0. The slow mode is the content process's, as [the patch cost flake](known-flakes.md#wolfmacostests-a-patch-cost-check-that-a-slow-page-fails) found, and no reading taken in that page escapes it.

So `view` and `paint` take a bound of 4.0. The slow pages measured read `view` at 2.05 to 2.85 and `paint` at up to 3.11, and pass under it, while the page logic before reads them at 12.00 and 11.68 in `WKWebView` and 10.33 and 9.40 in WebKitGTK, each past 1.25 times 4.0, so both still catch a walk.

No other bound moves, since the page logic before clears the bounds of the calls that change the page by little: `cycle` reads 5.62 and 5.71 against 5.5, and `fewer` 7.68 and 7.51 within its 8, so a wider bound would let a walk pass. `hit-slot` reads 0.95 and 1.00 before, so no walk fails it, and 0.82 to 0.89 of its bound in the slow pages.

The commands in the test, on macOS, 20 at once and one test at a time:

```sh
nix develop --command bazel test --keep_going --color=no --curses=no --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 '--test_filter=^PreviewStylesheetDomTests/(testASwapCostsInProportionToItsBody|testASwapCostsInProportionToItsBodyInModern|testASwapCostsInProportionToItsBodyInManuscript|testTheLongDocumentLaysOutWithPartsAsWithNone|testAChangeNearTheTopCostsAFractionOfALayout|testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes|testAPatchCostsAFractionOfASwap)$' //crates/wolf-macos:WolfMacOSTests
nix develop --command bazel test --keep_going --color=no --curses=no --show_progress_rate_limit=30 --lockfile_mode=error --test_output=errors --test_summary=short --nocache_test_results --runs_per_test=20 --local_test_jobs=1 '--test_filter=^PreviewStylesheetDomTests/(testASwapCostsInProportionToItsBody|testASwapCostsInProportionToItsBodyInModern|testASwapCostsInProportionToItsBodyInManuscript|testAChangeNearTheTopCostsAFractionOfALayout|testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes|testAPatchCostsAFractionOfASwap)$' //crates/wolf-macos:WolfMacOSTests
```

`sumglob.py` read the probes, over a batch's glob such as `"$p/base12_*.txt"`.

## The swap check

A `swap()` of the long document's body before any call, and after each group of calls that could leave a live range: a hundred `view()` calls with a range active, a `hit()` on rendered text, and a `paint()` of a string of 5,000 ranges and a `present()` that makes another range active, so the page paints the string again. Each side is the least of `SWAP_RUNS` swaps, in ms, by the cost check's commands for the runs before, and the WebKitGTK row after by its Linux commands on this tree whole:

|                    | before the calls | after `views` | after `hit` | after `paint` |
| ------------------ | ---------------- | ------------- | ----------- | ------------- |
| `WKWebView` before | 36               | 2,306         | 2,312       | 2,312         |
| WebKitGTK before   | 86               | 3,657         | 3,635       | 3,652         |
| WebKitGTK after    | 87               | 90            | 91          | 93            |

Over 20 runs alone, by the cost check's commands for the runs after, the slowest later swap read at worst 0.526 of `SWAP_BOUND` times the first in `WKWebView` and 0.556 in WebKitGTK. Before, the macOS test's script settles in about 34 s, past `pageTimeout`, so it runs under [a bound of its own](crates/wolf-macos/Tests/WolfMacOSTests/PreviewViewFixture.swift.md#the-call-metrics-scripts-bound). The GNOME test took 55.20 s before, so wolf-gnome's `DOM_DEADLINE` is 90 s, the multiple of 30 s at or above 1.5 times that.

One swap a side has less margin than the least of three. In three batches of 12 pages at once with one swap, `sh mix.sh swmix 12 "$p/swap.js"` and two runs of `sh mix.sh sw3mix<k> 6 "$p/swap.js" "$p/swap3.js"`, at load 7.08 → 7.78 and 1.66 → 13.26, the slowest later swap read at worst 0.840 and 0.778 of `SWAP_BOUND` times the first, and three swaps in the same two batches 0.570.

In the test, 20 at once under the first command of the slow page's block, one swap a side read 0.772 at worst at load 1.28 → 20.36, and three 0.708 at load 1.71 → 26.73. With the page logic before, five swaps would take each side past 13 s in `WKWebView`, at about 2,250 ms a swap, and the GNOME test to about 77 s, near its `DOM_DEADLINE`.
