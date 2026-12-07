# wolf-core/src decisions: search

Last verified at commit `e9fb1676390d0e2831cd37dc2512a0dfff18624b`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

## The content-search ceiling

Core holds every content-search match and projects them into the rows both front-ends draw, so core bounds the work:

- **The match cap.** Core kills `rg` at the first matching line past `SEARCH_MAX_MATCHES` and sets `SearchState::truncated`. That stop records no error, and a search of exactly the cap is not truncated. Core counts, rather than passing rg `--max-count`, because that flag caps each file and not the search. Which matches survive follows rg's emission order, which is not sorted across files.
- **The file-size limit.** rg gets `--max-filesize SEARCH_MAX_FILESIZE`, since the picker's walk has none to share. An `rg --json` event carries the whole matched line, so the limit bounds the longest line core reads, and it keeps a large generated file from filling the cap ahead of the files a person wrote. A skipped file does not set `truncated`, as depth pruning does not set `FileSearchState::truncated`.
- **The line window.** Each `SearchMatch` stores at most `SEARCH_LINE_CONTEXT` characters each side of its first match, which is itself cut to that many. The size comes from the sidebar: the widest macOS budget, at `EditorSplitViewController.maxThickness`, measured 102 characters, and GNOME's paned sets no maximum. For any budget below `SEARCH_LINE_CONTEXT`, `context_window` gives the same over the stored window as over the whole line, unless the first match is longer than that.
- **The range clamp.** `match_from_event` clamps every rg range to the stripped line and drops the empty ones: rg's range on a CRLF line can end past the stripped text, as `world.*` takes the `\r`, and a pattern like `^` reports an empty range. This runs before `line_window`, whose own clamp to its window does not replace it: a range with no text in the line, as a leading `^` or a CRLF line's `\r` gives, would otherwise place the window. A match left with no range is stored as the line's head.
- **The budget clamp.** `SearchProjectionCache::projection_for`, behind `SearchSession::projection`, clamps the budget to `SEARCH_MAX_BUDGET`, one below `SEARCH_LINE_CONTEXT`, since GNOME's budget has no maximum. A budget as wide as a stored line returns it whole with no ellipsis, though core cut it. The shortest window core stores for a line it cut is the head of a match with no range, exactly `SEARCH_LINE_CONTEXT` characters, so a budget of that many drops its ellipsis. Clamping in core rather than in GNOME's `char_budget` covers both front-ends.
- **The projection clamp.** `context_window` clamps ranges to its line too: on macOS its panic would sit inside the bridged `FfiSearch::projection`, whose guard logs it and returns an empty projection.
- **The projection.** `SearchSession::projection` carries at most `SEARCH_MAX_ROWS` line rows, so what a version costs a front-end does not grow with the matches. The session, not the bridge, memoizes it on version and budget: macOS reads once per version, so a bridge memo never hits, while GNOME reads it for its rows, its status line and each collapse toggle.

## The file-search rescan: a watcher and nvim events, walk-then-swap

A live `FileSearch` session rescans on a `notify` filesystem watcher, which is the immediate path for any change on disk, on the `wolf_fs_changed` notification from nvim, and on a core terminal pane losing focus. Each feeds `SearchRegistry::notify_fs_changed`, and the registry is the seam the watcher plugs into without touching the sessions. Its targeted invalidation spares the rescan both a refocus-edge dependency and a walk per refocus.

The watcher watches a root recursively while a live registry entry has it. The watched set is re-derived from the live entries on every register and every prune rather than counted separately, for the same reason the registry has no unregister handshake (below). When a root's watch goes live it forwards that root once, because the session's walk may have started before the watch existed and a change in that gap would be lost.

