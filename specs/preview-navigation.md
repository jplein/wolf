# Preview navigation

This spec owns what a preview pane's scratch buffer holds: the rendered text of its page, the writes through which core keeps that text current, and the map from it to the page. A difference between this file and the code is a bug in one of the two.

It links what it does not own. The scratch's place in a preview pane and the bodies core renders are in [Preview](preview.md#previews-and-their-bodies), the text a page range counts in [A unit's rendered text](edit-in-place-page.md#a-units-rendered-text), and the helper that writes the scratch in [`wolf_set_preview_text`](init-lua-helpers.md#wolf_set_preview_textsource_buf-buf-tick-first-last-lines).

## The text

The scratch holds one line for each block of its page that has rendered text: a paragraph, a heading, a list item's own text, a block quote's paragraph, a table cell and a footnote definition's paragraph. A code block, a document's front matter among them, holds one line for each of its lines, an empty one included, so front matter's delimiter lines are lines of the scratch. The lines stand in the order of the units whose text they hold.

A line is what its block adds to its unit's [rendered text](edit-in-place-page.md#a-units-rendered-text), each line feed taken by what writes it. A hard break ends a line, as each line end of a code block does, the line feed after a task list's checkbox is left out, and every other line feed, a soft break's among them, is a space, so a phrase matches across a soft break. `click [this link](https://example.com)` is the line `click this link`, with no seam at the link.

What no unit's rendered text holds is in no line: a link's address, an image's alt text, a list's bullets and numbers, an HTML comment, the hidden `.wolf-src` spans, a footnote definition's label and math. Inline markup adds no text of its own, so `press <kbd>x</kbd> now` is the line `press x now`, and a `<br>` in a paragraph ends no line.

A raw-markup block, such as `<div>foxtrot</div>`, has no line, though its page shows its text, since that text is no unit's rendered text. Nor does a block whose rendered text is empty, such as a thematic break, an empty list item, a table cell with no text or a paragraph that holds only an image. A body with no line of text leaves the scratch one empty line, as Neovim holds an empty buffer.

## The buffer

A source's scratch holds the text of the newest body core rendered for it. Every preview window of that source shows that one scratch, each with its own cursor.

Core writes the scratch through `wolf_set_preview_text` when a render's text differs from the text it last wrote there, and writes only the run of lines from the first that differs to the last. So a keystroke that changes one block rewrites that block's lines alone.

A write lifts `modifiable` for itself and holds `undolevels` at `-1`, so it makes no undo entry, and the scratch, a `nofile` buffer with no swap file, is one Neovim never marks modified. Between writes the scratch stays unlisted and `nomodifiable`. A write moves a window's cursor only as `nvim_buf_set_lines` moves it for the lines that came or went above it.

Core keeps the text it last wrote to each scratch, with the scratch's buffer number and `changedtick` after that write, and the helper writes a run of lines only into that buffer at that tick. So a scratch that another hand changed or reloaded, one that a new Neovim made, or one made again takes the whole text at core's next write there.

A scratch that no preview window shows is not written. A `wolf_windows` report that shows a source in a preview window when the report before showed it in none starts a pass that writes the whole text into its scratch, so the window shows what the scratch held until that pass ends. While no window showed it, Neovim may have emptied the scratch, as `:bunload` does, or [`wolf_ensure_preview_buf`](init-lua-helpers.md#wolf_ensure_preview_bufsource_buf-source_path) made it again after a `:bdelete` or a `:bwipeout`, and core sees neither.

Core writes a scratch whose source's text has not changed only at such a report, after Neovim restarts, and at the source's next body after a write of it that failed. So a scratch that `:edit` reloads in a window that shows it, or one emptied and shown again with no report between, holds one empty line until a render of its source gives another text than core last wrote there.

## The map

Each body carries, in `PreviewBody.text_map`, the map from the text of its source's scratch to its page, from the render that builds its projection. A session server sends its clients the map and not the text, which only the core that writes the scratch holds.

A range of the scratch is a 1-based line and a start and an end byte offset from that line's first byte, the end past the line's end for a range that runs on into later lines, each line end one byte. [`TextMap::to_page`](../crates/wolf-core/src/markdown/preview_text.rs) maps it to a page range for each line whose text it covers, in order, as [Mapping](edit-in-place-page.md#mapping) defines a page range, so [`paint()`](edit-in-place-page.md#painting) paints a range of the scratch with no change to the page logic.

A line's text is one run of its unit's rendered text, from the offset the map holds for the line, and a soft break's space and its line feed are one byte each. So a byte of a line maps to the byte of that run at the same distance from the run's start, and what the scratch leaves out lies between two lines' runs, never inside one.

A line's end maps to the line feed after its run where its unit's rendered text holds one, as after a hard break and after each line of a code block, and to nothing elsewhere, such as at the end of a table cell or of a paragraph. A range of the scratch therefore covers, on the page, exactly the text the scratch shows for it, a soft break's line feed where the scratch shows a space.

The map also answers the line a unit's text starts at, which a unit with no line has none of, and the unit a line belongs to, which the empty line of a body with no text has none of.
