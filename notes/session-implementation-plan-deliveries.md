# Session implementation plan: deliveries

Last verified at commit `122412ea2cc62a0599769b43150c146933df9b33`.

The deliveries, spikes, open questions and documents to write of the [session implementation plan](session-implementation-plan.md).

## Deliveries

Each delivery leaves the gates green on both platforms and is sized as one regina task. Sizes are relative.

### A. Terminals in any pane

| Id  | Delivery                                                                                                                     | Size   |
| --- | ---------------------------------------------------------------------------------------------------------------------------- | ------ |
| a1  | Core and `init.lua`: lifetime, show and move, the guard, kill, the drawer slot, the running-program query, the terminal list | Medium |
| a2  | macOS: the picker, the three commands, the bridge                                                                            | Medium |
| a3  | GNOME: the same                                                                                                              | Medium |

a1 also rewrites the terminal spec's lifetime, drawer and restore sections.

### B. Core owns the pane model

| Id  | Delivery                                                                                                                 | Size   |
| --- | ------------------------------------------------------------------------------------------------------------------------ | ------ |
| b1  | Delete the multi-tabpage model                                                                                           | Small  |
| b2  | Split `redraw.rs` into decode, a pure fold and effects                                                                   | Medium |
| b3  | The pane model in core, publishing a layout and taking operations                                                        | Large  |
| b4  | macOS renders the published layout                                                                                       | Large  |
| b5  | GNOME renders the published layout                                                                                       | Large  |
| b6  | Core captures and writes the saved tab; the front-ends stop gathering it                                                 | Medium |
| b7  | Preview as a push: the head once, the body per change, links classified in core, the image URL scheme on both front-ends | Large  |
| b8  | The blocking-call audit                                                                                                  | Medium |

b3 covers the tree, bindings, focus, zoom, the drawer, intents, restore as an explicit state machine, restart rebinding, and the other-pane and file-open targets. Its tests are headless, on a real Neovim.

b8 sorts the blocking methods into three classes. Those whose answer the snapshot already carries read the replica, and `full_width_for_win` is a candidate. Those on a hot path, `resize_grid` and `set_background`, become fire-and-forget. The rest stay requests, being one per user action.

Group B is the largest part of the plan and the riskiest, because it rewrites the glue the review found untested on both platforms. It is done in process, before any server exists, so that a regression is a pane bug and not a protocol bug.

### C. The session server, on one machine

| Id  | Delivery                                                                                                                    | Size   |
| --- | --------------------------------------------------------------------------------------------------------------------------- | ------ |
| c1  | The protocol module, the client replica, and one API both the in-process core and the client satisfy                        | Large  |
| c2  | `wolf internal-server`: the daemon, the socket directory, find-or-create, the hello, end, saved state, runtime resolution   | Large  |
| c3  | The state model and its migration                                                                                           | Medium |
| c4  | macOS on the client: attach and detach, the overlays, the session picker, End Session, Open Folder, launch                  | Large  |
| c5  | GNOME: the same                                                                                                             | Large  |
| c6  | `WOLF_SESSION_ID`, `wolf` inside a session, the session commands, and `--session` and `--dir` on `new-window` and `new-tab` | Medium |
| c7  | The latency benchmark in the gates; remove the in-process mode from both applications                                       | Small  |

c2 includes the per-version copy on macOS and a package with no GTK.

### D. Remote

| Id  | Delivery                                                                                                               | Size   |
| --- | ---------------------------------------------------------------------------------------------------------------------- | ------ |
| d1  | The ssh transport, `internal-broker` and `internal-attach`, the login-shell lookup, the version check                  | Medium |
| d2  | macOS: Open Remote Folder, typed paths for Open and Save As, titles, the disconnect overlay, recents with a machine    | Medium |
| d3  | GNOME: the same                                                                                                        | Medium |
| d4  | Parity checks: tree, search and preview images on a machine with no desktop, and a manual run with a Mac as the remote | Small  |
| d5  | `--host` on the command line, for session commands and for the commands that open                                      | Small  |

### E. Live mirror

| Id  | Delivery                                                                                         | Size   |
| --- | ------------------------------------------------------------------------------------------------ | ------ |
| e1  | The server: the driver rule, per-client resynchronization, command routing, the divergence check | Medium |
| e2  | macOS: paint at the driver's sizes, claim on activation and input, the layout echo rule          | Medium |
| e3  | GNOME: the same                                                                                  | Medium |

