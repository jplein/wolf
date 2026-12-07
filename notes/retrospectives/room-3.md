# Retrospective: pin `guard_rule`'s `Some(self)` check and literal handling with fixtures

Last verified at commit `eedb2dc2bd546112c3b0d2a346b840182cffe09b`.

The task added five fixtures to `crates/wolf-ffi/tests/guard_rule.rs` and made its `closing_paren` skip `'…'` char literals, carrying [fixes-3-2](fixes-3-2.md) recommendations 2 and 3. The whole change is that one test file, 154 lines in and 3 out, and no document changed.

The task ran straight through: architect, test writer, coder, both gates on both workers, technical writer and reviewer, each once, with no rejection, no failed gate, no discrepancy and no resume (measured: the prompt headers). The five invocations cost $6.27: `architect-1` $3.15 (46 turns, 10.5 minutes), `test-writer-1` $0.65, `coder-1` $0.73, `technical-writer-1` $0.51 and `reviewer-1` $1.23 (measured: each transcript's `result` record). Review 1 approved with no notes, so no notes pass ran.

## What went well

- **The plan's diff was applied byte for byte, again.** Plan 1 §9 carried the whole change as one diff checked with `git apply --check` at the landed commit. `test-writer-1` applied it with the plan's `awk` line for $0.65, and review 1 §1 found the committed file `cmp`-identical to the patched landed file. No system prompt of this task names the hand-off (measured: `grep` of `architect-1`'s system prompt), so this is [room-2](room-2.md) recommendation 4 come up again, with a second task as evidence.
- **A test file with no crate dependency let the architect run the draft.** `guard_rule.rs` reads source text and needs only `tempfile` and `wolf_test_support`, so `architect-1` compiled the patched copy with the pinned stable `rustc` over a small stub of those two and ran all 12 tests and each of G8 to G12 before writing the plan (measured: its Bash calls 23 to 34). Every red then landed where plan 1 §4 said, G10's second red included (measured: `coder-1`'s report and review 1 §4).
- **The falsifiers were one-line `perl` edits the plan wrote out.** Plan 1 §6 gave each as a `\Q…\E` match on a fragment without quotes, and `coder-1`'s report says the quoting worked as written. Its five Linux runs each showed a one-line `git diff --stat`, and a sixth, unedited run showed 12 passed.
- **The documentation sweep needed no edit.** `crates/wolf-ffi/tests/README.md` names `guard_rule.rs` only as a guard of the rule and links `crates/wolf-ffi/src/README.md` for what it checks, so a test-only refinement of the scan touched no Markdown. Plan 1 §5 and `technical-writer-1` both confirmed it.

## What did not go well

- **`architect-1` resolved `rustfmt` and `rustc` by hand from the Bazel output base.** Its Bash calls 12 to 14 found `rustfmt`, then the stable `rustc` and `clippy-driver`, under the external repositories (measured: its transcript). `room-2` lets `rustfmt_files.sh --check` take an outside file, but this task ran on the starting checkout's `architect.md`, which said it refuses one. No document or definition gives the stable `rustc` path for a standalone compile (measured: `git grep` of the Markdown and `.claude/`).
- **The falsifiers were run twice, and the documents were checked twice.** `architect-1` measured G8 to G12 on its stub-compiled macOS copy, and `coder-1` ran them again on Linux because its definition asks for reds from the workspace's own toolchain, for most of its $0.73. Likewise plan 1 §5 and `technical-writer-1` ($0.51) made the same sweep of the same three documents. Both are by design of the flow and caught nothing here; whether they are worth keeping for a test-only change is a guess, so this report recommends nothing for them.
- **The implementation gate took about 12 of the task's 32 minutes for one test file.** `coder-1`'s output is at 14:39 and the gate logs at 14:51 (measured: file times), and the Linux log shows `package`, `package-layout` and `package-smokes` ran. This is the cost [room-2](room-2.md) recommendation 2 names for Markdown-only changes; a test-file-only change still needs `build` and `test`, so nothing in that recommendation would have saved it.

## Recommendations

1. **Carry [room-2](room-2.md) recommendation 4, which came up again.** Write the diff hand-off into `.claude/skills/regina/agents/architect.md` and the owners' definitions. Here `architect-1` chose it unprompted for a second task in a row, and `test-writer-1` applied it with no departure, so the definition would make a cheap step dependable rather than an architect's habit.
