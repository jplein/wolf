# Retrospective: unit-window w05, a frame names its body

Last verified at commit `dbbb4a49e8062c3ec9859aed2ae40ff58f219ec6`.

The task gave `InPlaceFrame` a `body_version`, held the bodies frames name in `Snapshot.in_place_bodies`, and added the readers `in_place_body` and `in_place_frame`. A take crosses the session as `Published::UnitTable`, and `PROTOCOL_VERSION` went to 17. It took two plans: `coder-1` rejected plan 1 over one test line. Review 1 approved with one note to fix, which `test-writer-3` fixed in the notes pass.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $11.63 | 109   | 28.8    |
| `test-writer-1`      | $5.60  | 72    | 13.0    |
| `coder-1`            | $2.87  | 52    | 12.0    |
| `architect-2`        | $1.46  | 24    | 2.1     |
| `test-writer-2`      | $0.30  | 9     | 0.5     |
| `coder-2`            | $0.71  | 25    | 6.3     |
| `technical-writer-1` | $1.81  | 44    | 3.2     |
| `reviewer-1`         | $3.74  | 53    | 6.8     |
| `test-writer-3`      | $0.30  | 7     | 0.3     |

The total is $28.42 over about 91 minutes of wall clock. Every gate run passed on both workers at its first try: implementation 1 and 2, and documentation 1.

## What went well

- **The plan's diffs applied as written.** `coder-1` applied plan 1's spec diff with `tools/plan-diff.sh extract … coder | git apply`, and review 1 §1 matched the code to plan 1 §3 item by item. [unit-window-4](unit-window-4.md) credits the same tool.
- **The shared test seams gave the late table its shape.** B2 makes a table arrive late with `DEFER` in `crates/wolf-core/tests/edit_in_place_bodies.rs`, built like `HOLD` in `crates/wolf-core/tests/common/mod.rs`, which w04 moved there. Review 1 §3 found no wait that sleeps on a guess.
- **One shared comparison covered the replica.** `test-writer-1` added one line to `snapshot_differences` in `common/mod.rs`, and the through-server twins B11 to B16 and B6's digest check compared `in_place_bodies` with no helper of their own (review 1 §2).
- **Wiring was one stanza.** `edit_in_place_bodies` is a `wolf_nvim_test` in `crates/wolf-core/BUILD.bazel`, and the macOS gate log lists it as passed (review 1 §3).

## What did not go well

**`coder-1` rejected plan 1 over the protocol pin, a round trip of $2.47.** It added `architect-2`, `test-writer-2` and `coder-2`, though most of `coder-2`'s gate run would have been spent anyway. Plan 1 raised `PROTOCOL_VERSION` to 17 but gave the test writer no edit to `PROTOCOL_VERSION, 16,` in `frozen_messages_are_the_contracts_bytes` in `crates/wolf-core/tests/session_protocol.rs`. `coder-1` measured it failing on both workers with the plan's code.

- **The architect's search found the pin and cut it off.** `architect-1` ran `git grep` for `PROTOCOL_VERSION\|protocol 16\|version 16` piped into `head -20`, and the twentieth line was `session_client.rs:124`, so `session_protocol.rs:1352` was never printed (measured: its transcript). Plan 1 §5 then recorded that "`PROTOCOL_VERSION` has no number written in any doc", which is true of docs and not of tests.
- **Nothing points from the constant to its pin.** The doc of `PROTOCOL_VERSION` at `crates/wolf-core/src/session/protocol.rs:34` still says when to raise it and not that a test pins it. This is recommendation 1 of [edit-in-place-6](edit-in-place-6.md), come up again with the same round trip: that one cost $2.42. w04 escaped it only because its plan named the line, as that recommendation asked.
- **The test writer compiled against stubs, not the plan's code.** `test-writer-1` hand-wrote stubs of plan 1's public surface in its Linux snapshot to run clippy, about 37 lines over 5 files, while plan 1 carried the coder's diff (measured: its report). Plan 1 §6 told it to make no run. That a run of `session_protocol` on the applied coder diff would have shown the pin, in a file the test writer owns, is a guess; the failure itself is measured.

