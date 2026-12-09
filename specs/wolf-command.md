# The `wolf` command line

The grammar of the `wolf` command, its commands and the flags each takes, their text and JSON output, and the exit statuses and error codes they end with. What `wolf [--wait] [PATH]` and `open-file` do with a path, and the channel the command reaches a running Wolf through, are [cli-and-file-open.md](cli-and-file-open.md)'s.

A session is everything a tab holds: one Neovim, its terminals, its pane layout and one working directory. Session, window and tab IDs are random version-4 `uuid`s.

## 1. Grammar

```text
wolf [FLAGS] [PATH]
wolf VERB-NOUN [FLAGS]
wolf [VERB-NOUN] help
```

The first argument decides the form. When it names a command of §3, every argument after it is one of that command's flags, or `help`. Otherwise the command line is the first form, which opens `PATH` or activates Wolf as [cli-and-file-open.md §1](cli-and-file-open.md#1-the-command) says.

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

An `ID` is written in full, in the `8-4-4-4-12` form with hex digits in either case, and no command accepts a prefix. A `PATH` or `DIR` that is relative resolves against the command's working directory.

## 2. Global flags

- **`--help`** prints help and exits `0`. After a command it prints that command's usage and flags, the global ones included, and otherwise the forms, the commands and the global flags. Help wins over every usage error on its command line, so `wolf get-tab ID help` prints `get-tab`'s help.
- **`--output`** chooses the output of §4, `text` when it is absent. A usage error in its own value is reported as text.
- **`--host`** names the machine a session is on. Every command and the first form refuse it as a usage error.

## 3. Commands

| Command          | Flags                              | Carried out | Effect                                                            |
| ---------------- | ---------------------------------- | ----------- | ----------------------------------------------------------------- |
| `list-sessions`  |                                    | no          | The machine's sessions, running or saved, with their directories  |
| `new-session`    | `--dir`                            | no          | A new session with no window or tab, whatever the directory has   |
| `get-session`    | `--session`                        | no          | Its directory, unsaved files, running programs, and attached tabs |
| `delete-session` | `--session`, `--force`             | no          | End the session                                                   |
| `list-windows`   |                                    | no          | Every window, frontmost first                                     |
| `get-window`     | `--window`                         | no          | Frontmost, focused, and its tabs with the active one marked       |
| `new-window`     | `--session` or `--dir`             | no          | A window with one tab, empty or attached                          |
| `close-window`   | `--window`                         | no          | Close Window                                                      |
| `focus-window`   | `--window`                         | no          | Raise the window and make it active                               |
| `list-tabs`      | `--window`                         | no          | Every tab, or one window's                                        |
| `get-tab`        | `--tab`                            | no          | Its session if it has one, its window, and whether it is active   |
| `new-tab`        | `--window`, `--session` or `--dir` | no          | A tab in the named window, or else the most recently active one   |
| `close-tab`      | `--tab`                            | no          | Close Tab                                                         |
| `focus-tab`      | `--tab`, `--no-focus-window`       | no          | Select the tab and focus its window, unless told not to           |
| `open-file`      | `--file`, `--wait`                 | yes         | What `wolf [--wait] PATH` does                                    |

A command that is not carried out checks its command line against §1, §2 and the rules below, then answers `not-implemented` (§5) without looking for Wolf, so it never launches it. The rest of this section is each command's contract.

**Required flags.** `open-file` takes `--file`, and `new-session` `--dir`. `get-session` and `delete-session` take `--session`, which defaults to `WOLF_SESSION_ID` when that holds an `ID`. A command that acts on an existing window or tab names it, since nothing says which one is meant outside a Wolf terminal: `--window` is required on `get-window`, `close-window` and `focus-window`, and `--tab` on `get-tab`, `close-tab` and `focus-tab`. Nothing defaults to the frontmost window or tab, and `new-window` and `new-tab` take at most one of `--session` and `--dir`.

