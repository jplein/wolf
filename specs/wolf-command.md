# The `wolf` command line

The grammar of the `wolf` command, its commands and the flags each takes, their text and JSON output, and the exit statuses and error codes they end with. What `wolf [--wait] [PATH]` and `open-file` do with a path, and the channel the command reaches a running Wolf through, are [cli-and-file-open.md](cli-and-file-open.md)'s.

A session is everything a tab holds: one Neovim, its terminals, its pane layout and one working directory. Session, window and tab IDs are random version-4 `uuid`s.

## 1. Grammar

```text
wolf [FLAGS] [PATH]
wolf VERB-NOUN [FLAGS]
wolf [VERB-NOUN] help
```

The first argument decides the form. When it names a command of §3, every argument after it is one of that command's flags, or `help`.

When it is `internal-server`, the command runs a session server ([sessions.md](sessions.md#the-server-process)), and when it is `internal-broker` or `internal-attach`, one end of a channel from another machine ([sessions.md](sessions.md#remote)), each outside this grammar and its help; a file of such a name opens as `wolf ./internal-server`. Otherwise the command line is the first form, which opens `PATH` or activates Wolf as [cli-and-file-open.md §1](cli-and-file-open.md#1-the-command) says.

- **Parameters are flags.** Nothing bare follows a command, so `wolf get-tab ID` is a usage error. A flag that takes a value is written `--name VALUE`, `--name=VALUE` or `-x VALUE`, and its value is the next argument whatever that is, `help` included. Short flags do not combine, a flag that takes no value takes no `=`, and no flag but `--help` may be given twice.
- **`help`** is the one bare word. Anywhere after a command, or before `--` in the first form, it prints help as `--help` does (§2).
- **Reserved words.** The verbs are `get`, `list`, `new`, `delete`, `open`, `close` and `focus`, and the nouns `session`, `window`, `tab` and `file`. Every verb joined to every noun, singular or plural, is a command of §3 or a usage error, and as a bare argument is never a path, so a mistyped `wolf list-tab` opens no file. A file of that name opens as `wolf ./list-tabs` or `wolf -- list-tabs`.
- **`--`** ends the first form's flags, and every argument after it is a path. After a command it is a usage error.

Each flag has one letter, which means the same in every command that takes the flag:

| Flag                | Letter | Value          | Taken by                                                             |
| ------------------- | ------ | -------------- | -------------------------------------------------------------------- |
| `--help`            | `-h`   |                | every command and the first form                                     |
| `--output`          | `-o`   | `json`, `text` | every command and the first form                                     |
| `--host`            | `-H`   | `MACHINE`      | every command and the first form                                     |
| `--wait`            | `-w`   |                | `open-file` and the first form                                       |
| `--file`            | `-f`   | `PATH`         | `open-file`                                                          |
| `--dir`             | `-d`   | `DIR`          | `new-session`, `new-window`, `new-tab`                               |
| `--session`         | `-s`   | `ID`           | `get-session`, `delete-session`, `new-window`, `new-tab`             |
| `--window`          | `-W`   | `ID`           | `get-window`, `close-window`, `focus-window`, `list-tabs`, `new-tab` |
| `--tab`             | `-t`   | `ID`           | `get-tab`, `close-tab`, `focus-tab`                                  |
| `--force`           | `-F`   |                | `delete-session`                                                     |
| `--no-focus-window` | `-n`   |                | `focus-tab`                                                          |

An `ID` is written in full, in the `8-4-4-4-12` form with hex digits in either case, and no command accepts a prefix. A `PATH` or `DIR` that is relative resolves against the command's working directory, or with `--host` against the home directory of the account `ssh` logs into on that machine, as `scp` resolves one, where a leading `~` names that home too. A `DIR` that names no directory there is a usage error, and so is a `PATH` of that machine whose directory is none.

## 2. Global flags

- **`--help`** prints help and exits `0`. After a command it prints that command's usage and flags, the global ones included, and otherwise the forms, the commands and the global flags. Help wins over every usage error on its command line, so `wolf get-tab ID help` prints `get-tab`'s help.
- **`--output`** chooses the output of §4, `text` when it is absent. A usage error in its own value is reported as text.
- **`--host`** names the machine a session or a path is on, by the name given to `ssh`. The session commands answer for that machine's sessions. `new-window` and `new-tab` with `--session` or `--dir`, `open-file`, and the first form with a `PATH` open that machine's session or path in the application on the machine that runs the command (§3). Every other command, and `new-window`, `new-tab` and the first form when they name nothing on that machine, refuse it as a usage error, since they name only this machine's windows and tabs.

## 3. Commands

| Command          | Flags                              | Effect                                                            |
| ---------------- | ---------------------------------- | ----------------------------------------------------------------- |
| `list-sessions`  |                                    | The machine's sessions, running or saved, with their directories  |
| `new-session`    | `--dir`                            | A new session with no window or tab, whatever the directory has   |
| `get-session`    | `--session`                        | Its directory, unsaved files, running programs, and attached tabs |
| `delete-session` | `--session`, `--force`             | End the session                                                   |
| `list-windows`   |                                    | Every window, frontmost first                                     |
| `get-window`     | `--window`                         | Frontmost, focused, and its tabs with the active one marked       |
| `new-window`     | `--session` or `--dir`             | A window with one tab, empty or attached                          |
| `close-window`   | `--window`                         | Close Window                                                      |
| `focus-window`   | `--window`                         | Raise the window and make it active                               |
| `list-tabs`      | `--window`                         | Every tab, or one window's                                        |
| `get-tab`        | `--tab`                            | Its session if it has one, its window, and whether it is active   |
| `new-tab`        | `--window`, `--session` or `--dir` | A tab in the named window, or else the most recently active one   |
| `close-tab`      | `--tab`                            | Close Tab                                                         |
| `focus-tab`      | `--tab`, `--no-focus-window`       | Select the tab and focus its window, unless told not to           |
| `open-file`      | `--file`, `--wait`                 | What `wolf [--wait] PATH` does                                    |

Without `--session` or `--dir`, `new-window` and `new-tab` open an empty tab, as New Window and New Tab do. An empty tab has no session: `get-tab` reports none, and `list-sessions` omits its server. The rest of this section is each command's contract.

**Required flags.** `open-file` takes `--file`, and `new-session` `--dir`. `get-session` and `delete-session` take `--session`, which defaults to `WOLF_SESSION_ID` when that holds an `ID` and `--host` is absent, since the variable names a session of the machine that runs the command.

A command that acts on an existing window or tab names it, since nothing says which one is meant outside a Wolf terminal: `--window` is required on `get-window`, `close-window` and `focus-window`, and `--tab` on `get-tab`, `close-tab` and `focus-tab`. Nothing defaults to the frontmost window or tab, and `new-window` and `new-tab` take at most one of `--session` and `--dir`.

**Where a command goes.** The session commands are answered by `wolf` itself, from the sessions' servers and saved state ([sessions.md](sessions.md#the-registry)), so they need no application and never launch it. The window and tab commands, `open-file` and the first form go over [the channel](cli-and-file-open.md#2-the-channel) to the application on the machine that runs the command, but for a file opened in a session's terminal, which goes to the session's server ([cli-and-file-open.md §5](cli-and-file-open.md#5-opening-a-file)).

`new-window`, `new-tab`, `open-file` and the first form [launch it](cli-and-file-open.md#when-wolf-is-not-running) when nothing listens; a `list-` or `get-` command never launches it and reports no windows, and a `close-` or `focus-` command fails.

**On another machine.** With `--host`, the session commands ask that machine's [broker](sessions.md#the-broker), over the control connection an application of this machine holds to it when one is open. `new-window`, `new-tab`, `open-file` and the first form find their session or path there first, then go to the application on the machine that runs the command naming the machine, and launch it as they do without `--host`. A path of that machine opens as [cli-and-file-open.md §4 and §5](cli-and-file-open.md#4-opening-a-directory) say.

**Windows and tabs.** `list-windows` lists every window in Wolf's stacking order, frontmost first, and `list-tabs` every tab in that order of windows, each window's tabs in tab-bar order. A tab is active when it is its window's selected tab. A `--window` or `--tab` that names no window or tab of the running Wolf is `not-found` (§5), and so is every one `list-tabs` or a `get-` command is given while Wolf is not running.

**What Wolf reports.** Wolf answers `list-` and `get-` from the windows and tabs it last recorded, which follow each change of a window, a tab or the stacking order within a moment.

A `new-` or `close-` command answers once its window or tab has opened or closed, so a `list-` or `get-` command run after it reports the change, and a `new-window` or `new-tab` whose tab cannot open, because its Neovim does not start, its session cannot be started or attached, or the person cancels the restart of a session that runs another version of Wolf ([sessions.md](sessions.md#versions)), fails with `refused` (§5), whose message says why. A `focus-` command answers once it has asked for focus, and `frontmost` and `focused` report it once it arrives.

**Closing.** `close-window` and `close-tab` are Close Window and Close Tab, which [refuse](application-state.md#9-closing-a-window-and-quitting) while a tab they would close, whose Neovim ends with it, holds unsaved changes or its Neovim waits on the user. The command then fails with `refused` (§5), and the refusing tab is selected and its window raised, as when the user closes it.

**Attaching.** `--session` attaches to that session, which Wolf first starts under its ID when it is saved, or restarts when its server speaks another version of Wolf ([sessions.md](sessions.md#versions)), and is `not-found` (§5) when it names no session, running or saved.

A session whose server runs inside the application, as a folder tab's does when Wolf cannot start a server process, takes no other tab, so `--session` naming it is `refused`. `--dir` attaches to the directory's most recently used session, or cold-starts one, as Open Folder does. Neither focuses a tab already open on the session, since the command asked for a new one, so one application can hold two tabs on a session.

With `--host`, `--session` names a session of that machine and `--dir` a directory there, and the tab attaches through that machine's `wolf` as [Open Remote Folder](application-state.md#6-opening-a-folder)'s steps 2 and 3 attach one.

**Deleting.** `delete-session` refuses on an attached tab, an unsaved file, a running program or a Neovim that waits on the user, and `--force` overrides them all and closes the attached tabs on every client. `wolf` checks the tabs itself, counting every client attached to the session, and only then asks the server to end it, which [refuses](sessions.md#the-server-endpoint) on the rest. A tab closed a moment ago can still count as attached until its detach arrives, so the refusal names the tabs.

**Saved sessions.** `list-sessions` also lists a session whose server is gone and whose saved state remains, with `running` false. Attaching to one cold-starts it under the same ID, and `delete-session` on one removes the saved state.

**Describing a session.** `get-session` reports a session's directory and whether its server runs. Of a running session it also reports the protocol version its server speaks, the programs its terminals run ([sessions.md](sessions.md#the-frozen-messages)), each attached client by its tab and its machine, with whether that machine is another than the one that runs the command, and whether its Neovim holds an unsaved buffer, which is unknown while Neovim gives no answer, as while it waits on the user, or when the session's server speaks another protocol version than the command.

**Frontmost and focused.** A window is frontmost when it is first in Wolf's own [stacking order](application-state.md#3-stacking-order-and-tab-recency), which makes it the active window, whatever application is in front. A window is focused when it holds the keyboard, so none is while another application is in front: on macOS while Wolf is the active application and one of the window's tabs is its main window, so a picker panel changes nothing, and on GNOME while its `GtkWindow` is active.

**Asking for focus.** `focus-window` and `focus-tab` ask for focus, which a Wayland compositor may decline: the command reports that it asked, and `focused` says whether focus arrived. `wolf` passes on the `XDG_ACTIVATION_TOKEN` it was started with, which is how a launcher hands over the right to take focus, and on GNOME Wolf asks for focus with it ([cli-and-file-open.md §2](cli-and-file-open.md#2-the-channel)).

## 4. Output

**Text** is for people and is not a contract. `new-session` prints the new session's ID, `new-window` the new window's and `new-tab` the new tab's, a `list-` or `get-` command prints lines, and the rest, `open-file` and the first form among them, print nothing on success. `help` prints the help text. A failure prints `wolf: ` and its message on stderr, and a usage error adds a usage line.

**JSON** is a contract that changes only by adding keys. Every run prints one object on stdout, success and failure alike, indented by two spaces, and nothing on stderr. Every key is always present, with `false` or `null` where a value is absent.

| Output                                               | Keys                                                                                                                                                                       |
| ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `list-sessions`                                      | `sessions`, rows of `id`, `dir` and `running`                                                                                                                              |
| `get-session`                                        | `id`, `dir`, `running`, `protocol`, `unsaved`, `programs`, and `tabs`, rows of `id`, `remote` and `machine`                                                                |
| `new-session`, `delete-session`                      | `session`                                                                                                                                                                  |
| `list-windows`                                       | `windows`, rows of `id`, `frontmost` and `focused`                                                                                                                         |
| `get-window`                                         | `id`, `frontmost`, `focused`, and `tabs`, rows of `id` and `active`                                                                                                        |
| `list-tabs`                                          | `tabs`, rows of `id`                                                                                                                                                       |
| `get-tab`                                            | `id`, `session`, `window` and `active`                                                                                                                                     |
| `new-window`, `new-tab`, `open-file`, the first form | `session`, `window` and `tab`                                                                                                                                              |
| `close-window`, `focus-window`                       | `window`                                                                                                                                                                   |
| `close-tab`, `focus-tab`                             | `window` and `tab`                                                                                                                                                         |
| Help                                                 | `help`, the help's text                                                                                                                                                    |
| A failure                                            | `error`, an object of `code` and `message`, to which a refused `delete-session` adds `tabs`, rows of `id`, `remote` and `machine`, and `unsaved`, `waiting` and `programs` |

`window` and `tab` name the local application's tab on the session, and are `null` when there is none. Wolf answers `open-file` and the first form once it has the request, before it places the path, so their `window` and `tab` are `null`, and so is `session` unless a session's server took the request, when it names that session.

In `get-session`, `protocol` is the protocol version the session's server answered its hello with, a number, and `null` when no server runs the session. `unsaved` is `null` while Neovim gives no answer or when that `protocol` is not the command's, and a tab row's `id` is `null` for a client that shows the session in no tab. In a refused `delete-session`, `unsaved` and `waiting` are `null` when an attached tab refused it, since the server was not asked.

## 5. Exit statuses and error codes

A run exits `0` on success and after help. It exits `1` when a wait ends any way but its buffer closing, when a check refuses, or when an `ID` names nothing, and `2` for a usage error, a request Wolf does not carry out, or an application, a session's server or a machine that cannot be reached. A failure's `code` is one of:

| `code`            | Exit status | When                                                                                                                                                                                                                                                                |
| ----------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `usage`           | `2`         | The command line breaks a rule of §1, §2 or §3, such as `--host` on a command that names only this machine's windows and tabs                                                                                                                                       |
| `not-implemented` | `2`         | Wolf's listener does not carry out the request                                                                                                                                                                                                                      |
| `unreachable`     | `2`         | Wolf cannot be reached: nothing listens and it cannot be launched, its socket path is too long, or it does not answer as the channel specifies; or a session's server cannot be started, or it or a machine does not answer as [sessions.md](sessions.md) specifies |
| `not-found`       | `1`         | An `ID` names no window or tab of Wolf's, or no session, running or saved, on its machine (§3)                                                                                                                                                                      |
| `refused`         | `1`         | Close Window or Close Tab refused the close, the tab of a `new-window` or `new-tab` could not open, or `delete-session` was refused (§3)                                                                                                                            |
| `bad-request`     | `2`         | Wolf refused the request under the channel's rules                                                                                                                                                                                                                  |
| `wait-failed`     | `1`         | A wait ended any way but its buffer closing ([§6](cli-and-file-open.md#6-waiting))                                                                                                                                                                                  |

A failure Wolf's listener reports keeps the code its reply carries ([cli-and-file-open.md §2](cli-and-file-open.md#2-the-channel)).
