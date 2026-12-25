# wolf-gnome/src/pane_view

The child modules of `pane_view.rs`, one concern of a tab's pane view each. They are children, not modules `lib.rs` declares, so they read `PaneInner`'s private fields. Each file's doc comments state its rules.

The rationale for the decisions below is in [the pane view's decisions](../../../../notes/crates-wolf-gnome-src-pane_view-decisions.md).

## Decisions

- The command-line strip is one grid row, and the message toast and the completion popup are painted children of the tab page's `gtk::Overlay`, each sized to its content. The strip, the toast and the popup draw their text on grid cells, and a command line wider than the strip scrolls so its caret stays on it. A scroll on the toast moves the toast and never reaches core ([why](../../../../notes/crates-wolf-gnome-src-pane_view-decisions.md#the-command-line-the-message-toast-and-the-completion-popup)).
- Everything `paint.rs`'s `draw_pane` paints that a wake can change is read through `read_pane`, and so lands in the pane's paint sample: a value read anywhere else is one the render wake's redraw decision never sees ([why](../../../../notes/crates-wolf-gnome-src-decisions.md#what-a-render-wake-redraws)).
- A dragged divider sends core `PaneOp::Resize` for its pair, or `PaneOp::ResizeDrawer` for the drawer's, and takes back the layout its core presents at once, as [the layout echo](../../../../specs/sessions.md#the-layout-echo) gives. It rebuilds nothing, since a rebuild destroys every paned, and a resize's clamp is refused ([why](../../../../notes/wolf-gnome/pane-weights-and-dividers.md)).
- A preview's web view cancels every navigation the pane did not issue through `load_preview_document` ([Preview trust](../../../../specs/preview-trust.md)), and a clicked link is acted on out of band ([why](../../../../notes/wolf-gnome/following-a-link-in-the-preview.md)).
- A body core pushes while a preview's full load is in flight waits for that load's `LoadEvent::Finished`, which patches it in or loads it, so a view is never handed a second load while one is in flight ([why](../../../../notes/preview-typing-path.md#gnome)).
- `preview.rs` answers the `wolf-preview:` scheme for every preview view, registered once on the default `WebContext`, and finds a request's pane through a per-thread registry of live preview views that `sync_preview_view` keeps, so a view made outside it gets no images ([Preview trust §5](../../../../specs/preview-trust.md#5-the-image-url-scheme)).
