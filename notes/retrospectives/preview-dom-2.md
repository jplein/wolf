# Retrospective: the macOS stylesheet DOM tests and their wolf-ffi bridge

Last verified at commit `c06da186d3cec648987ae9d533766a0a35327b3c`.

The task added `PreviewStylesheetDomTests.swift` (D1 to D6). Each test previews one of wolf-core's stylesheet fixtures through the app's own preview path, runs `MEASURE_SCRIPT` in `previewWorld` and asserts that `check` reports nothing. wolf-ffi gained `wolf_ffi_dom_measure_script`, `wolf_ffi_dom_fixture` and `wolf_ffi_dom_check`, pinned by `dom_metrics_bridge.rs` (B1 to B6). The "no page loads" sentences went out of test comments, READMEs and `notes/`, in 25 files, 565 lines in and 60 out, in commits `619838fd` and `c06da186`.

It took two attempts. In the first, `architect-1` measured WebKit's content process being killed after every load, and stopped as the instructions require. A person retried. In the second attempt the process stayed up, and the work went through in one round: no rejection, no failed Regina gate, no discrepancy, no resume and no notes pass.

The six agent invocations cost $32.18 (measured: their `result` records):

| Invocation           | Cost   | Turns | Minutes | Why it ran                                    |
| -------------------- | ------ | ----- | ------- | --------------------------------------------- |
| `architect-1`        | $6.91  | 84    | 18      | attempt 1; returned `failed` with plan 1      |
| `architect-2`        | $15.21 | 154   | 30      | attempt 2, after a person's retry; plan 2     |
| `test-writer-1`      | $2.92  | 60    | 6       | plan 2's tests, fixture changes and sweep     |
| `coder-1`            | $1.96  | 49    | 13      | plan 2's bridge, spec edit and R1 to R17      |
| `technical-writer-1` | $1.14  | 26    | 2       | plan 2's documentation diff and a flake entry |
| `reviewer-1`         | $4.04  | 67    | 7       | review 1, approved                            |

## What went well

