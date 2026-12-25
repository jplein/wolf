# wolf-core/src decisions: search

Last verified at commit `14b2581c898a58ddc364628bb88535ebfcb8394a`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

## The content-search ceiling

Core holds every content-search match and projects them into the rows both front-ends draw, so core bounds the work:

- **The match cap.** Core counts matches across every `rg` run of a search, and at the `end` event of a file whose matches would take the search past `SEARCH_MAX_MATCHES` it keeps the matches up to the cap, kills the running `rg` and sets `SearchState::truncated`. That stop records no error, and a search of exactly the cap is not truncated. Core counts, rather than passing rg `--max-count`, because that flag caps each file and not the search. Which matches survive follows the order of the runs and rg's emission order within one, which is not sorted across files.
- **A file's matches wait for its `end`.** A search of the list drops a binary file's matches at its `end` event ([content search over the list](content-search-over-the-list.md)), so each file's matches are held until then and published together, in a walk too. The held matches stop growing one past the room the cap leaves, so a file with more matches than that costs no memory past it, though `rg` reads the rest of the file before the stop.
- **The file-size limit.** A walk's rg gets `--max-filesize SEARCH_MAX_FILESIZE`, and a search of the list skips a listed file longer than the limit, by the length its listing read, since rg applies no limit to a path it is given. The picker's list has no limit to share. An `rg --json` event carries the whole matched line, so the limit bounds the longest line core reads, and it keeps a large generated file from filling the cap ahead of the files a person wrote. A skipped file does not set `truncated`, as depth pruning does not set `FileSearchState::truncated`.
- **The line window.** Each `SearchMatch` stores at most `SEARCH_LINE_CONTEXT` characters each side of its first match, which is itself cut to that many. The size comes from the sidebar: the widest macOS budget, at `EditorSplitViewController.maxThickness`, measured 102 characters, and GNOME's paned sets no maximum. For any budget below `SEARCH_LINE_CONTEXT`, `context_window` gives the same over the stored window as over the whole line, unless the first match is longer than that.
- **The range clamp.** `match_from_event` clamps every rg range to the stripped line and drops the empty ones: rg's range on a CRLF line can end past the stripped text, as `world.*` takes the `\r`, and a pattern like `^` reports an empty range. This runs before `line_window`, whose own clamp to its window does not replace it: a range with no text in the line, as a leading `^` or a CRLF line's `\r` gives, would otherwise place the window. A match left with no range is stored as the line's head.
- **The budget clamp.** `SearchProjectionCache::projection_for`, behind `SearchSession::projection`, clamps the budget to `SEARCH_MAX_BUDGET`, one below `SEARCH_LINE_CONTEXT`, since GNOME's budget has no maximum. A budget as wide as a stored line returns it whole with no ellipsis, though core cut it. The shortest window core stores for a line it cut is the head of a match with no range, exactly `SEARCH_LINE_CONTEXT` characters, so a budget of that many drops its ellipsis. Clamping in core rather than in GNOME's `char_budget` covers both front-ends.
- **The projection clamp.** `context_window` clamps ranges to its line too: on macOS its panic would sit inside the bridged `FfiSearch::projection`, whose guard logs it and returns an empty projection.
- **The projection.** `SearchSession::projection` carries at most `SEARCH_MAX_ROWS` line rows, so what a version costs a front-end does not grow with the matches. The session, not the bridge, memoizes it on version and budget: macOS reads once per version, so a bridge memo never hits, while GNOME reads it for its rows, its status line and each collapse toggle.

## The file-search rescan: a watcher and nvim events, walk-then-swap

A live `FileSearch` session rescans on a `notify` filesystem watcher, which is the immediate path for any change on disk, on the `wolf_fs_changed` notification from nvim, and on a core terminal pane losing focus. Each feeds `SearchRegistry::notify_fs_changed`, and the registry is the seam the watcher plugs into without touching the sessions. Its targeted invalidation spares the rescan both a refocus-edge dependency and a listing per refocus.

