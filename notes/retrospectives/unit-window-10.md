# Retrospective: unit-window w10, the page trusts only the renderer's unit tags

Last verified at commit `ee458c051414ef2e7d4a1af111cf6cc3ba2bf932`.

The task closed the gap that let authored markup pass for a unit tag. Core draws a random key once per process, every tag's value reads `F-L K`, and the body opens with a `.wolf-src` span declaring the key. `ACTIVE_RANGE_SCRIPT`, the metrics scenario, wolf-gnome's `PAGE_READING_JS` and the Swift `readingScript` accept only keyed tags.

The task also carried the w04 leftovers, the `PROTOCOL_VERSION` raise to 18, the unit-table timing and the split of the markdown decisions note. The work is commits `23486321`, `7eb839f4` and `ee458c05`.

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $25.11 | 195   | 48.9    |
| `test-writer-1`      | $5.83  | 94    | 10.7    |
| `coder-1`            | $5.26  | 93    | 16.8    |
| `architect-2`        | $1.99  | 33    | 3.5     |
| `coder-2`            | $0.78  | 23    | 7.2     |
| `technical-writer-1` | $1.77  | 45    | 3.0     |
| `reviewer-1`         | $5.85  | 80    | 9.6     |
| `test-writer-2`      | $0.32  | 8     | 0.5     |

