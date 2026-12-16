# Retrospective: one line of space above every heading in the Markdown preview

Last verified at commit `49e22caff3a98306f4a98893440ddc662f423233`.

The task gave h1, h2 and h3 a 24px top margin in `crates/wolf-core/src/markdown/base.css`, taught `dom_metrics::check` to judge a heading's gap to the block before it, and rewrote the heading spacing in `specs/markdown-stylesheet.md`. It ran once through: `architect-1`, `test-writer-1`, `coder-1`, `technical-writer-1` and `reviewer-1`, with no rejection, no failed Regina gate, no discrepancy and no resume. Review 1 approved with no note for an owner, so no notes pass ran.

The five invocations cost $14.29: the architect $8.56, the coder $2.23, the reviewer $2.01, the technical writer $0.92 and the test writer $0.58 (their `result` records).

## What went well

**One checker served both front-ends.** The new gap comparison went into `check_grid` in `crates/wolf-core/src/markdown/dom_metrics.rs`, and both platforms' DOM tests picked it up with no front-end code change: the task touched `preview_dom.rs` and `PreviewStylesheetDomTests.swift` only in a doc comment (`git diff 9aa9e8e4`). `coder-1`'s falsifiers M5 on WebKitGTK and M6 on macOS WebKit each read the same 14 violations from the old CSS (its report).

**The existing fixture already held every case.** `crates/wolf-core/tests/testdata/stylesheet/headings.markdown` has each heading level after a paragraph and after another heading, so plan 1 decision 1 added no fixture line. The K-case pattern, `assert_breaks` comparing `(rule, block)` pairs on the conforming page, let plan 1 decision 5 show that K20 and K21 isolate the new comparison, and review 1 §3 agreed.

**Checked per-owner diffs kept the later agents cheap, again.** This is what [preview-dom-2](preview-dom-2.md) found. `test-writer-1` (11 turns), `coder-1` and `technical-writer-1` each applied their part with `tools/plan-diff.sh extract … | git apply` and made no other edit, and review 1 §1 found the change equal to the plan's diffs byte for byte. `coder-1` had applied, checked and recorded every red in about six minutes (measured: its transcript, 07:50 to 07:55).

**`notes/known-flakes.md` named the flake at once.** `coder-1` read the failing test log and matched the `file_search_*` signatures within seconds of its first failed gate run (its transcript), and debugged nothing in the change.

## What did not go well

**The watcher flake took most of `coder-1`'s time, for the fifth task running.** `coder-1` finished its work at 07:55 and its gate passed only on the third run, at 08:30: about 35 of its 40 minutes (measured: transcript timestamps). The two targets alone with `--nocache_test_results` failed seven runs in a row over about 25 minutes, and a copy of the landed tree failed the same way (its report). Regina's own implementation gate then passed on both workers.

That the flake stalls for half an hour at a time is measured here, and it weakens [preview-dom-1](preview-dom-1.md) recommendation 3's guess that `flaky = True` would clear most failures: Bazel's retries run within minutes, inside such a stall. `flaky` is still not set on either target in `crates/wolf-core/BUILD.bazel`. Each task also appends rate lines: `technical-writer-1` added two, `notes/known-flakes.md` holds 20 and is 13.5 KB, and the cause is still a guess.

**The architect cost 60% of the task for three changed CSS values.** `architect-1` ran 107 turns and 18 minutes. Much of it was sweeping for the number 48, which the repository uses for h1 and h2 line height, `scroll-margin-top`, the scroll seam's floor, the `hr` total and the table pitch: plan 1's sweep needed a 13-way pattern and excused six hits by hand. About a dozen greps hunted for Markdown headings inside front-end test sources, which no index lists (measured: its transcript; that they were needed is a guess).

**The spacing was restated in non-authoritative prose.** The old 48px was written out in five failure messages of `crates/wolf-core/tests/markdown_render.rs` and twice in `notes/crates/wolf-core/tests/markdown_render.rs.md`, beside the spec table that owns it (plan 1 § Sweep). `test-writer-1` and `technical-writer-1` edited those by hand, and the messages now quote 24px, so the next change to a heading margin meets them again. `CLAUDE.md` says to cite a named constant rather than restate a magic number.

**The architect built the preview page by hand for both probes.** P1 wrote a page "the way `render_body` writes them" for a scratch `WKWebView`, and P2 a C probe under `cage` on Linux (plan 1 § Measurements). This is [preview-dom-2](preview-dom-2.md) recommendation 2 come up again. The two probes took about five minutes of the architect's run (measured: transcript timestamps, roughly).

**A spec sentence disagrees with the checker, before and after this task.** Review 1's note for the retrospective: § Edge rules says "neither the sweep nor the grid rule of the DOM tests can see this", but `check_grid` wants an opening heading's `margin-top` to be 0 (`if is_first { 0.0 } else { above }` in `dom_metrics.rs`), so the grid rule does report it. Plan 1 carried the sentence from 48 to 24, and the task did not open it.

## Recommendations

1. **Do [preview-dom-1](preview-dom-1.md) recommendation 3 and [regina-land-scene-tweaks](regina-land-scene-tweaks.md) recommendation 1 first.** They came up a fifth time, at 35 minutes of one coder. Since retries would not have outlasted this stall, also say in `.claude/skills/regina/agents/coder.md` that a gate run failing only in a `notes/known-flakes.md` signature, with the targets failing alone on a landed-tree copy too, is reported and not retried; Regina's gate decides. Here that saves about 30 minutes.
2. **Fold the flake's rate lines into one count.** In `notes/known-flakes.md`, replace the per-task `Rate` lines of `file_search_publish` and `file_search_rescan` with a short tally and the longest stall seen, about 40 minutes on 2026-12-16. It keeps the file from growing by a paragraph per task, as `technical-writer-1`'s +1065 bytes did.
3. **Stop quoting the heading margins outside the spec.** In `crates/wolf-core/tests/markdown_render.rs`, let the failure messages of `first_child_margin_reset_reaches_the_opening_heading`, `first_child_margin_reset_survives_a_multi_anchor_leading_run` and `headings_declare_their_spec_margins` interpolate the value from `HEADING_MARGINS` or name the rule without a number. Do the same in § Edge resets skip leading anchors of its mirror note. It would have saved this task five message edits and the note's two.
4. **Settle the § Edge rules sentence.** Review 1's note: either narrow it in `specs/markdown-stylesheet.md` to the grid rule's position comparisons, or drop the `is_first` branch of `check_grid` so the edge rule alone owns the opening margin. It is a decision, so the task that does it must open the spec sentence by name.
5. **Do [preview-dom-2](preview-dom-2.md) recommendation 2.** A test-only binary that prints a fixture's preview page would have replaced P1's hand-built page; that it saves more than a few minutes per stylesheet task is still a guess.