The watcher watches a root recursively while a live registry entry has it. The watched set is re-derived from the live entries on every register and every prune rather than counted separately, for the same reason the registry has no unregister handshake (below).

A watched session's first listing passes a `WatchGate` before it reads the file system. On macOS the gate holds it until its root's watch is live, for at most `FS_WATCH_WAIT_DEFAULT`, so a change during the listing arrives as an event. On Linux it lists at once, as a recursive inotify watch walks the whole tree before it is live ([measured](one-listing-per-search.md#one-listing-per-search)). The watcher thread opens the gate once the watch is live, has failed or will not be made.

A listing that passed its gate before the watch went live gets a catch-up once it is: when the listing is `complete`, it is listed again, unless `catch_up_skipped` says the gap needs none. That skips a truncated walk, whose re-walk reproduces its list (below), and off macOS a git listing, whose stamps the repository-state poll compares (below). A walk outside a git working tree keeps its catch-up, as does a macOS listing whose watch outlasted the wait.

So on Linux, in a git working tree, a file created or removed in that gap, with no change to the repository's state, shows at the next event or re-list ([a present limitation](../crates-wolf-core-src-decisions.md#present-limitations)). An existence check of every listed file would cover it at about half a re-list's cost, and on macOS an FSEvents replay from an event ID taken before the listing does not cover the gap ([both measured](one-listing-per-search.md#one-listing-per-search)).

On Linux, notify 8.2.0's recursive add watches each directory with `IN_OPEN` in its mask and then opens it, while nothing reads the inotify queue, so on a tree of more than half `max_queued_events` directories the queue overflows before the watch is live.

`Watching::on_overflow` takes the first overflow after a reconcile pass that made a watch live for that pass's own when it comes within `OWN_OVERFLOW_GRACE` (`own_overflow`). It re-lists no session the pass gave a catch-up, which covers what the queue dropped, and re-lists every other session at once, as another root's watch shares the queue. Any other overflow, and every one FSEvents reports, forces every session.

No event tells the add's overflow from another, so the callback stamps each event as it gets it, and the grace is judged by that stamp, not by when the watcher thread reaches the event behind those queued ahead of it ([measured](one-listing-per-search.md#one-listing-per-search)). An unrelated overflow in the grace after an add that did not overflow is taken for the add's own, and a change it drops shows at the next event or re-list. notify 9.0's `Config::with_event_kinds` can leave `IN_OPEN` out, which would stop the overflow at its source.

A watcher remove or rename forces a rescan, since it may take a listed file away. A create or modify relies on `needs_rescan`'s `seen` check in an untruncated session, and a `.gitignore` edit forces, since it changes what either rule lists.

Every event is first judged by the walk's own rules — the excluded names, the depth cap, `skip_dirs` and the gitignore chain ([how the filter replays it](../crates/wolf-core/src/files.rs.md#the-gitignore-chain)). A `cargo build` under an ignored `target/` would otherwise cause a stream of rescans, and judging by the walk's rules means a dropped event is never one the walk would list.

Of the nvim triggers, path-carrying buffer events (`BufWritePost` conditional, `BufFilePost`/`BufDelete` force) cover changes nvim makes itself; path-less refocus-edge force events (`ShellCmdPost`/`FocusGained`) catch mutations that fire no buffer event — a `:!git mv`, an external terminal or Finder while the app is unfocused. Core adds a path-less force of its own, a terminal pane losing focus (`terminal_focus(id, false)`), which covers a command run in a terminal pane, the drawer's included: every exit from one passes a focus loss.

A session listed by [the git rule](../../specs/project-files.md#1-the-git-rule) also rescans when its repository's state changes, which no watcher event shows. The watcher drops every event under `.git/`, where a checkout, a `git add`, a `git rm` and an `info/exclude` edit write. The repository of a subdirectory root, a linked worktree or a submodule, and a `.gitignore` above the root, also lie outside the root's watch.

So the registry's `wolf-repo-poll` thread polls: every `REPO_STATE_POLL` while a session with `watch` set lives, it stamps the files each watched session's git listing recorded, and forwards each changed one once as a forced event. A stat poll covers all of these cases alike, with no watch descriptors to share and no wait on FSEvents. The thread is its own because the watcher thread waits in notify's watch, unwatch and drop, which on macOS start and stop an FSEvents stream, and the poll waits on none of them ([FSEvents under disk churn](fsevents.md)).

A git listing stamps each repository's index, `HEAD` and `info/exclude`, and the `.gitignore` files above the root, before it reads them, so a change during the read shows at the next poll. A rescan records the stamps even when it lists the same files and keeps the entries: a `git commit` rewrites the index and lists the same files, and the poll would otherwise forward the index at every interval. Only sessions with `watch` set are polled, so `WOLF_FS_WATCH=0` leaves a session on the nvim triggers alone.

A rescan waits for the session's first listing to reach `complete`, so that its swap never races the first listing's publishes, with no deadline: a git listing has no budget, and a rescan dropped at a deadline would lose a change made during a long first listing. The wait ends when the session is cancelled.

A session whose walk stopped at its entry cap or time budget rescans only on a forced event. Its listing lacks files by design, so a file absent from it is no news of a new file, and its re-walk would reproduce the same truncated list: under a home-directory root, every write of an unlisted file would cost a full walk. A forced event still rescans it, because a remove or rename can take a listed file away.

The debounce is a trailing edge: the registry decides a burst once it has gone the debounce window without an event. A window fixed from a burst's first event would split a burst longer than the window, such as a `git checkout`, into back-to-back rescans in every session it touches. A pure trailing edge re-arms on every event, though, so a listed file written steadily, such as a log under a home root, would postpone a pending delete's rescan for as long as the writes go on. So the decision falls due at the latest `RESCAN_MAX_WAIT_WINDOWS` windows after the burst's first event.

The refocus-edge triggers stay beside the watcher because the edges are human-paced and the debounce plus the equality skip bound each to at most one no-op rescan, and because they are the only path when the watcher cannot run or FSEvents drops its events ([measured](fsevents.md); see [the limitations](../crates-wolf-core-src-decisions.md#present-limitations)).

A rescan is list-then-swap, never streaming: it collects into a local vec, sorts it by `files::entry_order`, and takes its `ListChange` against the entries, the positions it removes and the entries it adds. When that change is not empty, or `truncated` differs, it swaps the vec in under one short write lock, bumping `version`, and the change is what a served search sends ([Sessions](../../specs/sessions.md#searches)).

It swaps in the vec it listed rather than applying the change, so a test that compares a client's list with the server's checks `ListChange::apply` against a list it did not make.

An empty change with the same `truncated` keeps the entries and their tree. It replaces only `FileSearchState::ranks`, bumping `version`, when the fresh MRU seed ranks the files differently, and bumps nothing when it does not, so a no-op event — a `:bdelete` of a still-existing file — causes no UI churn.

The list is in path order, whatever order the walk or the index gives, so that a re-list compares it position by position and an open, which changes only the MRU seed, changes only the ranks. A seed at the head of the list would move a file at every open, which a server would send as a change. A file that leaves the recent list, as an open evicts one when the store holds `mru::MRU_LIMIT` files, keeps its path position and loses its rank at the next re-list, so the empty query orders as a fresh listing does.

The registry holds strong handles to each session's state; its liveness signal is the session's existing `cancel` flag, which `Drop` sets. Dead entries are pruned on every register and every notify, so a closed picker or sidebar stops costing rescans after at most one more event. Do not add a separate unregister handshake — the flag is already the single cancellation truth, and a second signal could disagree with it.

## Publishing a file search

A file search publishes on a timer, every `SearchBounds::flush`, rather than every fixed count of entries. A count publishes in proportion to the listing, so a walk at the entry cap bumps the version hundreds of times, and each bump costs every front-end a refresh on its UI thread. A timer bounds the publishes by the listing's duration, and a fast listing of a small project publishes once.

The tree index is kept on the listing's thread and published with each version as `FileSearchState::tree`, so no front-end builds one on its UI thread, and the macOS bridge and GNOME's tree read the same index. Each publish adds its batch with `TreeIndex::add`, a rescan applies its change with `add` and `TreeIndex::remove`, and a session client applies each update's changes the same way, and only a client after a change that does not apply builds its index whole.

`TreeIndex` is a trie of `Arc` nodes, one per directory, keyed by path component and copied on write. A change copies only the directories it touches and the nodes on the path to them, and shares every other directory with the version before, so a clone copies the root's `Arc` alone. A map of every directory to its shared children would still copy its table at each version, which took 0.085 ms at 28,015 directories and 0.18 ms at 55,903. What the trie costs through a session server is in [What a large list costs](large-lists.md#a-tree-index-that-applies-changes).

`add` needs no list. Of two nodes for one path a file beats a directory, and of two files the one whose `abs_path` is lower in bytes wins, the first in `files::entry_order`. `remove` recomputes each path a removed entry touched from the list after the change: in path order every display under `c/` lies in one run, so a `partition_point` says whether a directory still holds a file, and the same search finds the first entry of a display. So the index equals `build` of the list through a file and a directory of one path and through entries of one display.

Every version is a new `Arc`, and no code changes a published index in place, so a reader holding an older one, as GNOME's `tree_view.rs` does between refreshes, keeps it unchanged.

A publish adds its batch and wraps the index before it takes the write lock, which only swaps the `Arc` in, so the lock stays short. A rescan applies its change to a clone of the published index before its swap, and one whose change is empty keeps the same `Arc`. A session client adds outside its write lock and removes under it ([why](../crates-wolf-core-src-session-decisions-searches.md#searches-run-in-the-server)).

Each publish sorts its batch by `files::entry_order` and merges it into the entries with `ListChange::apply`, moving entries and cloning none, so every version is in path order. A session client applies an addition with the same function, so a first listing's list is built by the code that mirrors it. A served search also logs each batch as an addition for its sender ([why only a served one](../crates-wolf-core-src-session-decisions-searches.md#searches-run-in-the-server)).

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

### The walk and content search

Outside a git working tree, the walk and content search's `rg` follow one set of ignore rules, `files::PROJECT_IGNORE`, so the two agree on the ignore files; [§6](../../specs/project-files.md#6-content-search) names where they still differ. In a git working tree the search reads the list itself ([content search over the list](content-search-over-the-list.md)). The Markdown-only search takes its extensions from `markdown::MARKDOWN_EXTENSIONS`.

`rg` follows the walk, not the other way round. The walk reads `.gitignore` outside a repository too (`require_git(false)`), and `WatchFilter`'s replay of [the gitignore chain](../crates/wolf-core/src/files.rs.md#the-gitignore-chain), the rescan tests that prime through `.git/info/exclude` in a directory that is not a repository, and the non-repository fixtures all rest on that. Moving `rg` takes only `--no-require-git` and `--no-ignore-dot`.

Measured on the pinned ripgrep 15.2.0, outside any repository: by default `rg` reads `.gitignore` only inside a repository, and reads `.ignore` and `.rgignore`. `--no-require-git` makes it read `.gitignore` as the walk does, and `--no-ignore-dot` turns off both `.ignore` and `.rgignore`, neither of which the walk reads. Its other defaults already read the global excludes, `info/exclude` and the parents' rules, as the walk does.

The extensions are the ones the pinned Neovim's filetype detection names `markdown`. It names none in upper case, but the Markdown-only search matches them case-insensitively, so a `README.MD` is searched. `mkdown` and `mdx` get no filetype and `rmd` gets `rmd`, so none of them is Markdown here.

A walk's Markdown-only search passes one `--iglob` per extension, so an upper-case extension is searched as the preview renders it. `rg` applies every `--iglob` after every `--glob` (ripgrep's `crates/core/flags/hiargs.rs`, `fn globs`), so the `EXCLUDED_DIR_NAMES` exclusions do not come last; they still prune, because each matches the directory itself and `rg` never descends into it. The exclusions stay case-sensitive `--glob`s, as the walk's `EXCLUDED_DIR_NAMES` comparison is.
