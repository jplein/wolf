# wolf-core/src decisions: search

Last verified at commit `14b2581c898a58ddc364628bb88535ebfcb8394a`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

## The content-search ceiling

Core holds every content-search match and projects them into the rows both front-ends draw, so core bounds the work:

- **The match cap.** Core counts matches across every `rg` run of a search, and at the `end` event of a file whose matches would take the search past `SEARCH_MAX_MATCHES` it keeps the matches up to the cap, kills the running `rg` and sets `SearchState::truncated`. That stop records no error, and a search of exactly the cap is not truncated. Core counts, rather than passing rg `--max-count`, because that flag caps each file and not the search. Which matches survive follows the order of the runs and rg's emission order within one, which is not sorted across files.
- **A file's matches wait for its `end`.** A search of the list drops a binary file's matches at its `end` event ([below](#content-search-over-the-list)), so each file's matches are held until then and published together, in a walk too. The held matches stop growing one past the room the cap leaves, so a file with more matches than that costs no memory past it, though `rg` reads the rest of the file before the stop.
- **The file-size limit.** A walk's rg gets `--max-filesize SEARCH_MAX_FILESIZE`, and a search of the list skips a listed file longer than the limit, by the length its listing read, since rg applies no limit to a path it is given. The picker's list has no limit to share. An `rg --json` event carries the whole matched line, so the limit bounds the longest line core reads, and it keeps a large generated file from filling the cap ahead of the files a person wrote. A skipped file does not set `truncated`, as depth pruning does not set `FileSearchState::truncated`.
- **The line window.** Each `SearchMatch` stores at most `SEARCH_LINE_CONTEXT` characters each side of its first match, which is itself cut to that many. The size comes from the sidebar: the widest macOS budget, at `EditorSplitViewController.maxThickness`, measured 102 characters, and GNOME's paned sets no maximum. For any budget below `SEARCH_LINE_CONTEXT`, `context_window` gives the same over the stored window as over the whole line, unless the first match is longer than that.
- **The range clamp.** `match_from_event` clamps every rg range to the stripped line and drops the empty ones: rg's range on a CRLF line can end past the stripped text, as `world.*` takes the `\r`, and a pattern like `^` reports an empty range. This runs before `line_window`, whose own clamp to its window does not replace it: a range with no text in the line, as a leading `^` or a CRLF line's `\r` gives, would otherwise place the window. A match left with no range is stored as the line's head.
- **The budget clamp.** `SearchProjectionCache::projection_for`, behind `SearchSession::projection`, clamps the budget to `SEARCH_MAX_BUDGET`, one below `SEARCH_LINE_CONTEXT`, since GNOME's budget has no maximum. A budget as wide as a stored line returns it whole with no ellipsis, though core cut it. The shortest window core stores for a line it cut is the head of a match with no range, exactly `SEARCH_LINE_CONTEXT` characters, so a budget of that many drops its ellipsis. Clamping in core rather than in GNOME's `char_budget` covers both front-ends.
- **The projection clamp.** `context_window` clamps ranges to its line too: on macOS its panic would sit inside the bridged `FfiSearch::projection`, whose guard logs it and returns an empty projection.
- **The projection.** `SearchSession::projection` carries at most `SEARCH_MAX_ROWS` line rows, so what a version costs a front-end does not grow with the matches. The session, not the bridge, memoizes it on version and budget: macOS reads once per version, so a bridge memo never hits, while GNOME reads it for its rows, its status line and each collapse toggle.

## The file-search rescan: a watcher and nvim events, walk-then-swap

A live `FileSearch` session rescans on a `notify` filesystem watcher, which is the immediate path for any change on disk, on the `wolf_fs_changed` notification from nvim, and on a core terminal pane losing focus. Each feeds `SearchRegistry::notify_fs_changed`, and the registry is the seam the watcher plugs into without touching the sessions. Its targeted invalidation spares the rescan both a refocus-edge dependency and a listing per refocus.

The watcher watches a root recursively while a live registry entry has it. The watched set is re-derived from the live entries on every register and every prune rather than counted separately, for the same reason the registry has no unregister handshake (below). When a root's watch goes live it forwards that root once, because the session's listing may have started before the watch existed and a change in that gap would be lost.

A watcher remove or rename forces a rescan, since it may take a listed file away. A create or modify relies on `needs_rescan`'s `seen` check in an untruncated session, and a `.gitignore` edit forces, since it changes what either rule lists.

Every event is first judged by the walk's own rules — the excluded names, the depth cap, `skip_dirs` and the gitignore chain ([how the filter replays it](../crates/wolf-core/src/files.rs.md#the-gitignore-chain)). A `cargo build` under an ignored `target/` would otherwise cause a stream of rescans, and judging by the walk's rules means a dropped event is never one the walk would list.

Of the nvim triggers, path-carrying buffer events (`BufWritePost` conditional, `BufFilePost`/`BufDelete` force) cover changes nvim makes itself; path-less refocus-edge force events (`ShellCmdPost`/`FocusGained`) catch mutations that fire no buffer event — a `:!git mv`, an external terminal or Finder while the app is unfocused. Core adds a path-less force of its own, a terminal pane losing focus (`terminal_focus(id, false)`), which covers a command run in a terminal pane, the drawer's included: every exit from one passes a focus loss.

A session listed by [the git rule](../../specs/project-files.md#1-the-git-rule) also rescans when its repository's state changes, which no watcher event shows. The watcher drops every event under `.git/`, where a checkout, a `git add`, a `git rm` and an `info/exclude` edit write. The repository of a subdirectory root, a linked worktree or a submodule, and a `.gitignore` above the root, also lie outside the root's watch.

So the watcher thread polls: every `REPO_STATE_POLL` while it watches any root, it stamps the files each watched session's git listing recorded, and forwards each changed one once as a forced event. A stat poll covers all of these cases alike, with no watch descriptors to share and no wait on FSEvents.

A git listing stamps each repository's index, `HEAD` and `info/exclude`, and the `.gitignore` files above the root, before it reads them, so a change during the read shows at the next poll. A rescan records the stamps even when it lists the same files and keeps the entries: a `git commit` rewrites the index and lists the same files, and the poll would otherwise forward the index at every interval. Only sessions with `watch` set are polled, so `WOLF_FS_WATCH=0` leaves a session on the nvim triggers alone.

A rescan waits for the session's first listing to reach `complete`, so that its swap never races the first listing's publishes, with no deadline: a git listing has no budget, and a rescan dropped at a deadline would lose a change made during a long first listing. The wait ends when the session is cancelled.

A session whose walk stopped at its entry cap or time budget rescans only on a forced event. Its listing lacks files by design, so a file absent from it is no news of a new file, and its re-walk would reproduce the same truncated list: under a home-directory root, every write of an unlisted file would cost a full walk. A forced event still rescans it, because a remove or rename can take a listed file away.

The debounce is a trailing edge: the registry decides a burst once it has gone the debounce window without an event. A window fixed from a burst's first event would split a burst longer than the window, such as a `git checkout`, into back-to-back rescans in every session it touches. A pure trailing edge re-arms on every event, though, so a listed file written steadily, such as a log under a home root, would postpone a pending delete's rescan for as long as the writes go on. So the decision falls due at the latest `RESCAN_MAX_WAIT_WINDOWS` windows after the burst's first event.

The refocus-edge triggers stay beside the watcher because the edges are human-paced and the debounce plus the equality skip bound each to at most one no-op rescan, and because they are the only path when the watcher cannot run or FSEvents drops its events (see [the limitations](../crates-wolf-core-src-decisions.md#present-limitations)).

A rescan is list-then-swap, never streaming: it collects into a local vec, sorts it by `files::entry_order`, and takes its `ListChange` against the entries, the positions it removes and the entries it adds. When that change is not empty, or `truncated` differs, it swaps the vec in under one short write lock, bumping `version`, and the change is what a served search sends ([Sessions](../../specs/sessions.md#searches)).

It swaps in the vec it listed rather than applying the change, so a test that compares a client's list with the server's checks `ListChange::apply` against a list it did not make.

An empty change with the same `truncated` keeps the entries and their tree, and builds no tree index. It replaces only `FileSearchState::ranks`, bumping `version`, when the fresh MRU seed ranks the files differently, and bumps nothing when it does not, so a no-op event — a `:bdelete` of a still-existing file — causes no UI churn.

The list is in path order, whatever order the walk or the index gives, so that a re-list compares it position by position and an open, which changes only the MRU seed, changes only the ranks. A seed at the head of the list would move a file at every open, which a server would send as a change. A file that leaves the recent list, as an open evicts one when the store holds `mru::MRU_LIMIT` files, keeps its path position and loses its rank at the next re-list, so the empty query orders as a fresh listing does.

The registry holds strong handles to each session's state; its liveness signal is the session's existing `cancel` flag, which `Drop` sets. Dead entries are pruned on every register and every notify, so a closed picker or sidebar stops costing rescans after at most one more event. Do not add a separate unregister handshake — the flag is already the single cancellation truth, and a second signal could disagree with it.

## Publishing a file search

A file search publishes on a timer, every `SearchBounds::flush`, rather than every fixed count of entries. A count publishes in proportion to the listing, so a walk at the entry cap bumps the version hundreds of times, and each bump costs every front-end a refresh on its UI thread. A timer bounds the publishes by the listing's duration, and a fast listing of a small project publishes once.

The tree index is built on the listing's thread and published with each version as `FileSearchState::tree`, so no front-end builds one on its UI thread, and the macOS bridge and GNOME's tree read the same index. The listing's thread keeps a `TreeIndexBuilder` and extends it by each batch, splitting and deduplicating only the batch's entries and re-sorting only the directories the batch added to, so no publish repeats that work for the whole index. The clone each publish makes still copies the whole index, so a publish costs in proportion to the listing, not to the batch.

Each publish clones the index into a new `Arc` before it takes the write lock, which only swaps the `Arc` in, so the lock stays short and a reader holding the previous index keeps it unchanged. A rescan, which swaps once, builds its index whole before its swap.

Each publish sorts its batch by `files::entry_order` and merges it into the entries with `ListChange::apply`, moving entries and cloning none, so every version is in path order. A session client applies an addition with the same function, so a first listing's list is built by the code that mirrors it. A served search also logs each batch as an addition for its sender ([why only a served one](../crates-wolf-core-src-session-decisions.md#searches-run-in-the-server)).

## What a project contains

[Project files](../../specs/project-files.md) says what a project's file list holds. This section records why.

### Reading a repository with gix

Core reads a git repository with the `gix` crate, in `git_listing.rs`, and never runs `git`. On macOS, `/usr/bin/git` without the Command Line Tools opens an install dialog, and no git can ship inside `Wolf.app` as `rg` does: git-scm.com's macOS page leaves binary builds to third parties, and nixpkgs' git links libraries from the Nix store. Bundling one would mean building git from source under Bazel, and a variable naming it for session servers.

A `git` subprocess would not spare the submodule work either: `git ls-files --cached --others --exclude-standard --recurse-submodules` refuses that mode (`fatal: ls-files --recurse-submodules unsupported mode`, git 2.54.0), so a listing would still open each submodule itself. Cargo lists the same set with gix, in `list_files_gix` of its `src/cargo/sources/path.rs`, and `git_listing.rs` takes its shape: the index's entries, then a `dirwalk` that emits the untracked files no ignore rule matches and each repository it meets.

On a generated repository of 251,204 listable files, the layout `file_list_probe` generates, with a warm cache and the median of three runs, `git ls-files` took 0.61 s on macOS and 0.21 s on Linux. gitoxide's CLI took 0.73 s on macOS for the index and the untracked walk together, at a peak of 74.5 MB against git's 70–77 MB.

### Nested repositories

An untracked repository inside the working tree is listed by its own repository's rule, as a submodule is and as cargo does. `git ls-files` shows such a clone as one directory, but the walk lists its files, so a clone inside a project stays listed.

### When the git rule gives way to the walk

A root whose repository gix cannot open is walked instead, under the walk's caps, and so is one whose git listing fails at any step, which logs one warning. A project then still lists, and shows no error. The walk takes the same dedup set, so what the git listing emitted before it failed is not repeated, and the walk only adds to it.

An excludes file that exists but cannot be opened counts as absent, as git treats it: git warns and lists on. gix instead fails the whole listing on any open error but a missing file or a directory (`read_in_full_ignore_missing` in gix-glob 0.30.0's `src/search/pattern.rs`). A macOS Bazel test process has no `HOME`, so gix reads the account's `~/.config/git/ignore`, which the Seatbelt worker denies, and without the skip every git listing in such a test falls to the walk.

`git_listing.rs`'s `skip_unreadable_excludes_file` makes the repository read no global excludes file then. The walk's `ignore` crate drops an unreadable global excludes file silently, so the two rules agree. `an_unreadable_excludes_file_counts_as_absent` in `tests/file_search_git.rs` is the test.

### No cap on a git listing

A git listing has no cap on its count, its time or its depth, so it is complete and never `truncated`. A walk stops at its cap in the order the file system gives, which on Apple's file system is not alphabetical, so which directories go missing is arbitrary. On the generated repository, the first `SEARCH_MAX_ENTRIES_DEFAULT` files of ripgrep's sequential walk, the `ignore` crate's under the walk's rules, held on macOS 21 of the 63 files under `.buildkite/`, `.circleci/` and `.config/`, and on Linux all 63.

Measured with `file_list_probe`, the median of three on a warm cache:

| Platform | Rule                     | Entries | Time to `complete` | Peak memory after |
| -------- | ------------------------ | ------- | ------------------ | ----------------- |
| Linux    | walk, stopped at its cap | 50,000  | 212 ms             | 71.9 MiB          |
| Linux    | git                      | 251,204 | 1,553 ms           | 356.6 MiB         |
| macOS    | walk, stopped at its cap | 50,000  | 403 ms             | 99.0 MiB          |
| macOS    | git                      | 251,204 | 2,589 ms           | 494.1 MiB         |

The peak memory grows with the entries listed, by the same ratio on both platforms, so it is the listing's cost per entry, not gix's. Two and a half seconds for a quarter of a million files needs no guard, and a guard would cut the list as arbitrarily as the walk's cap does.

### What a large list costs

`file_list_session_probe` runs one file search through a `SessionDaemon` in a process of its own, as `wolf internal-server` runs one, with its `SessionClient` in the probe's process. The first table below ran it on the generated layout at 251,204 and 500,204 listable files, under a root of 18 bytes on Linux and 121 on macOS, each a directory under the worker's `TMPDIR`. Every absolute path repeats the root, so on macOS the root adds about 103 bytes to a per-entry figure for each absolute path that figure holds per entry.

The probe triggers a re-list as a checkout does: it sets the modification time of `.git/index` back, its content untouched, and the watcher thread's next `REPO_STATE_POLL` forwards the changed stamp. It opens its typing file, outside the repository, before the search starts, so the first listing's MRU seed holds it.

It then records a listed file in its MRU store and triggers a re-list of the same files, which keeps the entries and sends the ranks alone: the `rerank` line. It triggers once more with nothing changed, which must send nothing: the `unchanged` line. To force the measured swap it records `forced.md`, a second file outside the repository, which the seed adds to the list, and triggers again, so the server swaps and sends that file alone, as one change. The code of commits `ea82ea95` and `97aa118c` sent the whole list instead, marked `reset`.

The server's times come from core's `debug` events `file search listed`, `rescanning file search` and `file search relisted`, which come before the server's send, and its frames from `file search update sent`. Keystrokes are timed as `local_hop` times them, through the server, from before the trigger until after the client applied the update. A counting global allocator counts requested bytes in both processes, and its cost is in every time. The structure bytes and the clone, build, encode and decode times are rebuilt in the client from a copy of its entries after the session ended.

The first table measured the code of commit `ea82ea95`, where each `FileEntry` carried its rank and the probe forced its swap by recording a listed file. Each figure is the median of three warm runs with the defaults, `RESCAN_DEBOUNCE_DEFAULT` and `SearchBounds::flush`: Linux on 32 CPUs, macOS on 12 under Seatbelt. A pair is server / client, or as the row names it:

| Figure                                                       | Linux 251,204                      | Linux 500,204        | macOS 251,204                      | macOS 500,204      |
| ------------------------------------------------------------ | ---------------------------------- | -------------------- | ---------------------------------- | ------------------ |
| `file_list_probe` in process, this session (the table above) | 1,558 ms, 356.6 MiB (1,553, 356.6) | —                    | 2,625 ms, 494.6 MiB (2,589, 494.1) | —                  |
| First listing to `complete`                                  | 1,862 / 1,988 ms                   | 4,194 / 4,447 ms     | 3,627 / 3,691 ms                   | 7,746 / 7,812 ms   |
| Updates the client applied to `complete`                     | 8                                  | 14                   | 18                                 | 34                 |
| Catch-up re-lists, none swapped                              | 1.2 s                              | 2.5 s                | 2.3–3.0 s                          | 5.2–6.3 s          |
| Peak `ru_maxrss` at the settle                               | 509 / 271 MiB                      | 996 / 523 MiB        | 610 / 352 MiB                      | 1,053 / 658 MiB    |
| Search bytes per entry at the settle                         | 464 / 625                          | 457 / 618            | 832 / 950                          | 849 / 968          |
| Trigger to the re-list's start / swap                        | 702 / 2,013 ms                     | 702 / 3,400 ms       | 530 / 3,075 ms                     | 422 / 5,551 ms     |
| Trigger to the client's next version                         | 3,054 ms                           | 5,470 ms             | 3,594 ms                           | 6,703 ms           |
| Extra bytes per entry: re-list / send / receive              | 574 / 931 / 773                    | 576 / 932 / 772      | 949 / 1,137 / 876                  | 951 / 1,138 / 875  |
| Peak `ru_maxrss` after the forced re-list                    | 510 / 507 MiB                      | 996 / 993 MiB        | 786 / 650 MiB                      | 1,546 / 1,282 MiB  |
| Key latency: median before / longest after                   | 12.6 / 758 ms                      | 12.8 / 1,502 ms      | 12.0 / 407 ms                      | 12.0 / 845 ms      |
| Keys over twice the median: count / sum / span               | 1 / 758 / 758 ms                   | 1 / 1,502 / 1,502 ms | 3 / 455 / 2,979 ms                 | 3 / 906 / 1,363 ms |
| Entries: bytes per entry / clone                             | 132 / 36 ms                        | 132.5 / 72 ms        | 235 / 11.5 ms                      | 235.5 / 55 ms      |
| `seen` bytes per entry                                       | 99.7                               | 100.2                | 202.7                              | 203.2              |
| Tree index: bytes per entry / build / clone                  | 221 / 304 / 74 ms                  | 221 / 632 / 165 ms   | 324 / 197 / 18 ms                  | 324 / 406 / 43 ms  |
| Whole-list frame: bytes (per entry)                          | 25.9 MB (103.0)                    | 51.8 MB (103.5)      | 51.7 MB (206.0)                    | 103.3 MB (206.5)   |
| Whole-list frame: encode / decode                            | 142 / 216 ms                       | 278 / 419 ms         | 71 / 104 ms                        | 137 / 202 ms       |
| Frame bytes per entry of `mru_rank` / `display`              | 10.0 / 37.5                        | 10.0 / 37.7          | 10.0 / 37.5                        | 10.0 / 37.7        |

The key latency before the trigger is the editor's own: `local_hop` gave an in-process median of 11.6 ms on the same macOS worker. On Linux one key per re-list stalled, its latency the longest after the trigger; the client's reader thread, which decoded and applied the whole list, also carries the redraws. On macOS the stalls were shorter and spread, with keys of normal latency between them: the span, from the first stalled key's send until the screen showed the last one, ran from 487 to 3,363 ms across the runs at 251,204.

Every run re-listed after its first listing, as the root's watch went live, one macOS run five times; none of the changes below removes that re-list, which swaps and sends nothing.

A person ran the probe with the first table's code on a Firefox checkout at `ac8fd43fe1a8`, 497,618 files. Each figure is the median of runs 2–4 of four. The macOS runs shared the machine with another regina run, at a load of 9–14, so their times are high; their bytes are not affected.

| Figure                                                     | macOS              | Linux              |
| ---------------------------------------------------------- | ------------------ | ------------------ |
| First listing to `complete`, server / client               | 10,256 / 10,338 ms | 4,415 / 4,739 ms   |
| Catch-up re-list, none swapped                             | 8,269 ms           | 2,755 ms           |
| Peak `ru_maxrss` at the settle, server / client            | 1,133 / 738 MiB    | 1,500 / 773 MiB    |
| Trigger to the re-list's swap / client's next version      | 7,024 / 8,648 ms   | 3,690 / 6,317 ms   |
| Peak `ru_maxrss` after the forced re-list, server / client | 1,560 / 1,395 MiB  | 1,500 / 1,242 MiB  |
| Key latency: median before / longest after                 | 11.5 / 1,327 ms    | 12.4 / 1,851 ms    |
| Keys over twice the median: span                           | 5,916 ms           | 2,131 ms           |
| Whole-list frame bytes (per entry)                         | 112.4 MB (225.8)   | 111.9 MB (224.8)   |
| `display` frame bytes per entry                            | 87.9               | 87.9               |
| Encode / decode / tree build                               | 177 / 186 / 599 ms | 352 / 470 / 888 ms |

The code of commit `97aa118c` holds the ranks beside the entries, and that of `aa48b9e3` keeps the list in path order and sends its changes ([above](#the-file-search-rescan-a-watcher-and-nvim-events-walk-then-swap)). The probe ran each at 500,204 files on both workers, under roots of 27 and 28 bytes on Linux and 116 and 124 on macOS. Each figure is the median of runs 2–4 of four, the first of which generated the repository, but for `aa48b9e3` on macOS, the median of the six of nine runs that passed.

The load was 2.9–4.6 on Linux and 2.9–3.4 on macOS for `97aa118c`. For `aa48b9e3` it was 4.7–5.5 on Linux, after 10.7–24.5 over the five minutes before each run from work outside the probe, and 2.0–3.4 on macOS. The whole-list frame is the list as one update, encoded in the client after the session ended: a `reset` under `97aa118c`, one change under `aa48b9e3`.

| Figure                                                            | Linux `97aa118c`       | Linux `aa48b9e3`       | macOS `97aa118c`       | macOS `aa48b9e3`       |
| ----------------------------------------------------------------- | ---------------------- | ---------------------- | ---------------------- | ---------------------- |
| First listing to `complete`                                       | 3,686 / 3,957 ms       | 3,733 / 3,972 ms       | 6,109 / 6,182 ms       | 6,109 / 6,173 ms       |
| Catch-up re-lists, none swapped                                   | 1,794 ms               | 1,594 ms               | 4,820 ms               | 4,707 ms               |
| Peak `ru_maxrss` at the settle                                    | 943 / 546 MiB          | 949 / 575 MiB          | 1,118 / 662 MiB        | 1,114 / 661 MiB        |
| Rank-only re-list: trigger to start / end / client's next version | 702 / 2,544 / 2,545 ms | 702 / 2,406 / 2,406 ms | 317 / 4,999 / 4,999 ms | 432 / 4,967 / 4,967 ms |
| Rank-only update's frame                                          | 80 bytes               | 80 bytes               | 80 bytes               | 80 bytes               |
| Unchanged re-list: trigger to start / end, frames                 | —                      | 702 / 2,254 ms, none   | —                      | 546 / 5,141 ms, none   |
| Forced re-list: trigger to start / swap                           | 702 / 3,045 ms         | 702 / 3,119 ms         | 469 / 5,437 ms         | 535 / 5,588 ms         |
| Trigger to the client's next version                              | 5,128 ms               | 3,274 ms               | 6,561 ms               | 5,684 ms               |
| Forced re-list's frames: count, bytes                             | 1, 51.3 MB             | 1, 203 bytes           | 1, 95.8 MB             | 1, 403 bytes           |
| Peak `ru_maxrss` after the forced re-list                         | 944 / 1,000 MiB        | 1,118 / 577 MiB        | 1,523 / 1,266 MiB      | 1,114 / 661 MiB        |
| Key latency: median before / longest after                        | 12.9 / 1,541 ms        | 12.3 / 160 ms          | 12.0 / 815 ms          | 12.0 / 96 ms           |
| Whole-list frame: bytes (per entry)                               | 51.3 MB (102.5)        | 51.8 MB (103.5)        | 95.8 MB (191.5)        | 99.8 MB (199.5)        |
| Whole-list frame: encode / decode                                 | 242 / 398 ms           | 238 / 366 ms           | 123 / 136 ms           | 134 / 165 ms           |

Under `97aa118c` a `FileEntry` is 8 bytes smaller than in the first table, and the reset frame carries the ranks' 9 bytes in all, not a 10-byte `mru_rank` pair per entry. On macOS that frame is 15 bytes per entry smaller, 5 of them the shorter root; on Linux it is 1 smaller, since the longer root adds 9 to each path. Under `aa48b9e3` the whole-list frame grows by the longer roots alone, 1 byte per entry on Linux and 8 on macOS.

A re-list of the same files builds no tree index, so under `97aa118c` its start to end, 1,842 ms on Linux and 4,682 ms on macOS, is shorter than the forced re-list's start to swap, 2,344 and 4,968 ms, and the catch-up re-lists are shorter than the first table's. Through the server it sends the 80-byte update, which the client applied within half a millisecond of its end, with no tree rebuilt. The first table records no load, so its other differences from `97aa118c`'s are not attributed to the change.

Against `97aa118c`, `aa48b9e3`'s forced re-list reaches the client's next version 1,854 ms sooner on Linux and 877 ms sooner on macOS. Its start to swap, 2,417 and 5,053 ms, is within 4% of `97aa118c`'s; what went is the gap from the swap to the client, from 2,083 to 155 ms on Linux and from 1,124 to 96 ms on macOS. It sends `forced.md` and the ranks in one frame of 203 bytes on Linux and 403 on macOS, and the unchanged re-list sends no frame.

The longest key after the trigger fell from 1,541 to 160 ms on Linux and from 815 to 96 ms on macOS. Each run had one key over twice the median, that longest one, but a macOS run that had two, over a span of 1,116 ms. The client still extends its tree index by the addition and clones the whole index, which the `structures` line times at 172 ms on Linux and 38 ms on macOS; the figures do not split the rest of the stall.

The client's peak `ru_maxrss` after the forced re-list stays at its settle's, where the reset raised it to 1,000 MiB on Linux and 1,266 on macOS. The server's on Linux rose from 944 to 1,118 MiB, and its re-list's extra bytes are 652 per entry against the first table's 576; the figures do not attribute that.

Three of the nine macOS runs, all within about five minutes of the repository's generation, failed at the forced re-list's step because its marks did not all arrive, and printed no detail. A guess, not measured: an FSEvents catch-up re-list that began before the trigger read the index's stamp after it and swapped `forced.md` in, leaving the trigger nothing to re-list. The probe prints the marks around the trigger when that step fails.

The changes these figures weigh, ranked by the cost the first table measures for each, largest first. The first and the last are in the code, and the figures decide none of the others:

- **A sorted list that sends only the changes.** In the first table the swap to the client's next version took 1,041 and 2,070 ms on Linux and 519 and 1,152 ms on macOS, 67–74% of it the reset's entries' clone, encode, decode and tree build; the `aa48b9e3` columns measure what is left. The re-list itself stays, 2.4 s on Linux and 5.1 s on macOS from start to swap. A change too large for one frame is split across frames that the client applies as one ([why](../crates-wolf-core-src-session-decisions.md#searches-run-in-the-server)), so no list size passes `wire::MAX_FRAME`.
- **A tree index that removes a file.** A re-list builds the whole index in the server before its swap, and `Mirrors::apply_file` rebuilds it from a clone of the client's entries for an update that removes: 304 and 632 ms on Linux, 197 and 406 ms on macOS, each time. An update that only adds extends the client's index.
- **A persistent structure with a cheap clone.** Every publish on the server and every update on the client that changes the list clones the tree index over the list so far, up to 165 ms on Linux and 43 ms on macOS at 500,204, and the forced re-list's addition still costs the client that clone. A served search also clones each first-listing batch into its log, and the client clones its entries for an update that removes.
- **Each path held once.** The `seen` set holds about 100 bytes per entry on Linux and 203 on macOS, `display` beside `path` costs 37.7 bytes per entry in the frame, and the index holds its own copies. The client's search bytes exceed its entries and one index by more than a second `tree_bytes`, since `Mirrors::apply_file` keeps its builder's index and publishes a clone of it.
- **The ranks beside the entries.** In the first table each entry carries its rank: a 10-byte `mru_rank` pair per entry in the frame, and 8 of a `FileEntry`'s 56 bytes. An open recorded between listings then reorders an otherwise equal re-list, which swaps and sends the whole list. `FileSearchState::ranks` holds the ranks by position instead, and a re-list of the same files sends them alone.

### The walk and content search

Outside a git working tree, the walk and content search's `rg` follow one set of ignore rules, `files::PROJECT_IGNORE`, so the two agree on the ignore files; [§6](../../specs/project-files.md#6-content-search) names where they still differ. In a git working tree the search reads the list itself ([below](#content-search-over-the-list)). The Markdown-only search takes its extensions from `markdown::MARKDOWN_EXTENSIONS`.

`rg` follows the walk, not the other way round. The walk reads `.gitignore` outside a repository too (`require_git(false)`), and `WatchFilter`'s replay of [the gitignore chain](../crates/wolf-core/src/files.rs.md#the-gitignore-chain), the rescan tests that prime through `.git/info/exclude` in a directory that is not a repository, and the non-repository fixtures all rest on that. Moving `rg` takes only `--no-require-git` and `--no-ignore-dot`.

Measured on the pinned ripgrep 15.2.0, outside any repository: by default `rg` reads `.gitignore` only inside a repository, and reads `.ignore` and `.rgignore`. `--no-require-git` makes it read `.gitignore` as the walk does, and `--no-ignore-dot` turns off both `.ignore` and `.rgignore`, neither of which the walk reads. Its other defaults already read the global excludes, `info/exclude` and the parents' rules, as the walk does.

The extensions are the ones the pinned Neovim's filetype detection names `markdown`. It names none in upper case, but the Markdown-only search matches them case-insensitively, so a `README.MD` is searched. `mkdown` and `mdx` get no filetype and `rmd` gets `rmd`, so none of them is Markdown here.

A walk's Markdown-only search passes one `--iglob` per extension, so an upper-case extension is searched as the preview renders it. `rg` applies every `--iglob` after every `--glob` (ripgrep's `crates/core/flags/hiargs.rs`, `fn globs`), so the `EXCLUDED_DIR_NAMES` exclusions do not come last; they still prune, because each matches the directory itself and `rg` never descends into it. The exclusions stay case-sensitive `--glob`s, as the walk's `EXCLUDED_DIR_NAMES` comparison is.

### Content search over the list

When the root lies in a git working tree whose repository opens, a content search lists the project through `files::list_files`, the listing a file search makes, on a thread of its own, and runs the pinned `rg` over the listed files it reads. The paths go to `rg` relative to the root, with the root as its working directory, in batches of at most `RG_BATCH_BYTES` of arguments, one `rg` at a time. Elsewhere one `rg` walks the root, as [above](#the-walk-and-content-search).

The mechanism was chosen on the repository `file_list_probe` generates, 251,204 listable files, where each of 250,000 `.ts` files holds `return` on two of its eight lines and every thousandth also holds `zebrafish`. A search for `return` stops at the cap, so its "complete" is the match past `SEARCH_MAX_MATCHES`, and `zebrafish` makes every mechanism read every file. "Batches" ran the pinned `rg` 15.2.0 through `xargs` over `git ls-files`, the index first, as `git_listing::list` emits it. Each figure is the range of three runs on a warm cache.

macOS, 12 CPUs, under Seatbelt:

| Mechanism                                                           | `return`: first / complete | `zebrafish`: complete                              |
| ------------------------------------------------------------------- | -------------------------- | -------------------------------------------------- |
| One `rg` walk                                                       | 4–31 ms / 29–89 ms         | 5.3–7.0 s; 8.2–8.7 s in a later session            |
| Batches of 64 KiB, one at a time                                    | 25–32 ms / 49–61 ms        | —                                                  |
| Batches of 256 KiB, one at a time                                   | 29–73 ms / 53–100 ms       | 7.7–8.0 s (the later session)                      |
| Batches of 256 KiB in `git ls-files -co` order, 1 / 2 / 4 at a time | —                          | 9.5–10.0 / 8.2–9.1 / 8.5–8.8 s (the first session) |
| `git grep --untracked --exclude-standard -I -n --column`            | 799–933 ms / 825–962 ms    | 7.7–7.9 s                                          |

Linux, 32 CPUs:

| Mechanism                                       | `return`: first / complete | `zebrafish`: complete               |
| ----------------------------------------------- | -------------------------- | ----------------------------------- |
| One `rg` walk                                   | 1–2 ms / 3–4 ms            | 160–161 ms                          |
| Batches of 64 KiB, one at a time                | 19–22 ms / 21–24 ms        | 1.33–1.35 s                         |
| Batches of 128 KiB, 1 / 2 / 4 at a time         | —                          | 1.06–1.09 / 0.65–0.67 / 0.45 s      |
| Batches of 256 KiB, 1 / 2 / 4 at a time         | 33–34 ms / 35–36 ms        | 0.93–0.98 / 0.57–0.60 / 0.40–0.42 s |
| Batches of 1 MB, 1 / 2 / 4 at a time            | —                          | 0.78–0.79 / 0.52–0.54 / 0.39–0.41 s |
| Batches of 256 KiB, 2 at a time, absolute paths | —                          | 0.62–0.63 s                         |
| `git grep`, as on macOS                         | 248–283 ms / 252–290 ms    | 0.66–0.92 s                         |

Through core, `content_search_probe` gave these medians of three warm runs, each a literal, case-insensitive search over all files:

| Platform | Word        | One `rg` walk: first / complete                        | Batches over the list: first / complete |
| -------- | ----------- | ------------------------------------------------------ | --------------------------------------- |
| Linux    | `return`    | 1 / 5 ms                                               | 23 / 30 ms                              |
| Linux    | `zebrafish` | 5 / 157 ms                                             | 23 / 930 ms                             |
| macOS    | `return`    | 2 / 36 ms, and 2 / 28 ms later in the session          | 17 / 48 ms                              |
| macOS    | `zebrafish` | 68 / 5,742 ms, and 155 / 7,055 ms later in the session | 33 / 7,366 ms                           |

Why this mechanism:

- **Not `git grep`.** It needs a `git`, which a Mac may lack ([above](#reading-a-repository-with-gix)). Git 2.55.0 refuses `--untracked` with `--recurse-submodules`, so it cannot search a submodule's untracked files. Its output carries no `--json` submatch ranges, and it was the slowest to a first result on both platforms, because it reads the untracked files before it prints.
- **The common word stays fast.** A listing emits the index first, so batches reach a first result and the cap within tens of milliseconds of the walk.
- **One `rg` at a time.** On Linux a full read waits on core's listing, which `file_list_probe` [measured](#no-cap-on-a-git-listing) at 1,553 ms with its tree index, so two or four `rg` at a time cut only `rg`'s share; on macOS two at a time stayed within the noise. One at a time keeps the single child slot a cancel kills.
- **Batches of 256 KiB of relative paths.** A path costs its length plus 9 bytes, for its terminating zero byte and its argument pointer. 256 KiB leaves room under macOS's `ARG_MAX` of 1 MiB for the environment and the fixed arguments, and on Linux 1 MB batches saved only 0.15 s of a full read. Absolute paths were slower, 0.62–0.63 s against 0.57–0.60 s, and fit fewer to a batch.
- **No timer.** The worker blocks for the first path, then takes what is queued, up to the budget. So the first batch holds the few paths the lister has sent, which gives the fast first result, and later batches fill while the previous `rg` runs.

What the pinned `rg` does with a path it is given, measured on macOS and, for binary files, links and errors, on Linux too:

- It applies no `--max-filesize`, `--glob`, `--iglob` or ignore file, and it does not quit on a binary file: ripgrep's `crates/core/flags/hiargs.rs` (15.1.0) builds `BinaryDetection::convert` for a haystack it is given and `quit` for one a walk finds. So core applies the size limit, by the length the listing read, and the Markdown-only filter, `is_markdown_name`, which matches a name as `--iglob '*.md'` does: in any case, `.md` itself included, and not `y.markdown.txt`.
- A walk skips a symbolic link to a file, while a given one is searched under its own path, so a search of the list searches the links the list holds.
- It prints a relative path as given, and `match_from_event` joins it to the root.

**The binary rule.** A search of the list drops every match of a file whose `end` event carries a `binary_offset`. A walk shows nothing of `\0head\nneedle after nul\n` or of `needle\n\0\n`, while given, `rg` prints their matches with the offsets 0 and 7, so the rule keeps the walk's result for a file whose zero byte lies in the first buffer `rg` reads. Keeping the matches before the offset instead would show `needle\n\0\n`'s line 1, which the walk never shows.

For a file whose first zero byte lies past 64 KiB, the parallel walk printed the match before it and `rg -j1` printed nothing, so the walk's result there depends on which thread's buffer `rg` grew; the list shows nothing. A given binary file is read up to its first match after the zero byte, or to its end: 500 files of 1 MiB, each with a zero byte first, took 20 ms given against 14–17 ms walked, warm, on macOS.

**The error rule.** A run that exits with code 2 or more records its message, and the first such message is the search's error. A run that printed its `summary` searched its batch, so the error is a file's, such as an unreadable one, and the next batch runs, as a walk searches on past an unreadable file. A run that printed none, as for an invalid regex or a failed spawn, failed before searching, so the search stops. The pinned `rg` printed its `summary` after an unreadable given file on both platforms.

**The cost.** Through core, the first result comes about 20 ms later than the walk's on both platforms. On macOS reading the files dominates a full read, and the list lies within one session's noise of the walk. On Linux a full read takes 930 ms against the walk's 157 ms ([a present limitation](../crates-wolf-core-src-decisions.md#present-limitations)).
