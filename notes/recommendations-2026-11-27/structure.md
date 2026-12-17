# Code review recommendations, 2026-11-27: structure

Last verified at commit `b00f5da940051b119d4fae91be2760529115ade1`.

A part of the [code review of 2026-11-27](../recommendations-2026-11-27.md), whose opening says what each status means and how a file or line is cited.

## Structure and coupling

### A1. Publish editor frames, as terminal frames are published

Done: split-frames tasks 13 to 17.

**The one structural change that pays for itself several times. Design recommendation.**

A terminal session builds an immutable frame, swaps it in behind an `Arc`, stamps a version per row, and wakes. A reader takes the frame in constant time, holds no lock while painting, and repaints only the rows whose version moved.

The editor grid has none of that. The redraw handler mutates one shared snapshot in place, readers hold its lock while they paint, there is one global `seq`, and nothing says which grid or row changed. That single difference is the root of R1 (torn frames), R2 (the spinning writer), P2 (the macOS repaint) and much of P3 (every pane repainted per wake).

**Change.** Buffer redraw events until `flush`, then publish each touched grid as an immutable frame with a version per row and a stamp per grid. Expose it over the bridge the way `FfiTerminalFrame` is exposed, with flat arrays in place of one object per cell. Both front-ends then invalidate by row, the read lock becomes a pointer swap, and a front-end can tell a terminal publish from an editor flush.

### A2. The front-ends know things only core should know

Partly done: the terminal-key row's core half, by session-b task 3, in which `terminal_text` routes one printable character as a key. That row's macOS half, which drops its own copy of the rule: session-b task 4. Its GNOME half: session-b task 5. The restart-directory row: session-b task 6.

The saved-session row: what a saved tab holds by session-b task 6; how much of a saved session to restore: macOS's, session-c task 4, which has no caps and keeps `RestoreSeam`'s directory rule; GNOME's: session-c task 5, which has no caps and keeps `workspace::launch_decision`'s directory rule. The preview document's byte shape, `MARKER_COLUMN_STRIDE` and preview-link rows: session-b task 7.

The close-gate row's core half: session-c task 2, whose close requests ask no Neovim that is not `Alive`. Its front-end gates for a tab on a session server, where such a tab detaches unasked: macOS's, session-c task 4, and GNOME's, session-c task 5. For a tab whose Neovim ends with it, macOS's and GNOME's: Open; folded into c7.

**Medium. Verified for the cases checked.**

Decision 1 of [`architecture.md`](../../specs/architecture.md) promises one front-end-facing surface. In several places each front-end has instead learned how core works and re-derived a rule from it:

| What the front-ends know                                                                                                                   | Consequence                                                                                                                                   |
| ------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
| The byte shape of the rendered preview document. Both scan for `<body` and the last `</body>`, and insert a style after the first `<html`. | The stylesheet spec forbids angle brackets in comments to keep the scan safe, and the whole document crosses the bridge to be cut apart (P8). |
| `MARKER_COLUMN_STRIDE`, mirrored by hand in Swift.                                                                                         | A change on one side silently breaks scroll sync.                                                                                             |
| That a restarted Neovim returns to its launch directory.                                                                                   | macOS compensates; GNOME does not (C4).                                                                                                       |
| That only an `Alive` core should be asked before a close.                                                                                  | The gate is written in each front-end; core's two request calls issue the call regardless.                                                    |
| What a saved session may contain and how much of it to restore.                                                                            | Two policies (C3).                                                                                                                            |
| Which preview links are safe to follow.                                                                                                    | Two classifiers with different answers (S3).                                                                                                  |
| That one printable character sent to a terminal must be a key event, so core's `<C-w>` router sees it.                                     | The rule is written in both.                                                                                                                  |

Each row is a rule with a precedent for hoisting next door: `file_open::choose_pane`, `app_state::restored_tab`, `tab_rebuild_spec`, `pane_status` and `rank` all live in core, and no reviewer found drift in any rule that had been hoisted.

**Change.** Move each row into core. The preview cluster is the best first step: return the head once and the body per render, own the root-style insertion and the page script, classify links, and coalesce renders. It removes a security divergence, a megabyte copy per render and a hand-mirrored constant, and it would give GNOME scroll sync from the script macOS already runs.

### A3. Process-wide things are owned per tab

Superseded: session plan, a session is a process.

**Medium. Verified.**