**A `git diff` could not show a falsifier's edit, again.** S2a sets `PROTOCOL_VERSION` back to 16, which `HEAD` then held, so `coder-2` took the edit's diff against a saved copy (measured: its report). This is [edit-in-place-6](edit-in-place-6.md)'s finding on C19a, and recommendation 1 of [edit-in-place-3](edit-in-place-3.md), come up again; its cost here was small.

**`specs/architecture.md` is 1 byte under the 50,000-byte limit.** It went from 49,995 to 49,999 bytes (measured: `wc -c` at `63963e9e` and `HEAD`), and plan 1 §3 made four cuts to fit the new contract. This is recommendation 5 of [unit-window-4](unit-window-4.md) and 1 of [unit-window-3](unit-window-3.md), come up a third time. w05's instructions did not carry it, which is for whoever writes the request's task files, and w06 to w09 each add a cross-crate contract.

**The notes pass fixed a dead intra-doc link that no gate reads.** The B6 row of the ID table in `edit_in_place_bodies.rs`'s module doc linked `a_session_client_holds_the_servers_frames_and_bodies`, a test that does not exist, and both implementation gates passed (review 1 §5). `tools/lint/rustdoc_links.sh` runs `cargo doc --workspace`, which does not document integration tests. This is recommendation 3 of [retro-fixes-4-2](retro-fixes-4-2.md) and 5 of [preview-dom-4](preview-dom-4.md), come up again.

The notes pass cost $0.30 for the test writer, the one owner with a note, in commit `dbbb4a49`. The coder and the technical writer had no note and did not run. `check-implementation-notes-last` found the test writer's change uncovered and did not skip its gate, so the implementation gate ran again on both workers, for a one-line doc change, and passed. `check-implementation-notes` and `check-documentation-notes` did not run.

Review 1 listed two notes for the retrospective. Neither was for this task to fix:

- **Two paragraphs of `specs/architecture.md` pull against each other until w07 and w08.** "Output: preview" says a page shows a frame with the body it names, while the next paragraph says a front-end joins `previews` or `in_place` to `preview_bodies` by `source_bufnr`, which is true of both front-ends today. w07 and w08 must rewrite that sentence for an `in_place` page, and the macOS and GNOME README sentences plan 1 excused.
- **`record_take`'s generation guard has no test.** A take answered by a Neovim that has since restarted is a race no case provokes, and a deterministic case needs a seam that holds an offer's answer across a restart. Whether to add one is a design decision.

## Recommendations

1. **Tie the version pin to the constant.** This is recommendation 1 of [edit-in-place-6](edit-in-place-6.md), come up a second time with a second dispute round. Delete the `PROTOCOL_VERSION` assertion from `frozen_messages_are_the_contracts_bytes`, whose own message says the frozen bytes do not depend on it, or name the test in the constant's doc. Either would have saved `architect-2`, `test-writer-2` and most of `coder-2` here, $2.47, and ends a two-owner edit at every raise.
2. **Let the test writer compile and run against the plan's coder diff.** In `.claude/skills/regina/agents/test-writer.md`, say that when a plan carries a coder diff, the test writer applies it in its Linux snapshot, instead of writing stubs, and runs the suites whose files it changed. `test-writer-1` wrote stubs for clippy, and a run of `session_protocol` on the real diff would likely have shown the pin in its own file, with no round trip.
3. **Make room in `specs/architecture.md` before w06.** This is [unit-window-4](unit-window-4.md) recommendation 5, come up a third time with 1 byte of headroom. Give a task of this request the cut, or move the edit-in-place contracts to a spec of their own that `architecture.md` links, before the next task must cut text it was not planned to cut.
4. **Name the join sentence in w07's and w08's instructions.** Have the task files of w07 and w08 open the `source_bufnr` join sentence of "Output: preview" in `specs/architecture.md` and the front-end README sentences review 1 names, so the spec stops describing two ways a page finds its body.
