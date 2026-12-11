# Session implementation plan: deliveries

Last verified at commit `8df450e9401f3c1840b9ea87b86584d331df156e`.

The deliveries, the review findings they take up, the spikes, the open questions and the documents to write of the [session implementation plan](session-implementation-plan.md).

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

b8 sorts the blocking methods into three classes. Those whose answer the snapshot already carries read the replica, as `full_width_for_win` reads the snapshot. Those on a hot path become fire-and-forget on core's ordered input channel, as `resize_grid` and `set_background` are. The rest stay requests, being one per user action.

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

Session-c task 2 keeps a resync behind a new client's hello and `attach`. Since c3, a server writes its directory's `project_state` beside its `session_state` row, and a front-end's store writes the row of each tab it runs in process.

Session-c task 4 serves an attached tab in its application's store, through `AppStateStore::serve_tab`: the store names the server's session for the tab, and writes no row and no project state of it, which its server writes.

Session-c task 4's `registry::start_server` undoes the starter's launch record in the server's environment, as a terminal's spawn does: the app's `TabCore.setLaunchDefault` puts bundle paths in the app's environment, and a server that inherited them would take Neovim from the bundle and defeat [the per-version copy](crates-wolf-core-src-decisions.md#the-per-version-copy).

Session-c task 5 attaches GNOME's tabs only when the `wolf` beside the app would find a captive `init.lua`, so a development build runs in process ([Modes](crates-wolf-gnome-src-decisions-sessions.md#modes)), and it pins `WOLF_IN_PROCESS=1` in the GNOME smokes' `cage_command`.

Session-c task 6 gives a core a front-end runs in process the session its tab is saved under, as the ID its terminals carry ([why](crates-wolf-core-src-session-decisions.md#the-session-id-a-cores-terminals-carry)). `get-session` reports `unsaved` as a boolean or `null`, not a list of files, and `wolf` itself starts a saved session a `--session` names. `delete-session` on a session run in process deletes its row only until the store's next write ([Opening files](wolf-core/opening-files.md#the-session-commands-and-the-in-session-open)).

Session-c task 7 makes spike 1's benchmark a gate step, `local-hop`, held under `HOP_LIMIT` ([why](gates.sh.md#local-hop)), and removes the in-process mode. Every tab of either application goes through a session server: a folder tab attaches to its session's own server process when the app can start one, and otherwise runs in a session server inside the app, as an empty tab always does ([macOS](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#modes), [GNOME](crates-wolf-gnome-src-decisions-sessions.md#modes)).

In the GNOME smokes, `cage_command` removes `WOLF_INIT_LUA`, and the smokes that start server processes keep their state directories in the cage's runtime directory and end their servers before they wait for `cage` ([Launching](crates-wolf-gnome-tests-smoke_headless-decisions.md#launching)). A client that owns its server gives that server's core the session its tab is saved under ([why](crates-wolf-core-src-session-decisions.md#the-session-id-a-cores-terminals-carry)).

### D. Remote

| Id  | Delivery                                                                                                               | Size   |
| --- | ---------------------------------------------------------------------------------------------------------------------- | ------ |
| d1  | The ssh transport, `internal-broker` and `internal-attach`, the login-shell lookup, the version check                  | Medium |
| d2  | macOS: Open Remote Folder, typed paths for Open and Save As, titles, the disconnect overlay, recents with a machine    | Medium |
| d3  | GNOME: the same                                                                                                        | Medium |
| d4  | Parity checks: tree, search and preview images on a machine with no desktop, and a manual run with a Mac as the remote | Small  |
| d5  | `--host` on the command line, for session commands and for the commands that open                                      | Small  |

Session-d task 1 adds `Remote`, the broker and the relay ([Remote](../specs/sessions.md#remote)). A machine's `remote-wolf` path in `wolf-config.yaml` runs with no login shell. The end and restart that an incompatible client is to offer is `registry::restart`, which the broker's `restart` runs, and neither front-end offers it: an attach to a server of another version fails as any failed attach does. `remote_probe` is the tool for spike 6 and the runs each way between the Mac and the Linux machine.

The same task closes every descriptor a detached `wolf internal-server` inherits but its standard three and, on macOS, its version lock, so a server process does not keep `cage`, which waits on a pipe it hands its client, from exiting.

Session-d task 2 gives macOS Open Remote Folder, recent folders and window-state references that name their machine, and a remote tab's typed Open File; macOS has no Save As, and `:saveas` takes a typed path. The broker answers `ensure`, a failed request closes `Remote`'s channel, and `Remotes` keeps one `Remote` per machine ([why](crates-wolf-core-src-session-decisions-remote.md#a-failed-request-closes-the-channel)).

The same task stops macOS's reconnect after `AttachSeam.attemptLimit` attempts, which [the client](../specs/sessions.md#the-client) has every front-end do. A launch that opens no saved tab shows the empty state rather than quit, so a machine that is down leaves macOS usable.

Session-d task 3 gives GNOME the same: Open Remote Folder… in the primary menu, Open Recent rows of every machine's folders, another's named `<machine>:<path>`, titles and tooltips that name the machine, and a remote tab's typed Open File and Save As. Its reconnect stops after `session_ui::ATTEMPT_LIMIT` attempts, as macOS's does, and a launch leaves out the tabs of a machine it cannot reach and opens the empty state when no saved window opens. `wolf_test_support::ssh_stand_in` holds the stand-in for `ssh` that wolf-core's, wolf-ffi's and wolf-gnome's tests share.

Session-d task 4 runs every client's file and content searches, recent files and preview images on its server, a local session's too, so a remote tab's tree, file picker, search panel and images show that machine's ([Searches](../specs/sessions.md#searches), [What a remote session has](../specs/sessions.md#what-a-remote-session-has)).

A search starts with an operation, so through a client its recent-files seed arrives with the server's first update. An image's reply carries its bytes as one msgpack binary, and it set `PROTOCOL_VERSION` to 4. A Mac or a Linux machine with no desktop as the remote, and spike 3, are person's checks, in [the spikes](crates-wolf-core-src-session-decisions-spikes.md#checks-only-a-person-can-run).

Session-d task 5 gives the `wolf` command `--host` ([On another machine](../specs/wolf-command.md#3-commands)). The session commands ask the machine's broker, which answers a new `describe` for `get-session` and `delete-session`, and it set `PROTOCOL_VERSION` to 5. `new-window`, `new-tab`, `open-file` and the first form resolve their session or path through the broker, then go to this machine's application naming the machine, which lands them as Open Remote Folder does ([why](wolf-core/opening-files.md#the-session-commands-and-the-in-session-open)).

The same task has the application, not `wolf`, start a saved session that `new-window --session` or `new-tab --session` names, and both front-ends answer `not-found` for an unknown session and `refused` for one a folder tab runs inside the app. The person's checks of `--host` are PC4 to PC7 in [the spikes](crates-wolf-core-src-session-decisions-spikes.md#checks-only-a-person-can-run).

### E. Live mirror

| Id  | Delivery                                                                                         | Size   |
| --- | ------------------------------------------------------------------------------------------------ | ------ |
| e1  | The server: the driver rule, per-client resynchronization, command routing, the divergence check | Medium |
| e2  | macOS: paint at the driver's sizes, claim on activation and input, the layout echo rule          | Medium |
| e3  | GNOME: the same                                                                                  | Medium |

Session-e task 1 makes a client the driver when it sends input, as well as when it attaches or sends `drive`, and has the server take the driver's sizes and appearance alone, which a client sends as it becomes the driver ([The driver](../specs/sessions.md#the-driver)). A terminal's pointer events carry their sender's cell size, a client asks a resync for itself, and a debug build's server sends a digest that each client checks ([Divergence](../specs/sessions.md#divergence)). It set `PROTOCOL_VERSION` to 6.

The same task leaves the front-ends as they were: an attach still claims the driver, since neither claims on activation, and both still veil a tab whose client does not drive. A terminal is shown or hidden by whichever client said so last, so a client whose tab hides a terminal stops its frames for the driver too, which e2 and e3's painting meets.

Session-e task 2 has macOS paint a session its client does not drive at the driver's sizes, clipped or padded, with no veil, and send `drive` as a tab gains focus ([The driver](../specs/sessions.md#the-driver)). Its End Session waits for the server's answer off the main thread, through the handle's `FfiSessionEnder`.

The same task changes the client and the server for both front-ends. A client echoes its own `Resize` and `ResizeDrawer` until the reply to the latest ([The layout echo](../specs/sessions.md#the-layout-echo)) and holds `SetArea` as a size of the driver's, and a server shows a terminal while any attached client shows it. No message changed, so `PROTOCOL_VERSION` stays 6. Two clients of one session on macOS are [PC8](crates-wolf-core-src-session-decisions-spikes.md#pc8-two-clients-of-one-session-on-macos), a person's check.

Session-e task 3 has GNOME paint a session its client does not drive at the driver's sizes, clipped or padded, with no veil, and send `drive` as a tab gains focus, the selected tab of an active window ([The driver](../specs/sessions.md#the-driver)). A terminal pane sends buttonless motion only while its tab holds the focus, and End Session waits for the server's answer off the main loop.

GNOME's divider takes the layout echo `SessionClient` gives both front-ends, and no message changed, so `PROTOCOL_VERSION` stays 6. Two clients of one session on GNOME are [PC9](crates-wolf-core-src-session-decisions-spikes.md#pc9-two-clients-of-one-session-on-gnome), a person's check.

### F. The command line

| Id  | Delivery                                                                                                                   | Size   |
| --- | -------------------------------------------------------------------------------------------------------------------------- | ------ |
| f1  | Window and tab ids: UUIDs saved in the window state and kept across a relaunch, on both front-ends                         | Small  |
| f2  | `wolf`: the grammar, `help`, reserved words, both outputs, exit statuses, `open-file`, the listener's requests and replies | Medium |
| f3  | `list-` and `get-` for windows and tabs, answered in core, with the focus setter; `new-`, `close-` and `focus-` on macOS   | Medium |
| f4  | GNOME: `new-`, `close-` and `focus-`, the activation token                                                                 | Small  |

Group F needs no server. It touches each front-end's window and tab code and not the pane files group B rewrites, so it can run beside A or B. Until c6, `new-window` and `new-tab` open empty tabs only. c6 adds the session commands and the two attaching flags, and d5 adds `--host`.

After f4 both front-ends carry out `new-`, `close-` and `focus-`, each answering once its change is recorded. GNOME reports focus by `is-active`, which spike 7 measures under real compositors, and hands the compositor `wolf`'s `XDG_ACTIVATION_TOKEN` with each raise. The Linux launcher hands `wolf-gnome` none of the command's terminals or pipes, so `$(wolf new-tab)` on a cold launch returns when `wolf` exits.

Wolf answers `open-file` and the first form at `taken`, before a front-end places the path, so their `window` and `tab` are `null` until a front-end answers after placing it. `WOLF_SESSION_ID` defaults `--session` only on `get-session` and `delete-session`.

The order is A, B, C, D, E, with F beside A or B. A is useful alone. C delivers the first two scenarios, D the remote one, and E the last.

### Tests

Core's tests keep constructing a `WolfCore` directly, since that is what a server wraps. c1 adds a mode that runs the same tests through a real server process and its socket, with a real Neovim, as [`CLAUDE.md`](../CLAUDE.md) asks. A test starts its server in the foreground as a child, under the throwaway `WOLF_STATE_DIR` every test binary already has, so no daemon outlives a test run.

Remote tests point a `WOLF_SSH_BIN` override at a stand-in that runs the remote command on the same machine. That exercises the broker, the relay and the reconnect path without an `sshd` in the gates. One manual run in each direction between the Mac and the Linux machine covers the real client.

The command line's grammar, its JSON and its `list-` and `get-` answers are tested in core with no display, against core's listener and a stand-in for the front-end that drains it. Session commands run against real servers. `new-`, `close-` and `focus-` need a running application: they get a smoke under `cage` on GNOME and a manual pass on macOS, and whether a requested focus arrives stays a manual check on both.

## The cleanup and the review

Each finding of the [2026-11-27 review](recommendations-2026-11-27.md) still open is taken up by a delivery, made moot by the plan, or left outside it. The review's status lines and table cells say which, as "Open; folded into the session plan's b2.", "Superseded: session plan, Quit detaches." or "Open; post-session cleanup.".

**Folded into a delivery.**

- **a1:** R4's dead-pane and spawn-colour rows, and D3's row on spawning, binding and removing a session, since a1 rewrites how a terminal starts and is shown in a window.
- **b1:** A8.
- **b2:** A4's `redraw.rs` row, A7's one `wolf_windows` notification, and both halves of R4's stale-preview row. That row is emit timing rather than the preview b7 renders: `wolf_preview` fires on `WinClosed` and `wolf_open_files` on `BufDelete`, each before its state changes. b2's one `wolf_windows` notification, scheduled after the change, fixes the first, and b2 also moves `wolf_open_files` after the buffer is gone, so the row closes whole.
- **b3 to b5:** A5; A2's terminal-key row; R3's `PendingFocus` seams; C7's per-leaf error isolation in `wolf_rebuild_layout`; D1's pane-tree and pane-model hoists; C11's divider, smallest-pane and dead-pane rows; the pane model of A4's `PaneContainerView.swift` row, in b4, and the rest of its `pane_view.rs` row, in b5; and P9's GNOME resize row in b5.
- **b6:** D1's restore hoists, A2's restart-directory and saved-session rows, and P9's GNOME re-gather row, since b6 stops the front-ends gathering the saved tab.
- **b7:** P8's open rows but its web process per preview pane, C11's three preview rows, and A2's and D1's preview rows, the document's byte shape, `MARKER_COLUMN_STRIDE` and link classification, which are what b7 moves into core.
- **b8:** C11's "A timed-out call still runs later", and D3's GNOME liveness-gate row, since b8 decides which calls still block.
- **c1:** A4's `api.rs` row, since c1 puts `WolfCore`'s surface behind the API the client also satisfies.
- **c2:** the core half of A2's and D1's close-gate rows, since ending a session asks Neovim in the server. Their front-end gates stay until c4 and c5, whose Close Tab, Close Window and Quit detach, since removing them first would edit code those deliveries replace.
- **c4:** A4's `AppDelegate.swift` row, C11's "Prefer tabs: Always" row and P9's macOS title row, which sit in the classes whose close, open and launch paths c4 rewrites.
- **c4 and c5:** the launch-restore policy's caps and its launch directory rule, which are D1's change 3 and A2's saved-session row's last parts. c4 and c5 rewrite launch, and lazy start is what lets the caps go, so one policy before them would change macOS's launch with no session to attach to.

R3 is done and keeps its status. b3 lifts its `PendingFocus` seams into core with focus, and can end a request on the `FocusWin`'s outcome, which neither seam reads: a `focus_win` Neovim refuses keeps the requested pane active until Neovim's window next moves.

**Superseded.**

- A3, and with it P1's process-wide services: a session is a process, so sessions share no watcher, listing or store in memory.
- C1's change 4, a modified-buffer mirror for Quit: Quit detaches.
- C3: one pane model restores on both platforms.
- P5: attaching is asynchronous, and Close Window and Quit detach.
- A6's application-state builder row: c3 replaces the state model it builds.
- C11's "GNOME handles no termination signal": Quit detaches, so the unsaved check moves to End Session.

**Outside the plan.** No delivery changes or removes A4's `init.lua` row, A4's terminal coordinator, per-wake scene value and one object per preview pane, P8's web process per preview pane, D1's terminal-frame and arithmetic hoists, D3's other open rows, or the open parts of T6, T8 and T9, so they stay open for a cleanup after the session work. S7's signing row is out of scope while Wolf is built locally.

## Spikes

Each is a measurement to take before the delivery that depends on it.

1. **The local hop.** Keystroke to flush at the client, in process and through a server. Before c1. The budget it sets becomes c7's gate.
2. **Daemon survival.** A server outliving the application's quit, and an ssh logout, on both platforms. On Linux this includes a machine with `KillUserProcesses` set. Before c2.
3. **macOS privacy prompts.** Which process a file-access prompt names for a server started by the application, and what a server started by ssh can read. Before c2.
4. **Upgrade under a running server.** Replacing the bundle on macOS, and a Nix garbage collection on Linux. Before c2.
5. **The remote `PATH`.** Finding `wolf` through a login shell from a non-interactive ssh command, for zsh, bash and fish. Before d1.
6. **Channel reuse.** The time to open a second channel on the control connection. Before d1.
7. **Focus on Wayland.** What `is-active` reads, and whether a requested focus arrives, on Mutter, niri and sway, with the command run from a compositor key binding. The cases are Wolf focused, another application focused, Wolf on another workspace, a launcher holding the keyboard, and a Wolf popover open. It is a check a person runs, and f4 is implemented ahead of it, on a reading of GTK's source.

Session-c task 2 measured what a worker can of spikes 2 and 4, and records them, with the checks left to a person and spike 3, in [the session decisions](crates-wolf-core-src-session-decisions-spikes.md#spikes-2-and-4). Session-d task 1 measured spike 5 for bash on both workers and zsh on macOS, and records it, with the shells no worker has and spike 6 left to a person, in [the session decisions](crates-wolf-core-src-session-decisions-spikes.md#spikes-5-and-6).

## Open questions

- **A server with no client and no work.** Nothing reaps a session. A list that shows age and running programs may be enough, or an idle session may need marking.
- **Compression.** Redraw traffic compresses well, and ssh's compression costs time on a fast link. The plan leaves it to the user's ssh configuration.
- **Search results at scale.** A re-walk resends a session's whole file listing. That is a few megabytes for a large project over a remote link, and may need a delta.

## Specs and docs to write

- A new `specs/sessions.md`: the server, the registry, the protocol's contract, attach and end, the driver, and remote.
- [`application-state.md`](../specs/application-state.md): the state split, sections 4 to 6, section 8's Neovim that outlives its tab, and section 9's move to End Session.
- [`terminal-panes.md`](../specs/terminal-panes.md): lifetime, the one-pane rule, the drawer, restore, and what a Neovim crash does.
- A new `specs/wolf-command.md`: the grammar, each command, its JSON keys and the exit statuses.
- [`cli-and-file-open.md`](../specs/cli-and-file-open.md): `WOLF_SESSION_ID` and the saved ids in section 3, the in-session route, and the listener's requests and replies.
- [`architecture.md`](../specs/architecture.md): a client component, the contract as the client presents it, and the pane model as core's.
- [`init-lua-contract.md`](../specs/init-lua-contract.md): the terminal helpers a1 changes, the tabpage helpers b1 deletes, and b2's `wolf_windows` notification.
- [`preview-trust.md`](../specs/preview-trust.md): the image URL scheme as a preview's base in place of `file://`, and its traversal guard.
- [`crates/wolf-core/src/README.md`](../crates/wolf-core/src/README.md), whose directory holds `bin/wolf/`: the install-layout revision, with its rationale in [the `src/` decisions](crates-wolf-core-src-decisions.md#how-core-embeds-neovim) beside the rules it revises.
- For every delivery, the README of each source directory it changes, with the rationale in that directory's decisions file, `notes/<flattened directory>-decisions.md`.
- [`build.md`](../build.md): the package with no GTK, and how to build and test it.
