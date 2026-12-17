# wolf-core/src/session decisions: spikes

Last verified at commit `b81ee806df3b78eae68534d51e48b4be70494fb3`.

A part of [the session decisions](crates-wolf-core-src-session-decisions.md), the rationale behind the decisions of [`crates/wolf-core/src/session/README.md`](../crates/wolf-core/src/session/README.md) that concern the spikes: what they measured, and what only a person checks.

## Spikes 2 and 4

Measured by `session_daemon.rs` and `session_server.rs` on the tree of session-c task 2 over commit `f2e6971be2d7118386f3e62d29607611d8fa2293`:

- **Spike 2**, on both workers. A daemon started by `wolf internal-server` from a `/bin/sh` in its own process group answers `identify` after that group is sent `SIGHUP`, `SIGTERM` and `SIGKILL` and the shell is reaped. Without its `setsid`, it dies with the group.
- **Spike 4**, on macOS. Two servers started from one bundle run from one per-version copy. After the bundle is removed and replaced by one whose Neovim exits at once, a Neovim restart in the first server succeeds and its liveness returns to `Alive`. Ending the first server keeps the copy, and ending the second removes it.

These are a person's checks, unmeasured:

- A server outliving an `ssh` logout, on both platforms, and on a Linux host whose `logind.conf` sets `KillUserProcesses=yes`, where logind ends every process of the login's scope and a server has no scope of its own.
- Spike 3: which process a macOS privacy prompt names for a server whose directory is under `~/Documents`, started from a terminal, over `ssh` and from the app, and what the `ssh`-started one can read, with the steps of [PC2](#pc2-spike-3-a-server-started-over-ssh-on-macos).
- Reinstalling `Wolf.app` with `bazel run //crates/wolf-macos:InstallWolf` under a running server, and `nix-collect-garbage` under a server running from the `wolf` package with no root left on its store path. Neovim's restart and a new terminal must still work in each.
- A bundle on a volume that cannot clone, whose server logs the failed clone and runs from the bundle, and whether Gatekeeper blocks a quarantined bundle's copied `wolf`.

## Spikes 5 and 6

Spike 5 is measured by `session_remote.rs`, through its stand-in for `ssh` ([why](crates-wolf-core-tests-decisions.md#a-stand-in-for-ssh)). A login `/bin/bash` 3.2 and `/bin/zsh` on macOS, and the dev shell's bash 5.3 on Linux, each find `wolf` through the login profile alone: with `-l` removed, `wolf_is_found_through_a_bash_login_shell` failed `exec: wolf: not found` on both workers, and `wolf_is_found_through_a_zsh_login_shell` failed `command not found: wolf`.

These are a person's checks, each run with [`remote_probe`](../crates/wolf-core/examples/remote_probe.rs), whose doc gives its commands, unmeasured:

- Spike 5 for the shells no worker has: fish as the login shell on a Linux host and on a Mac, and zsh on a Linux host, with `wolf` put on `PATH` by the login profile alone (`config.fish` under `status is-login`, `~/.zprofile`).
- Spike 6: two runs in a row against a host with key or agent authentication. The second run's `connect` and both runs' `attach` time a channel on the control connection the first opened; record them here.
- A run each way between the Mac and the Linux machine that attaches and detaches, after which `ssh <host> wolf list-sessions` lists the session running. It also checks Linux's OpenSSH against `SSH_OPTIONS`, which only macOS's `ssh -G` has parsed, and that the remote `wolf` finds its own Neovim and `init.lua`, which the stand-in hands it.
- That an `ssh` started from `Wolf.app` or `wolf-gnome` finds the user's agent through `SSH_AUTH_SOCK`, and that the `ControlPersist` master holds none of the application's pipes once it quits.

## Checks only a person can run

Session-d task 4's checks of a remote session's tree, searches and images, task 5's of `wolf --host` (PC4 to PC7), which the stand-in for `ssh` runs on this machine alone and no test drives through a front-end, session-e tasks 2's and 3's of two clients of one session, on macOS (PC8) and on GNOME (PC9), and the restart of a session of another version, on macOS (PC10) and on GNOME (PC11). Record each run's results here.

### PC1. A Mac as the remote machine

1. On the Mac, turn on System Settings › General › Sharing › Remote Login for the user. Install Wolf with `bazel run //crates/wolf-macos:InstallWolf`, and choose Install `wolf` Command in the app, which links `/usr/local/bin/wolf`.
2. On the client, a Linux machine running `wolf-gnome` or another Mac running Wolf, check that `ssh -o BatchMode=yes <mac> true` exits `0` and that `ssh <mac> 'exec "$SHELL" -l -c "command -v wolf"'` prints a path. If it prints nothing, add `remote-wolf:` with `<mac>: /usr/local/bin/wolf` under `config:` in the client's `wolf-config.yaml`.
3. On the Mac, make `~/wolf-d4` holding `docs/guide.md` with the word `needle`, `doc.md` with `![](img.png)`, and a PNG `img.png`.
4. On the client, Open Remote Folder with machine `<mac>` and path `~/wolf-d4`. Check each of these:
   - the title names `<mac>`;
   - the tree lists the three files;
   - Go to File lists them, and after `doc.md` is opened once, lists it first;
   - the search panel finds `needle` in `docs/guide.md`;
   - the preview of `doc.md` shows the image;
   - `touch new.md` in its terminal, then focusing the editor, adds `new.md` to the tree;
   - `wolf docs/guide.md` typed in the terminal opens it in the tab.
5. Close the tab. `ssh <mac> wolf list-sessions` lists the session running, and Open Recent `<mac>:~/wolf-d4` reattaches with its panes. Then End Session, after which `ssh <mac> wolf list-sessions` does not list it running.

### PC2. Spike 3: a server started over `ssh` on macOS

1. On the Mac, make `~/Documents/wolf-spike3`, `~/Desktop/wolf-spike3` and `~/Downloads/wolf-spike3`, each holding `note.md` with `needle`. No server runs for them.
2. Record whether Remote Login's "Allow full disk access for remote users" is on.
3. From the client, Open Remote Folder on each folder. Record for each:
   - whether it opens;
   - whether the tree lists `note.md`;
   - whether `:e note.md` shows its text;
   - whether the search panel finds `needle`;
   - whether a privacy prompt appears on the Mac's screen, and the process it names.
4. Repeat step 3 with the setting toggled.
5. In one session's terminal, run `echo x | pbcopy; pbpaste`, `open -a TextEdit` and `osascript -e 'display dialog "x"'`. Record each one's output or error.
6. On the Mac itself, Open Folder `~/Documents/wolf-spike3` in Wolf. It attaches the session the `ssh` login started, with the same ID in `wolf list-sessions`. Repeat steps 3 and 5 there.
7. Quit the client, so its `ssh` master ends. Check on the Mac that `wolf list-sessions` still lists the session running. End the sessions.

### PC3. A Linux machine with no desktop as the remote

Install `packages.wolf` there with `nix profile install <checkout>#wolf`, or set its `remote-wolf` to the package's store `bin/wolf`. Run PC1's steps 3 to 5 from Wolf on macOS and from `wolf-gnome`.

A remote tab's tree, picker, search panel and preview images are drawn on a display only in PC1 and PC3: no smoke reaches another machine.

### PC4. `wolf --host` over a real `ssh`

Against a machine `<m>` with `wolf` installed, as PC1's step 2 checks:

1. Run `wolf list-sessions --host <m>`, `wolf new-session --host <m> --dir <a relative directory of the remote home>`, `wolf get-session --host <m> --session <that ID>` and `wolf delete-session --host <m> --session <that ID>`. Record each output.
2. With Wolf open on a tab of `<m>`, run `ssh -O check -S <state>/ssh/<name> <m>` before and after step 1, `<name>` the file under `<state>/ssh/`. Check that both report a running master, so the commands used the app's connection.
3. Check that `$(wolf list-sessions --host <m> -o json)` returns as soon as `wolf` exits, whatever `ControlPersist` keeps in the background.

### PC5. `wolf --host` on macOS

1. Run `wolf new-window --host <m> --dir <a relative directory>`. Check that a window opens on that directory of `<m>`, its title naming `<m>`.
2. Run `wolf new-tab --host <m> --session <ID>` for a running session, a saved one and an unknown one. Check that the first two open a tab on the session and the third exits `1` with `not-found`.
3. Run `wolf --host <m> <dir>` and `wolf --host <m> <file>` with a tab of `<m>` open on an ancestor of the file. Check that the directory lands as Open Remote Folder does and the file opens in that tab.
4. Run `wolf --wait --host <m> <file>`, close the file's buffer, and check that the command exits `0`.

### PC6. `wolf --host` on GNOME

1. Run PC5's steps with `wolf-gnome`.
2. From a terminal in front of Wolf, run `wolf --host <m> <dir>` for a folder of `<m>` open in a tab of a window behind another, then for one no tab has open. Check that each brings its window forward, as `wolf <dir>` of a folder of this machine does.

### PC7. The refusals of `--session`

1. On macOS, in a build whose bundle has no `bin/wolf`, or after `:cd` out of an empty tab, read that tab's session with `wolf get-tab --tab <its ID>`. Check that `wolf new-tab --session <that session>` exits `1` with `refused` and the message `session <ID> runs inside Wolf, so only the tab it runs in shows it`.
2. On macOS and on GNOME, check that `printf '{"command":"new-tab","session":"<a fresh UUID>"}\n' | nc -U <state>/wolf.sock` answers `not-found`.

### PC8. Two clients of one session on macOS

1. Open a folder in Wolf, then run `wolf new-tab --session <ID>` from a terminal outside Wolf, with the folder's session ID from `wolf list-sessions`, so a second tab of the app shows the session. Drag that tab into a window of its own, and give the two windows different sizes.
2. Type in one window. Check that the other paints the same text as it is typed, with no veil, its panes clipped where the typing window's are larger and padded where they are smaller, and that a terminal's output shows in both.
3. Click the other window. Check that the session takes its sizes, and that a scroll over the window that is not key gives the session to that window too.
4. Drag a divider in one window. Check that it follows the pointer and never jumps back, and that the other window shows the new proportions.
5. In one window open the file picker and the palette, expand a tree folder, scroll a preview and change the font size. Check that the other window shows none of them.
6. Leave a buffer unsaved, choose End Session in one window and cancel its alert, then type `:WolfEndSession` in the other. Check that each alert shows over its own window alone and names the unsaved changes, and that ending anyway closes the tab in both windows. Then choose End Session on a tab of another machine over a slow link, and check that the window keeps answering clicks and typing while End Session waits for its server.

### PC9. Two clients of one session on GNOME

Under Mutter, niri and sway, with the installed package, which attaches its folder tabs to session servers:

1. Open a folder in `wolf-gnome`, then run `wolf new-tab --session <ID>` from a terminal outside Wolf, with the folder's session ID from `wolf list-sessions`, so a second tab of the app shows the session. Drag that tab out of the tab bar into a window of its own, and give the two windows different sizes.
2. Type in one window. Check that the other paints the same text as it is typed, with no veil, its panes clipped where the typing window's are larger and padded where they are smaller, and that a terminal's output shows in both.
3. Click the other window. Check that the session takes its sizes. Then scroll over the first window, now not active, and check that the session takes its sizes back.
4. In a terminal pane run `printf '\033[?1003h'; cat -v`, so the terminal reports every motion. Move the pointer over that pane in the window that is not active, and check that `cat -v` prints nothing more and the session keeps the active window's sizes.
5. Drag a divider in one window. Check that it follows the pointer and never jumps back, and that the other window shows the new proportions.
6. In one window open the file picker and the palette, expand a tree folder and scroll a preview. Check that the other window shows none of them.
7. Leave a buffer unsaved, choose End Session in one window and cancel its dialog, then type `:WolfEndSession` in the other. Check that each dialog shows over its own window alone and names the unsaved changes, and that ending anyway closes the tab in both windows. Then choose End Session on a tab of another machine over a slow link, and check that the window keeps answering clicks and typing while End Session waits for its server.

### PC10. A session of another version on macOS

With `Wolf.app` built from a commit whose `PROTOCOL_VERSION` is another, such as `05c4e393` (version 7), and this build's bundle:

1. In the other build, open folders A and B. Leave B's buffer unsaved and run `sleep 600` in its terminal, then quit.
2. Install this build and launch it. Check that A's tab restores without a prompt and with fresh shells, and that one prompt names B, says another version of Wolf started it, warns that its unsaved changes will be lost and names `sleep`.
3. Choose Cancel. Check that no tab of B opens and that the toast reads `Session not opened for <B>: it runs another version of Wolf`. Relaunch and choose Restart Session: check that B's tab opens with its saved tab.
4. With sessions of the other build running for folders C, left with unsaved work, and D, clean: open C from Open Recent in an empty tab and choose Cancel, and check that the toast shows in that empty tab. Open D from the palette's Open Recent row in a folder tab, and check that it opens without asking.
5. Run `wolf new-tab --session <C's ID>` with C still unsaved and choose Cancel. Check that it exits `1` with `refused` and a message naming the other version. Run it again with `--window <W>`, W a window holding one clean tab, and while its prompt shows on W, run `wolf close-window --window <W>` in another shell: check that the first command exits `1` at once with the same answer, and that no prompt is left on screen.
6. In one shell line, kill a tab's server and start its session with the other build's `wolf internal-server --dir <dir> --session <ID>`. Check that the tab's reconnect restarts it once, with no retry loop, and reattaches.
7. Kill it again and wait for Start Again, then start it with the other build as in step 6 and press Start Again. Check that the tab restarts the session and reattaches.

The `.otherVersion` overlay of a restart that opened nothing is not staged by these steps: `TabCoreTests.swift`'s MT2 covers its routing.

### PC11. A session of another version on GNOME

Run PC10's steps with the installed package of each build, under Mutter, and check the prompt as a dialog of its own whose buttons are Cancel and Restart Session. `session_ui.rs`'s S3 and S4 cover the `OtherVersion` overlay, which the steps do not stage.
