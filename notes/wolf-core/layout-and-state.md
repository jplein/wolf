# wolf-core/src decisions: layout and state

Last verified at commit `832ce9bd249f5e317aa5bb053690e4f51fe61b10`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

## The rebuild-layout wire format

`app_state::tab_rebuild_spec` renders a saved tab into the JSON `_G.wolf_rebuild_layout` decodes, and the shared `runtime/nvim/init.lua` is its one decoder, so a change to the shape lands in `app_state.rs` and `init.lua` only. Both front-ends hand the saved tab to core's `restore_panes`, whose restore renders it with `tab_rebuild_spec`, and wolf-ffi's `WolfCoreHandle::rebuild_tab` renders it in Rust for its FFI callers, so no front-end renders the document itself. The shape is documented once, in [`wolf_rebuild_layout`'s contract](../../specs/init-lua-contract.md#wolf_rebuild_layoutspec_json).

The document keeps `preview` and `terminal` booleans rather than the model's `kind`, because that is the shape `init.lua` decodes. An edit leaf's `cursor` and `top_line` and a terminal leaf's `number` and `name` are emitted only when set, and `"focused": true` only on the tab's focused leaf. `init.lua` ignores a terminal leaf's `number` and `name`, which core reads back from the document to start the terminal under them.

The wire document is deliberately not the model's serde shape, so nothing can be shared by serializing the type directly. A leaf path is arbitrary filesystem text, and one unescaped quote makes the Lua side's `pcall(vim.json.decode, …)` fail and abort the whole restore with no window handles at all — which is why the renderer does not hand-roll the JSON, and why it lives in core rather than once per front-end.

Leaf order is the other half of the contract. Children are emitted depth-first, the order `WolfCore::rebuild_layout` returns nvim window handles in, so `rebuild_layout`'s caller zips those handles onto the saved tree's depth-first leaves. A leaf Neovim could not make answers `0`, and the public `rebuild_layout` then answers no handle at all, so a caller's zip binds every leaf or none, while core's pane model takes the whole list and drops each `0` leaf. Reordering either side transposes every restored pane while every count-based assertion stays green.

## A saved view is applied twice

The rebuild applies each edit leaf's saved cursor and top line at the size Neovim gives the window, and a front-end sizes each grid only afterwards. Under Neovim's default `splitkeep=cursor`, a change of a window's inner height re-scrolls it to keep the cursor's relative row, so a saved top line survives only when the cursor sat on the window's top row.

A front-end that sizes its grids after the rebuild therefore applies each view again with `WolfCore::set_window_cursor` once they have settled, as GNOME's pane view does. The call is fire-and-forget on the ordered input channel, so it lands behind every resize queued before it, and the rebuild still applies the views so the first frames show the restored region.

`splitkeep=topline` in `init.lua` is rejected: it is global, changing how every split scrolls on both platforms, and under it Neovim moves the cursor when a window shrinks past it, so a restored cursor could be lost instead. Re-applying on a window's first `WinResized` is rejected too. It depends on the event firing, while `nvim_ui_try_resize_grid` changes only the inner size and `WinResized` compares the layout size, which was read in Neovim's source rather than measured; and only the front-end knows when its sizes are final.

## The persisted zoom mark

A tab's `zoomed` is a depth-first pane index, as [the spec's JSON](../../specs/application-state.md#2-the-state-model) has it. The index is safe because `app_state::restored_tab` drops no pane: a pane it cannot restore becomes an empty edit pane in the same position, so no index shifts, and a zoom on that pane is dropped. A zoom is dropped for a replaced pane only, never because a pane was saved with an empty path, which restores as it was saved. A terminal pane restores whether or not its directory exists, so its zoom is kept.

The rebuild document carries `zoomed` on every leaf, and `wolf_rebuild_layout` ends with Neovim's current window on the first zoomed leaf, else on the focused one. Under the contract, Neovim reporting another pane is a focus move, which unzooms.

A `focus_win` sent after the rebuild would leave a round trip in which a wake reads the last rebuilt window and unzooms the restore; making the window current inside the rebuild leaves no focus move in flight when `rebuild_layout` returns. A focused pane is made current inside the rebuild for the same reason, and a zoom wins over a focus, since the zoomed pane is the one shown.

## The application-state store

`AppStateStore` keeps [§1](../../specs/application-state.md#1-storage)'s `window_state`, `session_state` and `project_state` tables on one `wolf.sqlite` connection and writes them in one immediate transaction per write, so no crash or failed statement leaves a window state beside saved tabs or project states from another write ([§4](../../specs/application-state.md#one-transaction-per-write)). A failed write rolls back whole, and `flush` still returns: it reports that the write was attempted, never that it committed.

The store holds two inputs: the tabs cores post with `set_tab`, keyed by `TabId`, and the windows the front-end last submitted, whose `TabEntry::Core` entries name those tabs. It joins them with `app_state::join_windows` on every submit and every post, so a core's change writes with no commit from its front-end, and the one writer, its throttle, its unchanged-tree check and its transaction serve both. A `TabEntry::Saved` is a saved tab no core holds, which macOS keeps for a tab whose core failed to start, so the next launch tries it again.

The focused window a front-end reports with `set_focused` lives in the store's cell beside the windows last submitted, for the `wolf` command's `list-` and `get-`, and is never written and wakes no writer: [§4](../../specs/application-state.md#4-saving) does not save it, so a focus change costs no write.

The join leaves out a core entry with nothing posted and a window with no entry left, and a join with no window left changes nothing. A tab no core has captured or been seeded with has nothing to write, and writing its window anyway would put an empty tab, or an empty session, over a good save.

The window state holds a reference per tab, and a folder tab's saved tab is its session's `session_state` row ([§2](../../specs/application-state.md#2-the-state-model)), the row a session server writes for its own session. For a tab served inside the app, the front-end's store writes the row in the transaction that writes the references, so no reference it writes names a row that transaction left out unless `session_state` is newer or `AppStateStore::serve_tab` marked the tab's session as a server's.

An empty tab has no session ([wolf-command.md §3](../../specs/wolf-command.md#3-commands)), so its reference keeps its sidebar, which no row holds: a GNOME empty tab's sidebar preference must outlive a relaunch ([New Tab](../wolf-gnome/application-state.md#new-tab)).

The store keeps each tab's session in its cell: the one its reference named when `window_state` read it, else one the store mints the first time a join holds the tab. A relaunch therefore writes each tab under the session it was saved with, rather than ending every session and starting another.

A write deletes the row of each session the store's last committed write held and this one does not, as when its tab closes, which ends a session served inside the app. It deletes no other row. A session server's row is the server's, and the row of a tab GNOME's launch caps left unrestored is a saved session, which nothing reaps automatically ([Decisions taken](../session-implementation-plan.md#decisions-taken)). A failed write leaves the held set as it was, so the next write deletes what the failed one would have.

A tab attached to a session server is served (`serve_tab`): its reference names the server's session, and the store writes neither that session's row nor the project state of a directory holding the tab, since the server writes both in its own transaction and two writers of one row would each overwrite the other's newer tab ([§4](../../specs/application-state.md#4-saving)). Nor does it ever delete a served session's row as stale, so a session the store wrote before it was served keeps the row its server writes.

While `window_state` is newer, a write writes and deletes no row: this build writes no reference, so each row it wrote would name a session no window holds, and with no cap on `session_state` it would list as saved for good. While `session_state` is newer, a write still writes the window state, whose references name rows this build neither writes nor reads. A newer `session_state` makes `window_state` read nothing, as a newer `window_state` does, since no reference could be resolved.

`forget_tab`, which `shutdown` and `kill` call, drops a tab at once only when the windows last submitted do not name it. Otherwise it marks the tab, and the first submit that no longer names it drops it. macOS's close burst submits the windows as they stood at its first close while it tears the cores down in turn, so a tab dropped at its core's teardown would vanish from the windows that burst writes.

A failed write, one that cannot open `wolf.sqlite` included, clears the store's unchanged-tree baseline while its tree is still the latest, so the next join writes even an identical tree, the one at quit included. Otherwise the failed write would be taken for saved state and every identical tree skipped. When a newer tree is pending, that tree is the baseline already, and the next pass writes it.

The join replaces each number that is not finite as [§4](../../specs/application-state.md#4-saving) says, before it compares the tree with the baseline. `serde_json` writes such a number as `null`, which no `f64` parses, and `NaN` never equals itself, so an unsanitized tree would never match the baseline and every submit would write. A broken layout takes equal weights rather than a zero, because a zero weight collapses its pane and all-zero weights fail GNOME's `PaneTree::from_layout`.

`window_state` parses each window on its own and skips one that does not parse, so a bad value costs that window, not the session. A reference whose session has no row, or whose row does not parse, restores no tab, and a window left with none is skipped: its session ended while the application was away, and an empty tab in its place would bring back a tab the user closed.

`window_state` gives a window or a tab read with no ID, a malformed one or one an earlier window or tab holds a fresh ID, which the next write saves ([§2](../../specs/application-state.md#window-state)). A malformed ID costs the ID, not the window. A repeated tab ID would key two cores' posts to one entry of the store, and a repeated window ID would give two windows one name. Window and tab IDs need no version of their own: a build that does not read them parses the row and drops them, where a new version would freeze the table for that build and launch it with nothing restored.

References are the other case, and `window_state` is at version 2 for them. A build that reads version 1 finds no `sidebar` in a folder tab's reference, so the window holding it does not parse, and that build would restore nothing and write the window state without it. Version 2 freezes the table for that build instead, which leaves the references for the build that reads them.

`ensure_table` migrates a version-1 row in place, each folder tab becoming a row under a new session and its entry a reference ([§2](../../specs/application-state.md#window-state)). `AppStateStore::open` ensures `session_state` before `window_state`, so the migration finds the table it writes. A `session_state` a newer build wrote while `window_state` stayed at version 1 can fail the migration and the store's open with it, a pair only a newer build's server can make.

A state table at a newer version is frozen per `db::Table` handle. Its flag is set when `ensure_table` finds it, outlives every reopen and heal of that handle, and is checked by the store before each read and write. That makes the spec's "for the rest of the process" hold because each front-end opens one store per process, macOS through wolf-ffi's process-wide `SHARED_APP_STATE`. A second store would find the table newer again and leave it alone, but its unchanged-tree baseline is its own, so it would rewrite a tree the first had written.

## Core captures the saved tab

Each core captures its own tab, by the pure rules of `saved_tab.rs`, and posts it to the store; the front-ends gather nothing. A gather in each front-end is two rules that nothing compares, and they disagree exactly where a tab cannot be read, after a failed restore or with its folder missing. One rule in core holds for both, and it keeps the saved tab beside the pane model, as session state, which [the session plan](../session-implementation-plan.md) has a session server own.

What a capture may write is [§4](../../specs/application-state.md#4-saving)'s rule, and `saved_tab.rs`'s module doc gives why a folder tab always writes its root and why one unread leaf refuses the whole capture. The choices where the front-ends differed:

- A failed restore keeps writing the seed, the tab as saved, rather than the fallback pane it shows. The fallback is not what the user saved, and writing it would lose the split at the next launch.
- A tab restored empty because its folder was missing keeps writing the seed until it has a folder, rather than the empty tab it shows. So remounting a volume brings the session back, and the folder's project state is never touched by its absence.
- The seed is the saved tab as read, never as `app_state::restored_tab` rewrites it, so a launch that finds a file missing does not write the loss back. It carries the live sidebar.
- The views a restore saved seed the restored leaves only when they number the saved root's leaves, and never for a failed restore: a leaf Neovim could not make leaves the tree, and the views would shift onto the wrong panes.
- The sidebar is written as the front-end hands it: macOS hands an empty query and GNOME omits one, which keeps each platform's saved sidebar as it is.

The tab a core posts carries the ID `save_tab_to` posts it under, whatever ID its seed holds, so the window state keeps the tab under the ID its front-end knows it by even when the seed came from a project state, which saves no tab ID.

**The front-end hands core what only it holds**: the folder flag, the sidebar, each preview's scroll and, on GNOME, a hold on a restored view. An unchanged folder flag or sidebar saves nothing, so a front-end hands both at every commit. The folder flag is set before the tab's first wake, since a capture without it would write an empty tab's Neovim's home directory as a folder, with that directory's project state.

A preview's scroll is reported by its page, never read: a read of a web view is asynchronous, so a quit could not wait for it. No scroll is reported while a restored scroll waits to apply, since the page shows the top until then. Core keeps the reports by window and forgets them, with the views, when the restart generation moves, because a fresh Neovim numbers its windows from the same start.

**A front-end may hold a restored edit pane's view** with `WolfCore::hold_view`, and a capture then keeps the seeded view and reads nothing. A front-end that sizes its grids after the rebuild applies each view again once they settle ([why](#a-saved-view-is-applied-twice)), and until then Neovim shows a re-scrolled top line. A background tab that is never shown keeps its view pending until quit, which captures every tab, so without the hold that tab would save the top line Neovim happens to show. macOS applies no edit view again, so it holds none.

`sync_panes`, `pane_op` and `place_file` capture the pane the focus leaves before they return. An edit pane's view is read with `WolfCore::window_cursor`, from the snapshot's viewport, which carries the cursor's byte column, so a capture never waits on Neovim. It lags Neovim by a flush, so a capture, a quit's included, can miss the last movement ([why](threading.md#which-calls-block)).

## One connection for a core's stores

`WolfCore::start` opens `MruStore`, `RecentDirs`, `CommandMru`, `PreviewThemeStore` and `SettingsStore` on one `db::Table` handle, so a core holds one connection to `wolf.sqlite`, not one per store. A heal through any of them reopens the connection for all of them, by [the heal guard](#the-heal-guard)'s rules.

The cost is that their statements take turns on the handle's mutex, where separate `WAL` connections would let a read run beside a write; a statement touches a few rows, so a read waits about one record. Each store's `open` still opens a connection of its own, for a caller that needs one store alone.

## The settings table

The edit-in-place setting is state that a command flips, not configuration the user writes, so it lives in `wolf.sqlite` rather than the configuration file. Each machine holds one value, which the application and every session server there share, and another process may flip it at any moment, so `SettingsStore` keeps no copy and each read takes the stored value. `toggle_edit_in_place` reads and writes in one immediate transaction, for the reason [the recency records](#one-transaction-per-recency-record) take one.

The table holds a row per setting, keyed by name, so a later setting is a new row rather than a new table and a schema version.

## One transaction per recency record

`RecentDirs` and `CommandMru` stamp each record with `MAX(seq)+1`, read and written in one immediate transaction. Each tab's core holds a connection of its own to `wolf.sqlite`, so two cores recording at once would otherwise both read the same maximum and stamp one `seq` twice. `MruStore` orders by a timestamp in one statement, so it needs none.

The transaction is immediate rather than deferred. The bundled SQLite 3.45.0 gives a transaction that has already read no busy wait for the write lock, since `sqlite3BtreeBeginTrans` calls the busy handler only from no transaction. So a deferred record fails at once while another connection writes: with a deferred transaction, two records waiting on a third connection's write lock were both lost, where immediate ones wait out `db.rs`'s `BUSY_TIMEOUT_MS` and land.

## The heal guard

A heal deletes `wolf.sqlite` and its sidecars only while the path names the device and inode of the file the failing connection opened. Otherwise it removes nothing and opens the file the path names, and so does a failed open that carries no connection, since nothing records which file failed. Another handle's or process's heal may have replaced the file between the failing connection's check below and its fault, and the replacement holds every front-end's state ([§1](../../specs/application-state.md#1-storage)).

- The id is read before SQLite opens the file, or just after the open when the open creates it. A swap between the read and the open then only skips a removal, where an id read after the open could name a replacement and delete it.
- The failing connection is dropped after the comparison, never before. Its descriptor keeps the inode allocated, so the replacement cannot reuse the number, which a filesystem such as ext4 may do once the inode is freed.
- Size is not compared. A healthy file grows after the connection opens it, so a recorded size would make a single process's `with_conn` heal skip the removal it needs.
- Dropping a stale connection beside a live replacement is safe. SQLite's close checks `SQLITE_FCNTL_HAS_MOVED` and then neither checkpoints nor deletes the path's sidecars (`databaseIsUnmoved` in the bundled 3.45.0).

Before each use, `Table::with_conn` compares the device and inode the path names with its connection's, and when they differ, or the path names no file, drops the connection and opens what the path names, removing nothing. The app-state store, every tab's core and every session server each hold a connection to `wolf.sqlite`, so a heal through one unlinks the file under the others, in its own process or another.

Every process compares the same device and inode, so the guard holds across processes as it does within one, which `state_processes.rs` covers. A connection that never met the fault would otherwise go on reading and writing the deleted file, where no new connection sees its writes. The cost is one `stat` per use.

Its limitations: the comparison and the unlink are separate calls, because POSIX has no unlink conditioned on an inode. The check and the use are separate calls too, so a heal between them loses that use's write, and the next use reopens.
