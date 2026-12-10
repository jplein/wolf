# wolf-core/src decisions: opening files

Last verified at commit `d080d52f8f381fad8d628d2677179ddfe5049634`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

## Opening files from outside Wolf

[The `wolf` command and opening files](../../specs/cli-and-file-open.md) owns the contract. These are the decisions behind core's half of it.

- One `OpenListener` serves an app process, on std threads rather than a core's tokio runtime, because every core belongs to a tab that can close.
- Each connection is served on a thread of its own, with the read timeout `OPEN_REQUEST_TIMEOUT` and the line cap `OPEN_REQUEST_MAX`, so a client that stalls or floods holds up no other and holds no thread for long.
- A plain request is queued and the wake fired before `Taken` is sent, so a command that exited `0` has its request in the queue. A wait is answered `Taken` first and queued after, because once queued it can end at any moment, and its end must never reach the command ahead of `Taken`.
- A wait lives in its tab's core, in a registry the redraw handler and the supervisor share, and `OpenWait`'s `Drop` answers `1`. Any route that loses a wait, a tab closed before placement, a dropped drain or the app quitting, therefore ends its command rather than leaving it hanging.
- `wait_on` queues its registration as input, behind the `:edit` that opened the file, so the buffer exists when `init.lua` looks it up by name. A direct RPC could overtake that queued `:edit` and find no buffer.
- The supervisor ends a crashed Neovim's waits itself, without waiting for `restart_nvim`, because the user may never restart, and the crashed Neovim's buffers are gone.
- A command's hang-up is checked only when a hide asks `wolf_wait_live`, with no watcher thread per wait; otherwise the wait's final write fails and is ignored. A hung-up wait matters only to the "still waiting" toast, which must not name a file nobody waits for.
- The socket is mode `0600`, because any process that can connect can make Wolf open a path. It is bound only once the state directory is `0700`, so no other user can reach it between `bind` and the chmod, and `bind` refuses a directory it cannot make private. A umask around `bind` is rejected: the umask is process-wide, and a Neovim or shell forked meanwhile would keep it.
- An existing socket file is probed before it is unlinked, and only a refused connect marks it as stale, left by a crashed app. Any other connect failure is returned and removes nothing, because it does not show the listener is gone: a socket of another kind, or one the user cannot connect to, may be live. A live listener's socket is `InUse`, and a file that is not a socket is never removed.
- `Drop` unlinks the socket only when its `(dev, ino)` is still the one it bound, read through the absolute path recorded at bind, so a listener never removes a successor's socket, whatever the working directory has become.
- The accept loop polls the listener beside one end of a socket pair that `Drop` closes, so a drop stops it at once rather than at the next connection.
- The 103-byte limit measures the socket path as given, so a relative state directory passes. The tests rely on it, because Bazel's test `TMPDIR` on macOS leaves no room for an absolute socket path.
- The wire is one JSON object per line, and unknown keys are ignored, so either side can gain a field. A path that is not UTF-8 has no JSON string, so the command refuses it.
- The listener answers a request naming a command it does not carry out `not-implemented`, so an app older than its `wolf` names the command it lacks, and one naming no command `bad-request`, so no line is read as an open it did not ask for. `read_request` reads `command` from the parsed object before it reads the request's fields, rather than through an internally tagged enum, which would report an unknown name and a malformed line as one error.
- A linked worktree is recognised by reading `.git` and `commondir`, not by running `git`: a GUI app's `PATH` is minimal, and on macOS `/usr/bin/git` is an Xcode shim that can prompt.
- On macOS the command's `launcher` runs `/usr/bin/open -b` on Wolf's bundle identifier, which `crates/wolf-macos/Info.plist` also holds. Under a non-empty `WOLF_STATE_DIR` there is no launcher: an app started by Launch Services inherits no environment, so it listens in the default state directory and never in the override, and a launch could only wait out `LAUNCH_TIMEOUT`. This also keeps every test, which sets `WOLF_STATE_DIR`, from launching an installed Wolf.
- On Linux the `launcher` starts the `wolf-gnome` beside the executable, the package's `bin/` layout, and with none there is no launcher, which keeps a test's copied `wolf` from launching anything. The child inherits the environment, so it listens where the command connects and the `WOLF_STATE_DIR` rule does not apply; a relative `WOLF_STATE_DIR` is made absolute, since the child starts elsewhere.
- The Linux child starts in `/`, so its restore adds no window for the command's directory and a cold launch restores the session alone; the request carries its own absolute path. It gets no `WOLF_TAB_ID`, since the app belongs to no tab.
- The Linux child's stdout and stderr are nulled when they are a terminal or a pipe, or of a kind that cannot be read, and inherited otherwise, as a regular file such as a smoke's log or the journal's socket. Writing to a closed terminal would fail every later `eprintln!`, and a pipe's reader waits until every writer has closed it, so an app holding the pipe of `$(wolf new-tab)` would keep it waiting until the app quit. Nobody waits on a file. It runs in its own process group, so a terminal's hangup does not reach it.
- The Linux child inherits `XDG_ACTIVATION_TOKEN`. GDK reads and unsets it as it loads, so the app's first window takes it and no Neovim or shell the app starts inherits it.
- [§5.2](../../specs/cli-and-file-open.md#52-choosing-the-pane) rule 4's whole-tab split is `WolfCore::open_split_left`, a `topleft vsplit` that answers the new window synchronously and emits no `Split` intent. A `Split` intent names the pane it split from, which a front-end splits, never the whole tab, so the caller binds the window it is handed: core's pane model, or a front-end that keeps its own pane tree.

## The command line

[The `wolf` command line](../../specs/wolf-command.md) owns the grammar `bin/wolf.rs` parses. These are the decisions behind how it does.

- The parser, both helps, the usage lines and the reserved words read only `FLAGS` and `COMMANDS`, plus the verbs and nouns, so help and the reserved words cannot drift from what the parser accepts, and a flag's letter, defined once, means the same in every command.
- Parsed values live in a map keyed by the flag's long name, never in typed fields per command. A command not carried out checks its values and never reads them, and rustc's `dead_code` fails the lint on a field nothing reads.
- A command not carried out answers `not-implemented` before it connects, so it launches no Wolf and waits out no `LAUNCH_TIMEOUT` to answer nothing. Its command line is checked first, so one that is wrong is refused the same way once the command is carried out. `--session` and `--dir` on `new-window` and `new-tab` answer so too, after the exclusivity rule, so giving both is still `usage`.
- Help wins over every usage error on its command line, so `help` added to a wrong command line shows what is right. Under `--output json` help is an object too, so every JSON run prints exactly one object.
- `open-file` and the first form answer `null` for `window` and `tab`, because the listener answers `taken` before a front-end places the path (above). Naming the tab needs a front-end to answer after it places the path, which no front-end does.
- `--session` defaults to `WOLF_SESSION_ID` only where it is required. On `new-window` and `new-tab` it is optional and attaches, so a default would attach every `wolf new-tab` run where `WOLF_SESSION_ID` is set to that session, when an empty tab was asked for.
- `exit_status` matches `ErrorCode` with no wildcard arm, so a new code cannot reach a user without an exit status chosen for it.

## Window and tab commands

[The `wolf` command line](../../specs/wolf-command.md#3-commands) owns what the window and tab commands answer, and [the channel](../../specs/cli-and-file-open.md#2-the-channel) their requests and replies. These are the decisions behind how core answers them.

- `list-` and `get-` read the windows the front-end last submitted, through `app_state::open_windows`, never the joined tree. The join leaves out a core tab that has posted nothing, such as a tab just opened, so a `new-tab` followed by `list-tabs` would not list its tab. A `TabEntry::Saved` entry is no open tab, and a window with no open tab is left out.
- A listener with no store attached answers `list-` and `get-` `not-implemented`, and one whose front-end has not called `take_window_commands` answers `new-`, `close-` and `focus-` so too. It cannot tell an app with no window from one that does not report its windows, so it never answers either as "no window".
- A taken command is answered `taken` at once and its result once the front-end carries it out, as a wait is. A cold launch restores the session before it drains, which can outlast `REPLY_TIMEOUT`, so `wolf` reads `taken` within that bound and the result within `COMMAND_TIMEOUT`. A `TakenCommand` dropped unanswered answers `unreachable`, so a command lost with the app ends rather than waits out its timeout.
- Commands and open requests share one queue, drained in arrival order by `drain_queued`, so `open-file` then `new-window` act in that order. Sequential `wolf` runs need no lock of their own: a command's `wolf` exits only after `done`, which follows the drain.
- `drain_taken` returns the open requests alone and drops any command, which answers it `unreachable`, so a front-end that takes no command can keep `drain_taken`.
- The replies `windows`, `window`, `tabs`, `tab` and `done` each carry exactly the keys of its command's JSON output, so `wolf` prints a `list-` or `get-` reply as the reply object less its `reply` key, and the channel and the output cannot drift apart.
- With nothing listening, `bin/wolf.rs` answers a `list-` or `get-` command through core's own `answer_query` over no window, so the not-running answer cannot drift from the listener's.
