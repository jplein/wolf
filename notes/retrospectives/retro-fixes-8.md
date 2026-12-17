# Retrospective: retro-fixes 8, `plan-diff.sh replace` and the agent-definition fixes

Last verified at commit `3e5efda7238da14c53d094466ea2f594d4810377`.

The task carried [preview-dom-4](preview-dom-4.md) recommendations 2 and 3, [preview-dom-5](preview-dom-5.md) recommendation 5 and [retro-agents-2](retro-agents-2.md) recommendations 1 to 3. It added `tools/plan-diff.sh replace FILE OLD NEW` with cases T9 to T11 in `tools/lint/plan_diff_test.sh`. It rewrote rules in five of regina's definitions and three `/orchestrate` mirrors, and extended `drain_until_command`'s doc comment in `crates/wolf-core/tests/commands.rs`.

It ran once through: one plan, no rejection, discrepancy or resumed turn, and both gates passed on their first run on both workers. Review 1 approved with two notes for the retrospective and none to fix, so no notes pass ran and no `check-*-notes` state was reached. The five invocations cost $11.19:

| Invocation           | Cost  | Turns | Minutes |
| -------------------- | ----- | ----- | ------- |
| `architect-1`        | $6.56 | 71    | 17.3    |
| `test-writer-1`      | $0.55 | 12    | 0.9     |
| `coder-1`            | $1.06 | 23    | 3.9     |
| `technical-writer-1` | $0.87 | 21    | 1.4     |
| `reviewer-1`         | $2.16 | 35    | 4.6     |

## What went well

- **The new replacer worked from its first draft.** `architect-1` wrote `replace` into its scratch tree first, then made the plan's other edits with it: 25 replacements in 12 commands, none refused or failed (measured: its transcript). [retro-agents-2](retro-agents-2.md) recorded ad hoc `perl` replacers that failed first, and none was written for an edit here.
- **The plan's diffs applied cleanly again.** `tools/plan-diff.sh extract` gave each of the three owners its block, and review 1 §1 found every owner's change line for line equal to its block. [retro-fixes-7](retro-fixes-7.md) recorded the same.
- **A fast, uncached shell test made the twelve reds cheap.** `//tools/lint:plan_diff_test` is tagged `external` and passes in about a second, so `coder-1` ran R1 to R12, each with a checksum before and after its restore and a green re-run, in 3.9 minutes (measured: its transcript, `red_exit=3` and `green_exit=0` twelve times each).
- **`tools/nvim-probe.sh` settled item 6's premise in two calls.** Plan 1 probe P1 showed that a typed prefix runs the longer user command, that an ambiguous prefix fails with `E464` and that a longer name fails with `E492`, so the doc comment rests on a measurement (measured: `architect-1`'s transcript).
- **`tools/lint/regina_sections_check.sh` held the shared paragraphs.** The paragraph `architect.md` shares with `reviewer.md` and the count paragraph shared by the two technical-writer definitions changed in both copies, and `regina-sections` was 0 on both workers.

## What did not go well

- **Carrying rules to the `/orchestrate` mirrors took a ten-row survey.** Nothing ties `.claude/agents/coder.md` or `.claude/agents/architect.md` to its regina definition, so `architect-1` read task 226's commit `c90c1daf` in three diff views and every mirror whole, then argued each rule's fate in plan 1 §3.3. Three rules were carried and seven left out. What share of the architect's $6.56 this took is a guess; the item exists only because task 226 changed the definitions without their mirrors, which [retro-agents-2](retro-agents-2.md) recommendation 2 already named.
- **Item 5 of the instructions was read two ways.** It said the carried rules cover "at least" the empty-red, typed-command-name, count and `rm` rules. Plan 1 left the `rm` rule out, since no mirror has a Git rule, and put the count rule in the technical-writer pair, since the mirror architect has no count rule. Review 1 §1 accepted both under the instruction's leave-out clause, so it cost no rework, but a task-file author reading the "at least" list would expect all four carried as named.
- **The base-run order is decided for Linux only.** This is review 1's first note. Plan 1 D1 had the test writer reverse a named hunk inside a base run's `regina on linux` command (`test-writer.md` and `architect.md`). How a macOS base run undoes a hunk, and in what form a plan hands the hunk over, are left open, so the next plan to need a base run must design both.
- **`replace` with an empty `NEW` is not pinned.** This is review 1's second note. Deletion is how the architect would remove text, and only plan 1 probe P2 measured it, once.
- **No gate runs `plan-diff.sh` under `/bin/bash` 3.2.** `tools/README.md` says the script runs there, but `//tools/lint:plan_diff_test` inherits the dev shell's `PATH` and bash 5 (review 1 §3, and the target in `tools/lint/BUILD.bazel`). Only `architect-1`'s scratch runs tried 3.2. This is [polish-2](polish-2.md) recommendation 1, come up again with a new function that depends on bash parameter expansion.
- **The Linux gate took about 15 minutes; macOS took 48 seconds.** The macOS steps ran from 23:19:13 to 23:20:01, and the Linux log closed at 23:35 (measured: file times). The task's code was two shell scripts and one doc comment. This is [polish-2](polish-2.md) recommendation 3, come up again.

## Recommendations

1. **Decide how a base run reverses a hunk on either worker.** In `.claude/skills/regina/agents/architect.md` and `test-writer.md`, say in what form a plan gives the hunk to reverse, such as its own fenced diff for `git apply -R`, and how a macOS base run applies it. This is review 1's first note, and needs a design call before a plan relies on it.
2. **Pin `replace` with an empty `NEW`.** Add a T9 case to `tools/lint/plan_diff_test.sh` whose `NEW` holds only a newline and whose expected file lacks `OLD`'s text. This is review 1's second note; it turns P2's one measurement into a gate.
3. **Carry [polish-2](polish-2.md) recommendation 1.** It came up again: a second `sh_test` for `plan_diff_test.sh` with a system `PATH` would gate the 3.2 claim that `tools/README.md` makes and that only `architect-1` measured here.
4. **Carry [retro-agents-2](retro-agents-2.md) recommendation 2's second half.** It came up again: a task file that changes a regina definition should name the `/orchestrate` mirror to change with it. Here that would have spared plan 1 §3.3's survey of a past task's rules, the largest research item of the costliest invocation.
5. **Write a task file's must-carry list as one.** When a task file lists what a step must cover, it should say which items may still be left out. Item 5's "at least" list sat beside a leave-out clause, and plan 1 left out one listed rule and moved another.
6. **Carry [polish-2](polish-2.md) recommendation 3.** It came up again: about 15 minutes of Linux gate for two shell scripts and a doc comment.
