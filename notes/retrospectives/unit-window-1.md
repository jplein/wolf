# Retrospective: unit-window w01, the edit-in-place plan brought into line with the unit-window decisions

Last verified at commit `66390b5924013b719fa33cab6c27d8cfbd8260cf`.

The task changed `notes/edit-in-place-plan.md` only: four decisions, a Presentation section and a Which window section from a prototype and a probe outside the repository, a `winheight()` correction, and spec restatements cut to links. There was no rejection, discrepancy, resume or failed gate. Plan 1 handed off `documentation-only`, every gate passed on both workers on its first run, and review 1 approved with two minor notes, which `technical-writer-2` fixed.

| Invocation           | Cost  | Turns | Minutes |
| -------------------- | ----- | ----- | ------- |
| `architect-1`        | $4.28 | 57    | 12.4    |
| `technical-writer-1` | $1.12 | 27    | 1.6     |
| `reviewer-1`         | $1.87 | 30    | 4.1     |
| `technical-writer-2` | $0.34 | 11    | 1.0     |

The total is $7.61, of which the architect is 56%.

## What went well

- **The architect's draft reached the tree as a patch, unchanged.** `architect-1` drafted the file in a scratch copy of the checkout, linted it there, and cut the diff into plan 1 with `tools/plan-diff.sh cut`. `technical-writer-1` applied it with `tools/plan-diff.sh extract` and `git apply` on its first try, and review 1 §1 found the result identical but for the `Last verified` line (measured: both transcripts). This is [pre-session-9](pre-session-9.md) recommendation 1 at work on a `documentation-only` plan; keep `tools/plan-diff.sh`.
- **"Done means" named the documentation gate.** The instructions asked for the documentation gate on both workers, which is what the `documentation-only` route runs after the edit, so review 1 §7 did not have to argue which gate counts. That is [cleanup-15](cleanup-15.md) recommendation 5 carried.
- **The implementation gate cost nothing.** It ran on the landed commit before any edit, and `markdown_only.sh` found every changed path to be Markdown, so build, test and the `WolfRelease` build were skipped on both workers (the `implementation-1` logs).
- **Cutting restatements to links freed room.** The instructions allowed a section that restates a spec to become a link; the plan cut "The pane", "Tagging the page" and "Page rules" that way, and the file grew only from 35,056 to 38,475 bytes with two new sections. Review 1 §1 checked each link target held what was cut, and found that one cut restatement, the link-follow sentence, had been incomplete against Preview trust §4, which is the cost of a restatement that the link removes.

## What did not go well

- **Review 1's two notes came from a list that restates the design.** The plan's "Specs and docs to change" gives each spec a reason, and the architect's rewrite of it dropped two reasons the design sections state plainly: decision 5's change for a scroll inside a tall range, and the slot's height in the preview output section. The list repeats in one line per spec what "Scrolling" and "Height and width" say in full, so it can fall behind them silently; that this caused the gap is a guess. The notes pass cost `technical-writer-2` $0.34 and a second documentation gate run, `documentation-2`.
- **The probe's host is asserted by a sentence that predates it.** The "Measurements" intro says "The host was a shared Linux container" of every subsection under it, and the new "Three candidate windows" subsection went under it, though the instructions name no host for the probe. Review 1 §2 could not verify the claim and left it as its note for the retrospective. Nothing in the repository could have settled it; the cause is a one-sentence intro that covers whatever is added below it (measured: review 1 §2 and the plan's line under "Measurements").
- **Three agents checked the same code facts.** `architect-1`, `technical-writer-1` and `reviewer-1` each grepped `runtime/nvim/init.lua` for the `wolf_markdown_cursor` notification, read `preview_swap_script` in `crates/wolf-gnome/src/pane_view/preview.rs` and found `__wolfUpdate` (measured: the three transcripts). The writer's pass is the whole-file re-check `CLAUDE.md` requires before a `Last verified` bump, about 12 of its 20 shell calls; its share of $1.12 is a guess. This is the finding of [open-items-2](open-items-2.md) and [prep-5](prep-5.md), come up again.

The notes pass, owner by owner: the test writer and the coder had no note and did not run, so `check-implementation-notes` and `check-implementation-notes-last` skipped their gates, and `technical-writer-2`'s turn names `reviewer` as its sender with `reason: passed`. The technical writer fixed both of its notes for $0.34, and `check-documentation-notes` ran the documentation gate, which passed on both workers. `technical-writer-2` rightly left the `Last verified` line alone, since it re-checked one bullet and not the file.

## Recommendations

1. **Let "Specs and docs to change" name sections, not restate reasons.** In `notes/edit-in-place-plan.md`, have each item name the spec section and link the plan section that states the change, such as decision 5 with a link to `#scrolling`, in place of a one-line summary of it. Both of review 1's notes were reasons that the summary dropped and the linked section holds; with links, `md-anchor` keeps the list true and a rewrite cannot drop a reason.
2. **Give "Three candidate windows" its own setup line.** In the same file, have the subsection say where the probe ran, or that its host is unrecorded, and narrow the "Measurements" intro's host sentence to the measurements it was written for. This is review 1's note for the retrospective; the person who ran the probe is the one who can name the host.
3. **Carry [pre-session-18](pre-session-18.md) recommendation 4 into this plan.** "What exists" in `notes/edit-in-place-plan.md` states code facts, the notification's arguments and each front-end's swap, that every re-check finds again by grep. Where a spec or a decisions file holds one, link it, so that the next re-check of the file proves a link and not a grep, which is what this task's three passes over the same facts would have saved.