### F. The command line

| Id  | Delivery                                                                                                                   | Size   |
| --- | -------------------------------------------------------------------------------------------------------------------------- | ------ |
| f1  | Window and tab ids: UUIDs saved in the window state and kept across a relaunch, on both front-ends                         | Small  |
| f2  | `wolf`: the grammar, `help`, reserved words, both outputs, exit statuses, `open-file`, the listener's requests and replies | Medium |
| f3  | `list-` and `get-` for windows and tabs, answered in core, with the focus setter; `new-`, `close-` and `focus-` on macOS   | Medium |
| f4  | GNOME: the focus setter, `new-`, `close-` and `focus-`, the activation token                                               | Small  |

Group F needs no server. It touches each front-end's window and tab code and not the pane files group B rewrites, so it can run beside A or B. Until c6, `new-window` and `new-tab` open empty tabs only. c6 adds the session commands and the two attaching flags, and d5 adds `--host`.

The order is A, B, C, D, E, with F beside A or B. A is useful alone. C delivers the first two scenarios, D the remote one, and E the last.

### Tests

Core's tests keep constructing a `WolfCore` directly, since that is what a server wraps. c1 adds a mode that runs the same tests through a real server process and its socket, with a real Neovim, as [`CLAUDE.md`](../CLAUDE.md) asks. A test starts its server in the foreground as a child, under the throwaway `WOLF_STATE_DIR` every test binary already has, so no daemon outlives a test run.

Remote tests point a `WOLF_SSH_BIN` override at a stand-in that runs the remote command on the same machine. That exercises the broker, the relay and the reconnect path without an `sshd` in the gates. One manual run in each direction between the Mac and the Linux machine covers the real client.

The command line's grammar, its JSON and its `list-` and `get-` answers are tested in core with no display, against a stand-in for the application's side of the listener. Session commands run against real servers. `new-`, `close-` and `focus-` need a running application and get a manual pass on each platform.

## Spikes

Each is a measurement to take before the delivery that depends on it.

1. **The local hop.** Keystroke to flush at the client, in process and through a server. Before c1. The budget it sets becomes c7's gate.
2. **Daemon survival.** A server outliving the application's quit, and an ssh logout, on both platforms. On Linux this includes a machine with `KillUserProcesses` set. Before c2.
3. **macOS privacy prompts.** Which process a file-access prompt names for a server started by the application, and what a server started by ssh can read. Before c2.
4. **Upgrade under a running server.** Replacing the bundle on macOS, and a Nix garbage collection on Linux. Before c2.
5. **The remote `PATH`.** Finding `wolf` through a login shell from a non-interactive ssh command, for zsh, bash and fish. Before d1.
6. **Channel reuse.** The time to open a second channel on the control connection. Before d1.
7. **Focus on Wayland.** What `is-active` reads, and whether a requested focus arrives, on Mutter, niri and sway, with the command run from a compositor key binding. The cases are Wolf focused, another application focused, Wolf on another workspace, a launcher holding the keyboard, and a Wolf popover open. Before f4.

## Open questions

- **A server with no client and no work.** Nothing reaps a session. A list that shows age and running programs may be enough, or an idle session may need marking.
- **Compression.** Redraw traffic compresses well, and ssh's compression costs time on a fast link. The plan leaves it to the user's ssh configuration.
- **Search results at scale.** A re-walk resends a session's whole file listing. That is a few megabytes for a large project over a remote link, and may need a delta.

## Specs and docs to write

- A new `specs/sessions.md`: the server, the registry, the protocol's contract, attach and end, the driver, and remote.
- [`application-state.md`](../specs/application-state.md): the state split, sections 4 to 6, and section 9's move to End Session.
- [`terminal-panes.md`](../specs/terminal-panes.md): lifetime, the one-pane rule, the drawer, restore, and what a Neovim crash does.
- A new `specs/wolf-command.md`: the grammar, each command, its JSON keys and the exit statuses.
- [`cli-and-file-open.md`](../specs/cli-and-file-open.md): `WOLF_SESSION_ID` and the saved ids in section 3, the in-session route, and the listener's requests and replies.
- [`architecture.md`](../specs/architecture.md): a client component, the contract as the client presents it, and the pane model as core's.
- `wolf-core-decisions.md`: the install-layout revision and the decisions each delivery makes.
