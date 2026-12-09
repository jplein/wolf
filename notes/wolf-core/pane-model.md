# wolf-core/src decisions: the pane model

Last verified at commit `482b668f84e1d8186a725e327d4f9f702905af48`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md), for [The pane model](../../crates/wolf-core/src/README.md#the-pane-model). [Pane model](../../specs/pane-model.md) is the contract.

## Why core keeps the pane model

The session plan puts the pane tree beside Neovim, in the server that applies split intents and closes to it, so that a client attaching later receives the tree ([the plan](../session-implementation-plan.md#why-the-editor-goes-through-the-server)). That server is core, so the model is a module of `wolf-core`, not the separate GUI-free crate [D1](../recommendations-2026-11-27/structure.md#d1-two-thirds-of-the-macos-seam-logic-has-a-rust-twin) proposes.

The model is pure, taking one owned view of core per step and returning effects, because the glue a front-end binds its own tree with, as GNOME's does, lives in methods that hold widgets and has no headless test ([A5](../recommendations-2026-11-27/structure.md#a5-the-pane-model-is-written-on-both-platforms-and-tested-in-none-of-its-glue)). Its seams are tested headlessly and its rules against a real Neovim.

## The model advances on the caller's thread

`sync_panes` runs on the thread that calls it, from each wake, where the front-ends run their own passes. The restore's rebuild and the whole-tab split block there, as they do in the front-ends, so the model needs no lock and no thread of its own, and `WolfCore` holds it in a `RefCell`. A server calls it from its own wake.

A blocking effect's answer goes back into the model, so no model borrow is held while an effect runs. A `sync_panes` entered while one runs returns at once rather than borrow the model while it is borrowed.

The model drains the queue `drain_intents` drains, so a caller uses one or the other. That leaves GNOME's front-end, which keeps its own tree, untouched until it switches to the published layout.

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

A close keeps the survivors' proportions, so a resized layout survives a close; GNOME's own tree re-equalizes, which is C11's divider row. A resize moves one adjacent pair, so a drag changes the two panes beside the divider and no other. GNOME's paned chain sets a suffix fraction instead, so its switch to the model turns a paned position into a pair fraction.

The smallest pane is `MIN_PANE_COLS` by `MIN_PANE_ROWS`, the floor macOS's drags hold, on each side of the dragged pair, where GNOME stops at one cell and persists it (C11's smallest-pane row). It is counted in cells of the area the front-end reports, since only the front-end knows its size. The pair's span is its split's extent times the pair's share of the split, because the whole area would let a nested pair shrink below the minimum. A pair too small for both sides takes the midpoint, favouring neither.

## The restore's phases

A front-end that keeps its own tree, as GNOME's does, drives its restore through pending fields advanced from many functions, with no failure exit (A5). The model makes each wait a `RestorePhase` and each failure `Failed`, so a restore cannot wait forever.

A restore runs only with exactly one pane bound: the rebuild realizes the saved layout in the tab's starting window and replaces that window's pane. With more bound there is no one pane to replace, so the restore fails and keeps them. A leaf whose load raises keeps its window and its pane, and a leaf Neovim could not make, behind a split it refused, leaves the tree as a close does, so one bad leaf costs at most its own pane, not the whole restore ([C7](../recommendations-2026-11-27/security-and-correctness.md#c7-the-captive-neovims-command-interception-is-leaky)).

Placed files wait while the saved tab waits to be rebuilt, since the rebuild replaces the pane a placement before it would land in. They never wait for the reopened drawer: a drawer that never binds, as one whose shell cannot start, would strand every later open and its `wolf --wait`, which is C11's stranded-open row. So a placement, or an operation, while the drawer has yet to bind drops the restore's pending zoom and focus.

A placed file while a restored zoom waits for Neovim also ends the restore. §5.2 decides whether to unzoom from the model's zoom, which is still none while the restored one waits.

## A restart starts the model over

A Neovim restart resets the model to no pane, and the panes bound after it take fresh ids. A fresh Neovim numbers its windows and grids from the same start as the dead one, so a pane kept across the restart would bind to an unrelated window that reuses its handle. The terminal sessions outlive Neovim, so each one still running that a tree pane showed goes back into a new split, and the drawer reopens.
