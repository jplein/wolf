# wolf-core decisions: opening files

Last verified at commit `1abfb83b013b22dd42b5e13ae533b4f0346c99cd`.

## Opening files from outside Wolf

[The `wolf` command and opening files](../../specs/cli-and-file-open.md) owns the contract. These are the decisions behind core's half of it.

- The `wolf` command is `src/bin/wolf.rs` in this crate, not a crate of its own. The client and the listener share one protocol module, so the two sides cannot drift, and the command links no GUI toolkit because core has none.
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
- A linked worktree is recognised by reading `.git` and `commondir`, not by running `git`: a GUI app's `PATH` is minimal, and on macOS `/usr/bin/git` is an Xcode shim that can prompt.
- On macOS the command's `launcher` runs `/usr/bin/open -b` on Wolf's bundle identifier, which `crates/wolf-macos/Info.plist` also holds. Under a non-empty `WOLF_STATE_DIR` there is no launcher: an app started by Launch Services inherits no environment, so it listens in the default state directory and never in the override, and a launch could only wait out `LAUNCH_TIMEOUT`. This also keeps every test, which sets `WOLF_STATE_DIR`, from launching an installed Wolf.
- On Linux the `launcher` starts the `wolf-gnome` beside the executable, the package's `bin/` layout, and with none there is no launcher, which keeps a test's copied `wolf` from launching anything. The child inherits the environment, so it listens where the command connects and the `WOLF_STATE_DIR` rule does not apply; a relative `WOLF_STATE_DIR` is made absolute, since the child starts elsewhere.
- The Linux child starts in `/`, so its restore adds no window for the command's directory and a cold launch restores the session alone; the request carries its own absolute path. It gets no `WOLF_TAB_ID`, since the app belongs to no tab.
- The Linux child's stdout and stderr are nulled when they are a terminal, since writing to a closed terminal would fail every later `eprintln!`, and inherited otherwise, for the journal or a smoke's log. It runs in its own process group, so a terminal's hangup does not reach it.
- [§5.2](../../specs/cli-and-file-open.md#52-choosing-the-pane) rule 4's whole-tab split is `WolfCore::open_split_left`, a `topleft vsplit` that answers the new window synchronously and emits no `Split` intent. A `Split` intent names the pane it split from, which a front-end splits, never the whole tab, so the front-end binds the window it is handed.