A watcher remove or rename forces a rescan, since it may take a listed file away. A create or modify relies on `needs_rescan`'s `seen` check in an untruncated session, and a `.gitignore` edit forces, since it changes what the walk lists. Every event is first judged by the walk's own rules — the excluded names, the depth cap, `skip_dirs` and the gitignore chain ([how the filter replays it](../crates/wolf-core/src/files.rs.md#the-gitignore-chain)). A `cargo build` under an ignored `target/` would otherwise cause a stream of re-walks, and judging by the walk's rules means a dropped event is never one the walk would list.

Of the nvim triggers, path-carrying buffer events (`BufWritePost` conditional, `BufFilePost`/`BufDelete` force) cover changes nvim makes itself; path-less refocus-edge force events (`ShellCmdPost`/`FocusGained`) catch mutations that fire no buffer event — a `:!git mv`, an external terminal or Finder while the app is unfocused. Core adds a path-less force of its own, a terminal pane losing focus (`terminal_focus(id, false)`), which covers a command run in a terminal pane, the drawer's included: every exit from one passes a focus loss.

A session whose walk stopped at its entry cap or time budget rescans only on a forced event. Its listing lacks files by design, so a file absent from it is no news of a new file, and its re-walk would reproduce the same truncated list: under a home-directory root, every write of an unlisted file would cost a full walk. A forced event still rescans it, because a remove or rename can take a listed file away.

The debounce is a trailing edge: the registry decides a burst once it has gone the debounce window without an event. A window fixed from a burst's first event would split a burst longer than the window, such as a `git checkout`, into back-to-back walks in every session it touches. A pure trailing edge re-arms on every event, though, so a listed file written steadily, such as a log under a home root, would postpone a pending delete's rescan for as long as the writes go on. So the decision falls due at the latest `RESCAN_MAX_WAIT_WINDOWS` windows after the burst's first event.

The refocus-edge triggers stay beside the watcher because the edges are human-paced and the debounce plus the equality skip bound each to at most one no-op walk, and because they are the only path when the watcher cannot run (see [the limitations](../crates-wolf-core-src-decisions.md#present-limitations)).

A rescan is walk-then-swap, never streaming: a delete can only be expressed by wholesale replacement, so the re-walk collects into a local vec and replaces the session's list under one short write lock, bumping `version`. A result equal to the current listing skips both the swap and the version bump, so a no-op event — a `:bdelete` of a still-existing file — causes no UI churn.

The registry holds strong handles to each session's state; its liveness signal is the session's existing `cancel` flag, which `Drop` sets. Dead entries are pruned on every register and every notify, so a closed picker or sidebar stops costing walks after at most one more event. Do not add a separate unregister handshake — the flag is already the single cancellation truth, and a second signal could disagree with it.

## Publishing a file search

The walk publishes on a timer, every `SearchBounds::flush`, rather than every fixed count of entries. A count publishes in proportion to the listing, so a walk at the entry cap bumps the version hundreds of times, and each bump costs every front-end a refresh on its UI thread. A timer bounds the publishes by the walk's duration, and a fast walk of a small project publishes once.

The tree index is built on the walk's thread and published with each version as `FileSearchState::tree`, so no front-end builds one on its UI thread, and the macOS bridge and GNOME's tree read the same index. The walk keeps a `TreeIndexBuilder` and extends it by each batch, splitting and deduplicating only the batch's entries and re-sorting only the directories the batch added to, so no publish repeats that work for the whole index. The clone each publish makes still copies the whole index, so a publish costs in proportion to the listing, not to the batch.

Each publish clones the index into a new `Arc` before it takes the write lock, which only swaps the `Arc` in, so the lock stays short and a reader holding the previous index keeps it unchanged. A rescan, which swaps once, builds its index whole before its swap.

## What a project contains

The picker's walk and content search's `rg` follow one set of ignore rules, `files::PROJECT_IGNORE`, and the Markdown-only search and the browser preview one set of extensions, `markdown::MARKDOWN_EXTENSIONS`, so a file one lists the other searches.

`rg` follows the walk, not the other way round. The walk reads `.gitignore` outside a repository too (`require_git(false)`), and `WatchFilter`'s replay of [the gitignore chain](../crates/wolf-core/src/files.rs.md#the-gitignore-chain), the rescan tests that prime through `.git/info/exclude` in a directory that is not a repository, and the non-repository fixtures all rest on that. Moving `rg` takes only `--no-require-git` and `--no-ignore-dot`.

Measured on the pinned ripgrep 15.2.0, outside any repository: by default `rg` reads `.gitignore` only inside a repository, and reads `.ignore` and `.rgignore`. `--no-require-git` makes it read `.gitignore` as the walk does, and `--no-ignore-dot` turns off both `.ignore` and `.rgignore`, neither of which the walk reads. Its other defaults already read the global excludes, `info/exclude` and the parents' rules, as the walk does.

The extensions are the ones the pinned Neovim's filetype detection names `markdown`. It names none in upper case, but every reader compares case-insensitively, so a linked `README.MD` renders as a page in the browser preview and is searched. `mkdown` and `mdx` get no filetype and `rmd` gets `rmd`, so none of them is Markdown here.

The Markdown-only search passes one `--iglob` per extension, so an upper-case extension is searched as the preview renders it. `rg` applies every `--iglob` after every `--glob` (ripgrep's `crates/core/flags/hiargs.rs`, `fn globs`), so the `EXCLUDED_DIR_NAMES` exclusions do not come last; they still prune, because each matches the directory itself and `rg` never descends into it. The exclusions stay case-sensitive `--glob`s, as the walk's `EXCLUDED_DIR_NAMES` comparison is.
