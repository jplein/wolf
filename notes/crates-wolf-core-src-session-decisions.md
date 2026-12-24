# wolf-core/src/session decisions

Last verified at commit `832ce9bd249f5e317aa5bb053690e4f51fe61b10`.

The rationale behind the decisions of [`crates/wolf-core/src/session/README.md`](../crates/wolf-core/src/session/README.md). [Sessions](../specs/sessions.md) gives the reasons for the contract itself, such as why a `redraw` record carries Neovim's arguments untouched. Two parts hold sections of their own: [the remote decisions](crates-wolf-core-src-session-decisions-remote.md), on `Remote`, the broker and the relay; and [the spikes](crates-wolf-core-src-session-decisions-spikes.md), on what the session plan's spikes measured and what only a person checks.

## Inherent methods beside the trait

`WolfCore`'s methods are spread over `api.rs` and its children `api/panes.rs` and `api/saved_tab.rs`, and a trait impl is one block, so the methods stay inherent and the impl forwards to them. Inherent methods also leave every caller compiling with no import, which matters for wolf-gnome, whose sources and tests compile only on Linux. A caller that holds a client imports the trait. `shutdown` and `kill` carry `where Self: Sized`, so `dyn CoreApi` stays possible.

## Serde through `serde_json`'s tree

A typed body is serialized to a `serde_json::Value` and converted to `rmpv::Value`, so the protocol adds no crate: core already has `serde_json`, and `rmpv` for Neovim's messages. The cost is two tree conversions per typed message, which the hot path skips, since a `redraw` record carries Neovim's `rmpv::Value` as it came.

The tree is also why a map's keys are strings, an integer key its decimal string, and why a float that is not finite is nil. serde's `rc` feature stays off, so the protocol moves no lockfile, and `wire.rs`'s helpers serialize the `Arc` fields instead.

## wolf-vt's types

`wolf-vt` has no serde dependency, and adding one would move the lockfiles for a binding that has no other use for it. `#[serde(remote)]` definitions in `wire.rs` give serde to `Underline`, `CellWidth` and `CursorStyle` from outside.

## The redraw handler's records

A record carries the reset and the dismissals the server's fold took from outside the notification, because the server's fold takes a dismissal at the next notification or under the publish's lock. A replica that took its own, at its own moments, would order a dismissal and a `msg_show` differently, and its fold state would leave the server's.

The handler takes the fold lock before it checks whether a client is attached and decodes. An attach takes the fold lock too, so with the check outside it, a client could attach between a check that found none and the fold's apply: its attach would lack the notification, and no record would carry it. The cost is that decode's filesystem work runs under the fold lock, which an attach, a resync and `SessionServer::states` wait on.

## The catch-up record

An attach brings the fold up to date as the next notification would, so its states hold a pending reset or dismissal. That takes it from the fold's pending cells, so the next notification's record carries nothing of it, and the clients attached already would never apply it. The record of an empty `redraw` carries it to them.

## Taps under their guards

A change tapped under the write guard that makes it takes its place in the stream in the order the published snapshot took it. Tapped after the guard drops, it could follow a record tapped under a later guard, and a replica would apply the two in the other order.

The tap is a cell every clone of a core's `SharedSnapshot` shares, which the server fills, so the code that makes a change taps without knowing a server exists. With no client attached the check is one atomic load and nothing is cloned.

## Attach and resync

Under the fold lock no notification applies, and under the published snapshot's read guard no change outside the fold publishes, so the states an attach clones sit between two records. Registering the client's queue there puts the attach ahead of every record tapped after it.

Editor events cannot be skipped, so a client past the backlog needs a new base, and an attach is one. A resync drops only the records and published changes it replaces, and goes ahead of what is left: the state, the replies, the commands and the wait ends keep their order and their meaning, and a dropped reply would hold its request to the timeout.

## Latest-wins frames

A busy terminal publishes a frame every `TERMINAL_PUBLISH_INTERVAL`, and only the newest matters. A queued frame would wait behind every frame before it, so a slow client would fall further behind on a flood; read from the registry when the client can take more, each frame costs the link the rows changed since the last one sent.

## Frames ahead of a reply

