# wolf-core/src decisions: the pane model

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md), for [The pane model](../../crates/wolf-core/src/README.md#the-pane-model). [Pane model](../../specs/pane-model.md) is the contract.

## Why core keeps the pane model

The session plan puts the pane tree beside Neovim, in the server that applies split intents and closes to it, so that a client attaching later receives the tree ([the plan](../session-implementation-plan.md#why-the-editor-goes-through-the-server)). That server is core, so the model is a module of `wolf-core`, not the separate GUI-free crate [D1](../recommendations-2026-11-27/structure.md#d1-two-thirds-of-the-macos-seam-logic-has-a-rust-twin) proposes.

The model is pure, taking one owned view of core per step and returning effects, because a front-end's glue lives in methods that hold widgets and has no headless test ([A5](../recommendations-2026-11-27/structure.md#a5-the-pane-model-is-written-on-both-platforms-and-tested-in-none-of-its-glue)). Its seams are tested headlessly and its rules against a real Neovim.

## The model advances on the caller's thread

`sync_panes` runs on the thread that calls it, from each wake, where the front-ends run their own passes. The restore's rebuild, the whole-tab split and a placed file's preview block there, as such calls do in the front-ends, so the model needs no lock and no thread of its own, and `WolfCore` holds it in a `RefCell`. A server calls it from its own wake.

A blocking effect's answer can go back into the model, as the rebuild's and the whole-tab split's do, so no model borrow is held while an effect runs. A `sync_panes` entered while one runs returns at once rather than borrow the model while it is borrowed.

The model drains the queue `drain_intents` drains, so a caller uses one or the other. Both front-ends sync, and no front-end keeps a tree of its own.

## A pane closes on a report that lacks its window

A vanished grid is the front-ends' only close signal, and a window that closes before its grid exists leaves a pane nothing removes ([C11](../recommendations-2026-11-27/security-and-correctness.md#c11-smaller-correctness-findings)'s dead pane). A `wolf_windows` report that does not list the window is the second signal. A report can lag the intent that binds a pane, so only a report applied after the intent counts: each intent is stamped with the count of reports applied before it.

A sync reads the count under the drain's lock and only then reads the snapshot. The count goes up as an effect after the publish, so the snapshot holds every report the count includes. Read in the other order, a report applied in between makes the count name a report the snapshot lacks, and a live pane bound from an intent closes.

Every report is counted, changed or not. A window made and closed between consecutive reports leaves the later equal to the earlier, and that unchanged report is the one that proves the window gone.

A pane bound from a blocking call's answer, the rebuild's or the whole-tab split's, is stamped with the count after the call. Each of those helpers ends with `wolf_sync_windows`, whose `wolf_barrier` returns only once every earlier report is applied ([the barrier](threading.md#threading-and-locking)), so no report older than the window lands after the stamp.

## A focus request ends on its answer

A focus request makes its pane active before Neovim moves, so typing reaches it, and holds it while Neovim still reads the old window. Held until Neovim's window next moved, a focus Neovim refuses would keep the requested pane active indefinitely. Neovim refuses `nvim_set_current_win` in the command-line window with `E11`, measured headless; under core's UI attach it is unmeasured, and `pane_model_focus.rs` asserts the premise it needs.

So the input pump answers each `FocusWin` it applies, and a refused watched one gives the previous pane back and fires the wake, so the next sync sees it. An answer is matched by ticket, not by window, since requests can name the same window. The pump applies `FocusWin`s in order and a restart drops none, so the Nth issued is the Nth answered.

Core issues the ticket under the ledger's lock, held across the send, so the pump cannot answer a ticket before its watch is set. The whole-tab split's request sends no `FocusWin` and takes ticket `0`, which the ledger never issues.

## Proportions, pairs and the smallest pane

A close keeps the survivors' proportions, so a resized layout survives a close (C11's divider row). A resize moves one adjacent pair, so a drag changes the two panes beside the divider and no other, and GNOME's paned chain turns a paned position into a pair fraction ([Pane weights and dividers](../wolf-gnome/pane-weights-and-dividers.md)).

The smallest pane is `MIN_PANE_COLS` by `MIN_PANE_ROWS`, on each side of the dragged pair, so a drag stops there and never persists a one-cell pane (C11's smallest-pane row). It is counted in cells of the area the front-end reports, since only the front-end knows its size. The pair's span is its split's extent times the pair's share of the split, because the whole area would let a nested pair shrink below the minimum. A pair too small for both sides takes the midpoint, favouring neither.

## The restore's phases

The model makes each wait of a restore a `RestorePhase` and each failure `Failed`, so a restore cannot wait forever (A5).

A restore runs only with exactly one pane bound: the rebuild realizes the saved layout in the tab's starting window and replaces that window's pane. With more bound there is no one pane to replace, so the restore fails and keeps them. A leaf whose load raises keeps its window and its pane, and a leaf Neovim could not make, behind a split it refused, leaves the tree as a close does, so one bad leaf costs at most its own pane, not the whole restore ([C7](../recommendations-2026-11-27/security-and-correctness.md#c7-the-captive-neovims-command-interception-is-leaky)).

Placed files wait while the saved tab waits to be rebuilt, since the rebuild replaces the pane a placement before it would land in. They never wait for the reopened drawer: a drawer that never binds, as one whose shell cannot start, would strand every later open and its `wolf --wait`, which is C11's stranded-open row. So a placement, or an operation, while the drawer has yet to bind drops the restore's pending zoom and focus.

A placed file while a restored zoom waits for Neovim also ends the restore. §5.2 decides whether to unzoom from the model's zoom, which is still none while the restored one waits.

## Reading the default theme

Every session server is a process of its own, so a default a core kept would miss a choice made in another tab. A pane that first shows a page, a preview or an edit-in-place page, takes the default `wolf.sqlite` holds then instead, read in the sync that finds it with no theme. The model stays pure by asking for the read as `PaneEffect::ReadDefaultTheme`, whose answer goes back with a view read after it.

The model also keeps the default it last read or Set Theme set, which the layout publishes so that a front-end can show the theme a pane with none would take without a read of its own. It asks for a read while it holds none, so once per model, and no pane takes this copy, so a choice made in another tab reaches the next pane that first shows a page at once and the published copy at that read. A sync that holds a copy and finds no pane to theme asks for nothing, so the steady state reads nothing.

A theme kept by pane, not by source, survives a link, a source switch and a return to the source with no tracking of what the pane shows, and lets two panes show one source in two themes. A front-end loads a preview pane's page only once its binding carries a theme, so a page never loads in one theme to reload in another at once. Through a session client, the replica can show a window previewing before the `state` that themes its pane arrives. The server themes the pane in the sync that sees the preview, so the client waits only for that `state`.

## A restart starts the model over

A Neovim restart resets the model to no pane, and the panes bound after it take fresh ids. A fresh Neovim numbers its windows and grids from the same start as the dead one, so a pane kept across the restart would bind to an unrelated window that reuses its handle. The terminal sessions outlive Neovim, so each one still running that a tree pane showed goes back into a new split, and the drawer reopens.

## An edit pane's mode is settled from the reports

After each sync, and before Edit in Place or Edit reads the active pane's mode, `PaneModel::settle_modes` gives each tree pane the mode its window's contents call for, by the view: a preview, a terminal, any other buffer, or nothing yet, which changes nothing. That is the moment a pane becomes an edit pane, because a split intent can bind a pane before any report names its window, and a preview turns into an edit pane only through the reports.

A split hands the new pane the mode of the pane it split as a pending mode, which it takes only if the first report shows it an edit pane, and drops if that report shows a preview or a terminal. The split commands, `<C-w>s`, `<C-w>v`, `:split`, `:vsplit` and `:new`, all reach the model's split through `do_split` in `runtime/nvim/init.lua`, so each inherits.

The pane Edit in Another Pane lands in is plain whatever it was, so the command opens the document's plain grid beside the preview or the page it ran from. `_G.wolf_edit_in_other` ends with `wolf_sync_windows`, so when its query answers, core's snapshot names the window it focused and the intent log holds the split it made. Core makes that window's pane plain: at once when it is a pane bound into, and when it is the pane the command ran from, which it is on the split path, only as the model applies that split.

That order lets the split inherit. On its split the new window keeps what the window it ran from showed, so a pane that edits in place hands its mode to the new pane on its right before it turns plain, and no published layout holds it in place beside that pane. The ask lasts one pass over the layout intents, since the barrier puts the split in the first.

Edit in Place over a preview pane asks the pane to edit in place before Edit's `wolf_edit_source` binds the source there, and drops the ask when Edit answers `0`. The pane keeps the ask while the model finds it a preview, since the report of the bind comes after the query, and takes the mode at the first settle that finds it an edit pane, so no published layout holds it plain.

Edit in Place is a `WolfCore` method rather than a `PaneOp`, because it answers whether it changed a pane and from a preview pane runs Edit's blocking query, and `pane_op` does neither. Edit over a pane that edits in place changes the mode through the same model calls. Each settles the modes over a fresh view first, so a pane Neovim has just made an edit pane counts as one, and neither cancels what a restore waits for on its reopened drawer.

Each saves the tab, which holds each edit pane's mode, because the change itself wakes no sync that would save it: Neovim's report of the new in-place list changes the snapshot only for a pane on a named Markdown buffer.

## A restore gives each edit leaf its saved mode

A restore reads each pane's saved mode from the tab as saved, before `app_state::restored_tab` rewrites it. The rewrite turns a preview whose source is missing into an empty edit pane, which is plain as a new pane is, and leaves nothing to tell it from a plain one. So every caller of `restore_panes` hands it the tab as saved: a session server its row, GNOME's `pane_view::restore_saved_tab`, and macOS the `tab` of `WindowStateCodec.Rebuild`.

A rebuilt leaf holds its saved mode as a split holds the mode it inherits, and takes it when a report first shows it an edit pane, so a capture made before then writes no `in_place` for it. A lone edit pane with no file rebuilds nothing, and the pane its extras apply to may already have taken a mode, so the restore replaces that pane's mode at once.

## Neovim learns the in-place windows

`init.lua` gates the Markdown notifications and the `in_place` cursor of its `wolf_windows` report on the windows that edit in place, which only the model knows, so core tells it ([`wolf_set_in_place`](../../specs/edit-in-place.md#which-windows-edit-in-place)). Core compares the list with the one it last sent, so a sync costs Neovim nothing when no mode or window changed.

`_G.wolf_edit_in_other` gates on the same list rather than on the mode core holds. Its query runs behind queued input, so the list core last sent has reached Neovim, and the window it judges is the one Neovim runs it in.

The restart generation is in the comparison because a fresh Neovim starts with an empty list and reuses the dead one's window handles ([A restart starts the model over](#a-restart-starts-the-model-over)). A pane that binds after a restart on a window with the old handle gives the same list, which must still reach the new process.
