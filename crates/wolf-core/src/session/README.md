# wolf-core/src/session

The session protocol; an in-process server endpoint, `SessionServer`; the `registry` of the session servers' sockets; `SessionDaemon`, which serves a session on its socket; the saved-state store, `SessionStore`; `list_sessions` and `find_session`, which list the running and saved sessions and find one; `Unattached`, a connection that attaches nothing, for the `wolf` command; the client, `SessionClient`, with its `Replica`; and `remote::Remote`, a client's channels to another machine, with `remote::Remotes`, which keeps one per machine, and the `broker` that answers them there. [Sessions](../../../../specs/sessions.md) is the contract: the frames, the frozen messages, the traffic, the server process, the registry and the saved state, and what a client answers through each route.

A `SessionServer` binds nothing: it is handed each connection, as `SessionServer::connect` hands it one end of a socket pair and the daemon's accept thread hands it each one it accepts. `wolf internal-server`, in [`src/bin/wolf/`](../README.md#opening-files-from-outside-wolf), finds the runtime, detaches and runs the daemon; this directory does neither, since a library never forks. Beside it, `wolf internal-broker` runs `broker::serve` on its stdio, and `wolf internal-attach` relays its stdio to a session's socket.

The rationale for the decisions below is in [the session decisions](../../../../notes/crates-wolf-core-src-session-decisions.md).

## The API

- `CoreApi` (`core_api.rs`) declares every public `WolfCore` method but `start`. `WolfCore` keeps each as an inherent method, which stays the contract, and its `impl CoreApi` only forwards ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#inherent-methods-beside-the-trait)).
- A new method goes into the trait, `WolfCore`'s impl and `SessionClient`'s, and, unless the client answers it alone, into `protocol::Call`, as a variant named for the method in `PascalCase` with its arguments owned under their names, and into the server's dispatch.

## Encoding

- Every body but a `redraw` record's and an image's goes through `wire::to_value` and `wire::from_value`, by way of `serde_json`'s value tree, and an image's reply carries its bytes as one msgpack binary ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#images-as-a-binary)). An `Arc` field takes one of `wire.rs`'s `#[serde(with)]` helpers, since serde's `rc` feature is off ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#serde-through-serde_jsons-tree)).
- The `wolf-vt` types a frame carries take serde through `#[serde(remote)]` definitions in `wire.rs`, and `wolf-vt` takes no serde dependency ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#wolf-vts-types)).
- A type a message or `Snapshot` holds derives serde and `PartialEq`, which the round trips and the replica's comparison with the server's states need.

## Editor records

- The redraw handler takes the fold lock before it checks for an attached client and decodes (`redraw.rs`'s `handle_notify`), so no attach falls between the check and the record ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-redraw-handlers-records)).
- A record carries the reset and the dismissals the server's fold took from outside it, and the replica takes none of its own ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-redraw-handlers-records)).
- Every change to the published snapshot made outside the fold goes to the `Tap` under the write guard that makes it, as `SharedSnapshot`'s toast dismissals and respawn reset and `PreviewRenderer::publish` do. A new such change taps too ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#taps-under-their-guards)).
- An attach and a resync are one procedure, under the fold lock and the published snapshot's read guard, in the lock order `server.rs`'s module doc gives ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#attach-and-resync)).
- An attach queues the answer to its hello and its `attach` in the outbox's head, which `Outbox::take` hands out first and a resync never precedes ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-hello-and-attach-ahead-of-a-resync)).
- When an attach, a resync or `SessionServer::states` brings the fold up to date and that takes a reset or a dismissal, the server taps a record of an empty `redraw` carrying it ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-catch-up-record)).

## Frames and replies

- Terminal frames never enter a client's queue: its writer looks in the terminal registry after each pass for frames newer than those it sent ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#latest-wins-frames)). A new attach starts with its frames marked changed, so it is sent the session's terminals without waiting for a wake.
- A reply waits in the queue behind a marker at which the writer first sends the newer frames ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#frames-ahead-of-a-reply)).

## The server process