The recency stores are documented as global, the filesystem is process-wide, and a project's file listing is the same for every tab on it. Each is nonetheless created inside `WolfCore::start`, so each exists once per tab (P1). The process already has the right pattern in two places: `AppStateStore` and the open-channel listener are process-level, with reasons recorded.

**Change.** Introduce a process-level services object that owns the stores, one watcher and the walked listings keyed by root, and hand each core a cheap handle. The runtime can stay per tab with two workers, because shutdown relies on dropping it.

### A4. The largest units

Partly done: the `Done` column gives each row.

Functions are not the problem. Of about 2,900 functions only 22 exceed 100 lines, and the longest is a 290-line GTK `build`. The weight is in a few files and types that have collected unrelated state.

| Unit | Size | What it holds | Split along | Done |
| --- | --- | --- | --- | --- |
| `crates/wolf-gnome/src/pane_view.rs` | 5,409 non-test lines; `PaneInner` has 36 fields | Twelve responsibilities, from the wake order to file placement. Pane kind is encoded as optional fields, re-branched in every handler. | Message surfaces; the `Paned` tree and divider guards; the preview; pointer; terminal glue; and a pure pane model (A5). | Done: six `pane_view_*` child modules, cleanup task 10; the pane model, which it reads from core, and the terminal glue, a child module of its own, session-b task 5. |
| `PaneContainerView.swift` | 3,543 lines, 69 stored properties, 133 functions | The same twelve. 19 dictionaries keyed by one window handle, cleared by hand in two lists. | One object per preview pane; a terminal coordinator; a per-wake scene value read by draw and hit-testing; the same pane model. | Partly: nine extensions, cleanup task 9; the pane model, which it reads from core, session-b task 4. One object per preview pane, a terminal coordinator and a per-wake scene value: Open; post-session cleanup, structural splits with no behaviour, kept out of the switches to core's layout and to a pushed preview body so a regression stays the switch's. |
| `crates/wolf-ffi/src/lib.rs` | 6,653 lines in one file | About 650 lines of logic among 5,000 of adapters. Each call is described three times: in the bridge module, on the method, and in the README. | Keep the single bridge module so generated output stays byte-identical; move the glue into submodules. `BUILD.bazel` names `src/lib.rs` and needs a glob. | Done: fixes task 2 moved the discriminant modules to `src/discriminants.rs` and made `BUILD.bazel` glob `src/`, and fixes task 3 moved the methods of each opaque type to a module per feature. `lib.rs` keeps `mod ffi` and the types and free functions it names. |
| `AppDelegate.swift`, `WolfWindowController.swift` | 1,250 and 1,156 lines | Two classes that reference each other concretely across about 47 members. Only `TabCore` has a protocol boundary, so only it has a live test. | A session committer, a close coordinator, an open router, a menu controller, a launch restorer; a protocol for the controller's twelve callbacks. | Partly: the launch restorer, session-c task 4. The session committer, close coordinator, open router, menu controller and the controller protocol: Open; post-session cleanup, structural splits with no behaviour, kept out of the switch to session servers so a regression stays the switch's. |
| `crates/wolf-core/src/api.rs` | 2,302 non-test lines, 82 public methods | Mostly delegation; the real logic is `start`, the restart and `block_on_rpc`. About 1,000 lines are comment, with one timeout paragraph repeated about 20 times. | An `NvimSession` owning the runtime, process, liveness and timeout, with one `query` helper for the 25 hand-written wrappers. | Partly: the surface behind `CoreApi`, one `query` helper for the blocking queries whose every error is their fallback, and their timeout stated once, session-c task 1. The `NvimSession` split: Open; post-session cleanup, a structural split kept out of the change that adds the protocol, so a regression stays the protocol's. |
| `crates/wolf-core/src/redraw.rs` | `RedrawHandler::new` takes ten collaborators | The render fold also does persistence, terminal control and wait bookkeeping. It defines `WakeFn`, `TrackedCwd` and the queue types, so nine other modules import `redraw` for them. | Decode notifications into a typed event in one place and dispatch to owners. Move the shared primitives to their own module. | session-b task 2 |
| `runtime/nvim/init.lua` | 2,352 lines, about 60 globals | Internal state is global; some globals exist only after their setup step ran. | A `lua/wolf/` tree along the existing seams, which the bundle already supports for the colorschemes. | Open; post-session cleanup. |

### A5. The pane model is written on both platforms and tested in none of its glue

