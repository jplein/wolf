# Preview

This spec owns what core hands a front-end for a pane that shows a Markdown document rendered, a preview pane or an edit pane that edits in place: the snapshot entries of its windows, the bodies core renders for them and the page a front-end loads, a pane's preview mode and the commands and routes that set it, the content width, and the cursor a page follows and the scroll it restores. A difference between this file and the code is a bug in one of the two.

It links what it does not own. What a previewed document may do is in [Preview trust](preview-trust.md), the rest of the contract of an `in_place` window in [Edit in place](edit-in-place.md), and its page logic in [Edit-in-place page](edit-in-place-page.md). It is one part of [the core↔front-end contract](architecture.md#the-corefront-end-contract).

## Previews and their bodies

A preview pane is a real Neovim scratch buffer carrying [`b:wolf_preview_source`](init-lua-contract.md#wolf_ensure_preview_bufsource_buf-source_path), so the shell invents no document type of its own. Core reports one `PreviewInfo { source_bufnr, source_path, source_full_width }` per preview window in `Snapshot.previews`.

Core renders each previewed source's body itself whenever the source's `changedtick` or the code highlights' colours change, and publishes it in `Snapshot.preview_bodies`, keyed by `source_bufnr`, with a `version` that rises with every publish. Each body carries the unit table of the text it renders, `units`, and its page tags every unit as [Unit tags](markdown-stylesheet.md#unit-tags) specifies, so a reader of one body holds the table its tags name.

Each body also carries its [`projection`](edit-in-place-page.md#the-projection), which maps ranges of that text to the rendered text of its page and back, and its parts table, where each of its [parts](markdown-stylesheet.md#parts) starts in its HTML, from which core answers the [patch](edit-in-place-page.md#the-patch) from one body to a later one.

## Edit-in-place pages

An edit pane that edits in place ([Edit in place](pane-model.md#edit-in-place)) shows its Markdown buffer as that same page, with the same head, colours and width rule. For each window of such a pane that shows a named buffer whose `filetype` is `markdown`, the test of the Preview command's gate applied to the window's own buffer, core reports one `InPlaceInfo { source_bufnr, source_path, source_full_width, cursor }` in `Snapshot.in_place`, keyed by window handle as `previews` is.

Each field but `cursor` is read from the buffer the window shows, as a `PreviewInfo`'s is from a preview's source. Its entry goes when the pane flips to plain, becomes a preview or a terminal, or closes, and when the window shows a buffer that is not Markdown, and it comes back with a Markdown buffer. A nameless buffer gets no entry and no body, as a preview of one is no preview pane.

Core renders an entry's buffer as it renders a previewed source, on the same triggers, into the same `preview_bodies` entry, which a preview shows and `preview_body` and `preview_page` answer for. A body goes once neither shows its buffer: a `wolf_windows` report that changes the windows drops the bodies of buffers no page shows, as each publish does.

[Edit in place](edit-in-place.md) specifies the rest of the contract of an `in_place` window, from its unit marks to its frames and the [search matches](edit-in-place.md#search-matches) its page paints, whose string a front-end hands the page unread.

## Loading a page

A front-end joins a preview's `previews` entry to `preview_bodies` by `source_bufnr`, and reloads a preview pane when its body's version moves or its pane's theme changes: it swaps the pushed body into the page it loaded, and a theme change takes the full-load path.

For a full load it loads core's page around the body it read, in its pane's theme, composed by `markdown::preview_page` with `root_style` on its `<html>` tag. Core builds each theme's head once, with CSS and fonts inlined, and every page of a theme shares that theme's head, so a front-end may replace only the body while its pane's theme holds.

A preview's page takes no [patch](edit-in-place-page.md#the-patch), which only an edit-in-place page whose window has a frame takes ([Presenting frames](edit-in-place.md#presenting-frames)).

What a previewed document may do — the content security policy in that head, page script off in both web views, the cancelling of every navigation a front-end did not issue, core's classification of a clicked link, and the `wolf-preview:` URL scheme through which core serves a page's images under its guard — is specified in [Preview trust](preview-trust.md).

## Pane mode

Whether a pane previews or edits is derived, never stored: a pane is in preview mode iff its window appears in `Snapshot.previews`, and in edit mode otherwise. An edit pane's edit-in-place mode is [pane-model state](pane-model.md#edit-in-place). The Preview and Edit commands act in place on the active pane — `open_preview()` replaces its buffer with the preview scratch, and its inverse `edit_source()` replaces the preview with the source. Both return the resulting buffer number, or `0`, and the front-end learns the new bind on the next wake rather than from the return value.

Their other-pane flavors, `preview_in_other(target_win)` and `edit_in_other(target_win)`, split the decision across the boundary: the target window comes from the pane model's tree, as `other_pane_window` answers it, and is passed to core, with `0` requesting a split. The split and bind then happen atomically in the Lua helper, and a split surfaces to the shell as an ordinary vertical `Split` intent.

Pane mode also routes navigation: a preview-mode pane previews whatever a picker, an open dialog, or a sidebar row (the file tree, a search result) chooses, through `preview_file(win, path)` or `preview_buffer(win, bufnr)`. `preview_file` is also the link-follow entry, and its `path` must be absolute, because core does no relative resolution and Neovim would otherwise resolve it against its own working directory rather than the document's. Each returns the source bufnr or `0`, and on `0` the front-end falls back to a plain open or buffer switch, converting the pane to edit mode.

## Content width

A buffer's content area is capped and centered by default, in both the editor and its preview, and the Use full width for content command flips the buffer-local `b:wolf_full_width` for that one buffer. The cap is a column count each front-end names. There is no global default-to-full-width setting; the per-buffer toggle is the only control.

The contract is the fields `full_width`, keyed by window handle, `PreviewInfo.source_full_width` for a preview pane, `InPlaceInfo.source_full_width` for the page of an edit pane that edits in place and `current_is_full_width` for the menu checkmark, and the event `InputEvent::ToggleFullWidth`.

Applying the flag is the front-end's job, and it caps the content, never the pane: an editor pane centres its capped grid, and an inline style on a page's root element, a preview's or an edit-in-place pane's, caps and centres its content, so the page's scrollbar sits at the pane's edge ([macOS](../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#a-previews-content-width), [GTK](../notes/crates-wolf-gnome-src-preview-decisions.md#the-previews-content-width)).

## Cursor position

An out-of-band notification closes the loop from the editor cursor to the preview's scroll position. `wolf_markdown_cursor` carries flat scalars `(source_bufnr, line, col, win)`, which core upserts into `Snapshot.markdown_cursors` keyed by the source buffer number — the same key space as `markdown_ticks` and `PreviewInfo.source_bufnr`, so a front-end joins all three on one key. An absent entry, or a `line` of `0`, is the cursor-unknown sentinel, and a front-end must not scroll for it.

The column semantics are the contract: `line` is a 1-based hard buffer line and `col` a 0-based character column, not a byte offset, so nothing on the path converts. They pair with the `wl-{L}-{C}` position markers in the body core renders.

An `in_place` entry's `cursor` has the same semantics but is its own window's, since two panes can show one buffer. Core takes it from each `wolf_windows` report and from each `wolf_markdown_cursor` whose `win` is the entry's window, so it is current from the window's first report and after every cursor move in the window, insert mode included, and a window that is not current keeps its own rather than taking another window's.

A front-end reads a preview's cursor through `Snapshot::followed_cursor`, which answers the source's entry only while an editor pane, a window of `win_buffers`, shows the source, and the sentinel otherwise. A preview whose source no editor pane shows therefore keeps its own scroll, on arrival and on every body push. Whether a front-end follows the cursor at all is its own decision, per [decision 2](architecture.md#2-rendering-native-paint-per-platform).

## The recorded scroll

A pane's history entry for a preview records the scroll its page last reported through `set_preview_scroll`, the fraction [§4](application-state.md#cursor-and-scroll-capture) saves, when the pane leaves the entry by a history move or a new navigation. A new entry for a preview takes an earlier entry's scroll as [wolf-core](../crates/wolf-core/README.md#the-public-surface) says.

When a front-end's view loads a document it did not hold, its first load or a source switch with no fragment waiting, it restores the pane's recorded scroll, `history_preview_scroll`, once the page has rendered, and reports no scroll until then. That scroll wins over the cursor on arrival, and a later move of the cursor in an editor pane showing the source is followed. With nothing recorded, a front-end that follows the cursor follows it on arrival, and otherwise the page starts at its top.
