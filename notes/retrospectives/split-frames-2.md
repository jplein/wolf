# Retrospective: core clamps the content-search projection budget

Last verified at commit `ca2110e3ba70c1965c82cc35087d6e23d3023558`.

The task carried out recommendation 3 of [review-2-3](review-2-3.md), which repeats recommendation 4 of [review-2-2](review-2-2.md). `SearchProjectionCache::projection_for` in `crates/wolf-core/src/search_tree.rs` clamps its budget to a new `SEARCH_MAX_BUDGET`, one below `SEARCH_LINE_CONTEXT`, before its cache check. `crates/wolf-core/tests/search_projection.rs` gained two tests, and GNOME's `char_budget` is unchanged.

It ran five invocations for about $7.63: `architect-1` $4.02 (42 turns, about 13 minutes), `test-writer-1` $0.71, `coder-1` $0.84, `technical-writer-1` $0.58 and `reviewer-1` $1.48. There was no rejection, discrepancy, resume or failed gate. Both gates passed on their first run on both workers, and review 1 approved with no notes to fix, so no notes pass ran and neither notes check ran.

## What went well

- **"Measure first" in the instructions caught an off-by-one in the recommendation.** Review-2-2 and review-2-3 asked for a clamp "to `SEARCH_LINE_CONTEXT`" without measuring it. `architect-1`'s probe showed that at exactly 512 the head stored for a match with no range comes back whole and loses its right ellipsis, so plan 1 clamps to 511 (measured, plan 1 §1). `notes/wolf-core-decisions.md` already bounded its guarantee at "any budget below `SEARCH_LINE_CONTEXT`", and test T2 pins 511 against 512.
- **The window functions are pure and self-contained, so one probe call measured them.** `architect-1` copied `line_window`, `context_window`, `byte_to_char` and `ContextWindow` out of the sources with `sed` and compiled them with `rustc` through `regina on linux`, in one call. That gave the flags at each budget for four line shapes, which became the expected values of T1 and T2 and the falsifier table (measured, in its transcript).
- **The architect's scratch-copy check kept every quoted line true.** `architect-1` checked every planned Rust and Markdown edit in scratch copies with the toolchain's `rustfmt`, `markdown_check.sh --entry-words`, prettier and doc-lint, as its definition asks since [cleanup-17](cleanup-17.md) recommendation 1. `coder-1` applied the plan as written, and its first gate run passed on both workers. Its report says the plan "quoted every line to replace and every falsifier edit exactly"; in cleanup-17 a rewrapped line cost a second gate run.
- **One-line falsifiers run by a restore-and-checksum script made the reds cheap again.** `coder-1` ran C1a to C2 through one script, and review 1 §4 matched each red's line number against the file without asking for a rerun. [split-frames-1](split-frames-1.md) found the same.
- **The test file was already wired.** `rust_test(name = "search_projection")` in `crates/wolf-core/BUILD.bazel` ran both new tests on both workers with no `BUILD.bazel` edit (review 1 §3).

## What did not go well

- **The README entries had no room for 25 words.** In `crates/wolf-core/src/README.md`, the `search.rs` entry stood at 229 of 250 words and `search_tree.rs` at 238 (plan 1 §5, measured with `--entry-words`), so plan 1 cut three facts back to their doc comments to state the clamp. About eight of `architect-1`'s 42 tool calls went to fitting the text in scratch copies (its transcript; what share of its $4.02 they cost is a guess). This is [cli-open-2-4](cli-open-2-4.md) recommendation 1 and [application-state-10](application-state-10.md) recommendation 5, come up again.
- **The documents over the size warning grew again.** `notes/wolf-core-decisions.md` went from 58,944 to 59,499 bytes and `crates/wolf-core/tests/README.md` from 60,117 to 60,251. `crates/wolf-core/src/README.md` is at 49,443, 557 bytes under the warning (`technical-writer-1`'s report). The documentation gate's Linux log lists seven files over it. This is [split-frames-1](split-frames-1.md) recommendation 6, come up again.
- **The architect was half the cost again.** `architect-1` cost $4.02 against $3.61 for the other four together, as in [split-frames-1](split-frames-1.md). The probe and the scratch checks are why no later step needed a correction. Beyond the word budgets above, nothing in the repository invited the cost.
- **GNOME still keys its rebuild on the unclamped budget.** `refresh` in `crates/wolf-gnome/src/sidebar/search_panel.rs` compares `current_budget()` with its stored `budget`, so a resize between two widths past the clamp rebuilds the widgets from the same cached projection. Review 1 §2 found it by reading the code and judged it correct, with a cost bounded by `SEARCH_MAX_ROWS`. No run measured it.

Review 1 lists two notes for the retrospective, both outside the task:

- **Nothing tests that the cache key is the clamped budget.** If the clamp moved after the cache comparison, T1 and T2 would still pass while every wide read rebuilt.
- **`specs/architecture.md` says "each line cut to `budget` characters".** The clamp keeps that true as a bound, but a reader could take it as an exact width past `SEARCH_MAX_BUDGET`.

## Recommendations

1. **Pin that reads past the clamp share one build.** Review 1's first note. In `crates/wolf-core/tests/search_projection.rs`, read one `SearchProjectionCache` at two budgets above `SEARCH_MAX_BUDGET` and assert that `build_count()` is 1. It would fail if the clamp moved after the cache comparison, which no test catches today.
2. **Say "at most `budget` characters" in the spec.** Review 1's second note. When a task opens `specs/architecture.md`, change the sentence on the search projection to state a bound, or name `SEARCH_MAX_BUDGET`.
3. **Treat a value in a recommendation as a premise to measure.** For whoever writes task files: review-2-2 and review-2-3 gave "`SEARCH_LINE_CONTEXT`" from reading the code, and it was off by one. This task's "Measure first" caught it at no extra cost. Keep that clause in a task built from a recommendation that names a number.
4. **Split the READMEs and notes over the size warning.** This is [split-frames-1](split-frames-1.md) recommendation 6, come up again. Start with `crates/wolf-core/src/README.md`, whose `search.rs` and `search_tree.rs` entries are within 20 words of the budget and whose file is within 600 bytes of the warning.
