# wolf-core/src/session decisions

Last verified at commit `2287020c5c4c0cbe9ba8e5e4a5e90302ee6d8de3`.

The rationale behind the decisions of [`crates/wolf-core/src/session/README.md`](../crates/wolf-core/src/session/README.md). [Sessions](../specs/sessions.md) gives the reasons for the contract itself, such as why a `redraw` record carries Neovim's arguments untouched.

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

## The client's own machine

The searches and the recency stores are handles and stores a front-end reads in process, by snapshot and wake, which the protocol does not carry; while a client and its server share a machine, they read the same files. Running them in the client departs from [Where each thing lives](session-implementation-plan.md#where-each-thing-lives), which puts the walk, `rg` and the images in the server. A remote session needs them carried, which the session plan's group D owns.

## Relayed waits

The server's core keeps a client's wait in its wait registry as it keeps a `wolf --wait` command's, so the rules that end a wait run unchanged. The relayed `OpenWait` ends by queueing `wait_ended` for the client, and counts as connected while the client's queue is open, so a client that leaves frees its waits as a command that hangs up does.

## The handshake's read timeout

`connect` reads the answer to its hello and the attach under a read timeout, then clears it for the reader thread. macOS refuses that `setsockopt` with `EINVAL` on a socket whose peer has closed, which `session_sigpipe.rs` meets. The reader then reads the end of the connection, which ends the client as any lost connection does.

## Spike 1: the local hop

`local_hop` times keystroke to flush in process and through a server on one machine. At commit `fadb191c11952ffcadeb513ae1cf76a08eafd55c` plus session-c task 1, optimized, with 400 timed keys after 50 warm-up keys per route, in microseconds:

| Worker | Build                                                           | Route            | Median | p90   |
| ------ | --------------------------------------------------------------- | ---------------- | ------ | ----- |
| macOS  | `bazel run -c opt //crates/wolf-core:local_hop`                 | in process       | 11861  | 12294 |
| macOS  | same                                                            | through a server | 12142  | 12585 |
| Linux  | `cargo run --release --locked -p wolf-core --example local_hop` | in process       | 11224  | 11629 |
| Linux  | same                                                            | through a server | 11801  | 12721 |

The hop, the difference of the medians, is 282 µs on macOS and 576 µs on Linux. The input pump's `INPUT_COALESCE_DELAY` is most of each route's time. c7 makes the benchmark a gate.
