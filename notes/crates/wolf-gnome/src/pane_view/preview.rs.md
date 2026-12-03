# `crates/wolf-gnome/src/pane_view/preview.rs`

Last verified at commit `c4d76e113e348d7e5df0ef75b90c1a2c9ad8068e`.

## Every due pane has a view

The render pass records `loaded` whatever the HTML was, the empty string included. An RPC failure answers empty, and leaving `loaded` behind on that would re-arm the reload and re-issue the blocking render on every wake forever; the next real edit bumps the tick and reloads anyway.

It is also recorded on `load_preview_document`'s no-view early return, which is sound only because every pane that reaches the record already has a web view. The argument must hold on both entry paths: the pass runs inline on a wake and from the coalescer's one-shot, where nothing precedes it, so it cannot rest on `sync_preview_view` having just run. It rests on three facts instead:

- `current_load` is written only by `refresh_pane_state`, and a pane is due only when it is `Some`.
- Every wake that runs `refresh_pane_state` runs `refresh_previews`, and so `sync_preview_view` over every pane, later in that same wake.
- `consume_pending_layout` ends its wake before the wake's own `refresh_pane_state`, so it runs `refresh_pane_state` and then `refresh_previews` itself, and a pane its rebuild builds has a view before it can be due.

Moving any of the three records a document that was loaded into nothing, leaving the pane blank until the source's tick moves again. The due set is re-derived in the pass rather than captured at arm time, so a pane that closed mid-burst is simply no longer in it.
