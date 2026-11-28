# Retrospective: doc-lint's `code-count` rule, and `doc-anchor` moved to the documentation gate

Last verified at commit `1eca1dd2c747f4b147405c0040f46c89fe288f63`.

The task added doc-lint's `code-count` rule and swept its 68 findings at the task's start. It moved `doc-anchor` out of the implementation gate with `--skip-doc-anchor`, and closed three small gaps: the `See <token>` width exemption, `.swift` paths in `doc-ref`, and the all-caps message. Its commits are `7814c48` (the coder's and the test writer's work), `2ea8dc1` (the documentation) and `a8bf3d5` with `1eca1dd` (the notes pass).

Plan 1 was the only plan. There was no rejection, discrepancy or resumed turn, and every gate passed on its first run on both workers. Review 1 approved with three wording notes, one each for the test writer, the coder and the technical writer. The eight invocations cost about $20.01: `architect-1` $8.43 (80 turns, 27 minutes), `coder-1` $3.01, `reviewer-1` $3.19, `test-writer-1` $2.30, `technical-writer-1` $2.20, and the notes pass $0.89.

## What went well

- **Every sweep site was named by the text it held.** Plan 1 §3 gave each of the 68 sites as a match and its replacement, with the base line only as a hint. `test-writer-1` reports that each of its 43 replacements matched exactly once. The plan's line numbers did not drift into misses as they did in [retro-fixes-5](retro-fixes-5.md).
- **The plan's count was checked by the rule itself.** `coder-1` ran the built `doc_lint --root --skip-doc-anchor` over an archive of `47e4806` and got exactly the plan's 68 findings, 41 of them the test writer's. So the sweep was shown complete by the check the task added, not by a second grep.
- **doc-lint had one entry point for comment rules.** `comment_findings` in `tools/doc-lint/src/lib.rs` feeds `lint_source`, `--files` and `--root`, so one call put `code-count` in all three modes. `workflow_findings` gave the per-line dedup to copy, and `markdown::prose_lines` and `blank_inline_code` only had to become `pub(crate)` for the `notes/` half.
- **The fixture targets glob their inputs.** `:fixtures`, `:files_mode_fixtures` and `:markdown_check_test`'s `glob(["testdata/**"])` staged all nine new fixtures with no `BUILD.bazel` edit, and no new test file needed wiring.

## What did not go well

- **All three review notes were the plan's own replacement text.** Plan 1 §3 dictated each rewrite, and the owners applied them as given:
  - `preview_coalescer.rs:452` became "reddens every test in this module but one", which reads as if this test stays green;
  - the `release_profile.rs:4` and `:8` row left a bare "The" before a function name;
  - `notes/orchestration-recommendations.md:142` became "caught those tests", with no antecedent.

  The notes pass cost `test-writer-2` $0.24, `coder-2` $0.35, `technical-writer-2` $0.29, and a second run of both gates on both workers. The architect wrote 68 sentences without reading each in its paragraph. Nothing told the owners to reread the sentence after the swap.

- **The architect emulated the rule before it existed.** `architect-1`, 42% of the cost, wrote four scratch Python scanners to count the 68 sites, the 35 retrospective lines, D4's excluded hits and the `.swift` references, and the coder then counted again with the built rule. The test writer runs before the coder, so the test-side sites had to be listed before the rule existed. [cleanup-6](cleanup-6.md) shows the same pattern with four scanners.
- **"Keep every line count" left five long doc lines.** Under plan 1 D10, `crates/wolf-ffi/tests/preview.rs:17` (138 characters), `treesitter_highlight.rs:39` (144), `crates/wolf-gnome/tests/release_profile.rs:4` and `:8`, and `test-writer-1`'s own `tools/doc-lint/tests/fixtures.rs:347` (131) are past 100. Doc comments are exempt, so no gate fails and review 1 listed them only for the retrospective, but each file's wrap is broken. The constraint protected nothing, because the rows were located by text.
- **The base Regina named was 48 commits behind the task's start.** The mechanics gave `0f92851`, and the plan measured at `47e4806`. `coder-1`'s first cross-check found 70 findings rather than 68, at sites that `cleanup-10`'s split had since moved, and it took an archive of `HEAD` to reconcile. `technical-writer-1` and `reviewer-1` each opened by separating the task's commits.
- **Four `CLAUDE.md` sentences are now false, and no agent may fix them.** Plan 1 §5, `technical-writer-1` and review 1 each list them:
  - line 107's width exemption leaves out the `See <token>` line;
  - line 111, "Nothing checks such a count", is false for the nouns `code-count` names;
  - line 115 names Markdown paths only, but `.swift` paths are now checked for existence;
  - line 117, "every rule through Cargo on Linux", is wrong, because `doc-anchor` runs only in the documentation gate.
- **The rule's tables are only partly tested.** Review 1 §3: `four` to `twelve`, `guards`, `routes`, `exemptions` and `exemption` appear in no fixture finding, so a typo there passes every test. No fixture pins D8's rule that `X.swift.md#anchor` is a `.md` reference. Only the six real `.swift.md` mirror links exercise it, through the gate.
- **`./gates.sh` no longer checks anchors.** This is the trade the task asked for, and review 1 notes it. The repository has no CI, so a change made outside Regina checks anchors only if someone runs plain `doc-lint --root .`, which `build.md` gives as the way to run every rule.

## Recommendations

1. **Have the owner of a dictated rewrite reread its sentence.** In `.claude/skills/regina/agents/architect.md`, next to the sweep paragraph at line 84, say that a plan's replacement text is a suggestion, and that each owner rereads the whole sentence after the swap and fixes what no longer reads. All three of review 1's notes would have been caught by their owners, saving the $0.89 notes pass and the second run of both gates.
2. **Drop "keep every line count" from a sweep located by text, and rewrap the five lines.** The same paragraph of `architect.md` can say that a site matched by its text needs no line count kept. Rewrap `preview.rs:17`, `treesitter_highlight.rs:39`, `release_profile.rs:4` and `:8`, and `fixtures.rs:347` to 100 characters in the next cleanup that touches them.
3. **Test the `code-count` tables entry by entry.** Add a table-driven `#[cfg(test)]` block in `tools/doc-lint/src/count.rs`, or one `lang/rust/code_count.rs` line per entry, so every number word, ordinal and noun yields a finding. Add a `repo/` fixture line linking an `X.swift.md#anchor` that does not exist, so D8's precedence is pinned (review 1 §3).
4. **Ask a person to correct `CLAUDE.md` lines 107, 111, 115 and 117.** These are the four sentences listed above. Until then every agent reads a rule that says counts go unchecked and that Linux runs every rule.
5. **Let a rule list its own sweep.** When a request adds a check and sweeps its findings, split it in two tasks: the first lands the rule with a baseline allowlist the rule itself writes, and the second sweeps that list and deletes it. `architect-1`'s scanners and the coder's second count, and the same scanner cost in [cleanup-6](cleanup-6.md), would then be one run of the rule.
6. **Name the task's own start in the mechanics.** This is recommendation 8 of [cleanup-4](cleanup-4.md), come up again after recommendation 5 of [cleanup-12](cleanup-12.md). Here it cost `coder-1` a 70-against-68 reconciliation and an archive of `HEAD`.
