# Retrospective: what the page says is under a point, and what core does with a click there (in-place-rest r16)

Last verified at commit `e662bf2e02cefa067789e688f5b76a168b4a04d6`.

The task added `hit(x, y)` to `ACTIVE_RANGE_SCRIPT`, `InputEvent::PageMouse` with its gesture in the pump, `_G.wolf_page_click` in `runtime/nvim/init.lua`, and the retarget a click makes in `present()`. It cost $52.24 over eight invocations, with one round trip, a coder rejection of one falsifier, and a notes pass of one invocation. Every gate run passed on its first try on both workers: `implementation-1`, `documentation-1` and `implementation-2`.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $22.08 | 177   | 48      |
| `test-writer-1`      | $4.72  | 58    | 13      |
| `coder-1` (rejected) | $9.02  | 103   | 36      |
| `architect-2`        | $4.94  | 59    | 13      |
| `coder-2`            | $0.81  | 20    | 8       |
| `technical-writer-1` | $3.59  | 56    | 7       |
| `reviewer-1`         | $6.63  | 78    | 10      |
| `coder-3` (notes)    | $0.46  | 18    | 6       |

## What went well

- **The code was written once.** `coder-1` built all of plan 1 §5 and left it in the workspace when it rejected, and plan 2 changed no file under `crates/*/src`, `runtime/`, `specs/` or the tests (plan 2 §5). `coder-2` changed nothing and cost $0.81 (measured: its output document lists no file). `tools/plan-diff.sh extract` applied each diff at exit 0 (`test-writer-1`, `coder-1` and `technical-writer-1` reports).
- **Checksums let 33 reds stand without a rerun.** `coder-1`'s report lists `shasum -a 256` of each falsified file after its last restore. `coder-2` compared them before relying on the reds, as plan 2 §7 step 1 asked, and reran only HP5a. Review 1 §4 accepted the reds on that record.
- **The web-view probe settled the dispute in one loop on both engines.** Plan 2's M10 ran `tools/webview-probe.sh` over `click.markdown` at three `--size` and `--root-style` pairs on each engine, and every line fit one reading of the margin shift. Its command went verbatim into `notes/edit-in-place-measurements-clicks.md`, as [in-place-rest-7](in-place-rest-7.md) found of the probe.
- **The active-range checker's failure lines named what to read.** AG1's red under HP5a read "step 7 (hit left Kilo): hit() answers the offset 13 at (130, 272), wants one at the start of the needle's 0..4", tagged `specs/edit-in-place-page.md#what-is-under-a-point` (`coder-1`'s report). AM1 prints its viewport's height and its column's left edge on every run.
- **The earlier room tasks left room in the specs and READMEs.** `specs/architecture.md` ended at 47,117 bytes and `crates/wolf-core/tests/README.md` at 13,308, and none of the three documents the request says have no room was touched (review 1 §5).

## What did not go well

**Round trip 1: HP5a was predicted from the probe's layout, not AM1's (measured).** Plan 1 predicted that removing `hit()`'s margin clamp trips AM1 at `hit left Kilo`, from M7, which ran the probe at its default `--size 800x600` with the root capped at 600 px. AM1 lays the page out 960 px wide with its root at 55..905, and there WKWebView answers the line's start with or without the clamp (`coder-1`'s sweep). The same edit went red under AG1, whose root starts at 260.

- The round trip added `architect-2` and `coder-2`, $5.75, besides `coder-1`'s scratch checker lines and sweep inside its own $9.02.
- Nothing in the tree gave AM1's width or root before plan 2, and `tools/webview-probe.sh`'s default page matches neither harness (`tools/README.md`, "`800x600` unless given"). AM1 prints its height and its column's left edge but not its width or root, so `coder-1` read those with a scratch line that failed `Rule::Hit`.
- This is [in-place-rest-11](in-place-rest-11.md) recommendation 1, writing each harness's viewport down, come up again, for the width this time. This task's rider carried only the heights, 600 and 681 px. Plan 2 then recorded both harnesses' pages under "The harnesses' pages" in the new part note, and the tests README links it.
- It is also unmeasured falsifier predictions again, as in [in-place-rest-21](in-place-rest-21.md) recommendation 4: M7 measured the caret, not the falsifier in the harness that was to judge it.

**Plan 1's measurement section would have overfilled its note (measured by arithmetic).** Plan 1 §8 had the technical writer add M1 to M7 under `## Clicks` in `notes/edit-in-place-measurements.md`, then 40,948 bytes. Plan 1 §8 read the plan note's size, 34,526, and not this one's. The part note that took that content and M10 is 14,407 bytes, and plan 2 §1 split it out because the two together would pass 50,000. It cost nothing here, since plan 2 was written anyway; alone, the documentation gate would have refused `technical-writer-1`'s turn (a guess).

**The plan was the largest cost again.** The architect was 52% of the task, and `architect-1` alone 42%, for an 87,714-byte plan. `coder-1` wrote that the checker's spec of points, premises and rules "is spread over three paragraphs of §5.2" and that writing it took most of its time. [in-place-rest-7](in-place-rest-7.md) and [in-place-rest-21](in-place-rest-21.md) give the earlier shares, so nothing new is recommended.

**The falsifier driver was hand-written again (measured: `coder-1`'s report).** `coder-1` ran its 34 falsifiers "through a driver script" of its own that checksummed, edited, ran and restored each file. That is [in-place-rest-3](in-place-rest-3.md) recommendation 5, the shared falsifier driver, come up again, as [in-place-rest-21](in-place-rest-21.md) found.

**The notes pass ($0.46, `coder-3`).** Review 1's two notes to fix were the coder's, and none was the test writer's or the technical writer's, at $0 each. Both were doc comments that list the members of `DriverRole::DriverOnly` by name, `DriverOnly`'s own in `crates/wolf-core/src/session/protocol.rs` and `admit`'s in `crates/wolf-core/src/session/server.rs`, which `PageView` joining made false. Plan 1 §5.4 swept lists of typing events but not that list, and `coder-3` found a third copy, `hold_size`'s in `crates/wolf-core/src/session/client.rs`, still true (its report).

`check-implementation-notes-last` did not skip, since `coder-3` changed two files, and `implementation-2` passed on both workers. `check-implementation-notes` and `check-documentation-notes` did not run, since no note was the technical writer's.

**Review 1's notes for the retrospective,** none fixed in this task:

- Note 1: `hit()` walks every unit tag and builds a `Range` for each form on every call, and r17 and r18 will call it on each press, drag and release. Its cost per call is unmeasured.
- Note 2: the branch of `hit()` that answers the last position of the unit before, for a caret after every unit's form, is reached by no fixture step, and the plan did not list it as an accepted gap. That misses the rider from [in-place-rest-6](in-place-rest-6.md) that a gap the tests accept is recorded.
- Note 3: the task did not name `specs/init-lua-contract.md`, though its step adds a `_G.wolf_*` helper the contract owns; plan 1 D13 inferred the heading from `notes/edit-in-place-plan.md`.
- Note 4: the macOS suite has no "what is still unproven" note, so the clamp's accepted macOS gap lives only in `notes/edit-in-place-measurements-clicks.md`.

## Recommendations

1. **Let the probe lay a page out as each harness does.** Give `tools/webview-probe.sh` a `--harness macos` and `--harness gnome` that set M10's `--size` and `--root-style` for AM1 and AG1, read from the constants the harnesses use, and list both in `tools/README.md`. A plan that measured M7 under each would have seen HP5a stay green under AM1 and saved round trip 1's $5.75. This carries [in-place-rest-11](in-place-rest-11.md) recommendation 1 from a note into the tool, so no rider has to repeat it.
2. **Measure a falsifier in the harness that judges it.** [in-place-rest-21](in-place-rest-21.md) recommendation 4 and [in-place-rest-3](in-place-rest-3.md) recommendation 5 came up again. Here the prediction rested on a measurement in another layout, and `coder-1` wrote its own driver for 34 edits.
3. **Name `DriverOnly`'s members in one doc.** Have `admit`'s doc in `crates/wolf-core/src/session/server.rs` and `hold_size`'s in `crates/wolf-core/src/session/client.rs` link `DriverRole::DriverOnly` instead of listing "a size or the appearance". It would have saved review 1's two notes, `coder-3`'s $0.46 and the `implementation-2` run on both workers.
4. **For whoever writes r17 and r18: measure `hit()` first (review 1, note 1).** Time a call over `scrolling.markdown` with `tools/webview-probe.sh` on both engines before a front-end forwards drags, and decide from it whether a front-end asks for drags only while a gesture pressed on a cell.
5. **Record the unreached branch, and give the macOS suite a place for its gaps (review 1, notes 2 and 4).** Add `hit()`'s "last position of the unit before" branch to `notes/crates/wolf-gnome/tests/what-is-still-unproven-preview.md`. Add a "what is still unproven" note beside `crates/wolf-macos/Tests/WolfMacOSTests/README.md`, so the clamp's macOS gap has the home the request's gap rule assumes.
6. **For whoever writes task files: name `specs/init-lua-contract.md` (review 1, note 3).** A task whose step adds a `_G.wolf_*` helper names that spec and the heading it gains, so the architect need not infer it from the plan note.
7. **Read the size of every note a plan adds to.** In `.claude/skills/regina/agents/architect.md`, item 5 of "Plan contents", the Documentation section, say that a plan's Documentation section gives each target note's size before and after. Plan 1 §8 gave the plan note's and not the measurements note's, which its own addition would have taken past 50,000 bytes.
