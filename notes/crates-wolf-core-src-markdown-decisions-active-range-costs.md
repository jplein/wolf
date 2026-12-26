# wolf-core/src/markdown decisions: the page logic's costs

Last verified at commit `6fa12c883b64f8af6ffc1261ce765e8dde2333ab`.

A part of [the active range's decisions](crates-wolf-core-src-markdown-decisions-active-range.md#reading-through-the-parts): the readings behind the rule of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) that no function of the page logic but `swap()` walks the body, as `call_metrics.rs`' checks judge it.

Read on 2026-12-25 on the workers [Typing in a long document](edit-in-place-measurements-typing.md#the-readings) names. "Before" is `active_range.rs` as commit `938f7c10` holds it, whose functions walk the body at each call, with the rest of the tree as `6fa12c88` holds it, and "after" is `6fa12c88` whole.

## The cost check

Each row times one call in a real page of the long document and in one of a tenth of it, at the same fraction of the way down, and reads the long time over the short. Each has its own bound in `BOUNDS`, since a change's layout grows with the parts though the call reads only its own ([why](crates-wolf-core-src-markdown-decisions-active-range.md#reading-through-the-parts)).

The `past` row presents a range past the document's end, which no unit holds, so the call changes no node and reads what finding a range's parts costs, apart from the layout of a change. With only `apply()` walking the body, `const scope = null;` in place of its `partsOver` call, `past` read 11.36 in `WKWebView` and 8.41 in WebKitGTK, where the rows that change the page read at most 6.25 and 5.89.

| Row        | `WKWebView` before | `WKWebView` after | WebKitGTK before | WebKitGTK after |
| ---------- | ------------------ | ----------------- | ---------------- | --------------- |
| `typed`    | 7.89               | 2.83              | 7.59             | 3.77            |
| `view`     | 11.20              | 1.43              | 10.60            | 0.91            |
| `after`    | 7.53               | 3.41              | 7.25             | 3.69            |
| `before`   | 7.84               | 3.29              | 7.25             | 3.69            |
| `fewer`    | 7.78               | 5.31              | 7.41             | 5.70            |
| `cycle`    | 5.62               | 2.81              | 5.89             | 3.67            |
| `past`     | 8.31               | 0.77              | 8.21             | 0.78            |
| `turns`    | 3.48               | 2.10              | 3.29             | 1.94            |
| `landing`  | 6.70               | 2.79              | 6.38             | 2.72            |
| `paint`    | 10.32              | 1.05              | 8.80             | 1.00            |
| `hit-slot` | 1.07               | 1.03              | 0.98             | 1.00            |
| `hit-text` | 37.89              | 1.96              | 20.29            | 2.22            |

Before, `fewer`, `turns` and `hit-slot` stood within their bounds on both engines and every other row past its own. The commands, the first on macOS and the others on Linux, with `active_range.rs` written from `git show 938f7c10:crates/wolf-core/src/markdown/active_range.rs` for "before" and restored after:

```sh
nix develop --command bazel test //crates/wolf-macos:WolfMacOSTests --test_output=all '--test_filter=^PreviewStylesheetDomTests/(testPageCallsCostAlikeInALongDocument|testASwapAfterTheCallsCostsWhatOneBeforeDoes)$'
nix develop --command cargo build --locked -p wolf-core --bin wolf
nix develop --command cargo test --locked -p wolf-gnome --test smoke_headless -- --exact preview_dom::page_calls_cost_alike_in_a_long_document_under_cage --nocapture
nix develop --command cargo test --locked -p wolf-gnome --test smoke_headless -- --exact preview_dom::a_swap_after_the_calls_costs_what_one_before_does_under_cage --nocapture
```

## The swap check

A `swap()` of the long document's body before any call, and after each group of calls that could leave a live range: a hundred `view()` calls with a range active, a `hit()` on rendered text, and a `paint()` of a string of 5,000 ranges and a `present()` that makes another range active, so the page paints the string again. In ms, by the commands above:

|                    | before the calls | after `views` | after `hit` | after `paint` |
| ------------------ | ---------------- | ------------- | ----------- | ------------- |
| `WKWebView` before | 45               | 269           | 266         | 585           |
| `WKWebView` after  | 38               | 43            | 38          | 39            |
| WebKitGTK before   | 89               | 3,452         | 3,477       | 3,449         |
| WebKitGTK after    | 129              | 128           | 103         | 109           |

`SWAP_BOUND` has less margin in `WKWebView` than one run shows: one passing run read `paint` 80 against a `before` of 45, and five more read 43 to 48 against 41 to 50.
