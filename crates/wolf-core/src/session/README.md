# wolf-core/src/session

The session protocol, an in-process server endpoint, `SessionServer`, and the client, `SessionClient`, with its `Replica`. [Sessions](../../../../specs/sessions.md) is the contract: the frames, the frozen messages, the traffic, and what a client answers through each route. This directory binds no socket and runs no daemon: a server is handed each connection, as `SessionServer::connect` hands it one end of a socket pair.

The rationale for the decisions below is in [the session decisions](../../../../notes/crates-wolf-core-src-session-decisions.md).

## The API

- `CoreApi` (`core_api.rs`) declares every public `WolfCore` method but `start`. `WolfCore` keeps each as an inherent method, which stays the contract, and its `impl CoreApi` only forwards ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#inherent-methods-beside-the-trait)).
- A new method goes into the trait, `WolfCore`'s impl and `SessionClient`'s, and, unless the client answers it alone, into `protocol::Call`, as a variant named for the method in `PascalCase` with its arguments owned under their names, and into the server's dispatch.

## Encoding

- Every body but a `redraw` record's goes through `wire::to_value` and `wire::from_value`, by way of `serde_json`'s value tree. An `Arc` field takes one of `wire.rs`'s `#[serde(with)]` helpers, since serde's `rc` feature is off ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#serde-through-serde_jsons-tree)).
- The `wolf-vt` types a frame carries take serde through `#[serde(remote)]` definitions in `wire.rs`, and `wolf-vt` takes no serde dependency ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#wolf-vts-types)).
- A type a message or `Snapshot` holds derives serde and `PartialEq`, which the round trips and the replica's comparison with the server's states need.

## Editor records

- The redraw handler takes the fold lock before it checks for an attached client and decodes (`redraw.rs`'s `handle_notify`), so no attach falls between the check and the record ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-redraw-handlers-records)).
- A record carries the reset and the dismissals the server's fold took from outside it, and the replica takes none of its own ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-redraw-handlers-records)).
- Every change to the published snapshot made outside the fold goes to the `Tap` under the write guard that makes it, as `SharedSnapshot`'s toast dismissals and respawn reset and `PreviewRenderer::publish` do. A new such change taps too ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#taps-under-their-guards)).
- An attach and a resync are one procedure, under the fold lock and the published snapshot's read guard, in the lock order `server.rs`'s module doc gives ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#attach-and-resync)).
- When an attach, a resync or `SessionServer::states` brings the fold up to date and that takes a reset or a dismissal, the server taps a record of an empty `redraw` carrying it ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-catch-up-record)).

## Frames and replies

- Terminal frames never enter a client's queue: its writer looks in the terminal registry after each pass for frames newer than those it sent ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#latest-wins-frames)). A new attach starts with its frames marked changed, so it is sent the session's terminals without waiting for a wake.
- A reply waits in the queue behind a marker at which the writer first sends the newer frames ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#frames-ahead-of-a-reply)).

## The client

- The file and content searches, the recency stores and the preview's images run in the client, by the functions `WolfCore`'s methods use ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-clients-own-machine)).
- The replica publishes through `SharedSnapshot::write_unparked`, which never parks as a waiting writer, for the reason `SharedSnapshot::write_async`'s doc gives.
- A wait handed to the client reaches the server's core as an `OpenWait::relayed` ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#relayed-waits)).
- `SessionClient::connect` ignores the error of clearing its handshake's read timeout ([why](../../../../notes/crates-wolf-core-src-session-decisions.md#the-handshakes-read-timeout)).

## Testing

`SessionClient::start_in_process` starts a `SessionServer` and owns it. A test that needs the server itself, or a raw connection, starts one and calls `connect`. `SessionServer::states` and `SessionClient::replica_states` give each side's fold state and published snapshot, for a check that the replica holds the server's, and `Replica::new` with `Replica::apply` replays a recorded stream. The tests, and the mode that runs core's tests through a server, are in [the tests' README](../../tests/README.md).
