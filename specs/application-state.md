# Application state

What Wolf remembers between launches, where it keeps it, and how it decides what to save and what to restore. This spec owns the state database, the state model, the save and restore rules, the rule that every tab runs its own Neovim, how a new window is sized and placed, and what closing a tab and ending its session do when the tab has unsaved changes. The core↔front-end contract these rules travel over is in [architecture.md](architecture.md).

## 1. Storage

All persistent state lives in one SQLite database, `wolf.sqlite`, in `wolf_core::state_dir()`: `~/Library/Application Support/Wolf` on macOS and `~/.local/state/wolf` on Linux, with `WOLF_STATE_DIR` overriding both.

| Table           | Holds                                                                                    | Class       |
| --------------- | ---------------------------------------------------------------------------------------- | ----------- |
| `file_mru`      | Recently opened files, each tagged with its project directory                            | cache       |
| `folder_mru`    | Recently used directories, each with its machine, capped at `RECENT_DIRS_LIMIT`          | cache       |
| `command_mru`   | Recently run palette commands                                                            | cache       |
| `window_state`  | One row: the window state, as JSON                                                       | state       |
| `project_state` | One row per directory: the directory, `last_used`, and the project state as JSON         | state       |
| `session_state` | One row per saved session: its ID, its directory, `last_used`, and its saved tab as JSON | state       |
| `preview_theme` | One row: the default preview theme, by name                                              | state       |
| `settings`      | One row per durable setting: its name and its value                                      | state       |
| `schema`        | One row per table: its name and schema version                                           | bookkeeping |

The window state, each project state and each saved tab are JSON columns rather than normalized tables, because each tree is always read and written whole. Splitting tabs, layouts and panes into rows would add joins and buy nothing.

The default preview theme is the theme a pane takes when it first shows a page, a preview or an edit-in-place page, which the person's last choice of a theme for a pane of either kind sets ([Pane model](pane-model.md#preview-themes)). It is kept by the name `PreviewTheme::name` gives it, and no row, or a name no theme has, reads as Traditional. Each machine's `wolf.sqlite` keeps its own, which that machine's session servers read and set.