`open_terminal`'s contract holds the terminal's first frame when it returns. A writer sends frames after each pass, so a reply queued plainly would reach the client before the frame its call published, and `poll_frame` right after `open_terminal` would find none. The marker sends the newer frames at the reply's place.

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

## Images as a binary

`wire::to_value` goes through `serde_json`'s tree, where each byte of an image up to `PREVIEW_ASSET_MAX_BYTES` would be a number node and the frame an array of integers. So `protocol::asset_value` builds the reply's `Value` with the bytes as one `Value::Binary`, and `asset_of` reads it back, taking its `mime` from `preview::asset::image_mime`'s table. The request runs on the front-end's calling thread, its main thread, so a large image over a slow link holds the window for its transfer, a present limitation of both front-ends.

## Relayed waits

The server's core keeps a client's wait in its wait registry as it keeps a `wolf --wait` command's, so the rules that end a wait run unchanged. The relayed `OpenWait` ends by queueing `wait_ended` for the client, and counts as connected while the client's queue is open, so a client that leaves frees its waits as a command that hangs up does.

## The hello and attach ahead of a resync

An attaching client's queue is registered before the answer to its hello and its `attach` are queued, so that no record tapped after the attach's states is missed. A record tapped in between can then pass the backlog and mark the queue, and a writer that sent the resync first would put it ahead of the hello's answer, which `SessionClient::connect` refuses. The outbox's head holds those two, and `take` hands it out before anything else, the marked branch included.

## Socket names and the lock

A socket path must fit `OPEN_SOCKET_PATH_MAX`, and on macOS the state directory alone takes about half of it, so a socket is named for the first `SOCKET_NAME_LEN` hex digits of its ID rather than all of them. Two live sessions sharing that prefix would meet at the bind, where the second is refused as the socket's live owner's, never replacing it.

The find-or-create lock is named by `swap_dir_name`, the hash the swap directories use, so its name fits a file name whatever the directory's length and is the same in every process. A lock file stays once made: a starter that removed one while another waited on it would let a third lock a new file of the same name, and two starters would hold the lock at once.

The open channel and the daemon bind through one `bind_private` and accept through one `accept_until_stopped`, in `src/socket.rs`, so the private directory, the lock held until the socket listens, the probe before an unlink, the unlink of only its own socket and the backoff after a failed accept cannot drift between them.

## A bind holds its directory's lock

A socket bound and not yet listening refuses a connect with `ECONNREFUSED`, as a stale one does, on both workers, as a probe measured for flakes-and-followups task 3. So a probe in another process could connect between `UnixListener::bind`'s bind and its listen and remove the socket as stale, which a run of `session_daemon`'s cases, sharing one state dir, measured: the daemon's `chmod` of its socket then failed `ENOENT`.

