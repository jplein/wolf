# wolf-core

The platform-agnostic Rust core of Wolf. Core contains everything Neovim-related and draws no pixels: it spawns a hermetic, pinned `nvim --embed`, attaches as a multigrid UI, folds the entire `redraw` event stream into a render-state snapshot, surfaces a Neovim-to-shell layout-intent channel for native split panes, keeps each tab's pane model and publishes its layout, accepts abstract input events, and signals the front-end through a single wake callback when a new frame is ready.

It also owns the terminal sessions, each a shell in a pty emulated through [`wolf-vt`](../wolf-vt/README.md), which Neovim shows as placeholder windows and the front-end paints from their own frames.

The crate also holds the [`wolf` command](../../specs/wolf-command.md) and [the channel](../../specs/cli-and-file-open.md) the command reaches a running Wolf through, with the rules that place the path it opens.

The rationale for this directory's decisions is in [wolf-core's decisions](../../notes/crates-wolf-core-decisions.md). The modules' decisions are in [`src/README.md`](src/README.md), with a decisions file of their own.

For workspace context see [`architecture.md`](../../specs/architecture.md) and [`build.md`](../../build.md).

## Decisions

- Core compiles with no GUI toolkit in its dependency tree, which the `wolf-core-deps` gate checks. A new capability prefers a subprocess or a hand-rolled implementation over a crate that might pull one in. The project listing in a git repository is the exception: it reads the repository with `gix`, because no `git` can ship in the macOS bundle ([why](../../notes/crates-wolf-core-decisions.md#the-one-hard-rule)).
- Every public item but `app_state`'s and `session`'s is re-exported at the crate root, so a consumer writes `wolf_core::Snapshot`. `app_state` is reached as `wolf_core::app_state::…`, and `session` as `wolf_core::session::…` but for `SessionClient`, `SessionServer`, `ClientOptions`, `ServerOptions` and `SessionError` ([why](../../notes/crates-wolf-core-decisions.md#re-exports-at-the-crate-root)).
- The `wolf` command is a binary of this crate, `src/bin/wolf/` ([why](../../notes/crates-wolf-core-decisions.md#the-wolf-command-lives-in-this-crate)).

## Layout

| Directory | Contents |
| --- | --- |
| [`src/`](src/README.md) | The crate's modules and their decisions. |
| [`src/markdown/`](src/markdown/README.md) | Preview themes and assets. |
| [`src/licenses/`](src/README.md#layout) | Verbatim third-party licence texts. |
| [`src/terminal/`](src/README.md#sessions) | The submodules of `terminal.rs`. |
| [`src/session/`](src/session/README.md) | The session protocol, its server endpoint, the registry of the servers' sockets, the daemon, the servers' saved state, the client, and its channels to another machine with the broker that answers them. |
| [`src/bin/`](src/README.md#opening-files-from-outside-wolf) | The `wolf` command; `wolf internal-server`, a session server's process; and `wolf internal-broker` and `wolf internal-attach`, the remote ends of a client's channels. |
| [`tests/`](tests/README.md) | Integration tests, most against a real Neovim process, and how to add one. |
| `examples/` | `grid_dump`, a headless smoke dump of a core against the pinned nvim; `local_hop`, run by the gates, which times keystroke to flush in process and through a session server and exits non-zero over `HOP_LIMIT`; `remote_probe`, a person's timed run against a real machine over `ssh`; `file_list_probe`, a person's timed run of one file search to `complete`, which generates its repository when the directory it is given is missing; `content_search_probe`, a person's timed run of content searches to their first match and to `complete`, over the same generated repository; and `file_list_session_probe`, a person's timed run of one file search through a session server in a process of its own, to `complete` and through a forced re-list, with keystroke latency and memory, over that repository too. |

## The public surface

`WolfCore` and `CoreConfig` own a core's life. A front-end drives a `SessionClient`, whose `SessionServer` owns the `WolfCore` ([Sessions](../../specs/sessions.md)), and core's tests drive the `WolfCore` itself, through the same `CoreApi`. A front-end reads the `Snapshot` after its `WakeFn` fires, sends `InputEvent`s and drains commands; the file search, the content search and the terminal sessions publish the same way, and `AppStateStore` persists the window state.

For its panes it calls `sync_panes` on each wake, reads the published `PaneLayout` and sends `PaneOp`s, or drains the `LayoutIntent`s into a pane tree of its own ([Pane model](../../specs/pane-model.md#what-core-publishes)). Each public item's doc comment carries its contract.

`OpenListener` and `OpenClient` are the `wolf` command's channel. `SessionDaemon` serves a session on its socket for `wolf internal-server`, and `session::registry` lists, finds and starts the session servers. `session::remote::Remote` reaches the sessions of another machine through `ssh` ([Remote](../../specs/sessions.md#remote)).

`cell_shapes` defines the shapes both front-ends draw in place of the font for [the characters drawn from code](../../specs/architecture.md#cells-drawn-from-code).

## Building and testing

[`build.md`](../../build.md) has every command: [Building and testing](../../build.md#building-and-testing) on Linux, [Building](../../build.md#building) on macOS, and [The `wolf` command](../../build.md#the-wolf-command) on both.
