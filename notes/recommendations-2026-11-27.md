# Code review recommendations, 2026-11-27

Last verified at commit `b00f5da940051b119d4fae91be2760529115ade1`.

A review of the whole repository at that commit, written to answer eight questions about the code. It changes nothing: every item is a recommendation.

The code is about 82,000 non-test lines: 21,400 in `wolf-core`, 6,700 in `wolf-ffi`, 2,000 in `wolf-vt`, 29,500 in `wolf-gnome`, 19,800 of Swift in `wolf-macos` and 2,350 in `init.lua`. It was read in thirteen slices by separate reviewers, each reading its files in full. The code behind every claim this report leans on was then re-read by its author. [Method and limits](#method-and-limits) says what was and was not run.

Each finding carries a status:

- **Verified**: the cited code was re-read for this report and says what the finding says.
- **Tested**: verified, and confirmed by running something.
- **Reported**: a slice reviewer found it by reading and it was not re-checked. Confirm before acting.
- **Suspected**: the code path is real, but the consequence depends on platform or library behaviour nobody exercised.

Each finding also has a status line, the first paragraph under its heading, and the tables of S7, C11, R4, A4, A6 and the tests have a `Done` column. Each records what closed the finding or row, "Partly done" with what is left, "Superseded:" and what made it moot, "Out of scope" and when to revisit it, or "Open". It names a task by its label, and its number when it has one, as "review-2 task 16", with no link and no commit, and names a commit only where it names no task. The findings themselves still describe the commit above.

A finding, row or part that the [session implementation plan](session-implementation-plan-deliveries.md#the-cleanup-and-the-review) takes up reads "Open; folded into the session plan's" and its delivery, one the plan makes moot "Superseded: session plan," and the reason, and one it leaves to a cleanup after the session work "Open; post-session cleanup." A part's status follows its name and a colon.

Line numbers are those of the commit above. A bare Swift file name is under `crates/wolf-macos/Sources/WolfMacOS/` or `WolfKeyMap/`, a bare Rust file name is in the directory of the path before it, and a bare `:123` continues the file before it.

The findings are in parts beside this file:

- [Security and correctness](recommendations-2026-11-27/security-and-correctness.md): the S and C findings.
- [Races and scale](recommendations-2026-11-27/races-and-scale.md): the R and P findings.
- [Structure](recommendations-2026-11-27/structure.md): the A, D and T findings, and the documentation that disagrees with the code.

## Verdict

The architecture holds up. Core is free of any toolkit and a gate keeps it so. The boundary to the front-ends is three plain shapes. Decisions live in small pure seams with tests, and the tests drive a real Neovim, real ptys and a real compositor.

The hard things were looked for and not found: a data race, a lock-order cycle, a memory-safety defect in the unsafe code, a retain cycle that keeps a closed tab alive, or a `RefCell` re-entrancy panic. Several reviewers swept for each.

What needs work falls into five groups:

1. **Untrusted input is trusted.** A file name can become a shell command (S1). A previewed Markdown file can run script, take over its pane, launch things, and read the project through the browser preview (S2 to S5).
2. **A Neovim that is waiting on the user is treated as hung.** Close and Quit then skip the unsaved check and send `qa!`, which also deletes the swap files meant to be the safety net (C1). Failures elsewhere never reach the user (C2).
3. **Costs were sized for one tab.** Threads, database connections, watchers and descriptors multiply by tabs (P1). On macOS every wake repaints every cell through the bridge (P2). Wakes are uncoalesced and a busy terminal drives the editor's repaint (P3). Start, close and quit are serial per tab on the UI thread (P5).
4. **The same rule is written twice.** Two thirds of the macOS seam logic has a Rust twin in the GNOME crate, and the platform differences found here came from that layer (D1).
5. **A few units have grown very large,** and the pane-binding logic inside two of them is untested glue where several of the defects found here sit (A4, A5).

## What to change first

In rough order of value for effort. The first six are small.

| #   | Change                                                                                                                                                                                                 | Closes             |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------ |
| 1   | Stop building Ex commands from paths; use `nvim_cmd` with arguments.                                                                                                                                   | S1                 |
| 2   | Probe `nvim_get_mode` before a blocking query; refuse a close when Neovim is waiting on the user; never send `qa!` on an unchecked close.                                                              | C1                 |
| 3   | Lock the preview down: a content security policy in the rendered head, page script off, cancel navigations the app did not issue, allowlist launch schemes, and no `NSWorkspace.open` of a local file. | S2, S3             |
| 4   | Harden the browser preview server: check `Host`, add a secret path, refuse a non-absolute root.                                                                                                        | S4, S5             |
| 5   | Show failures: echo Ex errors to the toast; one visible "refused, and why" surface. Turn modelines off.                                                                                                | C2, S6             |
| 6   | Cheap per-tab relief: two runtime workers per tab, raise the descriptor limit, one database connection. Clamp search ranges. Bound automatic restarts.                                                 | P1, C5, C4         |
| 7   | Publish editor frames at `flush`, with a version per row; add scalar accessors; coalesce wakes.                                                                                                        | A1, R1, R2, P2, P3 |
| 8   | Bound content search in core and give both front-ends one capped projection.                                                                                                                           | P6                 |
| 9   | One restore policy and one crash-restart restore, in core and in the spec.                                                                                                                             | C3, C4             |
| 10  | Fan out start and shutdown across tabs; bound start with a timeout.                                                                                                                                    | P5, C9             |
| 11  | Hoist shared rules into core, the preview cluster first; then the pane model.                                                                                                                          | A2, A5, D1         |
| 12  | Gates: pin one Rust toolchain, add `--locked`, check the generated bindings, add a many-tab test and hostile-name tests, start a flake ledger.                                                         | T1 to T7           |

## Answers to the eight questions

### 1. Does the code repeat itself?

Within a file, rarely. Across layers, a great deal.

The largest duplication is between the two front-ends: about 2,700 lines of Swift seam logic, and about 9,700 lines of its tests, exist again in Rust (D1). Next is the list overlay, written three times on each platform (D2). Core repeats itself in the setup functions, the recency stores and the terminal bind path, and the bridge repeats its wake channel five times and describes each call three times (D3). The test plumbing is the most literal case: 124 hand-copied build stanzas (T5).

### 2. Is the code readable?

At the level of a function, yes. Of about 2,900 functions only 22 exceed 100 lines, names are precise, and comments give reasons.

At the level of a file, less so. Seven units are too large to hold in mind (A4). Comment volume has become a readability cost of its own: `pane_view.rs` is one third doc comment, `api.rs` nearly half, and the linter's limits apply to plain comments, not doc comments (T10). Long comments drift, and this review found stale or wrong statements in most large files.

### 3. Can the code be reasoned about? Is there deep coupling?

The pure parts are easy to reason about, and there are many of them. The boundary contract is easy too: a snapshot under a wake, a drainable queue, a bounded query.

Three kinds of coupling make the rest harder:

- **Front-ends know core's internals** and re-derive rules from them: the shape of the preview document, where a restarted Neovim starts, when a close may be asked (A2).
- **Contracts that exist only as prose.** There are two unordered channels into Neovim (R4). A read guard must not be held across a blocking call. The wake thunk must always defer. A timeout does not cancel its call. The steps of a wake must run in one fixed order. Each is documented; none is enforced.
- **Three notions of focus** are kept in step by hand: the front-end's active pane, the toolkit's first responder and Neovim's current window (R3).

The coupling is concentrated. `PaneContainerView`, `pane_view.rs`, `AppDelegate` with `WolfWindowController`, `TerminalRegistry` and `RedrawHandler` each know about most of their neighbours.

### 4. Are appropriate design patterns used?

Mostly, and consistently. Snapshot-and-wake with owned read guards, drainable queues, walk-then-swap, an effect queue in place of re-entrant C callbacks, generation stamps, an injected clock, and exhaustive matches with no wildcard arm are all the right tools and are applied the same way everywhere.

Seven are missing or misapplied:

| Where                             | In place of                                 | Use                                           |
| --------------------------------- | ------------------------------------------- | --------------------------------------------- |
| Editor grids (A1)                 | One shared snapshot mutated in place        | Published immutable frames, as terminals have |
| Paths into Neovim (S1)            | Ex command strings                          | Structured commands with arguments            |
| Liveness (C1)                     | Two states, alive and stalled               | A third: waiting on the user                  |
| Restore and close flows (A5, C11) | Flags advanced from many functions          | Explicit state machines with a failure exit   |
| Pane kind (A4)                    | Optional fields re-branched in each handler | A sum type                                    |
| Stores, watcher, listings (A3)    | One per tab                                 | Process-level services                        |
| Command interception (C7)         | Exact-word abbreviations                    | Parsing the command line                      |

### 5. Are there race conditions?

No data races were found. The logical races are in [Races](recommendations-2026-11-27/races-and-scale.md#races) and C1:

- A paint can read half of a redraw (R1).
- A click's focus is undone by an unrelated wake, sending keys to the wrong pane (R3).
- A blocking query can overtake queued input (R4).
- A close can race a Neovim that is busy or waiting, and lose unsaved work (C1).

### 6. What falls down with more windows, tabs or panes?

In the order a user is likely to meet them:

1. **A busy terminal anywhere in a tab** repaints every editor pane of that tab on each publish, on both platforms (P3).
2. **More panes on macOS**: frame cost is linear in visible cells and paid on every wake (P2).
3. **A broad content search** on a large project hangs the window (P6).
4. **Quit, or Close Window, with many tabs**: serial checks and serial shutdowns, each bounded by seconds (P5).
5. **Launch with many saved tabs**: every Neovim starts on the UI thread first, unbounded on macOS, and capped on GNOME by dropping tabs (C3, P5).
6. **Tens of tabs**: threads, connections and watchers multiply, and macOS may run out of descriptors (P1).
7. **A long-lived tab with many buffers**: each buffer switch does work linear in buffers ever opened (P9).

### 7. Are there major correctness, performance or security issues?

Yes, in each:

- **Security:** S1 and S2 are high; S3 to S6 follow from them or stand beside them.
- **Correctness:** C1 can lose unsaved work. C2 hides failed saves. C3 loses saved tabs. C5 can abort the app.
- **Performance:** P2, P3 and P6.

### 8. Other findings that should result in changes

- **Text input** is incomplete on both platforms, and on macOS that excludes input methods from the editor (C6).
- **Tests and gates** have gaps that let the two platforms drift and let scale regress unseen (T1, T2, T7).
- **Documentation** disagrees with the code in at least sixteen places, and the "last verified" stamps that should flag that are not checked (T9).
- **Parity gaps are recorded only in `notes/feat-list.md`**, not in either limitations list: macOS has no Save or Save As, and GNOME has no font-size commands.
- **A model nothing uses** is still carried: several tabpages per Neovim (A8).

## Suggested order of work

**First, the trust boundary and the data-loss path.** Items 1 to 5 of [What to change first](#what-to-change-first). Each is small, each closes a way to lose work or run someone else's code, and none depends on another. Land a test with each: hostile file names, a close during a pending chord, a document carrying script, a request with a foreign `Host`.

**Second, the cheap scale relief.** Item 6, plus the descriptor limit. These are a few lines each and buy headroom while the larger work is planned.

**Third, published frames.** Item 7 is the largest single change and the one most other performance findings wait on. Do core first, behind the existing accessors, then the bridge accessors, then each painter.

**Fourth, one policy in core.** Items 8 to 10 remove platform differences by deleting the front-end copy of a rule, not by reconciling two copies.

**Fifth, structure.** Item 11, and the splits in A4. The pane model is worth doing before the files around it are split, because it decides where their state goes.

**Throughout, the gates.** Item 12. The toolchain pin and `--locked` are one-line changes; the many-tab test is what would have caught P1.

## What is done well

These are patterns to keep, and several are the reason a finding has a small fix.

- **The one hard rule is gated.** Core has no toolkit in its graph on either build system, and a check fails if that changes.
- **The boundary is three shapes,** applied without exception: a snapshot under a wake, a drainable queue, a bounded query.
- **Decisions are pure and tested.** The seams are small, total and guarded against non-finite input. Matches over `Liveness`, `Command` and the layout intents have no wildcard arm, so a new variant fails to compile in both front-ends.
- **Locking is written down and the code matches it.** Decode before the lock, wake after it drops, no guard across an `.await`. Three reviewers traced every acquisition and found no cycle.
- **Timeouts detach, they do not drop,** with the nvim-rs reason recorded and matching the library's source. Liveness is lock-free transitions with exactly-once wakes.
- **The terminal layer is careful.** Library callbacks only push onto an effect queue. Frames are immutable with a version per row. The router is pure with an injected clock. Every `unsafe` block carries an invariant a reviewer could check against the pinned headers, and all of them held.
- **Paths reach Lua as arguments,** never interpolated, which is why S1 is confined to four lines of Rust and five of Lua.
- **Persistence fails safe.** Only a corrupt database is ever deleted, the application state is written in one immediate transaction, and nothing is committed when no view is live.
- **The open channel is defensive:** an inode check before unlink, and an acknowledgement always ahead of a wait's end.
- **Tests exercise the real thing,** and a readiness file replaces launch sleeps. Every downloaded artifact is pinned by hash. The gate script runs every gate after a failure.
- **Documented divergences are pinned by mirrored tests,** which is what made the undocumented ones findable.

## Ruled out

Checked and found sound, so nobody needs to look again.

| Concern                                                                           | Why it is not a problem                                                                                                                                                   |
| --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A `RefCell` re-entrancy panic in the GNOME front-end                              | Three reviewers walked every `borrow_mut` near a signal-emitting call. All are single statements, and every handler GTK can emit synchronously takes only shared borrows. |
| A closed tab kept alive by a reference cycle                                      | Closures hold weak references on both platforms; each teardown takes the core out once. Not checked with a profiler.                                                      |
| A wake delivered to the wrong tab, or to a torn-down one                          | Tokens are monotonic and never reused, the registry is touched only on the main thread, and a late wake finds nothing.                                                    |
| Memory safety in `wolf-vt`                                                        | Every constant, struct and signature in `ffi.rs` was checked against the pinned 1.0.0 headers. Nothing mechanical keeps it so, which is worth a size assertion.           |
| Injection into Lua, JSON, the app's own page scripts, or the privileged installer | Arguments are passed as values, the rebuild document is built by `serde_json`, and the installer's quoting is correct.                                                    |
| A paste injecting the bracketed-paste end sequence                                | The library replaces escape and control bytes.                                                                                                                            |
| Path traversal in the preview server with a real root                             | Canonicalization and a component-wise prefix test handle symlinks, `..` and percent-encoding. S5 is the empty-root case only.                                             |
| The cost of saving state on every wake                                            | The commit is throttled, makes no call to Neovim, and writes nothing for an unchanged tree.                                                                               |
| A resize feedback loop                                                            | Each size is sent only on a mismatch, and the toolkit's allocation never depends on Neovim's answer.                                                                      |
| An unwired test                                                                   | Every test file was checked against its build target on both build systems.                                                                                               |
| Function length                                                                   | 22 of about 2,900 functions exceed 100 lines.                                                                                                                             |

## Method and limits

**Slices.** Thirteen reviewers each read one slice in full:

- core's Neovim embedding and concurrency
- core's redraw fold, state and open channel
- core's search, Markdown and preview server
- terminal sessions with `wolf-vt`
- the bridge
- `init.lua` and its contract
- the macOS pane view
- the macOS application shell
- the GNOME pane view
- the GNOME shell
- the GNOME overlays and preview
- duplication between the front-ends
- tests, gates and build

Test code was sampled, not read in full.

**Verification.** For each finding marked Verified the cited lines were re-read while this report was written. Where two or more reviewers reached the same finding independently, the entry says so. Tables mix statuses and say which applies to each row.

**What was run.** Nothing was built and no test suite was run. What was executed ran in a scratch directory outside the repository. The pinned Neovim 0.12.6 ran headless for a check of S1's newline case and for the `init.lua` reviewer's eighteen scripts, which are the source of each "tested by a reviewer". Ripgrep ran on a scratch file for C5, and one reviewer read the system's descriptor limit for P1 and extracted the pinned libghostty-vt tarball to read its headers.

**Costs.** Every figure is an estimate from reading unless the text says measured. The measurements quoted are the project's own frame-time notes and the `init.lua` reviewer's timings.

**Not covered.** Vendored third-party code, the generated bindings beyond a skim, the icon resources, and anything that needs a running app: AppKit and GTK behaviour, WebKit's classification of navigations, and descriptor counts in a live process. Each such dependency is marked Suspected where it matters.