**Where a command goes.** The session commands are answered by `wolf` itself, with no application running. The window and tab commands, `open-file` and the first form go over [the channel](cli-and-file-open.md#2-the-channel) to the application on the machine that runs the command. `new-window`, `new-tab`, `open-file` and the first form [launch it](cli-and-file-open.md#when-wolf-is-not-running) when nothing listens; a `list-` or `get-` command never launches it and reports no windows, and a `close-` or `focus-` command fails.

**Attaching.** `--session` attaches to that session. `--dir` attaches to the directory's most recently used session, or cold-starts one, as Open Folder does. Neither focuses a tab already open on the session, since the command asked for a new one, so one application can hold two tabs on a session. An empty tab has no session: `get-tab` reports none, and `list-sessions` omits its server.

**Deleting.** `delete-session` refuses on an unsaved file, a running program or an attached tab, and `--force` overrides them and closes the attached tabs. A tab closed a moment ago can still count as attached until its detach arrives, so the refusal names the tabs.

**Saved sessions.** `list-sessions` also lists a session whose server is gone and whose saved state remains, with `running` false. Attaching to one cold-starts it under the same ID, and `delete-session` on one removes the saved state.

**Frontmost and focused.** A window is frontmost when it is first in Wolf's own [stacking order](application-state.md#3-stacking-order-and-tab-recency), which makes it the active window, whatever application is in front. A window is focused when it holds the keyboard, so none is while another application is in front. `focus-window` and `focus-tab` ask for focus, which a Wayland compositor may decline: the command reports that it asked, and `focused` says whether focus arrived.

## 4. Output

**Text** is for people and is not a contract. A `new-` command prints the new ID, a `list-` or `get-` command prints lines, and the rest, `open-file` and the first form among them, print nothing on success. `help` prints the help text. A failure prints `wolf: ` and its message on stderr, and a usage error adds a usage line.

**JSON** is a contract that changes only by adding keys. Every run prints one object on stdout, success and failure alike, indented by two spaces, and nothing on stderr. Every key is always present, with `false` or `null` where a value is absent.

| Output                                               | Keys                                                                                            |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `list-sessions`                                      | `sessions`, rows of `id`, `dir` and `running`                                                   |
| `get-session`                                        | `id`, `dir`, `running`, `unsaved`, `programs`, and `tabs`, rows of `id`, `remote` and `machine` |
| `new-session`, `delete-session`                      | `session`                                                                                       |
| `list-windows`                                       | `windows`, rows of `id`, `frontmost` and `focused`                                              |
| `get-window`                                         | `id`, `frontmost`, `focused`, and `tabs`, rows of `id` and `active`                             |
| `list-tabs`                                          | `tabs`, rows of `id`                                                                            |
| `get-tab`                                            | `id`, `session`, `window` and `active`                                                          |
| `new-window`, `new-tab`, `open-file`, the first form | `session`, `window` and `tab`                                                                   |
| `close-window`, `focus-window`                       | `window`                                                                                        |
| `close-tab`, `focus-tab`                             | `window` and `tab`                                                                              |
| Help                                                 | `help`, the help's text                                                                         |
| A failure                                            | `error`, an object of `code` and `message`; a refused `delete-session` adds what refused it     |

`window` and `tab` name the local application's tab on the session, and are `null` when there is none. Wolf answers `open-file` and the first form once it has the request, before it places the path, so their `window` and `tab` are `null`, and so is `session`.

## 5. Exit statuses and error codes

A run exits `0` on success and after help. It exits `1` when a wait ends any way but its buffer closing, when a check refuses, or when an `ID` names nothing, and `2` for a usage error, a command not carried out, or an application or machine that cannot be reached. A failure's `code` is one of:

| `code`            | Exit status | When                                                                                                                                           |
| ----------------- | ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `usage`           | `2`         | The command line breaks a rule of §1, §2 or §3, `--host` included                                                                              |
| `not-implemented` | `2`         | The command is not carried out (§3), or Wolf's listener does not carry out the request                                                         |
| `unreachable`     | `2`         | Wolf cannot be reached: nothing listens and it cannot be launched, its socket path is too long, or it does not answer as the channel specifies |
| `bad-request`     | `2`         | Wolf refused the request under the channel's rules                                                                                             |
| `wait-failed`     | `1`         | A wait ended any way but its buffer closing ([§6](cli-and-file-open.md#6-waiting))                                                             |

A failure Wolf's listener reports keeps the code its reply carries ([cli-and-file-open.md §2](cli-and-file-open.md#2-the-channel)).