**The instructions' stop clause made an environment fault a cheap, clean stop.** The task said to stop and report the denial and the log lines rather than weaken the test. `architect-1` changed no file, and plan 1 quoted its probe's source and its results. `architect-2` reran that probe as its first measurement and knew within its first minute that pages stayed loaded (plan 2 P1; measured: its transcript's timestamps).

**Test comments that named their environment made the sweep a grep.** Each test that relied on no page loading said so in its own words, such as "No page loads where the gate runs" and "no page loads offscreen to consume". `architect-2` found the sites with a few `git grep` runs, among them the race in `ExtrasRestoreTests` that a live page opened (measured: its transcript). Plan 2 fixed that race before any run showed it, and `coder-1`'s R9 red shows the reworked assertion can fail.

**Checked diffs in the plan kept the later agents cheap.** `architect-2` drafted the coder's and technical writer's diffs in a scratch tree, ran prettier, `markdown_check.sh`, doc-lint, rustfmt and `clippy-driver` over them, and quoted them for `tools/plan-diff.sh`. `coder-1` and `technical-writer-1` applied theirs unchanged (their reports), and review 1 found both blocks reverse-apply cleanly at `HEAD`. The cost moved into `architect-2`, as it did into `architect-1` of [preview-dom-1](preview-dom-1.md).

**A falsifier table that quotes unique whole lines let one script record every red.** Plan 2 §4 gave R1 to R17 each its exact line and replacement, checked unique. `coder-1` recorded all of them from one background driver, with a backup and a checksum around each edit (its report), and review 1 found one red per ID.

**`PreviewViewFixture.waitForPage` names the profile in its premise.** R7's red shows the message: the page did not load, "or WebKit's content process did not run, as under a Seatbelt profile without seatbelt-webkit's grants". A repeat of attempt 1's fault would fail there with that hint, not as an empty `check`.

**`notes/known-flakes.md` named the flake again.** `coder-1`'s first gate run failed only in `//crates/wolf-core:file_search_rescan` at `file_search_rescan.rs:250`. It matched the entry with one grep, passed the target alone and reran the gate, about a minute and a half from the failure to the second run (measured: its transcript).

## What did not go well

**Attempt 1: the profile the instructions relied on did not keep a page loaded.** Under `seatbelt-webkit`, `architect-1` measured the WebContent process killed with reason 4 within 1 to 34 ms of every `didFinish`. A synchronous read in `didFinish` won that race, but no awaited script answered: 8 of 8 failed for `MEASURE_SCRIPT` and 5 of 5 for `await document.fonts.ready` (plan 1 §5). The attempt cost $6.91 and 18 minutes.

**Why attempt 2 differed is not measured.** Seven minutes later `architect-2` got 5 of 5 awaited answers and no termination within a second. `seatbelt-webkit` in `.claude/skills/regina/flow.yaml` is unchanged since the base `6dc5ea19`, and the two architects' system prompts differ only in plan numbers. What did differ is the Regina process: attempt 1 ran in the 21st worker of a long-lived one, attempt 2 in the first worker of a fresh one (measured: the worker paths in the transcripts); that this caused it is a guess.

**The instructions' premise was measured by a criterion that misses the race.** They cite a host measurement in which a page "loads … and answers `evaluateJavaScript`". Plan 1 §5 found that measurement judged each grant by a synchronous read in `didFinish`, which answers even when the process dies a millisecond later. `notes/.claude-skills-regina-decisions.md` § `seatbelt-webkit` still calls the grants "the minimal set measured on the host" with no word of the criterion.

**Nothing in the repository records attempt 1.** Plan 1's probe, its stderr lines and the reason-4 reading are only in the run's files. The task's documentation says a page loads under `seatbelt-webkit` (`crates/wolf-macos/Tests/WolfMacOSTests/README.md`), which held in attempt 2. If the kill returns, D1 to D6 fail every macOS gate, and the next agent starts from nothing.

**The macOS worker has no way to run ad hoc Rust against wolf-core, so `architect-2` replayed Bazel's compiler by hand.** For P2, P3, P5 and P6 it took the `Rustc` action of `//crates/wolf-core:markdown_dom_metrics` from `bazel aquery`, rebuilt with `--remote_download_outputs=all` for the rlibs, and compiled scratch programs against them (six such commands; measured: its transcript). The main one printed each fixture's real preview page and ran `check` on metrics JSON.

What this cost of the 30 minutes is a guess: a few minutes of the stretch from minute 4 to minute 9, which also ran the WebKit probes.

**The fixture set is kept by hand in five places.** wolf-core's `FIXTURES` in `markdown_dom_metrics.rs`, wolf-ffi's `DOM_FIXTURES` in `src/lib.rs` and `FIXTURES` in `dom_metrics_bridge.rs` each `include_str!` the files, and GNOME's `preview_dom.rs` and `PreviewStylesheetDomTests.swift` hold one test per fixture (measured: `git grep` at `HEAD`). This task added the second and third lists and the last set of tests. Only the READMEs say that a new fixture joins them all, and a fixture missing from one is untested there with nothing failing (review 1, second note).

**preview-dom-1's recommendation 5 was meant for this task, and its instructions did not carry it.** [preview-dom-1](preview-dom-1.md) recommendation 5, a DOM fixture that says what it renders, says "Do it before or in `p2-dom-macos`", which is this task. The instructions do not name it. Plan 2 added a light form, a premise that the page's first block carries the fixture's opening word, and listed the full form as a follow-up (plan 2 §8).

**preview-dom-1's recommendations 1 and 3 came up again, and the plan made up for the first.** `coder-1`'s system prompt still has no `rustdoc`, so plan 2 §6 named `regina on linux -- ./tools/lint/rustdoc_links.sh --locked` itself, and `coder-1` ran it, exit 0. The `file_search_rescan` flake failed `coder-1`'s first gate run, its fourth task in a row; `flaky = True` is not set and the cause is still a guess in `notes/known-flakes.md`.

**Review 1's first note is unfixed.** `notes/feat-list.md:183` says the bundled text faces rest "on none" of the evidence, while the `faces` fixture checks each face's `FontFaceSet` status, `document.fonts.check()` and use by an element with text, on GNOME and macOS. No notes pass ran, since review 1 approved with nothing to fix, so `check-implementation-notes`, `check-implementation-notes-last` and `check-documentation-notes` were not reached.

## Recommendations

1. **Record attempt 1 in `notes/.claude-skills-regina-decisions.md` § `seatbelt-webkit`.** Say that under `seatbelt-webkit` the WebContent process was once seen killed with reason 4 within 34 ms of every `didFinish`, that a fresh Regina process did not show it, and that a grant is judged by an awaited script still alive a second after `didFinish`, never by a synchronous read in it. Keep plan 1's stderr signature there, the `launchservicesd` sandbox-extension refusal and `Connection invalid`, so a D test failing at `waitForPage` leads to it and saves a repeat of `architect-1`'s $6.91.

   The criterion also belongs in Regina's own `notes/seatbelt-webkit-and-client-profiles.md`, which is for that repository's maintainer.

2. **Give wolf-core a test-only binary that prints a fixture's preview page and checks a metrics file.** A `rust_binary` with `testonly = True` in `crates/wolf-core/BUILD.bazel`, run by `bazel run`, would write `preview_page` of each file under `tests/testdata/stylesheet/` and run `check` on a JSON file. It would have replaced `architect-2`'s `aquery` replay for P2, P3 and P5, and it serves any later stylesheet task on the macOS worker, which has no `cargo`. That it saves more than a few minutes of an architect's time each use is a guess.
3. **Turn "a new fixture joins every list" into a failing test.** Review 1's second note: let `dom_metrics_bridge.rs` assert that `DOM_FIXTURES`' stems equal the `.markdown` files in `crates/wolf-core/tests/testdata/stylesheet/`, read at run time with the filegroup as `data`, and let wolf-core's K tests do the same for their `FIXTURES`. A `wolf_ffi_dom_fixture_names()` call would let the Swift suite assert that each name has a D test. Whether the extra surface is worth it is a design decision, as the review says.
4. **Carry preview-dom-1's recommendation 5 into a named task.** For the person who writes the task files: it was aimed at this task and reached it only as plan 2's opening-word premise. The DOM tests on both front-ends still pass an extra wrapper or a missing block that leaves the first block intact.
5. **Re-check `notes/feat-list.md:183` against the `faces` fixture.** Review 1's first note: read it with `notes/crates-wolf-core-src-markdown-decisions.md` § Face loading, which says a glyph's face is inferred, not measured, and rewrite the "on none" clause to what the fixture measures.
6. **Do [preview-dom-1](preview-dom-1.md) recommendations 1 and 3 first.** Both came up again: here the plan named `rustdoc_links.sh` for the coder only because `architect-2` checked the Linux steps itself, and the watcher flake cost `coder-1` a gate run.
