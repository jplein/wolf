# The `wolf` command and opening files

How a path reaches a running Wolf from outside it: the `wolf` command, a file or folder opened from Finder or GNOME Files, and `wolf --wait` as an editor for other programs. This spec owns what `wolf [--wait] [PATH]` and its `open-file` command do, the channel the command uses, the rules that choose a project, a tab and a pane for a path, and the wait.

The command line's grammar, its other commands, its output and its exit statuses are [wolf-command.md](wolf-command.md)'s. Opening a folder, choosing a directory's tab, and restoring a session are [application-state.md](application-state.md)'s, which this spec cites rather than restates.

## 1. The command

```text
wolf [--wait] [PATH]
wolf open-file --file PATH [--wait]
```

| Invocation         | What it does                                                                                                                                                      | Exit status                   |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| `wolf`             | Launches Wolf, or activates it when it is running                                                                                                                 | `0` once Wolf has the request |
| `wolf DIR`         | Opens the directory (§4)                                                                                                                                          | `0` once Wolf has the request |
| `wolf FILE`        | Opens the file (§5)                                                                                                                                               | `0` once Wolf has the request |
| `wolf --wait FILE` | Opens the file, then waits (§6)                                                                                                                                   | `0`, or `1` (§6)              |
| `wolf help`        | Prints help ([wolf-command.md §2](wolf-command.md#2-global-flags))                                                                                                | `0`                           |
| anything else      | A usage error ([wolf-command.md §1](wolf-command.md#1-grammar)), such as `--wait` without a file, `--wait DIR`, several paths, an unknown flag or a reserved word | `2`                           |

`wolf open-file --file PATH` does what `wolf PATH` does, with `--wait` as well, and a command line that starts with another command is [wolf-command.md](wolf-command.md#3-commands)'s. A relative `PATH` resolves against the command's working directory, and with `--host` against the home directory of that machine's account ([wolf-command.md §1](wolf-command.md#1-grammar)). A path that exists as a directory is a directory; any other path is a file, including one that does not exist yet. A command that cannot reach Wolf exits `2`.

One `wolf` binary, written in Rust, serves both platforms. Wolf terminals set `WOLF_SESSION_ID` ([§3](#wolf_session_id)) and nothing else for it: setting `EDITOR` or `GIT_EDITOR` to `wolf --wait` is left to the user's shell configuration, which would override anything Wolf set.

### Installing it

- **macOS:** the binary ships inside `Wolf.app`. The application menu has "Install `wolf` Command" and "Uninstall `wolf` Command", modelled on Visual Studio Code's `code` commands. Install creates the symbolic link `/usr/local/bin/wolf` to the bundled binary, asking for administrator rights when the directory is not writable; uninstall removes that link and nothing else.
- **Linux:** the application's package ships `bin/wolf` beside `bin/wolf-gnome`, and the `wolf` package, for a machine with no desktop, ships it with what a session server runs and no GTK.

## 2. The channel

The running app listens on a Unix-domain socket in `wolf_core::state_dir()`. The command connects, sends one request, and reads the replies; the app answers on both platforms through the same `wolf-core` code. One channel on both platforms, rather than GApplication's command-line forwarding on Linux and Apple Events on macOS, keeps `WOLF_SESSION_ID`, the working directory, `--wait` and the exit status identical everywhere, and testable without a display. Apple Events carry neither the environment nor a wait.

A request is one JSON object on one line. It names its command under `command` and carries that command's fields beside it, and either side ignores a key it does not know. An `open-file` request, which `wolf [--wait] [PATH]` sends too, carries `path`, the absolute path or `null`, `wait`, whether to wait, and `session_id`, the command's `WOLF_SESSION_ID` when that holds a session ID.

A window or tab command carries the IDs its flags give as `window`, `tab` and `session`, `new-window` and `new-tab` carry `--dir` as the absolute `dir`, and `focus-tab` carries `focus_window`, `false` under `--no-focus-window`.

With `--host`, an `open-file` request and a `new-window` or `new-tab` carry `machine`, the machine's name, and `path` or `dir` is that machine's, canonical there. An `open-file` request then carries no `session_id`, and carries `directory`, whether `path` names a directory there, which that machine's broker told the command.

A request also carries `activation_token`, the `XDG_ACTIVATION_TOKEN` the command was started with, when that is set and not empty. On Wayland a launcher hands a program the right to take focus this way, and on GNOME Wolf hands the token to the compositor with each raise the request makes.

Each reply is one JSON object on one line, tagged by `reply`:

- `taken`: the app has the `open-file` request, or the `new-`, `close-` or `focus-` command a front-end carries out.
- `wait_ended`, with a `status` that is `0` when the buffer closed: the wait ended (§6). A wait is answered `taken` first, and a connection that closes before `wait_ended` ends the wait as an abnormal close.
- `windows`, `window`, `tabs` and `tab`: the answer to `list-windows`, `get-window`, `list-tabs` and `get-tab`, with the keys of that command's JSON output ([wolf-command.md §4](wolf-command.md#4-output)).
- `done`, with `session`, `window` and `tab`: the front-end carried out the command it took. A command is answered `taken` first, and a connection that closes before `done` or `error` is a failure.
- `error`, with a `code` and a `message`: the request failed, and the command exits with the status [wolf-command.md §5](wolf-command.md#5-exit-statuses-and-error-codes) gives the code. The app answers `bad-request` to a request that does not arrive whole in time, is malformed, names no command, carries a relative path, waits for anything but a file, carries both `session` and `dir`, or carries an empty `machine` or one with neither a path nor a `session` or `dir`, and `not-implemented` to one whose command it does not carry out.

  It answers `not-found` to an ID that names no window or tab, `refused` to a refused close or to a new window or tab that could not open, as when its session could not be attached, and `unreachable` to a command it took and ended before carrying out.

A socket path is limited to 104 bytes on macOS, the terminating null byte included, so on both platforms a socket path over 103 bytes is an error the command and the app both report, rather than a silent fallback elsewhere.

### When Wolf is not running

The command launches it, on macOS through Launch Services by bundle identifier and on Linux by starting the `wolf-gnome` beside it, then retries the connection until the app listens or a timeout passes. A cold launch follows the platform's convention: it restores the last session ([application-state.md](application-state.md) §5) and only then handles the request. The launched app holds none of the command's terminals or pipes, so a script that reads the command's output, as `$(wolf new-tab)` does, reaches its end when the command exits.

## 3. Tab IDs

Every tab has an ID, a random version-4 `uuid`, which the window state saves with the tab ([application-state.md §2](application-state.md#2-the-state-model)). A tab restored at launch keeps its ID, and so does a tab moved to another window; any other tab takes a fresh one when it opens. The window and tab commands name a tab by its ID ([wolf-command.md §3](wolf-command.md#3-commands)), so a script names a restored tab as it named it before the quit.

### `WOLF_SESSION_ID`

Every terminal carries in `WOLF_SESSION_ID` the ID of the session it runs in, its tab's terminal panes and drawer alike, since a shell outlives the tab that started it and a session can show in several tabs or none. A session's server process gives its session's ID, and a session server inside the application gives the ID of the session its tab is saved under ([application-state.md §2](application-state.md#2-the-state-model)), which a crash restart of its Neovim keeps. The variable is removed for a core given none, so a value the app inherited never reaches a shell.

A tab shows the session its terminals carry the ID of. The application handles a request whose `WOLF_SESSION_ID` names no session a live tab shows as if the variable were unset. That covers an ended session, one whose tabs have closed, and a process that inherited the variable and outlived its terminal, such as a tmux server.

## 4. Opening a directory

`wolf DIR` and a folder opened from Finder or GNOME Files are Open Folder ([application-state.md](application-state.md) §6) for `DIR`. "The current tab" there is the tab §5.1's first rule takes when the request's `WOLF_SESSION_ID` names a session a live tab shows, and otherwise the frontmost window's active tab.

`wolf --host MACHINE DIR` is Open Remote Folder ([application-state.md §6](application-state.md#6-opening-a-folder)) for `DIR` on that machine, from the frontmost window's active tab.

## 5. Opening a file

Opening a file `F` chooses a tab (§5.1), places `F` in a pane of it (§5.2), and activates the tab's window, the tab and that pane. A file opened from Finder or GNOME Files follows the same rules, with no `WOLF_SESSION_ID`. A file that does not exist opens as a new, unsaved buffer for that path.

A file of another machine, from `wolf --host MACHINE FILE`, goes to the tab Open Remote Folder lands from the frontmost window's active tab, on the nearest directory of that machine open in a tab that contains the file, else on the file's own directory, and §5.2 places it there. Neither the session rule nor the repository walk of §5.1 applies to it, since this machine cannot read that machine's disk.

When the command's `WOLF_SESSION_ID` names a session whose server answers on this machine in the command's protocol version, `F` goes to that server rather than to the application, as [an unattached connection's `open`](sessions.md#unattached-connections). The server places it by §5.2 in the session's panes, which every tab on the session shows, raises no window, and holds a wait (§6). `wolf DIR` and a bare `wolf` go to the application, the first rule of §5.1 choosing their current tab (§4).

### 5.1 Choosing the tab

1. **`WOLF_SESSION_ID` names a session a live tab shows:** that tab, whatever project `F` belongs to. Of several, it is the frontmost window's active tab when that is one of them, else the first of them by the [stacking order](application-state.md#3-stacking-order-and-tab-recency) of windows and each window's tab-bar order.
2. **Otherwise, find the project directory `P`.** Walk up from `F`'s directory, or from its nearest existing ancestor when it does not exist, to the first directory holding a `.git`, which can be a directory or, in a linked worktree or a submodule, a file. Call it the repository root `R`. Then `P` is the first of:
   1. the nearest directory that is open in a tab, contains `F`, and lies inside `R`, `R` included;
   2. the nearest directory above `R` that is open in a tab, unless `R` is a linked worktree of that directory's repository, meaning `git -C R rev-parse --git-common-dir` resolves to that repository's git directory; a submodule therefore resolves to its open superproject, and a worktree never does;
   3. `R` itself.

   With no repository above `F`, `P` is the nearest directory open in a tab that contains `F`, or else `F`'s directory, or its nearest existing ancestor when it does not exist. "Open in a tab" means a tab of this machine ([application-state.md §2](application-state.md#tab-reference)) is on that directory at the time of the request, not that a project state is stored.

3. **Then the tab.** When `P` is open in a tab, Wolf chooses one by the rule that chooses a directory's project state ([application-state.md](application-state.md) §4, "Which tab becomes a directory's project state"). Otherwise it opens `P` as Open Folder does (§6 there), and `F` goes into the tab that results.

A pane on `F` in a tab other than the chosen one plays no part.

### 5.2 Choosing the pane

In the chosen tab, a zoomed pane is unzoomed first. If an editor pane already shows `F`, Wolf focuses it: the active pane when it is one of them, else the first in depth-first order. An editor pane counts whether it edits in place or shows the plain grid, and a preview of `F` does not count. Otherwise the tab's active pane decides:

- **An editor pane.** `F` opens there, and the pane keeps its mode.
- **A preview pane.** `F` is previewed there, as a file a picker chooses is ([architecture.md](architecture.md#output-preview-core--front-end)). A file the pane cannot preview opens there as a plain open does, which makes it an editor pane. A `--wait` open is never previewed (§6), and is placed as when neither is active.
- **Neither**, as when a terminal pane or the drawer is active, or the tab has no pane. `F` opens in the first of:
  1. the leftmost editor pane;
  2. the leftmost editor or preview pane, which becomes an editor pane showing `F`;
  3. a new editor pane made by splitting the whole tab vertically, with the new pane on the left and everything the tab held on the right.

A pane that becomes an editor pane here takes its mode as [Edit in place](pane-model.md#edit-in-place) says. A leftmost pane is one whose left edge is the pane area's left edge; among several, the largest wins, and the topmost among equals. The terminal drawer is never a candidate, and neither is a terminal pane, so the terminal that ran `wolf` is never replaced.

## 6. Waiting

`wolf --wait FILE` returns when the buffer it opened is closed, so that `EDITOR="wolf --wait"` lets a program such as git hand a file to Wolf and resume when the user is done. If `F` was already shown in a pane, the wait is on that buffer. A `--wait` open is never previewed, since a previewed file has no window on its buffer to close: with a preview pane active, §5.2 places it as when neither kind of pane is active.

The buffer counts as closed when its last window closes, as with `:q`, `:wq`, `ZZ` or `:close`, or when it is deleted or wiped, as with `:bd` or `:bw`. Showing another buffer in its window, as with `:e` or `:b`, only hides it, and the wait goes on; Wolf then shows a toast saying that `wolf --wait` is still waiting for that file.

| Outcome                                                                                                                 | Exit status |
| ----------------------------------------------------------------------------------------------------------------------- | ----------- |
| The buffer closed, including by a close that also closes its tab or window, such as `:wq` on the tab's last pane        | `0`         |
| `:cq` in a window showing the waited buffer                                                                             | `1`         |
| The tab, window or app closed by any other route while the app holds the wait, the session ended, or its Neovim crashed | `1`         |

`:cq` in a window showing a waited buffer closes that buffer and does not quit Neovim, because a captive Neovim that quits is a crash Wolf restarts. Anywhere else, `:cq` keeps its ordinary meaning.

## 7. Finder and GNOME Files

Wolf offers to open Markdown files and folders, without claiming to be the default for either.

- **macOS:** `Info.plist` declares Markdown (`net.daringfireball.markdown`, imported as conforming to `public.plain-text`, extensions `md` and `markdown`) and folders (`public.folder`) as document types Wolf opens, with `LSHandlerRank` `Alternate`. The Markdown type names no icon, so Finder draws its generic document icon. `application(_:open:)` hands each URL to the same `wolf-core` handling as a request with no `WOLF_SESSION_ID`.
- **Linux:** the desktop file lists `text/markdown` and `inode/directory` in `MimeType`, and its `Exec` runs `wolf %f`, so GNOME Files goes through the command and its channel. A file's icon comes from the icon theme.
