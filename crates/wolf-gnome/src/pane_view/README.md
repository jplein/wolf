# wolf-gnome/src/pane_view

The child modules of `pane_view.rs`, one concern of a tab's pane view each. They are children, not modules `lib.rs` declares, so they read `PaneInner`'s private fields. Each file's doc comments state its rules.

The rationale for the decisions below is in [the pane view's decisions](../../../../notes/crates-wolf-gnome-src-pane_view-decisions.md).

## Decisions

- The command-line strip is one grid row, and the message toast and the completion popup are painted children of the tab page's `gtk::Overlay`, each sized to its content. The strip, the toast and the popup draw their text on grid cells, and a command line wider than the strip scrolls so its caret stays on it. A scroll on the toast moves the toast and never reaches core ([why](../../../../notes/crates-wolf-gnome-src-pane_view-decisions.md#the-command-line-the-message-toast-and-the-completion-popup)).
- Everything `paint.rs`'s `draw_pane` paints that a wake can change is read through `read_pane`, and so lands in the pane's paint sample: a value read anywhere else is one the render wake's redraw decision never sees ([why](../../../../notes/crates-wolf-gnome-src-decisions.md#what-a-render-wake-redraws)).
- A dragged divider sends core `PaneOp::Resize` for its pair, or `PaneOp::ResizeDrawer` for the drawer's, and takes back the layout its core presents at once, as [the layout echo](../../../../specs/sessions.md#the-layout-echo) gives. It rebuilds nothing, since a rebuild destroys every paned, and a resize's clamp is refused ([why](../../../../notes/wolf-gnome/pane-weights-and-dividers.md)).
- A page's web view, a preview's or an edit-in-place pane's, cancels every navigation the pane did not issue through `load_preview_document` ([Preview trust](../../../../specs/preview-trust.md)), and a clicked link is acted on out of band ([why](../../../../notes/wolf-gnome/following-a-link-in-the-preview.md)).
- `preview.rs` answers the `wolf-preview:` scheme for every page's view, registered once on the default `WebContext`, and finds a request's pane through a per-thread registry of live page views that `sync_preview_view` keeps, so a view made outside it gets no images ([Preview trust §5](../../../../specs/preview-trust.md#5-the-image-url-scheme)).
- Over an edit-in-place pane, which its page leaves uncovered along the statusbar strip alone, `pointer.rs` sends Neovim no press, drag or wheel: a press on the strip only focuses the pane, so no click places the cursor and no wheel scrolls the hidden grid ([decision 5](../../../../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-is-synthesized), [why](../../../../notes/wolf-gnome/window-structure.md)).
