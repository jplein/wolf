# Retrospective: retro-fixes 7, the markdown checker's line limit at 600

Last verified at commit `1b2f1e0bf65b4188cff0ddfd0c00874f754d7ff7`.

The task lowered `MAX_LINE` in `tools/lint/markdown_check.sh` from 800 to 600, added cases L1 to L4 to `markdown_check_test.sh`, and split the paragraphs at about 250 sites in about 90 files so that the gate passes. It carried [review-1-8](review-1-8.md) recommendation 5, [session-d-4](session-d-4.md) recommendation 2 and [session-d-5](session-d-5.md) recommendation 3.

It ran once through: one plan, no rejection, discrepancy or resumed turn, and both gates passed on their first run on both workers. Review 1 approved with no note to fix, so no notes pass ran and no `check-*-notes` state was reached. The five invocations cost $15.62:

| Invocation           | Cost  | Turns | Minutes |
| -------------------- | ----- | ----- | ------- |
| `architect-1`        | $7.70 | 101   | 21.9    |
| `test-writer-1`      | $1.04 | 25    | 2.2     |
| `coder-1`            | $2.91 | 48    | 9.3     |
| `technical-writer-1` | $1.59 | 27    | 2.3     |
| `reviewer-1`         | $2.38 | 40    | 5.0     |

## What went well

- **`WOLF_MD_MAX_LINE` let every agent measure at 600 before the default moved.** `architect-1` listed the 256 sites in 88 files with `WOLF_MD_MAX_LINE=600 ./tools/lint/markdown_all.sh` on the landed tree (plan 1 summary). `test-writer-1` found exactly its 12 sites the same way before any code changed, so no agent had to edit the checker to see the work.
- **The plan's diffs applied cleanly again.** `tools/plan-diff.sh extract` gave `test-writer-1` and `coder-1` their blocks, and review 1 §1 found the checker, both test scripts and three definitions byte-identical to the plan's result. This is what [retro-fixes-6-2](retro-fixes-6-2.md) recorded too.
- **`tools/lint/regina_sections_check.sh` made 27 copy edits safe.** Seven shared definition paragraphs were split identically in up to six copies each (plan 1 D6), and `regina-sections` was 0 on every gate run. Its test T17 also showed the architect that a new `check paragraph` line needs fixture text, before any agent ran (plan 1 D5, measured).

## What did not go well

- **A paragraph split in a shared definition needs a new check line and a new test case.** The section check keys a paragraph by its opening words, so splitting one leaves its second half unchecked. Plan 1 D5 therefore added two `check paragraph` lines, two fixture paragraphs and cases T18 and T19, a third of the test diff, for a change that altered no word (measured: plan 1 and review 1 §3).
- **macOS counts bytes and Linux counts characters.** This is review 1's first note. BSD awk under Bazel counts bytes, while the Linux dev shell's gawk under `LANG=C.UTF-8` counts characters (plan 1 D4, measured on both workers by `architect-1`). Every check command in plan 1 had to set `LC_ALL=C` by hand, and `tools/lint/README.md` and the checker's own message still say "chars".

  At 600 the margin is tight: a paragraph with a few em dashes can pass Linux and fail macOS. The tests use ASCII fixtures, so nothing pins either unit.

- **`CLAUDE.md` breaks the limit it sets.** This is review 1's second note. Its § Format paragraph at line 134 is 735 bytes (measured again for this report), and no gate sees it. `CLAUDE.md` is out of the checker's scope because it quotes the changelog words the checker bans ([why](../tools-lint-decisions.md#the-markdown-scope)), so every rule is lost with that one. No agent may edit `CLAUDE.md`.
- **Four agents each wrote their own sentence counter.** `CLAUDE.md`'s four-sentence limit has no mechanical check. `architect-1` split every site at ". " to find over-long sentences, `coder-1` wrote a splitter, and `technical-writer-1` and `reviewer-1` each wrote a rough count (measured: their transcripts). Each missed sentences after a bold lead-in or opening in lower case, and the coder found one site by hand that its script had misread (`coder-1`'s report).
- **The ownership table has no row for a sweep that a lint change forces.** The coder rewrote READMEs, decisions files, notes and three other tasks' retrospectives, which the table in `.claude/skills/regina/README.md` gives to the technical writer and to each report's own retrospective. `architect-1` argued the assignment from the `md-link` rows, `flow.yaml` and the precedent of `cleanup-13` (plan 1 D1, D2).

  That this cost a noticeable share of the architect's $7.70 is a guess: the transcript shows about eight calls on it among 101.

- **The Linux gate took 16 minutes for a lint script and Markdown.** The macOS gate steps ran from 22:28:16 to 22:29:15, and the gate's logs closed at 22:45:14 (measured: file times), so the Linux build, clippy, test, package and cage-smoke steps were the wait. No Rust, Swift or build file changed. The Markdown-only skip did not apply, because `markdown_check.sh` is code.

## Recommendations

1. **Make one unit of the line limit.** Set `LC_ALL=C` in `tools/lint/markdown_check.sh` so both workers count bytes, say "bytes" in its message and in `tools/lint/README.md` § What `:markdown` checks, and add an L-case of a multibyte line to `markdown_check_test.sh`. This is review 1's first note. It removes the hand-set `LC_ALL=C` from every check command of plan 1 and the case where Linux passes what macOS fails.
2. **Bring `CLAUDE.md` into the long-line rule.** Run `markdown_check.sh` over `CLAUDE.md` with only the `changelog` rule off, through a flag or a per-file exemption in `markdown_all.sh` and the root `markdown_srcs`, and split its line 134. This is review 1's second note; it needs the user's approval, since no agent writes `CLAUDE.md`.
3. **Let one check entry cover a span of paragraphs.** In `tools/lint/regina_sections_check.sh`, let `check paragraph` compare from its key to the next heading or to an end key, so splitting a paragraph inside a span needs no new check line. In this task it would have saved D5's two check lines, the two fixture paragraphs and T18 and T19.
4. **Add a row for documents that a lint change fails.** In the table under "Who writes which document" in `.claude/skills/regina/README.md`, give the coder, in the change that tightens a rule, the split-only rewrite of every document the tightened rule fails, retrospectives included. It would have settled plan 1 D1 and D2 without the argument from precedent.
5. **Carry [polish-2](polish-2.md) recommendation 3.** It came up again: a change to two `tools/lint/` scripts, their tests and Markdown paid 16 minutes of Linux gate, as it did in [fixes-6](fixes-6.md). Which paths count as building nothing on Linux remains a design call.
6. **Report sentence counts from the checker, without gating.** A `--sentences` mode in `markdown_check.sh` that lists paragraphs over four sentences, bold lead-ins and lower-case starts handled once, would replace the counters four agents wrote here. It ranks last: the counters were cheap, and the saving is a guess.
