# Retrospective: three task-file rules in the regina skill

Last verified at commit `6a1c29fe774cfbf26d517acae08dbb909ca50e0c`.

The task added three rules to `## The task files` in `.claude/skills/regina/SKILL.md`: find every spec a behavior change contradicts, mark a review-note finding the task closes, and carry a recommendation into the body of the task it names. It ran straight through: `architect-1`, `coder-1` in `6a1c29f`, `technical-writer-1` with no file changed, and `reviewer-1`, who approved with no note to fix. There was no round trip, so nothing below is rework.

The four invocations cost $2.71 in all, by their `result` records: `architect-1` $1.27 in 26 turns, `reviewer-1` $0.76 in 19 turns, `coder-1` $0.40 in 14 turns and 10.5 minutes, and `technical-writer-1` $0.28 in 7 turns. Both gates passed first time on both workers.

## What went well

- **Whole-line replacements checked in advance kept the coder's and the reviewer's work mechanical.** Plan 1 §3 quoted each of the three bullets whole, named its anchor by its opening words, and recorded that a scratch copy passed prettier and `markdown_check.sh`. `coder-1` applied all three in one scripted call, and `reviewer-1` compared them with one `git diff --word-diff` (measured in their transcripts). This is the pattern [harness-2-3](harness-2-3.md) also credits.
- **The gates covered the file that changed.** `tools/lint/prettier_claude.sh` and the markdown checker's `.claude/` scope ran in both gates on both workers, and doc-lint's `md-link` checked the new link to `notes/recommendations-2026-11-27.md`. Review 1 §7 relied on them rather than on its own checks. Before [regina-cleanup-4](regina-cleanup-4.md), [retro-fixes-6](retro-fixes-6.md) found the same kind of change passing gates that read none of it.

## What did not go well

- **`coder-1` ran the whole Linux gate on a Markdown-only change.** "Done means" said "`./gates.sh` exits 0 on both workers", as `SKILL.md` prescribes, and plan 1 §6 step 2 repeated it. `coder-1` ran the Linux gate beside the macOS one, about 9.5 of its 10.5 minutes (measured from transcript timestamps), and Regina's gate then ran both workers again. Its definition already says a change building nothing on Linux runs no Linux `./gates.sh`, so the cause is a guess: "both workers" read as an order to the coder.
- **The landed rule mixes two forms of status line in one note.** Edit C has the writer name the closing task as `review-2 task 16`, with no link and no commit, because the task's retrospective does not exist when the writer runs. Most of the note's existing lines link the retrospective and give a commit, so `notes/recommendations-2026-11-27.md` will hold both forms (review 1's note for the retrospective; `coder-1`'s report raises it too). No agent of a task can add the link later, since the retrospective agent writes only `notes/retrospectives/*.md`.
- **The technical writer ran with nothing to write, and ran the documentation gate anyway.** Plan 1 §5 said the writer would change no file. `technical-writer-1` still ran the gate's macOS line, just before Regina ran the same gate on both workers ($0.28). This is [cleanup-12](cleanup-12.md) recommendation 5 and [regina-cleanup-1](regina-cleanup-1.md) recommendation 3, come up again outside a notes pass.

## Recommendations

1. **Say who the "both workers" of "Done means" binds.** In the "End with what done means" bullet of `.claude/skills/regina/SKILL.md`, add that Regina's gate checks the second worker, and in `agents/architect.md`'s implementation order say that a plan names `regina on linux` only when the change reaches code built on Linux. This is [gnome-tabs-preview-4](gnome-tabs-preview-4.md) recommendation 3, come up again; here it would have saved `coder-1` about five minutes of Linux gate that Regina reran.
2. **Decide one form for a status line of a review note.** Either let `notes/recommendations-2026-11-27.md` use the linkless `review-2 task 16` form throughout, since a task's label already names its retrospective, or have a later documentation task backfill links and commits. This is review 1's note for the retrospective and needs a person's decision; until then, each task that follows Edit C adds a line in the second form.
3. **Skip the technical writer when the plan gives it nothing.** A plan whose documentation section is empty could hand off past `technical-writer`, or the writer's definition could exempt an empty pass from the gate it runs before `passed`. This adds the main writer pass to [cleanup-12](cleanup-12.md) recommendation 5, and would have saved `technical-writer-1` and one documentation gate run on each worker.
