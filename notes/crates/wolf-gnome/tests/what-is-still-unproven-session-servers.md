# What is still unproven: tabs on session servers

Last verified at commit `93113532d697fa9a5f495d86dc58d25617ae51aa`.

The sessions smoke under `cage` covers a Quit that detaches, the next launch's reattach with an unsaved edit intact, and `:qa!` closing the tab of the session it ends ([`sessions.rs`](../../../../crates/wolf-gnome/tests/smoke_headless/sessions.rs)). Every check below waits on a person, on a GNOME desktop with the installed package unless it says otherwise, and under niri and sway as well as Mutter for each overlay and dialog.

- **Open Folder starts a `wolf internal-server`**, and Quit leaves it running for the next launch, outside `cage`.
- **The server-gone overlay.** Killing a tab's server with `kill -9` shows "The session's server stopped" with Start Again, which cold-starts the session and restores its tab.
- **The reconnect loop.** A dropped connection to a live server shows "Reconnecting to the session…" and reattaches. One machine has no way to drop a socket without killing its server, so this waits for the deliveries' group D and its ssh transport.
- **The session picker.** It lists running and saved sessions, a saved one marked " (saved)", raises the tab already showing a session, and opens one in an empty tab, or in a new window from a folder tab.
- **End Session.** With an unsaved buffer or a running program, its dialog names them, End Session ends and Cancel keeps. With Neovim waiting on the user, it presents the window and offers nothing. On an empty tab it is Close Tab.
- **The veil and Take Back**, once a second client can attach to a session: the deliveries' c6 and its `--session`, or a client a developer connects to the session's socket.
- **`liveness_ui_of` asks `may_auto_restart` only of a dead Neovim.** No test observes the ask, whose answer decides nothing for a live or stalled one ([why](../../../crates-wolf-gnome-src-decisions-sessions.md#ended-or-lost)).
- **`wait_for_cage`'s timeout panic.** It is reached only when a process the guard cannot end still holds `cage`'s pipe,, and no red reached it.