The total is $46.91 (measured: each transcript's `result` record). There was one round trip, `coder-1`'s rejection of plan 1, which cost $2.77. Every gate run passed at its first try on both workers, and review 1 approved with one minor note.

## What went well

- **The riders quoted from earlier reports were all carried.** The task file quoted each recommendation it carried with its report, and review 1 §1 found every one in place: the protocol line, the helper move, the `edit_in` doc, W1, W5, W13 and the widened known gap. The `PROTOCOL_VERSION` pin that cost [unit-window-5](unit-window-5.md) a round was named in plan 1's test writer section and cost nothing here.
- **The globbed fixture directories made six new fixtures free to wire.** They sit in the `glob(["tests/testdata/stylesheet/*.markdown"])` and `active-range` filegroups of `crates/wolf-core/BUILD.bazel`, and wolf-ffi's lists took three stems each, so no `BUILD.bazel` changed (measured: review 1 §3). Keep these globs.
- **`tools/lint/shared_helpers_check.sh` held the helper move.** Plan 1 named the copies in four test files, including `session_client.rs`'s store-only `written` that the check would fail beside common's. `test-writer-1` ran the check once and it was clean (measured: its report). Review 1 found one definition of each.
- **Checked diffs in the plan made the documents and the round cheap.** `technical-writer-1` applied plan 1's diff and ran its move script with exit 0, for $1.77. Plan 2 kept plan 1 whole and gave a four-hunk diff, which `coder-2` applied with `tools/plan-diff.sh` and verified for $0.78 (measured: both reports).
- **The decisions split was done before it was forced.** [unit-window-9](unit-window-9.md) recommendation 4 asked for it at 30,031 bytes, and plan 1 scripted it. The main file went to 18,758 bytes, and the part is 14,365 bytes (measured: `technical-writer-1`'s report).

## What did not go well

**Plan 1's tag sweep left out `markdown.rs`'s own test module, which cost one round, $2.77.** `coder-1` found four `#[cfg(test)]` tests in `crates/wolf-core/src/markdown.rs` that quote the unkeyed tag, and rejected because no agent was assigned them. `architect-2` ($1.99) assigned them and `coder-2` ($0.78) applied the edit.

The cause is measured in `architect-1`'s transcript, which ran two searches: a `git grep -c` that gave `markdown.rs` only a hit count, and a `git grep -n` whose pathspec excluded `markdown.rs` and `active_range.rs`, the files the plan was rewriting. Plan 1 then cited the search without those exclusions, and plan 2 says it "did print them", which the transcript does not bear out.

The architect definition already asks for this sweep. Its line on renames names "the `#[cfg(test)]` blocks under `crates/*/src`", which is [regina-cleanup-2](regina-cleanup-2.md) recommendation 3, carried (measured: `architect-1`'s system prompt). What invited the miss is the file's shape: `markdown.rs` is 4,209 lines, and its `mod tests` runs from line 2,639, so a per-file grep cannot set its tests, 37% of it, apart from the code. It is the pattern [pre-session-3](pre-session-3.md) recommendation 2 named for `palette.rs`; that a sibling file would have been seen is a guess.

**Plan 1 listed its tag-string sites by line, and missed two.** It gave `edit_in_place_page.rs` "lines 990 and 1014" for `HEADING_TAG`. `test-writer-1` found the `<p data-wolf-unit="3-5">` and `"3-6"` literals at the two `missing` sites as well, and keyed them through a helper (measured: its report, "Departures"). That cost no round. It is the same shape as the miss above: the definition says a sweep without a check lists each site by its text, and a check that an unkeyed tag literal matches nothing would have caught both.

**`architect-1` was the most expensive architect of the request, at 54% of the task.** Its $25.11 follows $4.28 to $21.03 for the other nine `unit-window` tasks (measured: their reports). Most of its 179 shell commands read code or checked its doc diffs on tree copies. It also wrote the offscreen `WKWebView` probe from scratch twice for P1 (measured: two `probe.swift` heredocs in its transcript), with no recipe for it in `notes/build-recipes.md`. That is [unit-window-9](unit-window-9.md) recommendation 3, come up a fifth time; what the probe cost is not measured.

**Review 1 left five notes for the retrospective, none fixed, as the flow intends.** Each is a recommendation below. One concerns the rider from [unit-window-4](unit-window-4.md): W1's new row check is run over every record, but falsifier C6 trips only on the records before the first edit, so no red shows an edit's own snapshot is checked (review 1, second note). The rider asked only that the check run, so this is no miss of the task file, but the gap unit-window-4 named is still unseen red.

**A test-mirror heading was rewritten by the agent the ownership table does not give it to.** `test-writer-1` corrected "Edge resets skip leading anchors" in `notes/crates/wolf-core/tests/markdown_render.rs.md`, which said `wl-1-0` sits at byte 0. The table in `.claude/skills/regina/README.md` gives a test mirror's other headings to the technical writer, but `flow.yaml`'s `test-notes` set lets the test writer write the whole mirror (review 1, fifth note). The text is correct and cost nothing; the two rules disagree.

**The notes pass cost $0.32.** It had one note, owned by the test writer: "The last two test that key" in `markdown_units.rs`, a count by place that doc-lint's `code-count` does not catch. `test-writer-2` named U22 and U23; the coder and the technical writer had no note and ran no invocation. `check-implementation-notes-last` did not skip, and the implementation gate's second run passed on both workers. `check-implementation-notes` and `check-documentation-notes` did not run.

**The unit-table reading asks for no design change.** One `wolf_set_unit_table` call on 20,000 lines in 5,000 units took 3.4 to 5.4 ms (measured: plan 1 P3, rerun by `technical-writer-1` at 3.4 to 4.7 ms). A pass offers a table once per buffer and body version, and sustained typing renders about every 535 ms, so the cost is about 1% of the main loop at that size and under one 60 Hz frame. That arithmetic is a guess from `notes/wolf-core/preview.md`, not a measurement, and decoding the call's arguments is still unmeasured.

## Recommendations

1. **Move `markdown.rs`'s test module into a sibling file.** Replace `mod tests` at line 2,639 of `crates/wolf-core/src/markdown.rs` with `#[cfg(test)] #[path = "markdown_tests.rs"] mod tests;`, which keeps access to private items and leaves the file about 2,640 lines. A grep would then list the tests as their own file, which, as a guess, would have spared this task's round, $2.77. This is [pre-session-3](pre-session-3.md) recommendation 2, come up again for another file.
2. **End a sweep of a literal's format in a check that prints nothing.** In the sweep paragraph of `.claude/skills/regina/agents/architect.md`, say that a plan changing a literal's format gives the grep for the old form, over `crates/` with no pathspec exclusion, that must print nothing after the change. Here `data-wolf-unit="[0-9]+-[0-9]+"` with no key would have named the four in-source tests and the two `missing` sites. It needs a request that opens `.claude/skills/regina/`.
3. **Document the web-view probe for both engines.** This is [unit-window-9](unit-window-9.md) recommendation 3 and [unit-window-7](unit-window-7.md) recommendation 1, come up a fifth time: `architect-1` wrote the `WKWebView` program twice.
4. **Test that the unit key differs between processes.** Review 1's first note: `unit_key()` returning a constant passes every test, U23 included. Add a test that runs two `wolf` processes, or re-runs its own binary, and compares their keys. It needs a decision on how such a test spawns.
5. **Show W1's row check red on an edit's snapshot.** Review 1's second note: a falsifier that corrupts a row only an edit publishes, such as `lpha two` after `4G2|i<CR><Esc>`, would show what C6 does not.
6. **Compare `check_watched` against the premise's total.** Review 1's third note: in `crates/wolf-core/src/markdown/active_range_metrics.rs`, a watched word the page logic removed from the DOM reads `total == 0` and passes as both shown and hidden. Judge each step's `total` against the premise reading's.
7. **Probe a swapped body that opens with `<frameset>`.** Review 1's fourth note: by the HTML parsing algorithm, `DOMParser` may replace the body, and the author's nodes would then come first and could declare a key. A `WKWebView` probe settles whether `specs/markdown-stylesheet.md#the-key`'s "where no markup a document carries can stand" needs an exception.
8. **Make the test-mirror rule one rule.** Review 1's fifth note: either narrow `test-notes` in `.claude/skills/regina/flow.yaml` to what the table gives the test writer, or let the table in `.claude/skills/regina/README.md` give the test writer a mirror heading its change makes false. The write set and the table disagree.