The edit-in-place setting is the `edit_in_place` row of `settings`, off while there is none, and [Edit in place](pane-model.md#edit-in-place) says what it decides. Each machine's `wolf.sqlite` holds one, which the application and every session server on that machine share, and another process may change it at any time, so a reader takes the stored value each time it needs one. A front-end reads and flips it through its tab's core, which every tab has, an empty tab included (§8).

Beside the database, core keeps the captive Neovims' own files in directories it creates before each launch: swap files in one directory per project, the spell dictionary and any spell files Neovim downloads, and the copy a save makes of a file before overwriting it. They are Neovim's files rather than tables of the database, and [the decisions of wolf-core's `src/`](../notes/crates-wolf-core-src-decisions.md#the-bundle-is-wolfs-state_dir-is-the-users) name them.

### Versioning and recovery

Each table carries its own version in `schema`, so one table's schema change never touches another's rows. What a mismatch does depends on the table's class:

- A cache table at any other version is dropped and recreated. Caches are disposable by design.
- A state table at an older version is migrated in place.
- A state table at a newer version, written by a newer build, is neither read nor written by this build for the rest of the process. The launch behaves as if nothing were saved, and the newer build's rows survive.

A table's version follows its columns, not the trees its JSON columns hold. A key added to a tree changes no version: a row written before it lacks the key, which a reader takes as unset, and an older build reads past a key it does not know.

Only a database that is unusable as a file, `SQLITE_CORRUPT` or `SQLITE_NOTADB`, is deleted, together with its `-wal` and `-shm` sidecars, and recreated. A busy or locked database is never deleted: the read degrades to empty and the write is dropped, because deleting it would unlink the file from under every other live connection.

Before each read or write, a connection checks that the path still names the file it opened, and reopens when it does not, as after a heal through another connection, in this process or another, deleted that file. So no connection goes on reading or writing a deleted file.

The connection installs `busy_timeout` before setting `journal_mode=WAL`, for the reason the `db.rs` `connect` doc comment gives. Several processes write `wolf.sqlite` at once, an application and each session server among them, so every write waits out the busy timeout while another connection writes, and a write that reads first does so in an immediate transaction.

### Files Wolf removes

At launch Wolf deletes `state.json`, `state.json.tmp`, `file-mru.sqlite`, `folder-mru.sqlite` and `command-mru.sqlite` from the state directory, with their `-wal` and `-shm` sidecars, when they exist. None of their contents is imported.

### Size limits and pruning

`project_state` keeps at most `PROJECT_STATE_LIMIT` rows, 200. Each write sets the row's `last_used`, and so does Open Folder reading it; the write transaction then deletes the rows beyond the limit, least recently used first. `session_state` is never pruned: a row goes only when its session ends (§4).

A project state is never pruned because its directory has vanished. A directory on an unmounted volume looks deleted, and the size limit already bounds the table. `folder_mru` hides a vanished directory of this machine when it is read, and never checks another machine's, and `file_mru` deletes a vanished file's row when it is read.

## 2. The state model

The window state is the application's: its windows, and in each a reference to the session each tab shows. What a tab holds beyond that is its session's saved tab, a row of `session_state`, which the session's server writes ([sessions.md](sessions.md#saved-state)), or the front-end's store for a tab whose server runs inside the application (§4).

The window state:

```json
{
  "windows": [
    {
      "id": "6f1e2a7c-3b9d-4c0e-8a51-2d7f9b4e1c30",
      "frame": { "x": 120, "y": 80, "width": 1400, "height": 900 },
      "active_tab": 0,
      "tabs": [
        {
          "id": "b52c9e14-7a3f-4d86-9e02-5c1a8f3d7b69",
          "machine": null,
          "session": "3e9a51c4-0d27-4b8f-a6e3-71f2c8d04b95",
          "directory": "/home/user/dev/project",
          "title": "~/dev/project"
        }
      ]
    }
  ]
}
```

The saved tab the reference's session holds:

```json
{
  "id": "b52c9e14-7a3f-4d86-9e02-5c1a8f3d7b69",
  "directory": "/home/user/dev/project",
  "root": {
    "type": "layout",
    "orientation": "vertical",
    "weights": [0.5, 0.5],
    "children": [
      {
        "type": "pane",
        "kind": "edit",
        "path": "/home/user/dev/project/README.md",
        "cursor": { "line": 12, "col": 4 },
        "top_line": 1
      },
      {
        "type": "pane",
        "kind": "preview",
        "path": "/home/user/dev/project/README.md",
        "scroll": 0.25,
        "theme": "modern"
      }
    ]
  },
  "focused": 0,
  "zoomed": null,
  "sidebar": {
    "visible": true,
    "mode": "search",
    "query": "TODO",
    "case_sensitive": false,
    "use_regex": false,
    "all_files": false
  },
  "drawer": { "open": true, "share": 0.33 },
  "terminals": { "started": 1, "drawer": { "number": 1 } }
}
```

### Pane

A pane is one leaf of a tab's tree. `kind` is exactly one of `edit`, `preview` or `terminal`, and `path` means something different for each:

- `edit` — the buffer's absolute file path, or `""` for a buffer that is not a file, such as an unnamed buffer, help or quickfix. It carries `cursor`, with `line` 1-based and `col` a 0-based byte column as `nvim_win_get_cursor` reports them, and `top_line`, the 1-based first visible line, the active range's first while [the refit](edit-in-place.md#the-refit) pins the window of a pane that edits in place. Its `in_place` is `true` for a pane that edits in place and omitted otherwise ([Edit in place](pane-model.md#edit-in-place)).

  A pane that edits in place carries `theme` too, as a `preview` pane does, and no other edit pane carries one.

- `preview` — the absolute path of the Markdown source. It carries `scroll`, the fraction of the page's scrollable height above the viewport, from `0` to `1`, and `theme`, the name of the pane's preview theme ([Pane model](pane-model.md#preview-themes)). A pane in Traditional is saved with no `theme`, and a missing `theme`, or one that names no theme, reads as Traditional, for an `edit` pane as for a `preview`.
- `terminal` — the directory the shell starts in, the terminal's `number`, and the `name` a person gave it, which is absent while it has its default name ([terminal-panes.md](terminal-panes.md#terminal-names)). A shell process cannot be restored, so it carries nothing else.

### Layout

A layout splits its area along `orientation`, which uses `PaneOrientation`'s names. It holds its `children` in order, left to right or top to bottom, and a parallel `weights` list; each child is a layout or a pane.

### Tab

A saved tab holds one root node, a layout or a lone pane, plus:

- `id` — the ID of the tab it was saved from ([cli-and-file-open.md §3](cli-and-file-open.md#3-tab-ids)); a restore gives the tab its reference's. A tab inside a project state has none: a tab Open Folder opens from it is a new tab, with an ID of its own.
- `directory` — the absolute canonical path of its Neovim's working directory. A tab inside a project state has no `directory`, because the project supplies it.
- `focused` and `zoomed` — pane references. A reference is a pane's index among the root's panes in depth-first order, or `"drawer"`. A reference names a position rather than a path because the same file can be open in two panes. `zoomed` is `null` when nothing is zoomed.
- `sidebar` — whether the sidebar is visible, which mode it shows (`tree` or `search`), and the search panel's query and its three toggles, which mirror `SearchOptions`. Expanded tree folders are not stored.
- `drawer` — whether the terminal drawer is open, and `share`, the fraction of the pane area's height it takes.
- `terminals` — `started`, how many terminals the session has started, and `drawer`, the `number` and `name` of the terminal an open drawer shows, as a terminal pane holds them. A tab whose session has started no terminal has none, and so does an empty tab.

### Tab reference

Each tab of a window is a reference to the session it shows:

- `id` — the tab's ID ([cli-and-file-open.md §3](cli-and-file-open.md#3-tab-ids)).
- `machine` — the machine the session runs on, by the name given to `ssh`, `null` for the application's own. A tab of another machine is one whose reference names a machine.
- `session` — the session's ID, whose `session_state` row holds the saved tab, or `null` for an empty tab.
- `directory` — the saved tab's directory, or `""` for an empty tab, the front-end's "no folder" state.
- `title` — the title the tab shows until its session is reached: the directory with the home directory written `~`, `<machine>:<directory>` for a tab of another machine, or `Wolf` for an empty tab.
- `sidebar` — an empty tab's sidebar, as a saved tab holds it, since no session holds it. A tab with a session has none.

### Window

A window holds one or more tabs in tab-bar order, even when the tab bar is hidden, `active_tab`, the index of the selected one, and `minimized`, which is `true` for a minimized window and omitted otherwise. `frame` is the window's normal frame: its un-maximized, non-fullscreen geometry, in the writing front-end's coordinates (AppKit's bottom-left global coordinates on macOS). A platform that cannot report a window's position writes `x` and `y` as `null`, and restore ignores them; on GNOME this is always the case, since a Wayland client is never told its position.

`id` is the window's ID, a random version-4 `uuid` in lowercase `8-4-4-4-12` hex, as a tab's is. A window keeps its ID for as long as it is open, whatever tabs join or leave it, and a restored window keeps the one it was saved with. A window New Window or Open Folder opens takes a fresh ID, and so does the window a tab dropped outside every tab bar moves into (§7).

### Window state

The window state holds every open window in stacking order, frontmost first, with minimized windows behind all others. The active window is the first one, and nothing else records it. Several windows and tabs can share a directory.

No two windows in it share an ID, and no two tabs. A window read with no `id`, with one that is not a `uuid`, or with one an earlier window holds is given a fresh ID, and so is such a tab. The next write saves the fresh IDs, so a window state written without IDs takes them in place.

A window state at version 1 holds each tab's saved tab in place of its reference, and migrates in place: each saved tab with a directory becomes a `session_state` row under a new session ID, and its tab the reference to that session.

### Project state

A project state is a directory plus one window holding exactly one tab. Its JSON holds that window's `frame` and its tab as `tab`, with no `active_tab`, which a one-tab window does not need; the directory is the row's key. One a session server writes keeps the `frame` its row held, and has none when the row held none (§4). There is at most one per directory. It is what Open Folder restores, and it is never read at launch.

## 3. Stacking order and tab recency

Each front-end keeps the window stacking order itself, from focus changes, rather than querying the window system; on Wayland there is nothing to query. A window that gains focus moves to the front, and a window that is minimized moves behind every window that is not. Restore is the one other writer: it seeds the order from the window state.

Each window also keeps its tabs in order of recency, most recently selected first. Only the selection rule in §4 reads it, so it is not persisted; at launch it starts with the active tab first and the rest in tab order.

## 4. Saving

Core captures each tab: its directory, its pane tree with each pane's kind and path, each edit pane's mode, the theme of each preview and of each edit pane that edits in place, each terminal's number and name, the weights, the focus, the zoom, the drawer, how many terminals its session has started, and the tab's ID, its sidebar and whether it has a folder, which its front-end hands it.

The front-end submits only its windows: each one's ID and frame, its tabs in tab-bar order, the selected one, whether it is minimized, and its tabs' selection recency. It submits after each change of a window, a tab or the stacking order, and reports the window holding the keyboard after each change of focus, which is not saved; the `wolf` command's `list-` and `get-` read both ([wolf-command.md §3](wolf-command.md#3-commands)).

The front-end's store joins the two, and writes the join whenever it changes through a writer that throttles and coalesces: the window state, and each folder tab's saved tab as its session's `session_state` row. An unchanged join writes nothing. After a write fails, the next join is written even when it is unchanged, so a failed write is retried rather than taken for saved state.

The store keeps the session of each tab whose server runs inside the application (§8). Such a folder tab's session is the one its reference was read with at launch, else a new ID the first time the tab is written, and an empty tab has none. A write deletes the row of each session the store's last write held and this one does not, as when its tab closes, and never a row the store did not write.

A tab attached to a session server names that server's session, whose row and whose directory's project state the server writes, so the store writes neither ([sessions.md](sessions.md#saved-state)), and its reference names that server's machine when it is another. The row outlives the server and goes when the session ends.

A tab whose live state cannot be read yet, such as one whose Neovim is dead, whose panes are not bound or whose saved tab waits to be rebuilt, contributes its last known state rather than an empty one: the tab it last captured, else the saved tab it was restored from. Otherwise one launch that has not finished restoring would overwrite a saved layout with nothing.

A tab whose restore failed goes on contributing the tab it was restored from, and so does one restored empty because its directory was missing (§5), until it opens a folder. A tab with no known state contributes nothing, and a window none of whose tabs contributes is left out.

JSON cannot hold a number that is not finite, so such a number is saved as unknown where the model allows it, a frame's `x` and `y` and a preview's `scroll`, and otherwise as `0`, except that a layout holding a weight that is not finite is saved with equal weights.

### Cursor and scroll capture

Cursor, `top_line` and preview `scroll` change constantly, so they are captured at fixed moments rather than on every change: when focus moves to another pane, when a tab is switched away from, when a window closes, and at quit. Core captures a pane when focus leaves it, and the front-end asks core to capture every pane of a tab at the other three moments. A preview's scroll is the one its page last reported to core, and none is reported while a restored scroll waits to apply. A write carries the most recently captured values.

At quit, once its check passes (§9), every tab is captured before any Neovim exits, then the final write happens, then the Neovims shut down. A crash loses the movement since the last capture.

### One transaction per write

Every write of the front-end's store is one transaction that replaces the window state, writes and deletes its sessions' rows, writes the project state of every directory that has a tab open and no tab attached to a session server, and enforces `PROJECT_STATE_LIMIT`. The window state, the saved tabs and the project states therefore never disagree about a moment. A session server's write is one transaction too, of its row and its directory's project state.

### Which tab becomes a directory's project state

For each directory `D` with at least one tab open, the stored tab is:

1. the active tab of the frontmost window whose active tab is in `D`; or, when no window's active tab is in `D`,
2. the most recently selected tab in `D` of the frontmost window holding a tab in `D`.

The stored window is that tab alone, with the frame of the window it came from. A directory with no tab open keeps its stored row unchanged: absence never deletes a project state. An empty tab never produces one.

A session server writes its directory's project state from its own tab at each of its writes, keeping the frame the row holds. A directory's project state is therefore the tab written there last, by a store or a server.

A tab's directory is its Neovim's working directory, so `:cd` moves a tab to another project. The next write can then replace the destination's project state with panes from the directory the tab left, and that is accepted.

## 5. Restoring at launch

Launch reads the window state and each reference's saved tab, and recreates every window in stacking order, the first one frontmost and focused, and minimized windows minimized. The project state plays no part.

A folder tab attaches to its reference's session (§8): to its server when one runs, else to a server Wolf starts under the session's ID, which restores the saved tab itself by the rules below ([sessions.md](sessions.md#saved-state)). A tab whose session can be neither reached nor started is left out, and every save keeps its reference, so the next launch tries again.

A tab of another machine reaches its session through that machine's broker ([sessions.md](sessions.md#the-broker)), whose `wolf.sqlite` holds the session's row, so its tab is restored by that machine's server alone. No cap bounds how many tabs a launch restores.

A tab whose session's server speaks another version of Wolf is left out of the windows launch opens, and its reference is kept. Once they show, Wolf restarts each such session as [sessions.md](sessions.md#versions) gives, one at a time, so each prompt names one folder, and opens the restarted session's tab in the window it was saved in while that window is open, else in a new window. A session it does not restart keeps its tab's reference, so the next launch tries again.

A tab left out goes on contributing the saved tab launch read (§4), whole, until it opens. A front-end carries that tab as the store read it, never one rebuilt from its own model of the tab, which can lack a field, so its terminals keep their saved numbers and names and its session's count of started terminals for the launch that opens it.

- Each window and each tab keeps the ID it was saved with.
- A reference of this machine whose session has no row, or a row that does not parse, restores no tab, and a window left with no tab is skipped. A reference to no session restores an empty tab with its sidebar.
- A frame that intersects no screen is discarded on macOS, and the window is placed as a new one (§7). GNOME applies the size alone.
- A tab of this machine whose directory is missing restores as an empty tab.
- Each `edit` pane restores in the mode it was saved in, whatever the edit-in-place setting is at the restore, and the restore never writes the setting ([Restoring a saved tab](pane-model.md#restoring-a-saved-tab)).
- An `edit` pane whose file is missing, or a `preview` pane whose source is missing, restores as an empty pane in the same position. That pane is an edit pane: it keeps the saved mode of an `edit` pane, and one that was a `preview` takes the setting, as a new pane does. Neither takes its saved `theme`.
- A `terminal` pane, and an open drawer, start a fresh shell in the saved directory, falling back to the tab's directory when it is gone. The terminal keeps its saved number and name, and the session counts on from the saved `started`, so no saved number is handed out again.
- A cursor beyond the end of its file is clamped. A preview's `scroll` applies once the page has rendered. A `preview` pane, and an `edit` pane that edits in place, takes its saved `theme`, and one that carries none takes Traditional.
- `focused` and `zoomed` restore with their panes. A zoomed pane that restored empty, or whose zoom would hide nothing, restores unzoomed.
- A window whose saved JSON does not parse is skipped, and the other windows restore.

## 6. Opening a folder

Open Folder, Open Recent included, is the only reader of `project_state`. For a directory `D`:

1. If any tab is open on `D`, Wolf focuses it rather than opening another. It chooses the tab by the rule in §4, raises its window and selects it.
2. Otherwise, when `D` has a session, Wolf opens a tab attached to it, which shows the session's tab as its server holds it. The session is the running one of `D` a client attached to last, else the saved one of `D` saved last, whose server Wolf starts under its ID ([sessions.md](sessions.md#the-registry)). A session whose server speaks another version of Wolf is restarted first ([sessions.md](sessions.md#versions)).
3. Otherwise Wolf opens `D`'s stored tab in a new session of `D`.

The tab of step 2 or 3 fills the current tab when that is empty, and otherwise opens in a new window, at `D`'s stored frame when the project state has one. A filled tab's window takes that frame only when the tab is its window's only tab. When `D` has no project state, step 3 uses a fresh tab on `D`. A new window with no stored frame is sized by §7.

Open Folder counts only the tabs of this machine. Open Remote Folder takes a machine, by the name given to `ssh`, and a path typed or pasted, which that machine's broker checks names a directory there, `D` being that directory canonical ([sessions.md](sessions.md#the-broker)). It runs steps 1 and 2 over the tabs of that machine and its sessions, and in step 3 opens a fresh tab on `D` in a new session there, since `D`'s project state is that machine's. Open Recent names a folder of another machine `<machine>:<path>` and opens it as Open Remote Folder does.

Opening a folder never replaces a tab that has a directory. `:cd` inside Neovim is not Open Folder and reads no project state.

A session's tab and a stored tab keep their own sidebar setting. A fresh tab shows the sidebar, unless it fills an empty tab New Tab made (§7). It then shows the sidebar exactly when the tab New Tab was invoked from showed it at that moment, whether or not that tab is still open or has changed since.

## 7. New windows and tabs

New Window opens a window holding one empty tab (§2), and New Tab opens an empty tab in the window it is invoked from. The two empty tabs are alike: each shows the "no folder open" state with no sidebar, it and its window are titled "Wolf", and it runs its own Neovim (§8). Neither takes a directory, layout or sidebar from where it was invoked. New Tab only records whether the sidebar showed in the tab it was invoked from, for §6.

A new window with no stored frame to apply, from New Window or from Open Folder without one, takes the active window's normal frame size: never its maximized or fullscreen size. It always opens as a normal window. With no active window it opens at the front-end's default size.

Placement belongs to the platform. GNOME leaves it to the compositor. macOS has no window manager that places windows, so Wolf cascades the new window from the active window with `cascadeTopLeft(from:)`.

### Moving a tab between windows

A tab dragged onto another window's tab bar moves into that window where it is dropped, and becomes its selected tab. A tab dropped outside every tab bar moves into a new window that holds it alone. That window's size and placement belong to the platform; GNOME gives it the active window's normal size, as for New Window.

The tab is the same tab. Its Neovim, its terminal sessions, its tab ID ([cli-and-file-open.md §3](cli-and-file-open.md#3-tab-ids)), its panes, its previews and its unsaved buffers carry over untouched, and nothing is asked or restarted. A window whose last tab moves away closes without asking about unsaved changes, since nothing in it closes.

The window state (§2) holds the tab in the window it moved to, at its tab-bar position. A move changes the stacking order (§3) only through focus: the window a tab lands in moves to the front when it gains focus, and a window that closes leaves the order.

## 8. One Neovim per tab

Every tab runs its own captive Neovim, on both platforms. No two tabs of an application share a Neovim, even when they share a directory, so a `:cd` in one tab moves only that tab, and a Neovim crash restarts only its own tab.

A folder tab's Neovim is its session's ([sessions.md](sessions.md)): it starts and ends with the session and outlives a tab that detaches from it (§9). An empty tab's runs in a session server inside the application, which ends when the tab closes, and so does a folder tab's when the application cannot start a session's server process: in a macOS bundle holding no executable `bin/wolf`, or a GNOME build with no executable `wolf` beside it or no captive `init.lua` that `wolf` would find.

A crashed Neovim restarts by itself unless its tab's Neovim has been restarted `wolf_core::AUTO_RESTART_LIMIT` times within the last `wolf_core::AUTO_RESTART_WINDOW`. Every restart counts, the user's included, and so does a respawn that fails. Past the limit the tab stays in its crashed state, with its Restart Neovim button, until the user restarts it, even once the window has passed, so a Neovim that dies because of what it reopens is not restarted forever. That button restarts whatever the count.

A restart reopens the files its Neovim had open, the active one last, in the working directory that Neovim had moved to. Pane topology does not survive it, as [After a Neovim restart](pane-model.md#after-a-neovim-restart) says.

The cost is that tabs share nothing live: no registers, undo history or jump list, beyond what Neovim's shada file merges when an instance exits. Each tab also runs its own copy of every language server.

Two tabs can edit the same file, and the captive `runtime/nvim/init.lua` makes that quiet:

- `shortmess+=A` suppresses the swap-file prompt (`E325`), which would otherwise stop a captive Neovim at an unanswerable prompt. Swap files stay on, because crash recovery depends on them ([architecture.md](architecture.md) §8).
- `autoread` is on, and each tab's Neovim runs `:checktime` when the tab gains focus, the app becoming active included, so a file one tab saves reloads in another that has no unsaved changes.

Unsaved changes in both tabs remain an ordinary Neovim write conflict, which Neovim reports to whichever tab saves second.

## 9. Closing a window and quitting

Close Window and the window's own close button close every tab of the window, and the window with them. Quit closes every window, and on macOS a logout or shutdown asks Wolf to quit.

A folder tab detaches from its session when it closes, by Close Tab, Close Window, Quit or `:q` on its last pane. Nothing is asked, since nothing is lost: the session goes on in its server with its unsaved buffers and running terminals. The rest of this section asks only a tab whose Neovim ends with it (§8).

Close Window and Quit first ask every such tab they would close whether its Neovim holds a modified buffer, shown or hidden, as `:qa` checks. If one does, nothing closes: the first such tab is selected, its window is raised, and it shows Neovim's E37 or E162. Close Window takes the first in tab order, and Quit takes windows in the stacking order of §3, frontmost first, then tabs in tab order. A refused Quit also cancels a macOS logout or shutdown.

A tab whose Neovim waits on the user refuses Close Window and Quit the same way, and its own Close Tab too, but shows no message: its Neovim is not asked, since the user must answer it first. Neovim waits on the user after a half-typed command, such as `<C-w>` or a count, and at a prompt, such as `:write`'s question about a file changed on disk.

While a tab is moving between windows, Quit and the close of the last window are refused, and nothing is raised: the tab is in no window, so nothing could ask it.

A tab whose Neovim has crashed, is restarting or gives no answer within core's RPC timeout counts as having nothing unsaved, and closes unchecked, so a wedged tab never keeps its window or the app open. An unchecked close kills its Neovim rather than asking it to quit, so its swap files survive and keep its edits recoverable ([architecture.md](architecture.md#8-the-captive-neovim-is-hermetic-pinned-and-markdown-only)). A Neovim that was only busy would obey a quit once free, discarding its buffers and deleting their swap files.

### Ending a session

End Session, from the macOS File menu, the GNOME primary menu, the command palette or `:WolfEndSession`, and the `:qa` family in a session server's Neovim end the session, and every tab that shows it, in any client, closes without asking. `:WolfEndSession` runs End Session in the front-end of the session's driver ([sessions.md](sessions.md#ending-from-neovim)). On a tab whose Neovim ends with it, End Session is Close Tab.

An end refuses while a buffer is unsaved or a terminal runs a program, and kills a Neovim that gives no answer, so its swap files survive, as [the server endpoint](sessions.md#the-server-endpoint) gives for `end`. A refused `:qa` shows E37 or E162, or names the running programs. A refused End Session offers to end the session anyway, which ends it as `:qa!` does, unasked, and one whose Neovim waits on the user refuses with no offer, since the user must answer it first.
