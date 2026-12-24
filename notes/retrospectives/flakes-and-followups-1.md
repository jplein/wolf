# Retrospective: retire the Traditional head pin

Last verified at commit `5498d9d08346d2570da902b89ed61e5d71a8283a`.

The task deleted H8 `traditional_head_is_the_pinned_head` from `crates/wolf-core/tests/preview_page.rs`, which pinned Traditional's whole preview head by length and `FNV-1a-64` digest. It added H13 `each_head_carries_the_licence_notices_in_a_comment_before_its_style` for the one property only H8 guarded. It also fixed `themes/default.css`'s opening comment to name `PreviewTheme::Traditional`, and deleted the decisions-note paragraph that cited the pin. The work is commits `a9203cf6` (test writer and coder) and `5498d9d0` (technical writer).

The task went smoothly. There was one plan, one round of each agent and no rework: no rejection, no failed gate, no discrepancy and no resume. Both gates passed on both workers on their first run. The five invocations cost $6.04 in all: `architect-1` $3.52 (66 turns), `test-writer-1` $0.38, `coder-1` $0.60, `technical-writer-1` $0.54 and `reviewer-1` $0.99.

## What went well

- **Per-owner plan diffs held again.** Plan 1 carried a `test-writer`, a `coder` and a `technical-writer` block, which the architect checked with rustfmt, `doc_lint` and prettier in a scratch copy (measured: plan 1's lint section and its transcript). Each owner applied its block with `tools/plan-diff.sh extract … | git apply` and edited nothing else, for 10, 20 and 18 turns. This is the pattern [prep-5](prep-5.md) and [preview-dom-4](preview-dom-4.md) record; keep `tools/plan-diff.sh`.
- **The licence comment is one line of `build_head`, so the falsifiers were cheap.** The licence comment sits on a single line of `crates/wolf-core/src/markdown.rs` that occurs once in the file. Plan 1's C1a and C1b each replaced that line, and `coder-1` took both reds on macOS with `--exact` and checked the file's sha256 after each restore (measured: its report).

## What did not go well

- **A whole-artifact pin cost a task of its own.** [preview-themes-5](preview-themes-5.md) recommendation 2 foresaw this: H8 pinned every byte of three stylesheets, comments included, so any edit to them failed a test whose subject was a rename. The person's commit `ca2146e3` changed `base.css` and so needed this task, which cost $6.04 to retire H8 and to fix a comment that H8 had kept wrong (plan 1 D2 of the preview-themes-5 task). That recommendation came up again, and this task carried it out.
- **Retiring the pin needed an audit that no document holds.** Much of `architect-1`'s $3.52 went on finding what else guards each part of the head: the bulk of its tool calls before its scratch probes read `markdown_render.rs`, `licenses.rs` and `build_head` (measured: its transcript). The resulting map of each part of the head to the test that guards it is in plan 1 only, and does not outlive the run. Nothing in the repository invited the audit beyond the pin itself, so this is no separate recommendation.
- **The pin's failure on the base was taken on trust.** No invocation ran H8 on `ca2146e3`; the plan states it from the instructions, and the test writer's first run was already without H8 (measured: no `preview_page` red in any transcript). It cost nothing here, but the claim was never measured.
- **Review 1 left no notes for the retrospective, so no notes pass ran.** The reviewer's sender was `gate-documentation`, and `check-implementation-notes`, `check-implementation-notes-last` and `check-documentation-notes` did not appear in the run.

## Recommendations

1. **Prove a refactor byte-identical in the plan, not in a committed test.** Add a sentence under `## Conventions` in `crates/wolf-core/tests/README.md`: a test asserts a rule by name and never pins a whole generated artifact by length or digest. A one-time equivalence proof belongs in the plan's measurements, as preview-themes-5's M1 was. H8's pin is what cost this $6.04 task.
