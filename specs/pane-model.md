# Pane model

Core keeps each tab's pane model: the tree of editor panes, each pane's binding to a Neovim window, its grid and its terminal session, each edit pane's mode, each pane's preview theme and the default a pane takes, the active pane, the zoom, the terminal drawer and its share, the restore of a saved tab, the rebinding after a Neovim restart, and the panes the other-pane commands and a placed file land in. Wolf, not Neovim, owns the pane layout, and this model is where core holds it. It is one side of [the core↔front-end contract](architecture.md#the-corefront-end-contract).

## What core publishes

`WolfCore::sync_panes` advances the model on the caller's thread: it takes the layout intents and what Neovim reported since the last call, carries out what they cause, and publishes the result. A front-end calls it from each wake and then reads `pane_layout`, a shared, immutable `PaneLayout`. A caller that reads the layout never calls `drain_intents`, because both take the same intents. A call made while one runs returns at once.

`PaneLayout` holds a `version`, `0` before anything is published and one more per published change; the tree as `root`, `None` until the first pane binds and while every tree pane has closed; the drawer's pane and its share; every bound pane's binding to its window, grid and terminal session, with an edit pane's mode as `edit_mode` and a pane's preview theme once it has one, however it took it, the tree's leaves depth-first and then the drawer; the active pane; the zoomed pane; the restore's phase; and the default theme.

A tree split carries its orientation, one weight per child and its children: a `Vertical` split places its children side by side and divides width, a `Horizontal` one stacks them and divides height.

`shown_terminals` names the sessions the pane area shows: every pane's, or the zoomed pane's alone while it is bound. A pane id is allocated from 1 per core and never reused, a Neovim restart included.

`PaneLayout::themes` lists every theme a pane may take, Traditional first, each with the display name `PreviewTheme::title` gives, so a front-end keeps no list of its own. `PaneLayout::default_theme` is the default as [Preview themes](#preview-themes) says core last read or set it, for a front-end to show for an active pane that has no theme, and `None` until core has read it.

Both front-ends read the layout, and neither keeps a pane tree of its own.

## Layout operations

`pane_op` takes the operations, and every one but a split or a close is in the published layout when it returns.

- **Split** and **Close** act on the active pane: a focus of its window is queued first, so they act on it even while Neovim's current window lags it. Neovim decides: a split arrives as a split intent, and a close as the window going.
- **Resize** moves one divider of the tree, named by the split's child indices from the root and the divider's index, as [Sizes](#sizes) says.
- **Resize Drawer** sets the drawer's share of the pane area's height, as [Sizes](#sizes) says.
- **Move** takes a tree pane out, its neighbours closing up as on a close, and splits another tree pane on one of its edges with it, the two at half of that pane's space each, as [Moving a pane](#moving-a-pane) and [Sizes](#sizes) say. It changes no window in Neovim. It is refused while a pane is zoomed, for the drawer or any pane not in the tree, for a pane moved onto itself, and where it would leave every split's orientation and children as they were.
- **Focus** makes a pane active at once, unzooming when the zoom hides it, and moves Neovim to its window, as [Focus](#focus) and [Zoom](#zoom) say.
- **Toggle Zoom** and **Toggle Drawer** are [Zoom Pane](#zoom) and [Toggle Terminal](#the-drawer).
- **Set Theme** sets the theme of a pane that shows a page and makes it the default, as [Preview themes](#preview-themes) says.
- **Set Area** records the pane area's size in cells, which a resize keeps the smallest pane in.

`place_file` opens or previews a file in the pane [§5.2](cli-and-file-open.md#52-choosing-the-pane) chooses, `other_pane_window` answers the window an other-pane command binds into, `restore_panes` restores a saved tab, and `edit_in_place` is [the Edit in Place command](#the-edit-in-place-command). Every operation `pane_op` takes but Set Area, and every placed file, cancels what a restore still waits for on its reopened drawer, as [Restoring a saved tab](#restoring-a-saved-tab) says.

## Panes and their windows

With no tree pane bound, the tree's root binds to Neovim's current window once a flush has reported that window's grid, and never to another window, unless the drawer holds it; it becomes the active pane. A split intent binds a new pane to its window, splitting the pane bound to the window it came from, else the active pane, and the new pane becomes active. A split from the drawer, and one whose window a pane already holds, is ignored.

A pane closes when its window leaves Neovim, by either of two signals: the grid it is bound to is gone, or a `wolf_windows` report applied after the pane's window was known to exist does not list the window. The second closes a pane whose window closed before it ever had a grid. Each intent carries the count of reports applied before it, so a pane bound from an intent closes on the first report after that intent that lacks its window, and a pane bound from a blocking call's answer counts from the reports applied when the call returned.

A closed tree pane leaves the tree, and its neighbours keep their proportions. When the last tree pane closes, the tree is empty until the first pane binds again. A closed drawer unbinds. When the active pane closes, the first leaf becomes active.

A pane's grid binds once a flush reports it. A pane's terminal session is the one its window last reported showing.

## Sizes

A close keeps the survivors' proportions: each split's remaining weights are scaled back to a sum of 1. A split of the same orientation as the frame holding its pane adds a sibling right after that pane and evens the row or column out; a split across it nests the pane and the new one at half each. A move to a left or right edge puts the moved pane beside its target in a `Vertical` split holding the target, and one to a top or bottom edge in a `Horizontal` one, the two taking half the target's weight each; otherwise it nests the two at half each.

A resize moves one adjacent pair: the left or top child takes the requested fraction of the pair's combined weight, and every other weight stays. Each side keeps at least `MIN_PANE_COLS` columns or `MIN_PANE_ROWS` rows of the pane area, which a pair too small for both sides answers with the midpoint, and no weight reaches zero. The pair's span in cells is its split's extent in the pane area along the split's axis, times the pair's share of the split. Before the pane area's size is set, only the arithmetic floor applies, and a fraction that is not finite is refused.

The drawer's share starts at `DRAWER_SHARE`, a third, the height `init.lua` opens the drawer at. A resize of it is clamped as a stacked pair of the tree above and the drawer below would be across the whole pane area, and a share that is not finite is refused. Neither the drawer closing nor a Neovim restart resets the share.

## Moving a pane

A front-end moves a pane by a drag within its tab, and core decides where it drops. A drag starts only where `may_drag_pane` allows it: on a tree pane, never the drawer, with no pane zoomed and another pane in the tree. While it lasts, the front-end asks `drop_target` for the target under the pointer, from the published layout, each pane's rectangle in the pointer's coordinate space, the dragged pane and the pointer, and draws the rectangle the target carries.

A target is an edge of the tree pane under the pointer, never the drawer's or the dragged pane's own. Each edge's zone runs along it, the pane's full height at its left and right edges and its full width at its top and bottom, and reaches `DROP_ZONE_SHARE` of the pane's width or height inwards. Of the edges whose zone holds the pointer, the nearest is the target, and the middle of a pane, in no zone, has none. An edge whose Move would be refused is no target either, as for `A` over the left edge of `B`, its right neighbour, where the move would leave the tree as it was.

The rectangle a target carries is the half of its pane on that edge, where the dropped pane goes. A drop on a target sends Move with the dragged pane, the target's pane and its edge, and a drop with no target does nothing.

## Focus

Neovim's current window decides the active pane: the pane bound to it, else the pane whose grid holds the cursor. A window no pane holds, such as the command-line window, leaves the active pane where it is.

A focus by an operation or a placed file makes its pane active at once, so typing reaches it before Neovim moves, and queues Neovim's move to its window. Until Neovim answers, a sync that still reads the window Neovim was on keeps the requested pane active. A report of any other window ends the request and is followed, and so does the pane's window closing. When Neovim refuses the move, as it does in the command-line window, the pane active before the request becomes active again, and the model follows Neovim's window from there.

The focus chords, `<C-w>h`, `<C-w>j`, `<C-w>k` and `<C-w>l`, are intents that Neovim does not act on. The model resolves the move from the pane the chord was typed in and moves Neovim to the target. In the tree, the target is the nearest pane that way overlapping the origin on the other axis.

The drawer is full width at the bottom, outside the tree, so the move bridges its edge. Up from the drawer goes to the editor pane active last while it is a leaf, else to the bottom-most leaf, the leftmost on a tie. A move down from a tree pane with no neighbour that way goes into an open drawer. Any other move from the drawer, and any other move off the tree's edge, does nothing.

## Zoom

Zoom Pane is pane-model state: nothing of it crosses to Neovim as an intent, an input event or a command, and only the saved application state records it. It toggles the active pane, the drawer included, between zoomed and not, and moves Neovim to the zoomed pane. A zoomed pane fills the whole pane area, and every other pane is hidden while its Neovim window, buffer and terminal session live on at their last grid and session size. With nothing to hide, one pane and no drawer, it does nothing.

Each of these unzooms: Zoom Pane again; the zoomed pane closing by any path, such as Close Pane, `:close` or its shell exiting; a pane joining the layout, through the drawer opening or any split, from the split commands, `<C-w>s` or `<C-w>v`, `:split` or `:vsplit`, or an other-pane command, which unzooms first and then splits; a focus move to another pane; Toggle Terminal; and a placed file. A hidden pane closing keeps the zoom. While zoomed, the other-pane commands treat the zoomed pane as the only pane and take their split path.

A focus move to another pane, by the focus chords, a terminal pane's chords, or any path that moves Neovim's current window, such as `<C-w>w` or `:wincmd`, unzooms and focuses that pane. Its target is resolved from the zoomed pane in the unzoomed layout, as if the move had been made unzoomed, and a move with no target there keeps the zoom and the focus. Toggle Terminal unzooms and then opens the drawer, focuses it, or closes it as it would unzoomed. When the drawer is the zoomed pane, Toggle Terminal closes it, and the close unzooms as any zoomed pane's does.

Focus of a pane the zoom hides, such as a click routed to it or a front-end's focus request, unzooms in the same published layout that makes that pane active, before Neovim moves. Neovim's move to the pane's window follows, as under [Focus](#focus). Focus of the zoomed pane keeps the zoom.

A saved tab records the unzoomed layout and its zoomed pane, as [application-state.md](application-state.md) §2 and §5 define, and its restore re-zooms that pane, as [Restoring a saved tab](#restoring-a-saved-tab) says. The tab restores unzoomed when that pane is not restored: its file or preview source is gone, its leaf could not be made, or the restored pane has nothing to hide.

A Neovim restart unzooms, because it rebuilds no saved leaf, as [After a Neovim restart](#after-a-neovim-restart) says. A saved tab still waiting to be rebuilt at the restart is the exception, since it rebuilds the saved leaves and so re-zooms its leaf. Unzooming restores the layout exactly, divider weights and the drawer's share included.

## Edit in place

A document pane is an Edit pane, an Edit in place pane or a Preview pane. The first two are an edit pane in each of its two modes: `EditMode::Plain`, which shows the plain character grid, and `EditMode::InPlace`, which edits in place. An edit pane is a tree pane whose window is neither a preview window nor a terminal, whatever file or buffer it shows. The mode is pane-model state, which the pane's binding carries as `edit_mode`, and Neovim learns only which windows edit in place, through [`wolf_set_in_place`](edit-in-place.md#which-windows-edit-in-place).

A preview pane, a terminal pane and the drawer have no mode, and neither does a pane whose window no report has named yet.

The window's toolbar shows the active pane's kind, as [Window toolbar](window-toolbar.md) says.

A pane takes its mode when the model first finds it an edit pane, and no setting decides it. A pane made by a split of an edit pane, through the split commands, `<C-w>s`, `<C-w>v`, `:split`, `:vsplit` or `:new`, takes that pane's mode, unless its window first shows a preview or a terminal. A restored tab's edit leaf takes the mode it was saved in, as [Restoring a saved tab](#restoring-a-saved-tab) says. Every other pane is plain, but for a preview pane that [the Edit in Place command](#the-edit-in-place-command) makes an edit pane, which edits in place:

- a new pane, such as a tab's first pane, the empty pane a restore puts where a saved preview's source is missing, the whole-tab split a placed file makes, or a pane that binds after a Neovim restart;
- a preview pane that becomes an edit pane, by Edit or by any other route, such as the plain open a front-end or a placed file falls back to when `preview_file` answers `0`;
- a terminal pane whose window comes to show a buffer that is no terminal.

Edit in Another Pane runs from a preview pane, whose document is its source, and from an edit pane that edits in place, whose document is its own buffer; from any other pane it does nothing and answers `0`, before any split. The pane it edits the document in is a plain edit pane, whatever it was, and takes the focus.

When it binds into another pane, the pane it ran from keeps what it showed, and from a pane that edits in place the cursor stands where it stood there. When it splits, the pane it ran from edits the document on the left, and the new pane on its right keeps the preview, or edits in place as a split of the pane does.

A mode, once taken, stays with the pane whatever file is then shown in it, Markdown or not, so a document opened in a pane that edits in place is edited in place there. Only the Edit in Place, Edit and Edit in Another Pane commands change an edit pane's mode, as [the Edit in Place command](#the-edit-in-place-command) and the paragraphs above say, and a restore, which gives a pane its saved mode. A pane that becomes a preview pane or a terminal pane drops its mode, and takes one again when it is next an edit pane.

An edit pane shows the page core publishes for its window in `Snapshot.in_place` ([Edit-in-place pages](preview.md#edit-in-place-pages)) in place of its grid while that entry is there, which is while the pane edits in place and its window shows a named Markdown buffer, and the plain grid otherwise. It moves between the two as the entry comes and goes, with no change of focus. Either way it is an edit pane: its keys go to Neovim, and its command gates, saved view and navigation history are an edit pane's. A pane with no theme takes one at its first page ([Preview themes](#preview-themes)).

On that page the unit under the window's cursor, or in Visual and Select mode every unit from the selection's other end to the cursor, is shown as raw source, the rows of the window's grid drawn in its place, which typing changes, as [Active range](edit-in-place-page.md#active-range) specifies. The page scrolls, selects and takes clicks as [Edit in place](edit-in-place.md) specifies in [The slice](edit-in-place.md#the-slice), [The refit](edit-in-place.md#the-refit) and [Clicks](edit-in-place.md#clicks), and searches as [Page search](page-search.md) specifies.

### The Edit in Place command

The Edit in Place command runs `edit_in_place`, whether from `:WolfEditInPlace`, the command palette or the macOS View menu. From a plain edit pane whose buffer's `filetype` is `markdown`, the pane edits in place where it stands, its window, buffer and cursor and the focus as they were. From a preview pane, the pane edits the preview's source, as Edit makes it do, and takes the mode as the model first finds it an edit pane, so no published layout holds it plain.

Anywhere else it does nothing: over a pane that edits in place, a plain edit pane on any other buffer, a terminal pane or the drawer, and in a tab with no pane. It publishes the layout, saves the tab, which holds each edit pane's mode, and shows no message. `edit_in_place` answers whether it changed a pane: `true` when it made the pane edit in place or bound the preview's source into it, and `false` where it did nothing.

Edit from a pane that edits in place makes it a plain edit pane where it stands, publishes the layout, saves the tab, and answers the number of the buffer its window shows, as Edit from a preview answers its source's ([Pane mode](preview.md#pane-mode)). From a plain edit pane Edit does nothing and answers `0`.

## The drawer

The drawer's pane binds when Neovim reports the drawer open, outside the tree, and becomes active. Toggle Drawer is `WolfCore::toggle_terminal`, which opens, focuses or hides the drawer by [the drawer's cases](terminal-panes.md#the-drawer). Hiding it is a plain window close, which unbinds its pane and forgets the editor pane active last.

Close on the tab's last tree pane takes `:q`'s path whatever the drawer holds, since the drawer is no pane of the tree: the tab is asked to close, and the pane stays.

## Restoring a saved tab

`restore_panes` takes a saved tab as saved, rewrites it as [§5](application-state.md#5-restoring-at-launch) restores one, and waits for a sync with exactly one pane bound, the drawer counted; a later request replaces it. With more than one pane bound the restore fails and the panes stay. A tab whose root is empty, or a lone edit pane with no file, rebuilds nothing, and its extras below apply to the bound pane. Among them, a lone edit pane's saved mode replaces any mode the bound pane has taken.

Any other root is checked before Neovim is asked to make anything: a split with fewer than two children, a weight count other than its child count, a weight that is not finite or is negative, weights summing to zero, more than `MAX_RESTORE_LEAVES` leaves or a nesting deeper than `MAX_RESTORE_DEPTH` fail the restore and keep the pane.

Otherwise core rebuilds the windows through [`wolf_rebuild_layout`](init-lua-helpers.md#wolf_rebuild_layoutspec_json), blocking, and the sync ends there. No answer at all, or a count other than the leaf count, fails the restore. Otherwise the saved tree, its weights copied as they are, replaces the pane, and a leaf Neovim could not make leaves the tree as a close does. Each leaf saved as an `edit` pane takes its saved mode once the model first finds it an edit pane.

Then the extras apply. The drawer takes its saved share when it is finite and between 0 and 1. The saved focus becomes active, else the first leaf; a saved zoom wins the focus, and a reference to a leaf the rebuild dropped names nothing. With no drawer saved open, or one whose shell cannot start, a saved leaf zoom applies at once and the restore ends.

A drawer saved open is reopened, and when the focus is a leaf, Neovim is then moved to that leaf. When the drawer binds, a saved drawer zoom applies, and a saved leaf zoom waits for Neovim to reach its leaf. A focused leaf becomes active and holds as any focus request does under [Focus](#focus), while Neovim is still on the drawer's window, and a refusal gives the drawer back; otherwise the drawer is active.

The phases are `Waiting` until the rebuild, `AwaitingDrawer` until the reopened drawer binds, `AwaitingZoom` until Neovim reaches the zoomed leaf, then `Restored`, or `Failed`. An operation or a placed file while the drawer has yet to bind drops the restore's pending zoom and focus and ends it. A placed file while the zoom waits drops that zoom and ends the restore, as it undoes any zoom.

## After a Neovim restart

When the restart generation moves, the model notes the terminal sessions its tree's panes showed, in leaf order, and whether the drawer was bound, then starts over with no pane: no tree, no active pane, no zoom, no drawer and no focus request. A restore waiting on its reopened drawer or on its zoom ends. A saved tab still waiting to be rebuilt, the drawer's share, the pane area and the files waiting to be placed are kept.

Once a pane binds again and no saved tab waits, each noted session still running goes back once, in ascending order, into a new vertical split, and then the drawer reopens if it was bound, starting a new shell when its session ended. Pane topology does not survive a restart, and neither does a pane's mode: each pane that binds after one is a new pane, and an edit pane among them is plain, as [Edit in place](#edit-in-place) says. A saved tab still waiting to be rebuilt is the exception, since its rebuilt leaves take their saved modes.

## Opening a file and the other pane

A placed file waits, in order with the others, until a pane is bound, no saved tab waits to be rebuilt, Neovim is `Alive`, and every tree pane's window has been reported. Placing reads the tree as §5.2 does: a terminal pane is a terminal, a preview window a preview of its source, and any other window an editor pane of its file, in either mode. A zoom is undone first.

A pane already showing the file gets the focus, and the file opens at its line only when one is given. An editor or preview pane chosen to open it gets the focus and the file, at its line when one is given. Each focus is a focus request, as under [Focus](#focus).

An active preview pane chosen to preview the file gets the focus, and core previews the file there through `preview_file`, or opens it there as in an editor pane when that answers `0`. A preview drops the line, since it follows a cursor only while an editor pane shows its source ([Cursor position](preview.md#cursor-position)).

The whole-tab split adds a pane left of the whole tree, bound to the window Neovim makes, active. A `wolf --wait` goes to the tab once its file is placed, however it was placed.

The other-pane commands bind into the neighbour on their preferred side of the active pane, Right for Preview in Another Pane and Left for Edit in Another Pane, else the next or previous leaf, wrapping. A lone pane, or a zoomed one, asks for a split, which `other_pane_window` answers as `0`, and the drawer gets nothing.

## Preview themes

Every pane has a preview theme of its own, one of those [the stylesheet](markdown-stylesheet.md) sets out, whichever kind of page it shows: a preview, or the page of an edit pane that edits in place, whose window has an entry in `Snapshot.in_place` ([Edit in place](#edit-in-place)). A pane takes the default in the first sync that finds its window showing a page of either kind, and keeps that theme for as long as it exists.

So a pane that goes back to its source and previews again, previews another document by a followed link, a source switch or any other path, or goes from a preview to an edit-in-place page or back, keeps the theme it had. A pane that has shown neither kind of page, and took no theme from a restore, has none: an edit pane that edits in place takes none while its window shows no named Markdown buffer, and a split of a pane is a new pane, which takes the default at its first page.

The default is the theme the person chose last, which `wolf.sqlite` keeps ([application-state.md §1](application-state.md#1-storage)). Core reads it when a pane first shows a page, never from a copy of its own, so a choice made in one tab reaches a pane that first shows one in another, and changing it changes no pane that has a theme. A restored preview pane, and a restored edit pane that edits in place, takes the theme its saved pane holds instead ([§2](application-state.md#pane)), unless it restores empty ([§5](application-state.md#5-restoring-at-launch)).

The layout's `default_theme` is the default as core last read it, which core does while it holds none and whenever a pane first shows a page, or as Set Theme last set it. No pane takes it, so it can be behind a choice made in another tab until core next reads the default, while a pane that first shows a page takes the one read at that moment.

Set Theme sets the theme of a pane that shows a page of either kind and makes that theme the default, and does nothing for a pane that shows neither. The commands Preview Theme: Traditional, Preview Theme: Modern and Preview Theme: Manuscript, `:WolfPreviewThemeTraditional`, `:WolfPreviewThemeModern` and `:WolfPreviewThemeManuscript`, each run Set Theme on the active pane with their theme, so on a pane that shows no page they do nothing.

## What stays the front-end's

The front-end paints, and turns the weights into each pane's pixel rectangle. It turns a divider drag into a pair fraction, finding the divider under the pointer by its own hit test or its toolkit's. It sizes each grid through `resize_grid` and each session through `resize_terminal` from its pane, and reports the pane area's size in cells with Set Area.

It applies a restored edit pane's saved view again once the pane's grid has settled, and a preview's saved scroll. It loads a pane's page of either kind, a preview or an edit-in-place page, only once the layout gives that pane a theme. It owns keyboard focus, which follows the active pane, and which of `shown_terminals` a tab that is not selected shows. Every key typed while a preview pane is active reaches Neovim as it does in an editor pane, whether a click or a chord made it active.
