# wolf-core/src/session decisions: searches

Last verified at commit `832ce9bd249f5e317aa5bb053690e4f51fe61b10`.

A part of [the session decisions](crates-wolf-core-src-session-decisions.md), the rationale behind the decisions of [`crates/wolf-core/src/session/README.md`](../crates/wolf-core/src/session/README.md) that concern the searches a server runs for its clients.

## Searches run in the server

[Where each thing lives](session-implementation-plan.md#where-each-thing-lives) puts the walk, the watcher, `rg`, the recent files and the images on the server, and [Decisions taken](session-implementation-plan.md#decisions-taken) has a local session use the server path a remote one does. So every client's searches go through its server, not only a remote one's: a flag that routed only remote clients would keep two paths, and the local tests would not cover the remote one. The recent folders and the command palette's recency stay the client's own machine's, as the plan's table gives.

A search starts with an operation, so opening a picker or the tree never waits on a link or on the server's thread, and the handle it returns starts empty. Through a client the recent-files seed therefore arrives with the server's first update, which the server sends as soon as it starts the search, and is not present when the start returns ([architecture](../specs/architecture.md#output-file-search-session-core--front-end)).

One sender per served search, under its own lock, builds and queues every update, so updates reach the client in order. A content search's update carries the matches past the count sent. A file search's carries the changes its core's search logged since the last one, which `FileSearch::take_changes` drains under the search's write lock: `ServedSearch::file` starts the log with a change adding every entry present, and each publish and each re-list that changes the list adds its own.

Only a served search keeps a log: an in-process search has nothing to drain it, and would keep a copy of every batch for as long as it lives.

A change carries a removal as its position in the list before the change, and an addition as the entry alone. Both sides keep the list in `files::entry_order`, so an entry's place follows from the entry, and the client's list equals the server's after each update, so a position names the same file on both sides. A position costs at most 9 bytes where an entry costs its path and its display, and the client removes by it with no path compared.

A file search's ranks travel as positions too. The client applies them by assignment, with no pass over its list on the reader thread that also carries the redraws, and ranking a keystroke hashes no path. They travel only when they differ from those last sent, and a merge moves the ranked entries, so each publish re-ranks the list, and a batch that lands before a ranked entry sends the ranks again.

The server splits an update by an upper bound of its msgpack bytes, the constants in `searches.rs` that `the_bound_holds_the_encoded_update` checks, never by encoding it first: that would encode an update of up to the whole list only to learn it must be cut, and a bound decides every part before any encode. `SEARCH_FRAME_DEFAULT` is a bound well under `wire::MAX_FRAME`, chosen without a measurement, and `ServerOptions::search_frame` lets a test split at a small one.

A part takes whole changes while they fit. A change too large for one is cut into consecutive changes, its removals first, each run's positions lowered by the positions the runs before it remove, then its additions, so the parts are changes that `ListChange::apply` takes in order like any others. Every part but the last is marked `more`, and the client holds their changes until the last, so its version, tree and wake move once per update and no reader sees a re-list's removals without its additions.

An update with no change keeps the client's tree index and its `Arc`. One that changes the list adds its entries to the mirror's index before the write lock, since `TreeIndex::add` needs no list, and applies its changes in place under it.

A removal's positions name entries only in the list the update's earlier changes leave, so the client clones the entries at a change's positions just before it applies that change, and calls `TreeIndex::remove` against the final list before the lock drops, so no reader sees entries and an index of different versions. After a change that does not apply, it builds the index from the list instead, so the index matches the list ([how the index shares its directories](wolf-core/search.md#publishing-a-file-search)).

The sender encodes every part before it pushes any, and when one does not encode it warns and pushes none, so the client never holds `more` parts whose end never comes. A file whose path is not UTF-8 fails its update's encode, which drops the update and leaves the client's list behind the server's, a present limitation.

The wake a served search hands its core's search holds a `Weak`: a strong one would make a cycle through the core's search registry, and dropping the server's entry would leave the listing or `rg` running. A handle's end hook decides whether it has run by a swap of its own, not the cancel flag, which the listing shares. `end` and `kill` drop every served search before they take the core down, since dropping the core's runtime waits for its blocking tasks, and a listing or `rg` still running would hold the shutdown up.
