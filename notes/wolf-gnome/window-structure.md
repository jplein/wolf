# Window structure

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

A part of [the decisions of wolf-gnome's `src/`](../crates-wolf-gnome-src-decisions.md).

The window is an `adw::ApplicationWindow` whose content is a vertical box: an `adw::HeaderBar`, then a horizontal `gtk::Paned`. The `adw::TabBar` sits in a row between the two, or inside the header bar as its title widget, by `gtk-titlebar-style` and the number of tabs ([`tab_bar_slot.rs`](../../crates/wolf-gnome/src/tab_bar_slot.rs)).

The Paned's start child is the sidebar, a `gtk::Stack` of the file tree and the search panel with no switcher of its own, since its page is chosen from the header bar; its end child is a `gtk::Overlay` whose main child is an `adw::TabView`. Each `adw::TabPage` carries a `gtk::Overlay` of its own whose main child is the pane view — a tree of nested `gtk::Paned` with one host `gtk::Overlay` per Neovim window, built from the layout core's pane model publishes, plus a one-row command-line strip along the bottom.

**Every tab owns its own core**, a `tab_core::TabCore`, which runs a Neovim in the app or is a session server's client ([One Neovim per tab](../../specs/application-state.md#8-one-neovim-per-tab)), so the tab boundary cuts below the transient overlays: the core, its wakes and liveness, the pane view, its empty state, its message toast and its completion popup are per tab, while the header bar, the `win.` actions, the transient overlays and the crash overlay stay per window, each acting on the selected tab's core.

The crash overlay shows the selected tab's liveness, and a switch re-applies it for the tab coming on screen, so a background tab's crash covers nothing. A tab switch closes every transient overlay, since each was opened over a pane view the switch takes off screen.

**The sidebar stays per window, and that is a measured consequence rather than a preference.** Moving it into a page forces the `adw::TabView` above the `gtk::Paned`, which widens the window-level `gtk::Overlay` from the pane area to the whole window and moves the left edge both the crash-overlay click and the picker/preview overlap band are derived from.

Nothing forces the move: the tree follows the selected tab's live working directory through the shell's one settle point, so a switch to a tab in another directory re-roots it. Its traversal stays on the core it started on across a switch, since a tab in the same directory would only repeat it, and restarts on the selected tab's core when that tab closes ([`tree_view.rs`](../../crates/wolf-gnome/src/sidebar/tree_view.rs)).

**`adw::TabBar`'s autohide is load-bearing.** At one page the bar sits in its row under either style and allocates zero height, so a one-tab window's geometry is identical to a build carrying no tab layer at all and every pointer smoke's derived target still holds; turning it off shifts the pane origin by the bar's height and breaks the pointer smokes loudly through their shared origin assertion, which is the guard. Autohide works by allocating nothing rather than by hiding the widget, so `is_visible()` reads `true` at one page and an assertion on it would say nothing.

**The terminal drawer is outside the pane tree**, as core's pane model holds it ([The drawer](../../specs/pane-model.md#the-drawer)), so the pane view builds the tree's chain and the drawer's paned apart: the pane area holds the editor tree alone or, while a drawer is bound, a vertical `gtk::Paned` of the editor tree over the drawer's full-width strip. The drawer never reaches the tree's root, and so never a saved tab's root, as [Session restore](../../specs/terminal-panes.md#session-restore) requires.

**The paned's handle is the drawer's divider, and its position lives in the share the tab's core publishes.** A drag sends that tab's core `PaneOp::ResizeDrawer`, and every `max-position` notify, rebuild and wake re-derives the position from the published share. A background tab's divider is not allocated, so a switch wakes the tab coming on screen, and its drain re-derives the divider from the share that tab kept.

Closing and reopening the drawer, a tab switch and a Neovim restart keep the share. A new tab starts at `wolf_core::DRAWER_SHARE`, New Tab's and a new window's alike. A relaunch restores each tab's saved share through core's restore, or, for an empty saved tab, which no restore reaches, through the share `TabsHandle::open_tab` sends as `PaneOp::ResizeDrawer` ([Application state](application-state.md#the-extras)). With no drawer bound there is no paned, so the pane origin `PANE_ORIGIN_Y_EXPECTED` pins and every pointer smoke's targets hold.

**While a tab is zoomed, the pane area holds the zoomed pane's host alone**, with no tree paned and no drawer paned, so no `notify::position` can send a resize. The other hosts are unparented, as on every rebuild, but stay bound: their drawing areas are not allocated while hidden, so the sizing sends nothing for them, and their Neovim windows and terminal sessions live on at their last size.

The zoom is core's and touches neither the weights nor the drawer's share, so the unzoom is an ordinary rebuild whose fresh paneds re-derive every position from them, dragged dividers included. No paned is held aside across the zoom, because a `gtk::Paned` disposed after its children are re-parented unparents them. With nothing zoomed the rebuild is unchanged, so `PANE_ORIGIN_Y_EXPECTED` holds.

Everything else treats the drawer as an ordinary pane, with no drawer branch anywhere: its status line, its `full_width_for_win` cap, its own `resize_grid` and its paint. Its grid is sized from its own allocation like every pane's but one that shows an edit-in-place page, because Neovim re-divides only the grids the front-end has not sized. The focus bridge between the tree and the drawer is core's ([Focus](../../specs/pane-model.md#focus)), and the drawer divider's arithmetic is [`drawer.rs`](../../crates/wolf-gnome/src/drawer.rs)'s.

Each pane leaf is a host `gtk::Overlay` whose main child is a `gtk::DrawingArea` and whose only overlay child is a `webkit6::WebView`, added when the pane comes to host a rendered Markdown page, a preview's or that of an edit pane that edits in place, and removed when it stops.

**The tree parents the host, never the drawing area**, which is what carries a live web view through a rebuild instead of costing a `WebProcess` respawn and a fresh cold load on every layout change. A window-level overlay child is rejected for the view: a divider drag rebuilds nothing and issues no wake, so a margin-positioned window child would sit stale over a pane that had moved.

**A pane that hosts a page, of either kind, skips exactly its text grid and its scrollbar thumb, and needs no containment seam to do it.** The structure is the proof: the web view is the host's overlay child, which GTK paints after the drawing area, and it spans the pane below the strip, so whatever the area paints there is under it. The view is opaque from its creation, since `apply_preview_frame` gives it `Normal`'s background, which WebKitGTK documents as what it paints before the page renders ([unobserved](../crates/wolf-gnome/tests/what-is-still-unproven-preview.md)).

So the skip is a one-bit predicate, whether the pane hosts a page, with no tolerance, unlike [macOS's containment test](../../crates/wolf-macos/Sources/WolfKeyMap/README.md#previews). It holds for an edit-in-place pane, whose grid carries the buffer's lines, as for a preview's scratch buffer. The draw func fills the whole allocation with the editor background before anything else, so a skipped grid leaves that background rather than garbage, and the pane's paint sample holds no grid frame, so a flush of the hidden grid queues no redraw.

The statusbar strip is never skipped, and the cursor goes with the grid, since under an opaque view it would paint invisibly.

The pane's statusbar strip, its editor padding, its text grid and its scrollbar thumb are all painted into the drawing area with Cairo rather than being widgets of their own. The padding must be filled in the editor's own per-frame background out of the snapshot, and this front-end takes no colour from the GTK theme into the grid, so a widget leaf would draw a theme-coloured frame around a Neovim-coloured grid.

Every pixel-to-grid conversion routes through [`editor_inset.rs`](../../crates/wolf-gnome/src/editor_inset.rs)'s arithmetic either way. Under a page, which spans the pane below the strip, the padding is the page's ([why](../crates-wolf-gnome-src-preview-decisions.md#the-previews-content-width)).

**The scrollbar is painted rather than a `gtk::Scrollbar`, though it is a control ([The scrollbar](the-scrollbar.md)), for the strip's reason and one more.** A widget child would ride the pane's host overlay, re-parented into a freshly rebuilt tree on each layout change, inside the region the focus regime below warns about. Only its thumb is drawn, never a track.

A pane's body is painted identically whether the pane is active or not: no scrim, no tint, no border, nothing conditional in the grid paint. **The strip's text is the only active-pane signal** — bold at full strength in the active pane, both lines scaled by `STATUSBAR_INACTIVE_ALPHA` in the others — and macOS draws the same.

An edge treatment is the thing to resist: it lands in the padding gutter [`scrollbar.rs`](../../crates/wolf-gnome/src/scrollbar.rs)'s thumb hides in, and a long thin high-contrast line above a narrow pane's text is measured to corrupt `tesseract --psm 11`'s scale estimate for the whole pane. Masking that top line alone restored a heading `--psm 11` had misread on a retained capture; masking the same pane's right or bottom edge alone left the misreading in place, which is what pins the cost to the edge above the text rather than to the ink in general.

The header bar is the unified toolbar: a linked Back/Forward pair and the sidebar's Files/Search toggle group at the start, the preview theme control, the pane mode group and the primary menu at the end, and between them the window title, or the tab bar under `tabs` from the second tab. Those are the macOS toolbar's items, so the file picker has no button of its own and opens from `Ctrl+Shift+O`, the menu's Go to File… and the palette.

**At one tab, and always under `native`, no title widget is set**, so Adwaita draws the title itself and the bar keeps its natural height. That is load-bearing rather than incidental — the bar's height is one term of the pane origin `PANE_ORIGIN_Y_EXPECTED` pins, the statusbar strip and the editor padding above the grid being the others, and every pointer smoke that clicks inside a pane derives its targets from that origin, so a title widget silently retargets every one of them. The toggle groups are 34 px tall, as the image buttons are, so they leave that height alone.

Only [`sidebar.rs`](../../crates/wolf-gnome/src/sidebar/sidebar.rs)'s relay sets the Files/Search group's active toggle, and every show, hide and page switch already reaches the relay, so no path that moves the sidebar syncs the group itself. A click never reaches the group's own activation; why is [`sidebar_toggles.rs`](../../crates/wolf-gnome/src/sidebar/sidebar_toggles.rs)'s.

**The pane mode group shows the selected tab's active pane** ([Window toolbar](../../specs/window-toolbar.md)), and the window's tabs share the one header bar. So each tab keeps the mode its own wakes last read by [`pane_mode_ui.rs`](../../crates/wolf-gnome/src/pane_mode_ui.rs)'s `reading`, a background tab's included, and the group shows the selected tab's at each of that tab's wakes and when the tab is selected. A hold keeps the tab's own last mode, so the group never shows another tab's.

A click never reaches this group's activation either. The shell runs the clicked toggle's command through `AppShell::dispatch_command`, the route of its Ex command and its palette row, gate and refusal included, and nothing selects the clicked toggle. So the group changes only when a wake reads the pane changed, a refused click leaves the pane's kind selected, and the keys stay where they were, since the group never takes focus.

**The preview theme control is a `gtk::DropDown` the shell sets from the selected tab's active pane** ([Window toolbar](../../specs/window-toolbar.md#the-preview-theme-control)), at the end of each of that tab's wakes and when the tab is selected, through [`preview_theme_ui.rs`](../../crates/wolf-gnome/src/preview_theme_ui.rs)'s `state`. It is enabled while the active pane hosts a page by the snapshot its pane view's last full pass read, which holds the windows core's Set Theme acts on.

A choice runs from the `activate` of the dropdown's popup list, which a click on a row and Return raise for any row, the one shown included, and a set never does. The dropdown's `notify::selected` would not do: a set raises it, so the set that follows a focus change would run Set Theme on the newly active pane and make its theme the default, and choosing the theme shown raises none, since `gtk_drop_down_set_selected` notifies nothing for the position it holds.

The theme chosen is the row the list has selected, which GTK sets the dropdown to, rather than the row `activate` names: under `cage` against the pinned GTK, a probe found that the list opens with its first row focused, and that Return there activates that row while GTK keeps the selected one. A choice runs Set Theme on the active pane through `AppShell::set_preview_theme`, the Preview Theme commands' route, which asks the tab for a wake, since the pane view's `pane_op` fires none: the full pass of the wake that reads the new theme loads the page in it and sets the control from the pane.

The button shows its theme in a homogeneous `gtk::Stack` of every theme's title, so it is as wide whichever theme it shows, while the list keeps the dropdown's own factory, which marks the shown theme with a check.

The open list takes the keys, and the shell gives them back to the selected tab's command-line strip from the list's `closed`, after a choice or with none. Under `cage` against the pinned GTK, a probe found that without it the keys go on to the primary menu's button, and that a focusable dropdown button takes them from the strip again after Escape and after a choice, so the button is not focusable. A dropdown that is not `can_focus`, as the pane mode group is not, kept its open list from moving by key.

The group and the preview theme control each raise the header's minimum width, which the window cannot go below, by its own width and a spacing. As the window narrows, the window title or the in-header tab bar gives way first, down to its own minimum, and no button narrows.

**Under `tabs` from the second tab the tab bar is the title widget, and a second stylesheet is what keeps the header's height.** The tab bar's natural height, its tab box with the padding above and below it and its box's padding below, would make the header taller and move every pane origin.

[`tab_bar_slot.rs`](../../crates/wolf-gnome/src/tab_bar_slot.rs)'s `IN_HEADER_CSS` strips those paddings, and the box's inner shade, under a `headerbar` only, so the tab bar is a tab's own height and a window of two tabs or more keeps the one-tab `PANE_ORIGIN_Y_EXPECTED`. `titlebar_tabs.rs` checks it through `TABS_HEADER_GROWTH_PX`.

So the geometry the pointer smokes rest on differs by style. At one tab under either style, and under `native` always, it is the header's natural height and the autohiding row, which at two tabs is `TAB_BAR_HEIGHT_EXPECTED` tall and moves the pane area down by it. Under `tabs` at two tabs or more it is the header's natural height alone, held by that stylesheet; [Smoke conventions](../../crates/wolf-gnome/tests/smoke_headless/README.md#smoke-conventions) says when a smoke pins `native` for the row.

**The in-header bar is centred, and the header it leaves beside the narrower group of controls still drags the window.** GTK gives an expanding centre child the width between the wider of the two side groups, so the bar stops short of the narrower group by the difference between the groups' widths, and two tabs meet at the header's centre.

Filling that remainder would need libadwaita's internal start box realigned, or the header's controls moved into the bar's action widgets as Ghostty does, and either changes the controls' place and behaviour. Every part of the header the tabs leave drags the window ([Present limitations](present-limitations.md)).

**The header bar and the tab bar take the editor background through a CSS provider per window, and its rule declares `background-color` and nothing else** ([`titlebar_background.rs`](../../crates/wolf-gnome/src/titlebar_background.rs)). So neither bar's natural height moves, and the title, the header bar's icons and the tabs' text keep libadwaita's foreground for the scheme `appearance.rs` resolves, which `ForceDark` and `ForceLight` make independent of the desktop's.

Its tab bar selector matches the bar in either place, and the in-header geometry is the separate stylesheet's above. libadwaita's 1 px shade under the header bar is a `box-shadow`, and it is kept on purpose.

The themed background holds while the window is inactive, by the user's decision. libadwaita's own `:backdrop` rules swap both bars to `--headerbar-backdrop-color`, but GTK takes each property from the highest-priority provider with a matching rule before it compares specificity. The one rule at application priority matches in every state, so it outranks them with no `:backdrop` selector of its own, while libadwaita's backdrop dimming of the bars' contents, a filter, stays.

The overlay's children are added a pane drag's fill, then its ghost, then empty state, then message toast, then completion popup, then picker, then command palette, then buffer picker, then the terminal pickers, then crash overlay, then restart banner, and that order is the stacking. Project search is not among them: it is a sidebar page.

At most one transient overlay is open — the shell closes the others when it opens one — so their relative order is not observable, while each must sit above the empty state or it would open invisibly in a project-less window. The toast and the popup are above the empty state for the same reason, since a tab's Neovim runs in a project-less window too and its messages have to be readable there, and below every transient overlay so a message is never drawn over rows the user just opened.

When the selected tab's core crashes, its cover must hide the picker's Open, a palette row, a buffer-picker row and a terminal picker's Show row, since each would send into that dead Neovim. A search result row sits in the sidebar, outside that cover, so `search_panel::activation_route` refuses it instead. The banner is topmost and click-through, so it confirms a restart without swallowing a click meant for the editor.

**An overlay composites over a preview, and that is observed rather than argued.** The transient overlays are children of the window-level `gtk::Overlay`, while a web view is a child of a per-pane overlay nested inside that overlay's main child, and GTK 4 paints overlay children after the main child and all its descendants.

One window captured twice, with nothing between the frames but the chord that opens the file picker, reads the document's background and its heading ink where the two regions overlap, and exactly none of either with the box open. [`preview_picker.rs`](../../crates/wolf-gnome/tests/smoke_headless/preview_picker.rs) owns the smoke.

A WebKit rendering through a Wayland subsurface would sit outside that ordering entirely, and does not: against a fixture forcing an accelerated-compositing layer, the same rectangle holds three quarters of the layer's own colour with no overlay and none of it with the picker open. A promoted layer is inside the GTK scene, so a sibling overlay child occludes it like anything else.

**GTK keyboard focus never lands on a pane area.** Pane drawing areas are not focusable, their host overlays and web views cannot take focus either, and nothing grabs focus on any of them; a click parks focus on the persistent command-line strip instead, which is also the focus-return target the picker, the command palette, the sidebar, the search panel's Escape and opened results, and the crash overlay use.

Every widget under the pane area is destroyed and rebuilt on each layout change, and a destroyed focus widget leaves the toplevel with no focus at all — after which window-level key dispatch dies outright while Neovim stays alive and silent.

`gtk::Paned` sets its dividers focusable itself and this crate cannot change that, so a rebuild additionally samples the toplevel's focus widget before unparenting anything and returns focus to the strip. That sample must stay above the teardown: the moment a widget is unparented rather than hidden, a later sample stops reporting it.

Moving the tab bar between its row and the header bar unparents it, which is the same hazard when focus is in the bar, so the move samples the toplevel's focus first. When the focus was inside the bar, or there was none, it returns to the selected tab's strip. The move runs from an idle rather than inside the notify that asks for it ([why](../../crates/wolf-gnome/src/tab_bar_slot.rs)).

That strip belongs to a tab, so each overlay resolves its return target from the selected page at close time instead of capturing one when it is built. A captured strip is an unmapped widget after a tab switch, and a setter called on each switch turns a forgotten call into a silent wedge of exactly the kind above.

**The sidebar's search panel is not an overlay.** It is outside the one-at-a-time rule: showing it closes the transient overlays, and nothing closes it, so a tab switch or a crash leaves its query, its rows and any running `rg` alone. Only a new run, an empty-query Enter, Escape while it runs, the close of the tab whose Neovim runs it, or the window's close cancels the search, and the rows stay drawn after Escape or a tab's close.

A run stays on the tab whose Neovim it started on, while a result opens in the selected tab. While focus is inside the panel, `wire_keys` forwards nothing to Neovim and offers nothing to the input method, as it does while an overlay is open.

Its list never takes focus, because every streamed batch replaces every row and a destroyed focus widget is the wedge above. For the same reason, focus inside the sidebar is returned to the selected tab's strip before the sidebar or its Search page is hidden: a hidden focus widget leaves the toplevel with none.

Input has two regimes. Keys are global: a capture-phase controller on the window matches this crate's own chords and stops propagation, and a bubble-phase controller offers everything else to the window's own `gtk::IMMulticontext` and routes only what the context declines through the key seam into the selected tab's Neovim, or into the session of a terminal pane that is that tab's active pane ([Terminal panes](terminal-panes.md)). So a bound chord is never also forwarded — and never offered to the input method either, which is the half that is easy to lose.

While a pane drag holds a press or drags a pane, a capture-phase controller on the tab's pane view takes Escape before the bubble-phase one sees it ([The pane drag](the-pane-drag.md#the-held-press)).

What the context claims arrives instead as a `commit` string, and becomes core input through [`im_ui.rs`](../../crates/wolf-gnome/src/im_ui.rs)'s rulebook, or session input through [`terminal/input.rs`](../../crates/wolf-gnome/src/terminal/input.rs)'s.

Pointer input is per pane, on each drawing area, except over a page, gutters and side margins included. Over an edit-in-place pane the area forwards Neovim no press, drag or wheel from the strip it still covers, and a press there only focuses the pane ([why](../crates-wolf-gnome-src-preview-decisions.md#one-hosting-for-both-kinds-of-page)).

Resize flows per pane through the geometry seam into `resize_grid` and then resizes the outer grid, but for a pane that shows an edit-in-place page, whose grid takes the page's answer ([The page's grid](../crates-wolf-gnome-src-preview-decisions.md#the-pages-grid)); the authoritative sizes come back from core. A terminal pane also sends its pointer to its session and sizes the session itself ([Terminal panes](terminal-panes.md)).

**A press on a page is the web view's, and the area's gesture never sees it.** GTK picks the view, which is the area's sibling in the host overlay rather than its child. So the view carries a primary-button `gtk::GestureClick` of its own, whose press runs the same focus path as a press on the strip. It sits on the view and not on the host overlay, where it would also see every strip press and handle it twice.

That gesture runs in the capture phase, because WebKitGTK's own click gesture claims every press in the bubble phase and would deny a bubble-phase gesture before it began. It never claims the sequence: a claim stops the press before WebKit sees it, and the link click and the drag selection go with it. It sends Neovim no mouse event, since the pointer is over the page rather than the grid, and with WebKit owning the sequence no drag or release would follow, leaving Neovim's mouse mid-drag.

An edit-in-place page's own script posts its presses, drags and releases instead, which reach Neovim through core ([A press on the page](../crates-wolf-gnome-src-pane_view-decisions.md#a-press-on-the-page)).

**Do not route the press to the area with `set_can_target(false)` on the view.** It kills scrolling and link following together, and with them most of what makes the pane a page rather than a picture.
