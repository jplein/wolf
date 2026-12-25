# wolf-core/tests

Integration tests for [`wolf-core`](../README.md). Most of them drive a real, pinned Neovim rather than a mock.

```sh
cargo test -p wolf-core                     # all of them, on the Linux and Nix path
bazel test //crates/wolf-core:file_search   # one target, on the macOS Bazel host
```

The rationale for the conventions below is in [the decisions of wolf-core's tests](../../../notes/crates-wolf-core-tests-decisions.md).

## What the tests cover

Each file's `//!` doc says what it covers.

Together they cover attaching to Neovim and the render state folded from its `redraw` stream; input and the blocking queries; a window's rows for its scrollbar, the scrolls a scrollbar asks for and the last screen every scroll stops at; commands, Ex interception, the layout intents and core's pane model; the name lists of the `init.lua` contract; and liveness, restart and saving.

Further, they cover the captive runtime's behaviour, such as autoread, modelines, spell and the user's runtime and parsers; the file search, content search and terminal sessions; the state on disk, with the tabs and recent folders of another machine, its migration and several processes writing it, and each core's saved tab; the Markdown preview, its links and images, its themes and the stored default; and opening files and the `wolf` command.

They also cover the pure modules, the pane model's tree and rules, the redraw fold, config and the socket directory's lock against a probe, headlessly; the shared harness's flush wait and [test-thread cap](../../wolf-test-support/README.md#test-threads); and the process's descriptors, threads and workers.

- The `session_*.rs` files cover the session protocol, its server endpoint and client: the frames and the frozen bytes, the replica against the server's fold, the latest-wins frames, a client's resync, past its backlog or on a digest it disagrees with, and its requests' fallbacks, a search a client or a closed connection ends, and in `session_attach.rs` the end that reaches every client, the driver and a client's tab ID.
- `session_echo.rs` covers a client's layout echo against a scripted server on a socket pair, with no Neovim: its own resize shown at once and sent, a `state` older than its latest resize taken but for the layout, the server's layout taken at that resize's reply, and the pane area held while the client does not drive.
- `session_driver.rs` covers the driver rule with two clients on one server: input making its sender the driver, the session's sizes and appearance following the driver, a command reaching the client that typed it, a terminal's mouse and scroll events at their sender's cell size, and an end that claims nothing; and a pane area from a client that does not drive dropped, and a terminal shown while either client shows it, until that client detaches.
- `session_server.rs`, `session_daemon.rs` and `session_attach.rs` run `wolf internal-server`: its socket directory, the registry and its opening and starting of a directory's session, the daemon, the end, a quit in its Neovim, the saved state and where the runtime comes from; `session_daemon.rs` also covers the descriptors a detached server closes, the version lock it keeps, and a server of another version restarted through `attach::Host`.
- `session_remote.rs` runs `wolf internal-broker` and `wolf internal-attach`: the broker's requests, `ensure` among them, a failed request closing the broker's channel, `Remotes`, the relay, a server of another version restarted, through `attach::Host` too, where unsaved work and a running program refuse it unless forced, a reattach after the link drops, the login-shell lookup for bash and on macOS zsh, the `remote-wolf` path, a login profile's output, the options every channel passes to `ssh`, and the client's file and content searches, recent files and a preview's images through the relay.
- `session_commands.rs` covers the `wolf` session commands and a file opened in a session's terminal, against real servers.
- `session_host.rs` runs the `wolf` command with `--host` through the stand-in for `ssh`: the session commands against a machine's real servers and saved rows, the refusals before any channel, and a session or path found there before `new-window`, `new-tab` and an open reach the application.
- `open_files_paths.rs` covers a listed buffer's real path across a focus change and a rename, and a hidden buffer leaving the mirror at its `:bdelete`; no case lists a buffer anew, after `:bdelete` and `:badd`, which [Open-file real paths](../../../notes/crates/wolf-core/src/redraw/decode.rs.md#open-file-real-paths) says resolves it again.
- `state_processes.rs` runs each writer or heal in a child process, by re-executing its own binary on an `#[ignore]`d payload. A payload returns at once when the variables its parent sets are unset, so a run of the ignored tests passes it.
- `markdown_dom_metrics.rs` tests the preview stylesheet's DOM-metric `check` on hand-built metrics, and parses every fixture under `testdata/stylesheet/`, which wolf-gnome's [stylesheet DOM tests](../../wolf-gnome/tests/smoke_headless/README.md#the-stylesheets-dom-tests) and wolf-macos's [`PreviewStylesheetDomTests`](../../wolf-macos/Tests/WolfMacOSTests/PreviewStylesheetDomTests.swift) load into a real web view.

  A fixture is a `.markdown` file, which prettier and the Markdown checker leave alone, since its bytes are test input; its expectation block, in the grammar of `Fixture::parse`'s doc, declares the top-level blocks its page renders and names the theme it renders in, Traditional when it names none. Its stem ends in `modern` or `manuscript` exactly when it names that theme, as `every_fixture_parses` asserts. A new one joins wolf-ffi's `DOM_FIXTURES` and no other list.

- `spawn.rs` is the suite's smoke test: when it fails, nothing else in the real-nvim set is meaningful.
- The in-source `#[cfg(test)]` tests, `db.rs`'s state-table migration among them, run in `//crates/wolf-core:wolf_core_lib_test`.
- `many_cores.rs` prints its per-core costs, and `markdown_render_scale.rs` its render times, on stderr even on a pass; under Bazel, `--test_output=all` shows them. A test whose timings are read on a pass writes them to `std::io::stderr()` through `writeln!`, as these do, because libtest captures `eprintln!` on a pass.

## Adding a test file

Cargo discovers every `tests/*.rs`. **Bazel does not.** A new file needs a matching target in [`../BUILD.bazel`](../BUILD.bazel) or it runs under `cargo test` alone, which makes it a silent macOS-only gap. Declare it by kind:

- **Real-nvim** — `wolf_nvim_test(name = "<file stem>")`, the [macro](../../wolf-test-support/README.md#declaring-a-real-neovim-test) that supplies the harness, the staged nvim and `init.lua`, their env and `no-sandbox`. A call passes only what its test adds: `size`, `flaky`, a `data` entry with the `env` value naming it, or `env_inherit`. [`nvim-test-macro`](../../../tools/lint/README.md#nvim_test_macro) fails a file with `mod common;` and no call, and a call whose file has none.
- **Headless** — a plain `rust_test`, carrying only what its test adds, such as a `data` entry and its `env`. It carries `no-sandbox` only when it spawns a process or binds a socket, which the macOS build sandbox refuses too.

Every target is `//crates/wolf-core:<file stem>`. Under Cargo, a real-nvim test needs `WOLF_NVIM_BIN`, which the flake devShell exports.

## The shared harness — `common/mod.rs`

Not a test — the shared harness `wolf_nvim_test` compiles into every real-nvim target in this directory. Headless targets do not include it.

It re-exports the helpers wolf-core's, wolf-ffi's and wolf-gnome's tests share from [`wolf-test-support`](../../wolf-test-support/README.md), whose [`src/README.md`](../../wolf-test-support/src/README.md) points to their rules. Its module doc names each of its own helpers.

A file with `mod common;` never defines a name the module defines or re-exports, and a helper with another contract takes another name; [`shared-helpers`](../../../tools/lint/README.md#shared_helpers) fails it.

- A state the test's own input produces, one that arrives out of band, or one that spans flushes is read with `poll_until`, never once after one `wait_for_flush`. Its `observe` closure holds no snapshot guard past itself, for the reason `poll_until`'s doc gives.
- A case that waits for an ended server to be gone waits on `registry::running`, as `registry::restart` does, never on a listing, which drops an ending server before its socket stops taking a connect.
- A fixture that needs a swap file sits under `short_tempdir()`.

## Conventions

- A settle, wedge or bound constant is widened, never tightened, when its case flakes ([why](../../../notes/crates-wolf-core-tests-decisions.md#widening-a-bound-that-flakes)).
- On macOS no case's pass depends on FSEvents delivering an event ([why](../../../notes/crates-wolf-core-tests-decisions.md#fsevents-timing)). A watcher case there starts its core with `WOLF_FS_WATCH_FED=1`, whose watcher makes no FSEvents stream, and hands it the events notify's FSEvents backend gives for its change through `WolfCore::feed_fs_event`, as `file_search_rescan.rs`'s `surface` does. On Linux it waits on the real inotify watcher.
- A case that asserts when the rescan debounce decides starts its session with `WOLF_FS_WATCH=0` and asks for each rescan with a `FocusGained` edge ([why](../../../notes/crates-wolf-core-tests-decisions.md#fsevents-timing)).
- A case that changes the tree between a listing's start and its root's watch going live holds the watch back with `WOLF_FS_WATCH_DELAY_MS`, set before its core starts, and reads core's `fs watch live` event, as `file_search_watch_gap.rs` does.
- Temp paths are canonicalized, or compared through `pwd -P` ([why](../../../notes/crates-wolf-core-tests-decisions.md#canonical-temp-paths)).
- A case that binds an `OpenListener` names its state dir relative to a canonical temp dir that its binary enters once, as `wolf_wait.rs`'s `env` does ([why](../../../notes/crates-wolf-core-tests-decisions.md#relative-socket-paths)).
- The startup buffer is a named `<cwd>/Untitled.md`. Reaching `[No Name]` needs a raw typed `:enew`, since `InputEvent::NewBuffer` names its buffer, and history depths and buffer counts are asserted relative to the startup buffer.
- A case that sets process-global state, such as `WOLF_STATE_DIR`, `WOLF_FS_WATCH`, `WOLF_FS_WATCH_WAIT_MS`, `WOLF_FS_WATCH_DELAY_MS`, `WOLF_FS_WATCH_FED`, `WOLF_SEARCH_*`, `WOLF_RG_BATCH_BYTES`, `WOLF_RPC_TIMEOUT_MS`, `WOLF_START_TIMEOUT_MS`, `WOLF_RG_BIN`, `SIGPIPE`, the descriptor limit, a global `tracing` subscriber or a write lock on the binary's hermetic `wolf.sqlite`, holds its file's lock or owns its binary. A case that counts the whole process's threads, descriptors or child processes owns its binary ([why](../../../notes/crates-wolf-core-tests-decisions.md#process-global-state)).
- A case whose assertions hold for any client takes a body generic over `C: CoreApi` and runs in its binary as `<name>` on a `WolfCore` in process, and `<name>_through_server` on a client from a `start_served_*` starter ([why](../../../notes/crates-wolf-core-tests-decisions.md#in-process-and-through-a-server-in-one-binary)).

  One that steers the pane model on its caller's thread between a server's wakes, or counts the process's threads, descriptors or child processes, runs in process alone, its doc saying why. `copy_paste.rs`, `cmdline_pum.rs`, `close_waiting.rs`, `preview_push.rs` and `pane_model_layout.rs` hold such cases.

- A case's `wolf internal-server` is a `--foreground` child of the test, a `ServerChild`, under a state dir relative to a base its binary entered once, and the case ends it. A daemon a case starts, being no child, is ended by a guard that also runs on panic, as `session_daemon.rs`'s `EndsDaemons` does, which then also ends a daemon still starting by the session IDs the case learned ([why](../../../notes/crates-wolf-core-tests-decisions.md#no-server-outlives-a-run)).
- A case that reaches another machine points `WOLF_SSH_BIN`, once per binary, at a stand-in written with `wolf_test_support::ssh_stand_in` that runs the remote command on this machine as `sshd` does, under `env -i` with a machine directory of the case's own as `HOME`, as `session_remote.rs`'s `remote_base` does ([why](../../../notes/crates-wolf-core-tests-decisions.md#a-stand-in-for-ssh)).

  That stand-in's `WOLF_STATE_DIR` is relative, so the session's Neovim keeps its swap files under the session's directory, where a file search lists them, and a case that reads a listing leaves them out, as its `listing` does.

- A case that makes a `SessionClient` points `WOLF_STATE_DIR` at the binary's throwaway dir first, through `hermetic_state_dir()` or `config()`, since a client opens the recency stores. It holds no snapshot read guard across a call the client sends as a request, which the guard would hold to its timeout ([The client](../../../specs/sessions.md#the-client)).
- Cases assert membership, counts and round trips such as `grid_for_win`, never literal window or grid handles or map order.
- A plain `:hi` fires no `ColorScheme`, so a case follows it with `:doautocmd ColorScheme`.
- A script or binary that a case or the code under test runs, such as the core or Neovim, is written through `write_executable`, and the built `wolf` a case runs from a path of its own is linked there through `link_executable`, as [Executables a test runs](../../wolf-test-support/README.md#executables-a-test-runs) requires. A bundle's `wolf`, whose change time the bundle's fingerprint reads, is a clone of such a link, through `session_server.rs`'s `clone_wolf_copy`.
- A case that builds a git repository runs `git` with the developer's configuration shut out on each command, through the command's own `GIT_CONFIG_NOSYSTEM=1` and `GIT_CONFIG_GLOBAL=/dev/null`, never the process's environment, as `file_search_git.rs`'s `git_in` does ([why](../../../notes/crates-wolf-core-tests-decisions.md#git-in-a-test)).
- A missing premise or staged tool panics rather than skipping. `search.rs`'s `rg_bin_or_skip` is the exception.
- A case types `^C` into a job only once the job has printed from its own code, as `terminal_list.rs`'s job prints `job-42`: a `^C` typed when the terminal list first reports the job running can be lost ([why](../../../notes/crates-wolf-core-tests-decisions.md#interrupting-a-job)).
- A session's program starts before `open_session` returns, so a case that asserts the program's output shows no sooner than a time the case measures holds the program on a `read` until the case sends a key, and measures from that key, as `terminal_session.rs`'s render-hold cases do ([why](../../../notes/crates-wolf-core-tests-decisions.md#timing-session-output)).