Done: the pane model in core, with the restore an explicit `RestorePhase` that has failure exits, by session-b task 3. The macOS glue, replaced by the published layout: session-b task 4. GNOME's glue: session-b task 5.

**Medium. Reported by three reviewers independently.**

The pure pane tree exists in Swift and in Rust (D1). The logic that binds it to Neovim does too: ensuring a first pane, applying intents, detecting closes, resolving grids and following the active window. On macOS that is a hand port of GNOME's functions into `PaneContainerView`. In both it lives in methods that hold widgets, so it has no headless test, and both decisions notes say such paths are covered by smokes or by hand only.

That untested band is where R3, the zombie panes and the stranded file opens of C11 all sit. Beside it, each front-end drives launch and restart restore with several `pending` fields advanced from many functions, an implicit state machine with no failure exit.

**Change.** One pure pane model that owns the tree, the bindings, the active pane, the drawer and the zoom. Its transitions take a snapshot view and return effects, such as "focus this window" or "capture that pane", for thin glue to perform. Make the restore sequence an explicit enum with a failure exit. In a shared crate it serves both front-ends (D1); even per platform it turns about 500 lines of glue into testable code.

### A6. The bridge's contract has four gaps

Done: review-2 task 6 and pre-session tasks 5 and 6. The application-state builder row: Superseded: session plan, c3 replaces the state model it builds.

| Gap | Detail | Status | Done |
| --- | --- | --- | --- |
| **A panic aborts every tab.** | The release profile is `panic = "unwind"`, the shims are `extern "C"`, and no crate uses `catch_unwind`. A panic in any of 98 bridged methods is `SIGABRT` for every window. No reachable panic was found except C5. Funnel the methods through one helper that catches, logs, marks the core dead and returns the neutral value. | Verified | pre-session task 5 |
| **Nothing checks the committed bindings.** | Swift compiles against the committed header, and C linkage carries no types. A signature changed in `lib.rs` without regenerating still compiles and links, then corrupts arguments. Generate into a temporary directory in a test and compare. | Verified | review-2 task 6 |
| **Application state crosses through a process-global builder.** | About 860 lines, 16 free functions and five discriminant tables feed a scratch tree post-order, and three pure queries read it. It is safe only because every caller re-feeds first. A serialized value would cross as one string. | Reported | Superseded: session plan, c3 replaces the state model it builds. |
| **Discriminants are kept by hand in four places.** | Only `command_kind` is checked mechanically. Swift's decoders fail open: an unknown close answer decodes to "no answer", which closes unchecked. `AppMenu.Tag` is an unchecked fifth copy for menu items. | Reported | pre-session task 6 |

The decisions note also says the wake fires on a tokio worker. It can fire synchronously on the main thread inside a bridged call, which is safe only because the Swift thunk always defers. That invariant should be written down.