- A socket is `sessions/<name>` under the state directory, `<name>` the first `SOCKET_NAME_LEN` hex digits of the session ID, with `<name>.log` beside it. Find-or-create locks `sessions/<swap_dir_name(dir)>.lock`, and no lock file is deleted. `bind_private`, in `src/socket.rs`, makes the directory private, probes before it unlinks and binds, for the daemon and the open channel alike ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#socket-names-and-the-lock)).
- `SessionDaemon::start` starts the core before it binds, so a socket appears only once its server can answer ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-core-starts-before-the-bind)).
- `identify` sends a hello of version `0`, which no server speaks, so the server attaches nothing ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#identifying-attaches-nothing)).
- A connection whose hello attached nothing is answered `describe` and `open` beside `end`, which `Unattached` sends for the `wolf` command ([Unattached connections](../../../../specs/sessions.md#unattached-connections), [why](../../../../notes/crates-wolf-core-src-session-decisions.md#unattached-connections)).
- A server gives its core its own session's ID before it restores, and a client's `set_session_id` gives the ID only to a server it owns, as `start_in_process` starts one, since a daemon's terminals are the daemon's ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-session-id-a-cores-terminals-carry)).
- A server touches its socket at each attach, and `registry::find` takes the matching session whose socket is newest ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#recency-is-the-sockets-modification-time)).
- `guarded` catches a panic in the handling of each event, each `send_state` and each call, logs it, and answers the interrupted request `nil` ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#panics-are-caught-per-message)).
- A server given `ServerOptions::state` posts each changed saved tab to its `SaveWriter`, whose thread writes it with its directory's project state, so no SQLite commit runs on the server's thread. `end` and `kill` stop the writer, dropping what is pending, and delete the row; a writer merely dropped writes what is pending and keeps it ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-saved-state-writer)). `session_state` takes no cap ([§1](../../../../specs/application-state.md#size-limits-and-pruning), [why](../../../../notes/crates-wolf-core-src-session-decisions.md#no-cap-on-saved-sessions)).
- `registry::start_server` undoes the starter's launch record in the server's environment, and `open_dir` and `ensure` take the directory's find-or-create lock, as `find_or_create` does ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#starting-a-server-from-an-application)).
- Once its session ends, the server waits up to `CLOSE_WAIT` for its writers, then shuts down each connection still writing and joins its writer ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-end-drains-every-writer)).

## Ending and the driver

- Every way the session ends, `end`, `kill` and an end from its Neovim, sends `ended` to each attached client before the connections close ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#ended-reaches-every-client)).
- A message for the window that shows the session, as `commands`, goes to the driver alone ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-driver)).
- The `:qa` family in a server's Neovim reaches the server as the end request `WolfCore::take_end_request` answers on each wake, never as a `Command`, and only a Neovim of `wolf internal-server` sends it, which `WOLF_SESSION_SERVER` in its environment marks ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#ending-from-neovim)).

## The client

- The searches, the recent files and the preview's images are the server's: a client starts a search with an operation and mirrors its server's updates (`searches.rs`), and asks for the rest with a request. The recent folders and commands stay the client's own ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#searches-run-in-the-server)).
- The replica publishes through `SharedSnapshot::write_unparked`, which never parks as a waiting writer, for the reason `SharedSnapshot::write_async`'s doc gives. The reader thread holds the replica's mutex while it waits for that write lock, so a call made under a read guard must not take the replica's mutex, which is why `live_cwd` reads a lock of its own.
- A wait handed to the client reaches the server's core as an `OpenWait::relayed` ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#relayed-waits)).
- `SessionClient::connect` ignores the error of clearing its handshake's read timeout ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-handshakes-read-timeout)).

## Remote

- `Remote` runs the system `ssh`, or the program `WOLF_SSH_BIN` names, and never an ssh library, with Wolf's own control socket under the state directory it is given and the options of `remote.rs`'s `SSH_OPTIONS` ([Remote](../../../../specs/sessions.md#remote), [why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#the-system-ssh)).
- A channel's command line holds fixed words and a session ID alone. A typed path crosses inside a broker message, and reaches Neovim as its server's working directory or through `wolf_path_cmd` ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#no-typed-text-on-the-command-line)).
- The remote command runs `wolf` through the remote account's login shell, or, given the machine's `remote-wolf` path, runs that path with no login shell ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#the-login-shell-and-the-override)).
- Every remote command writes its ready line, ending in `READY`, before anything else, and the client writes nothing before it. `wolf internal-broker` and `wolf internal-attach` own their stdout, the ready line then frames alone, and write every diagnostic to stderr ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#the-ready-line)).
- A channel is this process's end of a `UnixStream::pair()`, whose other end is `ssh`'s stdin and stdout, and the `Command` is dropped right after the spawn ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#a-channel-is-a-socket-pair)).
- `registry::restart` reads the session's saved row before it ends the session and writes it back before it starts the session again under its ID ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#a-restart-keeps-the-saved-tab)).
- A broker request whose channel fails, or whose answer is late or does not decode, closes `Remote`'s channel, and `Remotes::get` connects a new `Remote` in place of a closed one ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#a-failed-request-closes-the-channel), [one per machine](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#one-remote-per-machine)).
- The broker's `ensure` starts a session under its ID only when no server runs it, as `registry::ensure` does, and leaves a running one alone ([why](../../../../notes/crates-wolf-core-src-session-decisions-remote.md#ensure)).

## Testing

`SessionClient::start_in_process` starts a `SessionServer` and owns it. A test that needs the server itself, or a raw connection, starts one and calls `connect`. `SessionServer::states` and `SessionClient::replica_states` give each side's fold state and published snapshot, for a check that the replica holds the server's, `SessionServer::served_searches` counts the searches a server runs for its clients, and `Replica::new` with `Replica::apply` replays a recorded stream.

`ServerOptions::panic_on` makes one call's handling panic, and `ServerOptions::protocol` makes a server speak another protocol version, seams no flag of the binary sets.

[The tests' README](../../tests/README.md) has the tests, among them the mode that runs core's tests through a server and those that run `wolf internal-server`, the broker and the relay.
