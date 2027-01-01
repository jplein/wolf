# Preview

This spec owns what core hands a front-end for a pane that shows a Markdown document rendered, a preview pane or an edit pane that edits in place: the snapshot entries of its windows, the bodies core renders for them with their [unit tags](#unit-tags) and [key](#the-key), the page a front-end loads and the preview's patch rule that brings a pushed body into it, a pane's preview mode and the commands and routes that set it, the content width, and the cursor a page follows and the scroll it restores. A difference between this file and the code is a bug in one of the two.

It links what it does not own. What a previewed document may do is in [Preview trust](preview-trust.md), the rest of the contract of an `in_place` window in [Edit in place](edit-in-place.md), its page logic in [Edit-in-place page](edit-in-place-page.md), and what a preview's scratch buffer holds in [Preview navigation](preview-navigation.md). It is one part of [the core↔front-end contract](architecture.md#the-corefront-end-contract).

## Previews and their bodies

A preview pane is a real Neovim scratch buffer carrying [`b:wolf_preview_source`](init-lua-helpers.md#wolf_ensure_preview_bufsource_buf-source_path), so the shell invents no document type of its own, and it holds its page's rendered text, as [Preview navigation](preview-navigation.md#the-text) specifies. Core reports one `PreviewInfo { source_bufnr, source_path, source_full_width }` per preview window in `Snapshot.previews`.

Core renders each previewed source's body itself whenever the source's `changedtick` or the code highlights' colours change, and publishes it in `Snapshot.preview_bodies`, keyed by `source_bufnr`, with a `version` that rises with every publish. Each body carries the unit table of the text it renders, `units`, and its page tags every unit as [Unit tags](#unit-tags) specifies, so a reader of one body holds the table its tags name.

A document's front matter, a first line of `---` or `+++` through the line that closes it, renders as a code block of its lines, its delimiter lines inside, in `yaml` for `---` and `toml` for `+++`, as a fence of those lines would. It is never parsed, and its block is the unit of its lines.

Each body also carries its [`projection`](page-projection.md#the-projection), which maps ranges of that text to the rendered text of its page and back, the [map](preview-navigation.md#the-map) from a preview scratch's text to that page, and its parts table, where each of its [parts](markdown-stylesheet.md#parts) starts in its HTML, from which core answers the [patch](edit-in-place-page.md#the-patch) from one body to a later one. Its projection also names the raw-markup blocks whose text core asks the page for ([The question](raw-markup-text.md#the-question)).

## Unit tags

The page tags each unit of its source, as `unit_table` in [`markdown.rs`](../crates/wolf-core/src/markdown.rs) computes the table, so that a script finds a unit's rendered nodes from its first and last source line. A tag names its unit as `F-L K`: `F-L` its first and last line, 1-based as the table gives them, and `K` the page's [key](#the-key). Every leaf carries the tag of its unit, so a unit whose leaves share a line is tagged once per leaf.

A leaf with an element of its own carries `data-wolf-unit="F-L K"` on that element, which is the leaf's rendered form: a paragraph's `p`, a heading's `h1` to `h6`, a code block's `pre`, a table's `table`, a thematic break's `hr` and an empty list item's `li`.

A list item's own text in a tight list has no element, so two marker spans, children of the item, bound it: `<span class="wolf-src" data-wolf-unit="F-L K"></span>` before its first node and `<span class="wolf-src" data-wolf-unit-end="F-L K"></span>` after its last. The nodes between them, a task list's checkbox included, are the text's rendered form, and the item's nested lists and other blocks lie outside them. The start span carries the attribute an element carries, so `[data-wolf-unit="F-L K"]` selects every element and start span of a unit.

A raw-markup block holds markup Wolf does not write, so two comments bound it at its own level, `<!--wolf-unit F-L K-->` before its first line and `<!--/wolf-unit F-L K-->` after its last, which a script finds among the body's comment nodes. The one unit of a source with no leaf has the same two comments, together at the start of the body's first part, which follows the key's span. Markup that leaves an element open, or closes one it did not open, moves the comments with it, so only balanced markup keeps its nodes between them.

A unit span carries the class `wolf-src`, so the marker rule makes it a zero-size inline box, and the [edge rules](markdown-stylesheet.md#edge-rules) and `MEASURE_SCRIPT` pass over it as they pass over a position marker. It has no `id`, `data-line` or `data-col`, so no lookup of a `wl-` marker returns it. It sits only in an item's inline content, never between two blocks.

The tags move nothing. No unit is wrapped in an element, an attribute or a comment lays out no box, and no selector of a theme's sheets stops matching an element for them, so every block of a page is laid out where it is without them. What wraps a block is its [part](markdown-stylesheet.md#parts). The [DOM tests](markdown-stylesheet.md#tests), whose pages carry the tags, check the stylesheet's rules on both front-ends.

### The key

The key `K` is 16 lowercase hexadecimal digits that core draws at random once per process, so a document's author cannot know it. The body's first node declares it, `<span class="wolf-src" data-wolf-key="K"><wbr /></span>`, ahead of everything else in the body, where no markup a document carries can stand. It has no `id`, `data-line` or `data-col`, and the marker rule makes it a zero-size inline box, which the edge rules and `MEASURE_SCRIPT` pass over as they pass over a position marker.

A front-end brings a body into an edit-in-place page through the page logic's `swap()`, which keeps the body's nodes in their order, so the span stays first, and into a preview's page by the preview's patch rule, which keeps the span.

Each parses the body with `DOMParser`'s `parseFromString(html, 'text/html')`, with no `<body>` tag before it. There the `wbr` sets the HTML parser's frameset-ok flag to "not ok", as a full load's `<body>` tag does, so a `<frameset>` that opens a document's markup is ignored rather than taking the body's place ([why](../notes/crates-wolf-core-src-markdown-decisions.md#the-key-in-each-tag)).

The page logic's [`patch()`](edit-in-place-page.md#the-patch) keeps the span and parses the HTML of each run of parts it puts in as a document's body after a `<wbr>` of its own, which leaves the parser as the span leaves it, so a `<frameset>`, a `</body>` or an `<html>` tag in a run does what it does in the whole body ([measurement](../notes/crates-wolf-core-src-markdown-decisions-parts.md#the-pages-patch)).

A node is a tag only when it carries the key the body's first node declares: an element whose `data-wolf-unit` or `data-wolf-unit-end` reads `F-L K`, or a comment that reads `wolf-unit F-L K` or `/wolf-unit F-L K`. The page logic, and every other script that reads a tag, takes no other node for one, and tells a start span from an element by the element's name, never its class, which a heading's own attributes can set.

No markup a document carries can therefore be a tag, though a raw-markup block or inline HTML may write a `data-wolf-unit`, a `.wolf-src` span or a unit comment of its own: core passes such markup to the page unchanged, and the page lays it out as it lays out the rest of the document's markup.

## Edit-in-place pages

An edit pane that edits in place ([Edit in place](pane-model.md#edit-in-place)) shows its Markdown buffer as that same page, with the same colours and width rule, in its pane's theme ([Preview themes](pane-model.md#preview-themes)), which the window toolbar's [preview theme control](window-toolbar.md#the-preview-theme-control) chooses.

For each window of such a pane that shows a named buffer whose `filetype` is `markdown`, the test of the Preview command's gate applied to the window's own buffer, core reports one `InPlaceInfo { source_bufnr, source_path, source_full_width, cursor }` in `Snapshot.in_place`, keyed by window handle as `previews` is.

Each field but `cursor` is read from the buffer the window shows, as a `PreviewInfo`'s is from a preview's source. Its entry goes when the pane flips to plain, becomes a preview or a terminal, or closes, and when the window shows a buffer that is not Markdown, and it comes back with a Markdown buffer. A nameless buffer gets no entry and no body, as a preview of one is no preview pane.

Core renders an entry's buffer as it renders a previewed source, on the same triggers, into the same `preview_bodies` entry, which a preview shows and `preview_body` and `preview_page` answer for. A body goes once neither shows its buffer: a `wolf_windows` report that changes the windows drops the bodies of buffers no page shows, as each publish does.

[Edit in place](edit-in-place.md) specifies the rest of the contract of an `in_place` window, from its unit marks to its frames, and [Page search](page-search.md) the [search matches](page-search.md#search-matches) its page paints, whose string a front-end hands the page unread.

## Loading a page

A front-end joins a preview's `previews` entry, or an edit-in-place page's `in_place` entry, to `preview_bodies` by `source_bufnr`, and reloads a pane's page of either kind when its body's version moves or its pane's theme changes: it brings the pushed body into the page it loaded, an edit-in-place page's as [Presenting frames](edit-in-place.md#presenting-frames) says, and a theme change takes the full-load path.

A pane renders its page of either kind in its own theme ([Preview themes](pane-model.md#preview-themes)), one of those `PaneLayout::themes` lists. The window toolbar's [preview theme control](window-toolbar.md#the-preview-theme-control) runs Set Theme for the active pane.

For a full load it loads core's page around the body it read, in its pane's theme, composed by `markdown::preview_page` with `root_style` on its `<html>` tag. That style carries the page's colours and its links' face ([Colours](markdown-stylesheet.md#colours)), as `preview_colour_properties` writes them, and the editor's cells a theme reads ([Manuscript](markdown-stylesheet.md#manuscript)), as `editor_cell_properties` writes them.

Core builds each theme's head once, with CSS and fonts inlined, and every page of a theme shares that theme's head, so a front-end may replace only the body while its pane's theme holds.

A preview's page takes a pushed body by the preview's patch rule, `markdown::PREVIEW_PATCH_JS`, which each front-end wraps and none copies. The rule keeps the key's span when the new body declares the same key, and the nodes of each block the edit left alone, with their images and the page's selection, and its body comes to equal the pushed one but for the cell's probe the page logic keeps in that span. Core's [patch](edit-in-place-page.md#the-patch) goes only to an edit-in-place page whose window has a frame ([Presenting frames](edit-in-place.md#presenting-frames)).

A body pushed while a preview's full load is in flight reaches the page after that load: GNOME brings it in, or loads the page anew, once the last load finishes, and macOS loads the page again around it, which supersedes the load in flight. So the pane shows the newest body once its last load finishes.

A page scrolls in its web view. Wolf's stop of a window's scroll at its last screen, and its scroll back past that stop ([`wolf_setup_scroll_rows`](init-lua-contract.md#wolf_setup_scroll_rowschan)), act on Neovim's windows, and pass over a window that shows its page, whose view its [refit](edit-in-place.md#the-refit) sets.

What a previewed document may do — the content security policy in that head, page script off in both web views, the cancelling of every navigation a front-end did not issue, core's classification of a clicked link, and the `wolf-preview:` URL scheme through which core serves a page's images under its guard — is specified in [Preview trust](preview-trust.md).

## Pane mode

Whether a pane previews or edits is derived, never stored: a pane is in preview mode iff its window appears in `Snapshot.previews`, and in edit mode otherwise. An edit pane's edit-in-place mode is [pane-model state](pane-model.md#edit-in-place), which [the Edit in Place command](pane-model.md#the-edit-in-place-command) and Edit change.

The Preview and Edit commands act in place on the active pane — `open_preview()` replaces its buffer with the preview scratch, and its inverse `edit_source()` replaces the preview with the source, or makes a pane that edits in place a plain edit pane. Both return the resulting buffer number, or `0`, and the front-end learns the new bind on the next wake rather than from the return value.

Their other-pane flavors, `preview_in_other(target_win)` and `edit_in_other(target_win)`, split the decision across the boundary: the target window comes from the pane model's tree, as `other_pane_window` answers it, and is passed to core, with `0` requesting a split. The split and bind then happen atomically in the Lua helper, and a split surfaces to the shell as an ordinary vertical `Split` intent. `edit_in_other` runs from a preview pane and from an edit pane that edits in place, whose own buffer it edits, and the pane it edits in is plain ([Edit in place](pane-model.md#edit-in-place)).

Pane mode also routes navigation: a preview-mode pane previews whatever a picker, an open dialog, or a sidebar row (the file tree, a search result) chooses, through `preview_file(win, path)` or `preview_buffer(win, bufnr)`. `preview_file` is also the link-follow entry, and its `path` must be absolute, because core does no relative resolution and Neovim would otherwise resolve it against its own working directory rather than the document's. Each returns the source bufnr or `0`, and on `0` the front-end falls back to a plain open or buffer switch, converting the pane to edit mode.

## Content width

A buffer's content area is capped and centered by default, in both the editor and its preview, and the Use full width for content command flips the buffer-local `b:wolf_full_width` for that one buffer. The cap is a column count each front-end names. There is no global default-to-full-width setting; the per-buffer toggle is the only control.

The contract is the fields `full_width`, keyed by window handle, `PreviewInfo.source_full_width` for a preview pane, `InPlaceInfo.source_full_width` for the page of an edit pane that edits in place and `current_is_full_width` for the menu checkmark, and the event `InputEvent::ToggleFullWidth`.

Applying the flag is the front-end's job, and it caps the content, never the pane: an editor pane centres its capped grid, and an inline style on a page's root element, a preview's or an edit-in-place pane's, caps and centres its content, so the page's scrollbar sits at the pane's edge ([macOS](../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-previews-content-width), [GTK](../notes/crates-wolf-gnome-src-preview-decisions.md#the-previews-content-width)).

## Font size

A tab's font scale is its font size over the size it opened at: 1 until a font size command changes the tab's size, and 1 again after Reset Font Size. A size `wolf-config.yaml`'s `font-size` or `WOLF_FONT_PT` sets is the size a tab opens at, so it leaves the scale at 1. Neither the size nor the scale is saved.

A page in Traditional or Modern, a preview's or an edit-in-place pane's, is drawn at its tab's font scale: its web view's zoom, which `markdown::page_zoom` answers for the page's theme, draws everything the theme sizes that many times as large, its text, its line heights, its margins and indents and so the baseline unit, and its pictures. Its text wraps to the content column at that size, which stays the editor's capped columns wide on the screen ([Content width](#content-width)).

So every length a page's root style carries, and every one a front-end reads of a page or hands it, such as a cell's box or a pointer's place, is in the page's CSS pixels, which its view draws at that zoom. A page in Manuscript is never zoomed, since it follows the editor's cells ([Manuscript](markdown-stylesheet.md#manuscript)), and the rows of the block being edited in place take their block's size ([The rows](edit-in-place-page.md#the-rows)), so they are drawn at the scale of the text around them.

A change of scale reaches every page of the tab at once, with no reload, and no other tab's, and a page loaded while the scale is not 1 is drawn at it from its first paint.

Under a zoom, WebKitGTK draws a text set at 9 CSS pixels or more at no fewer than 9 of its view's pixels. So on GNOME such a text that the scale would draw smaller is drawn at 9 pixels, its line height still at the scale, where macOS draws it at the scale.

## Cursor position

An out-of-band notification closes the loop from the editor cursor to the preview's scroll position. `wolf_markdown_cursor` carries flat scalars `(source_bufnr, line, col, win)`, which core upserts into `Snapshot.markdown_cursors` keyed by the source buffer number — the same key space as `markdown_ticks` and `PreviewInfo.source_bufnr`, so a front-end joins all three on one key. An absent entry, or a `line` of `0`, is the cursor-unknown sentinel, and a front-end must not scroll for it.

The column semantics are the contract: `line` is a 1-based hard buffer line and `col` a 0-based character column, not a byte offset, so nothing on the path converts. They pair with the `wl-{L}-{C}` position markers in the body core renders.

An `in_place` entry's `cursor` has the same semantics but is its own window's, since two panes can show one buffer. Core takes it from each `wolf_windows` report and from each `wolf_markdown_cursor` whose `win` is the entry's window, so it is current from the window's first report and after every cursor move in the window, insert mode included, and a window that is not current keeps its own rather than taking another window's.

A front-end reads a preview's cursor through `Snapshot::followed_cursor`, which answers the source's entry only while an editor pane, a window of `win_buffers`, shows the source, and the sentinel otherwise. A preview whose source no editor pane shows therefore keeps its own scroll, on arrival and on every body push. Whether a front-end follows the cursor at all is its own decision, per [decision 2](architecture.md#2-rendering-native-paint-per-platform).

A scroll that follows the source's cursor is a scroll of the page as any other is, so it moves the preview's own cursor, that of its scratch, onto the first block in view when that cursor's place leaves the view, as [The view](preview-navigation.md#the-view) says.

## The recorded scroll

A pane's history entry for a preview records the scroll its page last reported through `set_preview_scroll`, the fraction [§4](application-state.md#cursor-and-scroll-capture) saves, when the pane leaves the entry by a history move or a new navigation. A new entry for a preview takes an earlier entry's scroll as [wolf-core](../crates/wolf-core/README.md#the-public-surface) says.

When a front-end's view loads a document it did not hold, its first load or a source switch with no fragment waiting, it restores the pane's recorded scroll, `history_preview_scroll`, once the page has rendered, and reports no scroll until then. That scroll wins over the cursor on arrival, and a later move of the cursor in an editor pane showing the source is followed. With nothing recorded, a front-end that follows the cursor follows it on arrival, and otherwise the page starts at its top.
