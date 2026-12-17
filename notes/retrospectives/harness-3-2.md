# Retrospective: hold shared paragraphs and take a root in the sections check

Last verified at commit `825ebda73888a71b7517d1845f17ff4c86c55cdf`.

The task taught `tools/lint/regina_sections_check.sh` to compare paragraphs across a pair where one copy lies under `.claude/agents/`, added `check paragraph` lines for "Before you read a plan,", the technical writers' count ban and eight reviewer bullets, and gave the script an optional `[ROOT]`. It took one round trip: `coder-1` disputed the test, and plan 2 fixed one line of it. The run cost $8.21 over eight invocations, `reviewer-1` approved with no notes to fix, and both gates passed on both workers at their first run.

## What went well

- **The full script text in the plan made the coder's step mechanical again.** `architect-1` wrote the whole script into plan 1 §3 after running it in a scratch copy on both workers, with and without mutations. `coder-1` wrote it byte for byte, `architect-2` and `reviewer-1` confirmed it with `cmp`, and no later invocation touched it. This is the pattern [cleanup-17](cleanup-17.md) and [harness-3-1](harness-3-1.md) praise; keep it.
- **The existing test's helpers made six new cases cheap.** `fresh`, `edit`, `run` and `expect_fail` in `tools/lint/regina_sections_check_test.sh` let `test-writer-1` add T10 to T15 and two `.claude/agents/` fixtures for $0.86 in 133 s, extending `edit` and `run` rather than writing new helpers. Its `reviewer_bullets INDENT` helper writes both reviewer fixtures from one list, which `reviewer-1` singled out as keeping the copies from drifting.
- **The falsifier table settled the review.** Plan 1 §4 named one disabling edit per case, C1a to C15, and `coder-2` took each red against the committed test. `reviewer-1` matched the reds in the transcript and found no gap, for $1.19.

## What did not go well

- **A fixture helper broke on a pattern that starts with `-`, and nobody ran the case before the coder.** `edit` ran `grep -qxF "${old}" "${file}"`, and T12's line to replace, `- Mocks where a real Neovim would work. Mocks.`, reads as options to both BSD and GNU `grep`, so `edit` aborted the test with its `FAIL: fixture:` line before T12 to T15 ran on any script. This was measured by `coder-1` on both workers and by `architect-2` in a scratch file (plan 2 §1).

  Plan 1 §6 told the test writer "Do not run it", which is what the architect definition's implementation-order rule asks: a test writer runs a test only on the base code, and only when the plan expects it to pass there. `test-writer-1` ran T1 to T9 with T10 to T15 cut out, as told, so the abort first showed in `coder-1`'s base run.

- **The round trip cost $1.77 and about five minutes, and redid the reds.** `architect-2` ($0.69, 87 s), `test-writer-2` ($0.27, 19 s) and `coder-2` ($0.81, 197 s) were spent on a one-line fix, `grep -qxF -- "${old}"`. `coder-1` had already taken all eight falsifier reds against a patched scratch copy of the test, and plan 2 §4 had `coder-2` take them again against the committed one, so that part of `coder-1`'s $1.00 was spent twice.
- **The task instructions named a document that does not describe the check.** They pointed at `tools/lint/README.md` "where the sections check is described", but it does not mention it; the description is in `.claude/skills/regina/README.md` under `## Agents`. `architect-1` measured this with `git grep` (plan 1 §5) and planned the README edit instead, so it cost one search and no rework.
- **No notes pass ran.** Review 1 lists no note to fix, so neither `check-implementation-notes` nor `check-documentation-notes` ran, and the retrospective follows the reviewer directly.

## Recommendations

1. **Let the test writer run a reworked shell test once on the base code, red cases included, to tell a fixture error from a red.** In `.claude/skills/regina/agents/architect.md`, the implementation-order rule, and the matching run rule in `.claude/skills/regina/agents/test-writer.md`, allow one base run of a test whose cases mutate a fixture before they assert, reading only whether any case aborts in its fixture.

   One `/bin/bash tools/lint/regina_sections_check_test.sh` on the landed script would have printed `FAIL: fixture:` from T12, and saved the $1.77 round trip and `coder-1`'s first set of reds. This is a narrower form of [regina-land-linux-titlebar](regina-land-linux-titlebar.md) recommendation 2, which came up again.

2. **Say "section or paragraph" where the sections check is summed up.** Review 1 notes that the sentence beginning "`regina-sections` runs" in `notes/gates.sh.md` and the script's closing line `every copy of each shared section matches` both still say only "section". Widen the note's sentence, or cut it to a link to `.claude/skills/regina/README.md#agents`, the next time that note is verified, and reword the closing line; `gates.sh` reads only the exit status.
3. **Check a premise about where a document lives before writing it into task instructions.** For whoever writes the task files: the `tools/lint/README.md` premise above was false, and a `git grep -n -i sections tools/lint/README.md` would have shown it.
