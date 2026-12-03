# wolf-gnome/src/pane_view

The child modules of [`pane_view.rs`](../README.md#pane_viewrs), one concern of a tab's pane view each; its entry says why they are children.

## Files

#### `cmdline.rs`

Purpose: the command-line strip and the two overlay surfaces above it, the toast and the completion popup. Each is painted from its folded snapshot field and sized to its content on every wake, and a scroll on the toast moves the toast and never reaches core. [`cmdline_ui.rs`](../README.md#cmdline_uirs) holds the rules, and [the decisions note](../../../../notes/wolf-gnome-decisions.md#the-command-line-the-message-toast-and-the-completion-popup) says why they are painted overlays.

#### `divider.rs`

Purpose: the tree as a right-leaning chain of `gtk::Paned` over the pane hosts (`build_layout_widget`), the drawer's vertical paned (`build_drawer_paned`), and the `DividerGuard` that ties each divider to the tree's weights or to the tab's `DrawerShare`.

**Decisions**

- A dragged divider writes the tree's weights, since rebuilds destroy paneds, re-applying per `max-position` notify; a resize's clamp is refused ([why](../../../../notes/wolf-gnome/pane-weights-and-dividers.md)).

#### `initial.rs`

Purpose: binds the tab's first pane to Neovim's active window, once a flush reports that window's visible grid, and to no other window (`ensure_initial_pane`).

#### `pointer.rs`

Purpose: a pane area's mouse and wheel input. Press, drag and release go to Neovim at the cell under the grid-local point, or to a terminal pane's session at its cell pixels; a primary press focuses first, and a scroll never moves focus.

**Decisions**

- The press pins the target grid and button for the whole sequence, and an editor pane takes only the primary button.

#### `preview.rs`

Purpose: a preview pane's web view, created on the pane's host when the pane becomes a preview and dropped when it stops, framed below the strip, and filled by the coalesced render pass (the only `WolfCore::render_preview` caller) as a body swap or a full load. It also follows links and restores the scroll. The rules are [`preview_ui.rs`](../preview/README.md#preview_uirs), [`preview_link.rs`](../preview/README.md#preview_linkrs), [`preview_width.rs`](../preview/README.md#preview_widthrs) and [`preview_coalescer.rs`](../preview/README.md#preview_coalescerrs).

The view is built with `preview_ui::preview_settings`, and its `decide-policy` cancels every navigation the pane did not issue through `load_preview_document` ([Preview trust](../../../../specs/preview-trust.md)). A clicked link launches only on the navigation's `is_user_gesture()`. A refused one, and a `file:` link core declines, say why through [`refusal::refuse`](../README.md#refusalrs), and a declined link never reaches the desktop's default handler.

#### `statusbar_font.rs`

Purpose: the statusbar strip's fonts: the desktop UI family a `gtk-font-name` names and nothing else of it (`ui_font_family`), and each line's description at an absolute pixel size (`strip_font`).
