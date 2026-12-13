# What is still unproven: tabs on session servers

Last verified at commit `b81ee806df3b78eae68534d51e48b4be70494fb3`.

The sessions smoke under `cage` covers a Quit that detaches, the next launch's reattach with an unsaved edit intact, and `:qa!` closing the tab of the session it ends ([`sessions.rs`](../../../../crates/wolf-gnome/tests/smoke_headless/sessions.rs)). Every check below waits on a person, on a GNOME desktop with the installed package unless it says otherwise, and under niri and sway as well as Mutter for each overlay and dialog.

- **Open Folder starts a `wolf internal-server`**, and Quit leaves it running for the next launch, outside `cage`.
- **The server-gone overlay.** Killing a tab's server with `kill -9` shows "The session's server stopped" with Start Again, which cold-starts the session and restores its tab.
- **The reconnect loop.** A dropped link to another machine, by `ssh -O exit -S <state>/ssh/<name> <machine>` or the network going down, shows "Reconnecting to the session…" and reattaches once the link returns. A link down through `session_ui::ATTEMPT_LIMIT` attempts shows "Could not reconnect to the session" with Start Again, which starts the session there when no server runs it and attaches. A local tab whose attach keeps failing while its server runs gives up after the same attempts, but a server of another protocol version stops the loop and is restarted once.
- **The session picker**, from the primary menu, the palette and `:WolfSessions`. It lists running and saved sessions, a saved one marked " (saved)", raises the tab already showing a session, and opens one in an empty tab, or in a new window from a folder tab.
- **End Session**, from the primary menu, the palette and `:WolfEndSession`. With an unsaved buffer or a running program, its dialog names them, End Session ends and Cancel keeps. With Neovim waiting on the user, it presents the window and offers nothing. On an empty tab it is Close Tab.
- **A session of another version**, restarted at launch, from each route and by the reconnect, its dialog and both its buttons, and the overlay when its restart opens no tab: [PC11](../../../crates-wolf-core-src-session-decisions-spikes.md#pc11-a-session-of-another-version-on-gnome) in the session decisions.
- **Two clients of one session**, the live mirror and its claims of the driver, the divider's echo and End Session off the main loop: [PC9](../../../crates-wolf-core-src-session-decisions-spikes.md#pc9-two-clients-of-one-session-on-gnome) in the session decisions.
- **`liveness_ui_of` asks `may_auto_restart` only of a dead Neovim.** No test observes the ask, whose answer decides nothing for a live or stalled one ([why](../../../crates-wolf-gnome-src-decisions-sessions.md#ended-or-lost)).
- **`wait_for_cage`'s timeout panic.** It is reached only when a process the guard cannot end still holds `cage`'s pipe, and no red reached it.

A tab of another machine needs a Linux or macOS machine reachable over `ssh` with key authentication; [`remote_tab.rs`](../../../../crates/wolf-gnome/tests/remote_tab.rs) covers its broker calls and attach behind a stand-in for `ssh`.

- **Open Remote Folder…**, from the primary menu, the empty state's button, the palette and `:WolfOpenRemoteFolder`. Its fields take a pasted path with a trailing newline, and Escape, Cancel and a blank field open nothing. The folder opens in a tab titled `<machine>:<dir>` in the window title and the tab bar, whose tooltip names the machine, and a second Open Remote Folder of it focuses that tab. A path naming a file, and a machine that cannot be reached, each show the refusal toast with the broker's or `ssh`'s words.
- **Typed paths.** In a remote tab, Open File… and Save As… ask for a typed path. One from `~` shows the refusal toast, a relative one lands under the session's folder, and Save As over an existing file shows Neovim's `E13` rather than replace it.
- **Nothing of this machine's.** A file dragged from GNOME Files onto a remote tab's grid, tree or preview opens nothing, and Open With Wolf on a local file never opens in it. Its file tree, file picker and search panel list the machine's files, and its preview shows that machine's images.
- **Open Recent.** The palette lists `<machine>:<path>` rows, and choosing one opens the folder as Open Remote Folder does.
- **Launch with a machine down.** It names the machine in the toast and restores the other tabs. With only that machine's tab saved, the empty state shows and the app stays open, and the next launch with the machine up restores the tab.
