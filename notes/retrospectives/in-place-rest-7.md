# Retrospective: the macOS review notes and the frameset key (in-place-rest task 7)

Last verified at commit `c365b1a513af9035f9e755dfa9478e1d3b41a618`.

The task closed six review notes that the `unit-window` and `edit-in-place` requests left for the macOS front-end. `reloadDirtyPreviews` now skips a framed edit-in-place window before it reads `pushed_body`, and keeps its cached selection. `PagePresentationSeamTests` pins `cellJS` and `cellBox(answer:)`. `EditInPlaceViewFixture.renderedText` is the one reading of a page's rendered text. Both key handlers call `PaneContainerView.windowKeyChanged()`, which EF13 drives offscreen.

The `<frameset>` hole was real on WKWebView, and core closes it with a `<wbr />` in the key span. `WolfCoreHandle::preview_body` and `preview_page` left the bridge.

There was no round trip. One plan and one invocation of each agent sufficed, every gate passed on both workers at its first run, and review 1 approved with one note to fix. The seven invocations cost $34.53 in all (measured: each transcript's `result` record):

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $25.54 | 207   | 42.7    |
| `test-writer-1`      | $1.00  | 22    | 3.1     |
| `coder-1`            | $2.80  | 53    | 17.2    |
| `technical-writer-1` | $1.32  | 28    | 1.9     |
| `reviewer-1`         | $3.57  | 56    | 6.1     |
| `technical-writer-2` | $0.30  | 8     | 1.0     |

## What went well

- **The web-view probe found the hole in one call, and its command became the record.** `architect-1` ran `tools/webview-probe.sh --markdown … --js-file …` and saw `parsed.body` turn into the author's `FRAMESET` on its first try (plan 1 M1, measured: its transcript at 02:09). Plan 1 C9 turned the same command into one that `coder-1` ran unchanged on both workers, with the same answer, and the decisions note quotes it. In [in-place-rest-4](in-place-rest-4.md) and [in-place-rest-6](in-place-rest-6.md), the architect wrote scratch WebKit programs instead.
- **An existing offscreen key seam made item 4 one function.** `OffscreenWindow.reportsKey`, which `TerminalCursorFocusTests` already sets, let EF13 flip the key state and call `windowKeyChanged()` with no real window (plan 1 D4). The test needed no new harness, and the README's person's check shrank to whether a real window delivers the notification.
- **Globs wired every new test.** EF12, EF13 and PP10 went into globbed Swift files, and `authored-frameset.markdown` into the `active_range_fixtures` glob that wolf-ffi's `compile_data` takes, so no `BUILD.bazel` changed (review 1 §3). [unit-window-7](unit-window-7.md) found the same.
- **Drafted diffs applied cleanly for every owner.** `tools/plan-diff.sh extract` and `git apply` gave exit 0 for `test-writer-1`, `coder-1` and `technical-writer-1`, and review 1 reverse-applied all three to `HEAD`. Plan 1's §6 listed the thirteen GNOME smokes the change drives, and `coder-1` ran them on Linux before the gate, as the request's standing rule asks.

## What did not go well

**The architect was 74% of the cost.** That is the highest share in this request, against 56% in [in-place-rest-1](in-place-rest-1.md), 66% in [in-place-rest-3](in-place-rest-3.md) and 63% in [in-place-rest-5](in-place-rest-5.md), and it bought a 119,734-byte plan that made the other agents cheap. Its transcript's timestamps split its 43 minutes into reading, 11; item 5's probes and the tracing of the key span, 17; drafting on a scratch tree, 14 (measured). Item 5's share has two causes in the repository, the next two findings.

**The active-range harness swapped a body unlike either front-end (measured).** `active_range_metrics.rs` swapped `document.body.innerHTML`, which the full load had already stripped of the frameset, and parsed it as `'<body>' + pushed`. M1's third bullet measured that this form keeps the real key, so no fixture could see the hole. The swap's parse lives in three places, `PreviewScrollSeam.swift:720`, `crates/wolf-gnome/src/pane_view/preview.rs:1318` and the harness, and nothing keeps them alike, so plan 1 D5 had to change the harness before its fixture could fail.

**The key span's form is kept in three places, and a test helper chose its spelling (measured).** `key_span()` in `crates/wolf-core/src/markdown.rs`, `key_span()` in `markdown_render_scale.rs` and `KEY_OPEN`/`KEY_CLOSE` in `markdown_units.rs` each write the span. `architect-1` spent about 30 calls, 85 to 118, finding every reader of the old form. Plan 1 D5 writes `<wbr />` with the slash only because `body_children` in `markdown_render.rs` steps over a tag ending `/>`, and its `VOID_TAGS` lacks `wbr`.

**The architect still could not run the probe on Linux.** Plan 1 §2 says its definition forbids the probe's `cargo` build, so WebKitGTK's side of item 5 waited for `test-writer-1`'s base run of AG1 and `coder-1`'s C9. It cost nothing here, since both engines agreed. `architect-1`'s system prompt names no `webview-probe` (0 hits), so [in-place-rest-4](in-place-rest-4.md) recommendation 1 came up again.

**Review 1's notes for the retrospective.**

- The hoisted skip calls `handle.in_place_frame(win, false)` only to read `body_version()`, and that read builds core's presentation on every coalesced pass while typing (`core_handle.rs:1812`). The task offered a `has_frame`-style bridge read, and plan 1 D1 chose the hoist alone, which meets the task's decision. [unit-window-7](unit-window-7.md) recommendation 3's second half stays open.
- `WolfCore::preview_page` (`crates/wolf-core/src/api.rs`) has callers only in wolf-core's tests. It stays because `specs/sessions.md` lists `preview_body` and `preview_page` among the replica's reads, a spec this task did not open.

**The notes pass.** Review 1's one note to fix was the technical writer's: a sentence in `notes/crates-wolf-core-src-markdown-decisions.md` said text sets the frameset-ok flag, where only text other than whitespace does. `technical-writer-2` fixed it for $0.30, and the test writer and coder had no note and did not run. The sentence came verbatim from plan 1's drafted diff, so the cause is the architect's recall of the HTML algorithm (a guess), and nothing in the repository invited it.

The reviewer handed off to the technical writer, so neither `check-implementation-notes` nor `check-implementation-notes-last` was on the path, and no second implementation gate ran. `check-documentation-notes` did not skip its gate: the documentation gate's second run exited 0 on both workers.

## Recommendations

1. **Give the swap's parse one source.** Put the script that parses a pushed body into a page in one place, such as a constant in core, that `PreviewScrollSeam.swift`, `crates/wolf-gnome/src/pane_view/preview.rs` and `active_range_metrics.rs` embed, or pin the three texts equal in a test. In this task the harness's own copy hid a real hole from every fixture until a probe found it. The saving is a guess: the next difference would fail a fixture rather than wait for a review note.
2. **Keep the key span's test copy in one place.** Move `key_span` and `KEY_OPEN`/`KEY_CLOSE` into `crates/wolf-core/tests/common/`, used by `markdown_units.rs` and `markdown_render_scale.rs`, with U23 still pinning it against `markdown.rs`. Add `wbr` and the rest of HTML's void elements to `VOID_TAGS` in `markdown_render.rs`, so the helper no longer chooses how core spells a tag. This would have saved one file of the test writer's diff and part of the architect's 30-call trace.
3. **Let the architect run the web-view probe on Linux.** This is [in-place-rest-4](in-place-rest-4.md) recommendation 1, come up again. Here it would have let plan 1 measure WebKitGTK at plan time instead of marking D5's premise unmeasured for the coder.
4. **Decide the presentation cost of the reload skip.** For whoever writes the next request's tasks: review 1's first note, a `has_frame`-style bridge read that builds no presentation, is open, and so is whether `specs/sessions.md` keeps `preview_body` and `preview_page` among the replica's reads, which a task must open the spec to settle.