Done: review-2 task 16 records the wake rule in [`wolf-ffi-decisions.md`](../crates-wolf-ffi-src-decisions.md#the-wake-is-a-registered-c-function-pointer-not-extern-swift).

### A7. One contract in two languages, checked by neither

Done: the name-list test by pre-session task 7, and the one `wolf_windows` notification by session-b task 2.

**Low to medium. Reported; the arity check is the reviewer's.**

The Lua-to-Rust contract is 19 notifications and two requests. A reviewer checked every one and they agree today. Nothing enforces that: no test asserts that each helper core calls exists in `_G`, or that each notification `init.lua` sends has a decoder, and a mistyped helper name comes back as an error reply the pump discards (C2).

The per-window state arrives as three notifications with three delivery disciplines, one scheduled and suppressible and two immediate, which core joins by window handle while tolerating either order. Nine call sites re-emit by hand with comments calling the order load-bearing.

**Change.** One scheduled `wolf_windows` notification carrying everything per window. One test that walks both name lists.

### A8. A multi-tabpage model nothing uses

Done: session-b task 1.

**Low. Verified by search.**

Both front-ends run one tabpage per Neovim. Core, the bridge and `init.lua` still carry `create_tabpage`, `set_current_tabpage`, `close_tabpage`, `cwd_for_tabpage`, two input events, per-tabpage payloads on hot emit paths, and a paragraph of scoping rules in the architecture spec. No front-end calls any of it.

**Change.** Delete it, and simplify the snapshot contract's tabpage rules with it.

## Duplication

### D1. Two thirds of the macOS seam logic has a Rust twin

Partly done: the core halves of the pane-tree and pane-model hoists of change 6, by session-b task 3, in `wolf-core` rather than a new crate. Their macOS halves: session-b task 4. Their GNOME halves: session-b task 5. The terminal-frame and arithmetic hoists of changes 5 and 7: Open; post-session cleanup, since neither is pane-model work, no session delivery touches the terminal frame's crossing, and change 7 needs a decision on the GUI-free crate session-b task 3 declined.

Change 2: session-b task 6. Change 3: tree validation by session-b task 3 and what a saved tab holds by session-b task 6; its caps and directory rule: macOS's, session-c task 4, which has no caps and keeps `RestoreSeam`'s directory rule; GNOME's: session-c task 5, which has no caps and keeps `workspace::launch_decision`'s directory rule.

Change 1, the preview cluster: session-b task 7. Change 4's core half: session-c task 2, in which `request_close_tab` and `request_unsaved` ask no Neovim that is not `Alive` and a session server's `end` asks through them.

Change 4's front-end gates for a tab on a session server, where such a tab detaches unasked: macOS's, session-c task 4, and GNOME's, session-c task 5. For a tab whose Neovim ends with it, macOS's and GNOME's: Open; folded into the session plan's c7.

**Medium, structural. Reported in detail; the cases cited were verified.**

The GNOME decisions note says several seams are deliberate ports of a macOS counterpart, "so the two front-ends can be compared as values". A reviewer paired every seam:

- About 2,700 of 4,080 Swift seam lines have a counterpart in about 3,550 lines of Rust.
- The tests are ports too: about 9,700 Swift lines against about 21,000 Rust lines, often with matching names.
- Keeping the state model in Swift costs a further 1,200 lines of codec and bridge builder.

A GUI-free Rust crate that both front-ends already depend on sits beside all of it.

The ports have no reference side, and nothing checks that they agree. The drift found in this review came from exactly this layer: C3, C4, S3, the divider and pane-size rows of C11, and the preview cadence of P8. Smaller cases: the scrollbar inset is 2 px on one platform and 6 px on the other while a README says the rules are the same, and `cursor_colors` is duplicated Rust to Rust between `wolf-gnome` and `wolf-ffi`, kept identical by a comment.

**Change.** Hoist by value for cost, not all at once:

1. The preview cluster (A2).
2. The crash-restart restore, into `restart_nvim` (C4).
3. The launch-restore policy (C3).
4. The close gate, into core's two request calls.
5. Terminal frame work: one call for the changed rows, and cells resolved in the frame.
6. The pane tree cluster and pane model (A5), in a new GUI-free crate under the same forbidden-dependency gate, so core's surface stays about Neovim.
7. The small arithmetic, such as cell metrics, statusbar layout and scrollbar thumb, in that same crate.

Keep native what is native: key tables and input methods, glyph attributes, window stacking, AppKit tab-group handling, and the dispatch tables.

### D2. One list view, written three times on each platform

Done: pre-session tasks 2 and 3.

**Medium. Reported, with diffs.**

On macOS the file picker, the command palette and the buffer picker share their layout constants, search bar, key handling and selection code verbatim; two of them differ in 128 lines, mostly comments. On GNOME the three overlays repeat about 200 lines each, and their bugs exist in triplicate: the stale Enter of C11, and a selection that scrolls out of view.

**Change.** One list component per platform, taking a row source and an activation closure.

### D3. Smaller duplication

Partly done: the real-Neovim test-target row, by the `wolf_nvim_test` macro of cleanup task 5, the `wolf-ffi` test-helpers row, by prep task 3, and the spawn-and-bind row, by session-a task 1. The GNOME liveness-gate row: Open; post-session cleanup, since session-b task 8 left each gate guarding a call it still refuses. The rest: Open; post-session cleanup.

| What                                                   | Copies                                                                                                            | Where                                                                        |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| The wake channel: a static, a setter and a thunk       | Five on each side of the bridge, four more in GNOME                                                               | `crates/wolf-ffi/src/lib.rs:1590`, the five `*WakeBridge.swift` files        |
| The `setup_*` function body                            | Twelve, differing in a helper name; the chain that calls them is copied into `start` and the restart              | `crates/wolf-core/src/nvim.rs`, `api.rs:449` and `:2136`                     |
| The recency store                                      | `RecentDirs` and `CommandMru` differ in a table name, a key and a limit; `MruStore` is a third variant            | `crates/wolf-core/src/recent_dirs.rs`, `command_mru.rs`, `mru.rs`            |
| Spawn a session, bind it, remove it on failure         | Four                                                                                                              | `crates/wolf-core/src/terminal.rs:579` and `:634`, `api.rs:1280` and `:1835` |
| The terminal cell, cursor and scrollbar types          | Three layers, field for field                                                                                     | `wolf-vt`, `wolf-core`, the bridge                                           |
| The snapshot-and-wake session state                    | Hand-copied between file search and content search; the note tells new code to "adopt" a pattern that has no type | `crates/wolf-core/src/files.rs`, `search.rs`                                 |
| The liveness gate before a blocking call               | Ten in one GNOME slice, which is how the tree's click came to have none                                           | `crates/wolf-gnome/src/`                                                     |
| Home-directory abbreviation; the "Preview: name" label | Three each                                                                                                        | core, `CwdTitleSeam.swift`, `title.rs`                                       |
| A real-Neovim test target                              | 124 hand-written stanzas, 3,019 lines of `BUILD.bazel`                                                            | T5                                                                           |
| Test helpers in `wolf-ffi`                             | `char_key` 26 times, `send_ex_command` 24, 179 hand-rolled poll loops                                             | T5                                                                           |

## Tests, gates and build

The suites are large, about 164,000 lines in test directories and 36,000 inline, and their foundations are good: a real pinned Neovim, real ptys, a real compositor, state isolation funnelled through one place, and every download pinned by hash. A reviewer checked mechanically that no test file is unwired. The gaps are at the edges.

| # | Finding | Detail | Status | Done |
| --- | --- | --- | --- | --- |
| T1 | **The two platforms build with Rust toolchains far apart.** | Bazel pins 1.85.0 (`MODULE.bazel:47`). The flake takes `stable.latest` (`flake.nix:35`), 1.99 by the retrospectives. No `rust-version` is declared, so Linux clippy can demand an API macOS cannot compile, and the `notify-types` hold exists only as a lockfile line. Pin one version on both sides. | Verified | review-2 task 8 |
| T2 | **Nothing tests more than two cores or three tabs.** | The scale model has no automated signal for thread, descriptor or process growth. Add one test that starts about 16 cores, drives each, shuts them down in mixed order and checks the counts return to baseline. | Reported | review-2 task 7 |
| T3 | **The security guards are thinly tested.** | No hostile file name is ever opened (S1). The preview server has no test for an empty root, a symlink leaving the root, or a foreign `Host` (S4, S5). | Reported | Partly: hostile names by review-1 task 1, the empty root and a foreign `Host` by review-1 task 6. A symlink leaving the root: Superseded: the browser preview is removed (prep task 1). |
| T4 | **Flaky tests have no owner.** | Four retrospectives ask for a ledger; `notes/known-flakes.md` does not exist. One of the flakes is probably C8. | Verified | cleanup task 1 |
| T5 | **Test plumbing is copied, not shared.** | No Bazel macro, so a shared attribute means editing 124 stanzas. Swift test sources are literal lists where the same file globs its library. The `wolf-ffi` suite re-implements its harness in every file. | Reported | Done: the macro, `9cfc875`; the rest by prep task 3 |
| T6 | **Waits are sized by time.** | Fixed settles of 100 to 300 ms, about 660 fixed sleeps in the compositor smokes, and no cap on test threads, so a machine with N cores can run N squared Neovims. `wait_for_flush` reads its baseline after the input was sent. | Reported | Partly: the thread cap and `wait_for_flush`'s baseline by pre-session task 17. The fixed settles and sleeps: Open; post-session cleanup. |
| T7 | **The gate has holes.** | No `--locked`, and `.bazelrc` sets `lockfile_mode=update`, so a gate can pass on a lockfile it rewrote. The release bundle and the Nix package are never built by a gate. macOS lint skips the test code. `wolf-ffi` tests that find no Neovim pass silently. | Verified in part | Done: review-2 task 6; the release bundle by prep task 4 |
| T8 | **Pins are synchronized by hand.** | libghostty-vt, Neovim, ripgrep, Zig and the grammar revisions are named separately for Nix and Bazel with no parity check. One `pins.json` read by both would remove about 1,400 lines of scanners. | Reported | Open; post-session cleanup. |
| T9 | **"Last verified at commit" is not verified.** | The checker tests only that the value is 40 hex digits. [`wolf-gnome-decisions.md`](../crates-wolf-gnome-decisions.md) is 176 commits behind its crate, [`wolf-core-decisions.md`](../crates-wolf-core-decisions.md) 99, and 30 of 72 notes still carry the commit that created the scheme. The files a reader is told to trust first are the stalest. Check ancestry and report the distance, or move the stamp to each section. | Verified | Open; post-session cleanup. |
| T10 | **Prose is growing where the limits do not apply.** | Plain comments, which the linter caps at two lines, are 2 to 5% of lines. Doc comments, which are exempt, are 27 to 29%. Each test file is described in its header and again in a 48 to 75 KB README. Of the last 400 commits, 132 are documentation and 110 are retrospectives, against 141 of code. | Verified in part | Superseded: the documentation model in `CLAUDE.md` § Documentation. |

## Documentation that disagrees with the code

The repository's rule is that such a disagreement is a defect in one of the two. These were found in passing; the code is right unless the row says otherwise. The `Settled` column records each row's outcome.

| Document | Says | Code | Settled |
| --- | --- | --- | --- |
| [`architecture.md`](../../specs/architecture.md), decision 10 | No user-config source path is added | `init.lua` loads `init_user.lua` last | Fixed in review-2 task 16 |
| [`architecture.md`](../../specs/architecture.md) | The snapshot is a complete, paint-ready frame | Not between redraw batches (R1) | Fixed in review-2 task 16; R1 by split-frames task 13 |
| [`application-state.md`](../../specs/application-state.md) §5 | Launch recreates every window | GNOME caps it (C3) | Fixed in review-2 task 16; C3 is superseded by the session plan |
| [`wolf-core-decisions.md`](../crates-wolf-core-src-decisions.md) | The browser preview is blank after a restart until the command is run again | Re-running reuses the server and its stale handle, so it never recovers. The code is wrong; give the server the shared handle | No longer holds: review-1 task 6 records the spawn-time handle as a present limitation. The server is not given the shared handle |
| [`wolf-core-decisions.md`](../crates-wolf-core-src-decisions.md) | Cancelling a search kills ripgrep | Not before the child is published (R4) | Fixed in review-2 task 16; R4's cancelled search by pre-session task 15 |
| [`wolf-ffi-decisions.md`](../crates-wolf-ffi-src-decisions.md) | The wake fires on a tokio worker | Also on the main thread inside a bridged call | Fixed in review-2 task 16 |
| [`wolf-gnome-decisions.md`](../crates-wolf-gnome-src-decisions.md#threading-and-the-wake) | Three one-shot timers exist | Four | Fixed in review-2 task 16: the crash banner's auto-dismiss is the fifth |
| `crates/wolf-gnome/src/README.md` | Tabs never move to another window | Comments in `tab_bar_slot.rs` describe a tab dragged in | No longer holds: `af25493` removed "never move", and `995959d` added the move between windows |
| `crates/wolf-macos/Sources/WolfKeyMap/README.md` | The scrollbar thumb follows the same rules as GNOME's | Different insets | Fixed in review-2 task 16 |
| `notes/feat-list.md` | macOS restores no more than GNOME after a crash | macOS restores the directory (C4) | Fixed in review-2 task 16; C4's working directory is superseded by the session plan |
| `crates/wolf-core/src/input.rs` | `fnameescape` mirrors Vim's; a failed `saveas` is logged | Neither (S1, C2) | No longer holds: `af6019d` deleted `fnameescape`, and `bd3f7e9` reports a failed `saveas` |
| `crates/wolf-core/src/browser_preview.rs` | `abort` is the path `shutdown` uses | `abort` has no caller | No longer holds: `c8f62b0` removed `abort` |
| `crates/wolf-core/src/recent_dirs.rs`, `command_mru.rs` | One transaction | Three statements. The code is wrong | No longer holds: `c4e239c` rewrote both docs to three autocommit statements; R4's race by pre-session task 9 |
| `crates/wolf-core/src/nvim.rs`, `redraw.rs` | `wolf_current_file` has two arguments; `wolf_preview` sends triples | Four, and four-tuples | Fixed in review-2 task 16 |
| `PaneTree.swift` | A remove re-equalizes | It renormalizes proportionally | Fixed in review-2 task 16 |
| `runtime/nvim/README.md` | User settings override every Wolf default | The setup steps install their mappings afterwards | Fixed in review-2 task 16 |

Several source comments also narrate history ("now also fires", "moved from `app.rs`") or count callers, which the repository's own rules forbid.
