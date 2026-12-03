# `crates/wolf-gnome/src/pane_view_preview.rs`

Last verified at commit `5234bf196f97e7b2440921eb93258c958e5d861d`.

## Every due pane has a view

The render pass records `loaded` whatever the HTML was, the empty string included. An RPC failure answers empty, and leaving `loaded` behind on that would re-arm the reload and re-issue the blocking render on every wake forever; the next real edit bumps the tick and reloads anyway.

It is also recorded on `load_preview_document`'s no-view early return, which is sound only because every pane that reaches the record already has a web view. The argument must hold on both entry paths: the pass runs inline on a wake and from the coalescer's one-shot, where nothing precedes it, so it cannot rest on `sync_preview_view` having just run. It rests on three facts instead:

- `current_load` is written only by `refresh_pane_state`, and a pane is due only when it is `Some`.
- Every wake that runs `refresh_pane_state` runs `refresh_previews`, and so `sync_preview_view` over every pane, later in that same wake.
- `consume_pending_layout` returns early from its wake before `refresh_pane_state`, so a pane built by a layout rebuild carries `current_load == None`, and is not due, until a wake that does both.

Moving any of the three records a document that was loaded into nothing, leaving the pane blank until the source's tick moves again. The due set is re-derived in the pass rather than captured at arm time, so a pane that closed mid-burst is simply no longer in it.