A rename onto the path of a socket bound under another name would close the gap with no lock, but a rename replaces a live socket, which the bind must refuse ([Socket names and the lock](#socket-names-and-the-lock)). A second connect before the removal only narrows the gap. The lock is a `flock` on the directory, which creates no file and, as the probe measured on both workers, excludes another open file of the directory in the same process too. It blocks with no timeout: a probe takes it only after a refused connect, and `bind_private` holds it only across its own system calls.

## The core starts before the bind

A socket appears only once its server can answer, so a starter's readiness means a client can connect at once, and a listing never meets a server still starting Neovim. The cost is that a socket a live server holds is found only after the core has started, and the refused server then exits.

By then the refused server has restored its session's saved row and started its writer, and dropping the writer may write back the tab it restored; the live server's next write supersedes it. No probe runs before the core starts to narrow this, since the bind's own refusal is what `session_server.rs` covers, and an earlier probe would catch the live socket first, leaving that refusal untested.

## Identifying attaches nothing

An attach encodes the session's whole fold state and published snapshot, and marks the session used. A listing identifies every server, so `identify` sends a hello of version `0`, which no server speaks: the server answers it on its mismatched-version path, which attaches nothing. A listing then costs each server one small answer, and leaves each socket's modification time alone.

## Unattached connections

The `wolf` command asks a session questions and opens files in it, and neither may change the session. An attach would make `wolf` the driver, taking the session from the tab of the user who typed the command, touch the socket, changing which session Open Folder picks next, and encode the whole fold state and snapshot for a client that reads none of it. So `Unattached` sends the hello of version `0` that [identifying](#identifying-attaches-nothing) sends, and the server answers `describe` and `open` on its mismatched-version path, as it answers `end`.

`describe` and `open` are not frozen, so a server of another build may not know them, and one that does not closes the connection. `wolf` sends them only when the hello's answer names its own `PROTOCOL_VERSION`: otherwise a file goes to the application and `get-session` reports `unsaved` as unknown.

## The session ID a core's terminals carry

A terminal carries its session's ID rather than its tab's, because a shell outlives the tab that started it and a session can show in several tabs or none ([Saved state](session-implementation-plan.md#saved-state)). A server gives its core its own session's ID before it restores, so a terminal the restore starts carries it too. A daemon's client's `set_session_id` does nothing, since its terminals are its server's.

A client that owns its server, as the client of a tab served inside its application does, gives that server's core the session its tab is saved under, `AppStateStore::session_of`, minted and recorded when the tab has none. Such a tab's session has no server process of its own, and its row is its store's, so the ID its terminals carry must be the one its store saves it under: `file_open.rs` and `tab_move.rs` route by that ID, and the default GNOME smokes serve their tabs inside the app.

## Recency is the socket's modification time

A directory's session is the one a client attached to last. The socket is already one file per live session, removed when the session ends, so its modification time keeps that order with no store and nothing to clean up. `utimes` sets a bound socket file's modification time on both platforms, as a probe on each worker measured for session-c task 2.

## Panics are caught per message

A server holds the user's Neovim and shells, and a server that dies hangs up every one of them, where a core panic inside a bridged call on macOS takes down only its tab ([Failures](session-implementation-plan.md#failures)). So the server catches a panic in each event's handling and each call, and goes on serving. A request whose call panicked is answered `nil` at once, which its client takes as its fallback, rather than waiting out the client's timeout.

The release profile unwinds (`panic = "unwind"` in the workspace `Cargo.toml`), so this holds in a packaged server too. The seam that makes a handler panic is `ServerOptions::panic_on`, which no flag of the binary sets, so no fault injection ships, and the test that uses it runs a server in process.

## The saved-state writer

The server's thread carries every client's traffic, and a commit to the `wolf.sqlite` several servers share can wait on its busy timeout. Where a session's isolation and its latency conflict, latency wins ([Decisions taken](session-implementation-plan.md#decisions-taken)), so the server posts each changed tab to a writer thread, which lets a burst coalesce for `SAVE_COALESCE_DELAY` and writes the last.

`end` and `kill` drop what is pending and delete the row, so a row outlives only a server that died, which is what lists a session that lost its server as saved ([Saved state](session-implementation-plan.md#saved-state)). A writer dropped without either writes what is pending and keeps the row, since nothing ended the session.

The write holds the row and its directory's project state in one transaction, so the project state Open Folder reads is the tab a session wrote last, whether a server or a front-end's store wrote it ([Saved state](session-implementation-plan.md#saved-state)).

A frame is a client's, and a server knows no window, so it keeps the frame the project state holds, and writes none when the row held none. `ProjectState.frame` is optional for that, and `project_state` keeps its version: a build that requires a frame reads a frameless row as no project state and opens a fresh tab there, where a new version would freeze the whole table for that build.

A tab served inside its application has a row its store writes and no server process, so `list_sessions` lists its session as saved while the app runs, and `delete-session` deletes that row only until the store's next write.

## No cap on saved sessions

`project_state` keeps at most `PROJECT_STATE_LIMIT` rows, and `session_state` keeps every row. A row is a saved session, which the user may attach to again, and [Decisions taken](session-implementation-plan.md#decisions-taken) reaps nothing automatically, so a cap would delete sessions the user never ended. A row goes when its session ends, or, for a tab served inside its application, when its store's next write no longer holds the tab.

## The end drains every writer

`ended` must reach its client before the process exits, so once its loop ends the server closes every queue and waits for each writer to send what is left. A client that reads nothing must not keep its session from ending, so after `CLOSE_WAIT` the server shuts down each connection still writing, which wakes a writer blocked on a full socket with an error. `wolf` ignores `SIGPIPE` (`WolfCore::start`), so that error is `EPIPE` returned to the writer, not a signal that kills the server. `CLOSE_WAIT` sits well inside the tests' `FLUSH_TIMEOUT`, within which they expect a server to exit.

| Premise | Command and result |
| --- | --- |
| `shutdown(SHUT_RDWR)` from another thread wakes a thread blocked writing to an `AF_UNIX` stream socket | Measured for session-c task 2 on both workers, with the flake's `python3`: a `socketpair`, a thread `sendall`ing 8 MiB the peer never reads, and the main thread's `shutdown(SHUT_RDWR)` after 0.5 s. Both print `writer alive before shutdown: True`, then `writer alive 3s after shutdown: False {'r': 'error 32 Broken pipe', 't': 0.51}` |

`session_server.rs`'s `a_client_that_reads_nothing_does_not_hold_the_end` holds the server to it: on macOS its client's writer blocks, and the server exits about 2.8 s after the end, just past `CLOSE_WAIT`. Without the shutdown it never exits.

## Ended reaches every client

A client whose connection drops cannot tell from the drop whether the session ended or its server died, and a front-end must close the tab on the first and reconnect on the second ([Failures](session-implementation-plan.md#failures)). So the server sends `ended` to every attached client whenever the session ends, by `end`, `kill` or a quit in its Neovim, before it closes the connections, and the client records it before the drop.

`end` answers its sender through its reply, which carries the reasons a refusal gives, so `announce_end` passes over the sender; `kill` has no reply, and announces to every client, the killer included. A refused `end` answers its sender alone, since nothing ended for the others.

## The driver

The commands a core queues act on a window: Close Tab closes it, Open File puts up a dialog over it. Sent to every client, one `:q` would close the tab in each window showing the session, so the server sends them to one client, the driver, and to every client only while none is attached as one. The driver is the client the user turned to last, by attaching, by `drive`, which each front-end sends as a tab gains focus, or by input, so each claim takes a number and a driver's detach hands over to the remaining client with the highest.

Neovim merges every client's keys into one queue and cannot say whose key raised a command, so the server makes the sender of input the driver before it applies the input, and the command is queued while that client drives. The claim is the server's, so it holds whatever the front-end, and lands ahead of the input. An `end` is not input, so End Session on a tab's own connection claims nothing, and `session::end_session` sends the hello of version `0` that [identifying](#identifying-attaches-nothing) sends, so a connection that only ends a session takes it from no client.

A Neovim UI and a pty each have one size, so the session takes the driver's sizes and appearance, and the pane area every resize is clamped in. The server drops another client's rather than trusting each client to stop sending, since a size the old driver sent before it read the claim would otherwise land after the new driver's. A client holds the last of each and sends them as it becomes the driver, under the lock it holds them under, so one its front-end gives meanwhile is neither lost nor overtaken, and only then reads itself the driver, so its next call follows them.

A terminal's pointer position arrives in pixels, which core reads at the terminal's cell size, the driver's. The input that makes a client the driver applies before the sizes it then sends, so each mouse and scroll event carries its sender's cell size, and core rescales the position to its own.

`drop_conn` hands the driver over even for a connection already removed, as `message`'s fallback arm removes one that sent a message out of turn, so a connection that left that way never stays the driver.

## The layout echo

A divider drag sends a resize at each move of the pointer. As a request it would wait a round trip on the main thread at each move, and an echo applied as it arrived would set the divider back behind the pointer. So the client applies its own `Resize` and `ResizeDrawer` to the layout it presents, through the pane model's own tree and clamp, which need no Neovim, and sends each as a request it does not wait for.

The server sends the `state` a request caused before the request's `reply`, on the one connection that carries both in order, so the last `state` before the reply to the client's latest resize holds that resize. The client cannot tell that `state` from an older one until the reply comes, so until then it takes all of each `state` but the layout. The reply is the acknowledgement, so the protocol gains no sequence number and the server keeps nothing per client for it.

The presented layout changes while the server's does not, and a front-end reads a layout again only when its `version` moves, so the version counts what the client presented. The clamp takes the pane area the client last gave, which is the server's while the client drives; a client that does not drive can clamp otherwise than the server, and the reply sets its layout right.

## Shown while any client shows it

A terminal that is not shown builds no frame for any client. Applied as sent, a word from one client's background tab, which marks its terminals hidden on each pass, would freeze them in another client's window until that client's next pass. So the server keeps each connection's last word on each terminal with the connection, shows a terminal while any attached connection's word shows it, and recomputes the terminals a connection spoke of when it detaches. A terminal no attached connection has a word on keeps its state, so a new one starts shown, as in process.

## Divergence

A replica is right only while both sides fold one stream the same way, which nothing else checks once a session runs. So a debug build's server sends a hash of its fold state and published snapshot at intervals, and a client that disagrees logs it and resynchronizes; a release build pays nothing. The hash is taken under the fold lock and the read guard and queued as a record is, so both sides hash one point of the stream, and it brings nothing up to date, so it changes nothing a client would see.

`generation` counts each side's own writes, so the hash leaves it out. Both sides hash the JSON of `serde_json`'s value tree, whose maps keep their keys in order while its `preserve_order` feature is off, so two maps of the same entries hash alike in two processes, and `FNV-1a` is fixed where `std`'s hasher may change between releases. A client asks a `resync` for itself alone, which its server takes as it takes a backlog overflow, and checks no digest until it arrives, so the digests already queued ask for nothing more.

## Ending from Neovim

The `:qa` family in a session server's Neovim ends the session rather than closing one client's tab, so `do_quit` must know it runs in a server. `wolf internal-server` sets `WOLF_SESSION_SERVER` in its own environment, which its Neovim inherits, and names it in the launch record so no terminal's shell does. It is an environment marker rather than a `CoreConfig` field, because a session server inside an application, an empty macOS tab's, runs the same core and must keep `:q`'s unsaved check and `close_tab`, since its session ends with the tab.

Neovim's `wolf_end_session` becomes an end request the server takes on its wake, not a `Command`, because the server acts on it and no client should: a `Command` would go to the driver. The server ends the session as `end` does with the same force, so `:qa` refuses as End Session does. Its refusal for a running program is Wolf's own text, echoed as an error, because on the pinned Neovim neither `:help E948` nor `:qa` over a running `:terminal` job gave a message to copy.

## Starting a server from an application

An application sets launch defaults in its own environment, such as `WOLF_NVIM_BIN` at its bundled Neovim, and records them in `WOLF_LAUNCH_ENV`, so a terminal's shell takes them out.

A server it starts must find the runtime of its own binary, which [Finding the runtime](../specs/sessions.md#finding-the-runtime) resolves from the environment first: inheriting them, it would take Neovim from the bundle and defeat [the per-version copy](crates-wolf-core-src-decisions.md#the-per-version-copy). So `registry::start_server` undoes the record as a terminal's spawn does, through the same `launch_env_undo`.

`open_dir` and `ensure` take the directory's find-or-create lock, so two clients opening a folder, or a launch's cold start racing an Open Folder, start one server, and `ensure` probes the socket again under it.

## Spike 1: the local hop

`local_hop` times keystroke to flush in process and through a server on one machine. At commit `fadb191c11952ffcadeb513ae1cf76a08eafd55c` plus session-c task 1, optimized, with 400 timed keys after 50 warm-up keys per route, in microseconds:

| Worker | Build                                                           | Route            | Median | p90   |
| ------ | --------------------------------------------------------------- | ---------------- | ------ | ----- |
| macOS  | `bazel run -c opt //crates/wolf-core:local_hop`                 | in process       | 11861  | 12294 |
| macOS  | same                                                            | through a server | 12142  | 12585 |
| Linux  | `cargo run --release --locked -p wolf-core --example local_hop` | in process       | 11224  | 11629 |
| Linux  | same                                                            | through a server | 11801  | 12721 |

The hop, the difference of the medians, is 282 µs on macOS and 576 µs on Linux. The input pump's `INPUT_COALESCE_DELAY` is most of each route's time. The gates' `local-hop` step runs the benchmark ([why](gates.sh.md#local-hop)).
