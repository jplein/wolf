# Page projection

This spec owns one part of the page logic of an edit pane that edits in place, core's [`ACTIVE_RANGE_SCRIPT`](../crates/wolf-core/src/markdown/active_range.rs), and of what core builds for it to draw: the projection of ranges of the source onto its rendered text and back, and the painting of those ranges. A difference between this file and the code is a bug in one of the two.

[Edit-in-place page](edit-in-place-page.md) owns the rest of that page logic and of what core builds for it.

## The projection

The page paints ranges of the source, such as search matches, on the rendered text that shows them, while the active range's rows show Neovim's own highlights. Core maps each range to that text, and the page logic paints it with the CSS Custom Highlight API, which adds no element and changes no style, so no box moves ([why](../notes/crates-wolf-core-src-markdown-decisions.md#the-projection)). It marks a range that covers no text with a box out of flow, which moves none either.

### A unit's rendered text

A unit's rendered text is the text of the text nodes of its tags' rendered forms, in document order: the subtree of a leaf's own element, and the nodes between a run's spans as [Hidden units](edit-in-place-page.md#hidden-units) bounds them. A text node under a `math` element or the slot does not count, nor does a child of a `table`, `thead`, `tbody`, `tfoot` or `tr` element, which holds only the line ends pulldown-cmark writes between rows.

A raw-markup block's rendered text is the text of its shown text nodes as the page read them, once core holds that text ([Raw-markup text](raw-markup-text.md#what-the-page-counts)), and an empty item has none. Text the stylesheet generates, such as a list's bullets, is in no text node. An offset into the rendered text counts its UTF-8 bytes.

### Mapping

Each body carries its projection, which the render that builds the body and its unit table builds from the same events. Rendered text that is its source's bytes maps byte for byte: text, inline code's content, a code block's text whether Neovim highlighted it or not, and a soft break's line end when it is one line feed. Other rendered text maps as a whole from the bytes that render it, so a range over any of them covers all of it: a character reference such as `&amp;`, a hard break's line end, a footnote reference's number, and inline code whose content is not its source's bytes.

Text that renders from no byte, such as the line end pulldown-cmark writes after a task list's checkbox, sits at a point of the source, and a range covers it only when it runs across that point. Math, an image's alt text and a checkbox render no text, so a range in them maps to no page range, as does one over markup alone, such as `**` or a link's address.

[`markdown::projection`](../crates/wolf-core/src/markdown/projection.rs) maps a list of source ranges against one body. A source range is a 1-based line and a start and an end byte offset from that line's first byte, the end past the line's end for a range that runs on into later lines. It maps to a page range for each unit whose rendered text it covers, in order: the unit's first and last line, as its tags name them, and the offsets of the first byte it covers and past the last.

A range that covers no rendered text maps to its point instead, the unit and the offset where its text would stand: before the first rendered text after it in the unit that holds its line, or after the last when none follows. In a unit with no rendered text, as a block that is one HTML comment, the point is the start of the next unit in document order that has some, or the end of the last one when none follows. Each point also names the unit that holds the range.

It maps a unit and an offset back to a 1-based line and a 0-based byte column, as a range's start to the byte of the character after the offset, and as a range's end to the byte past the character before it, text that maps as a whole to its first byte and past its last. A byte maps to the last line that starts at or before it, and its offset from that line's first byte.

### Painting

`paint(s)` takes the JSON string [`projection::paint_string`](../crates/wolf-core/src/markdown/projection.rs) builds, `{"version":v,"sets":[{"name":n,"ranges":[[first,last,start,end],…],"points":[[first,last,offset,source_first,source_last],…]},…]}`, and paints each set's page ranges under the highlight name `n`, each a `StaticRange`, with the set's index as its priority, so a later set paints over an earlier one.

It finds a unit's rendered form by its keyed tags, as `activate()` does, in the parts that hold the units the string names, so its cost grows with them and not with the document. It marks each set's points as [A match with no rendered text](page-search.md#a-match-with-no-rendered-text) says.

The page shows body `v` from a `present()` whose frame names `v` until `swap()` or `patch()` brings another body in. A string for a body the page does not show paints nothing until the page shows that body, and the page keeps the latest string it was given, so a page loaded anew holds none. An empty string, or one with no range and no point, clears every set.

A range in a unit that shares a line with the active range is not painted, since that unit's rendered form is hidden, nor is one whose unit the page lacks or that runs past its unit's text. In the task of each `swap()`, `patch()`, `activate()`, `deactivate()`, `reapply()` and `present()`, the page paints the kept string again on the nodes it shows, so a released unit is painted with no new string and no frame shows a swapped body without its ranges.

Core names two sets: `wolf-search`, the search matches and their points, and after it, in a preview's string alone, `wolf-cur-search`, the [current match](preview-navigation.md#the-current-match). The theme's `::highlight()` rule for each sets `color` and `background-color` alone, which both engines apply in such a rule, from the [colours](markdown-stylesheet.md#colours) of `Search` and `CurSearch` ([why](../notes/crates-wolf-core-src-markdown-decisions.md#the-projection)).

Which string core answers for an `in_place` window's page is in [Search matches](page-search.md#search-matches), and when a front-end hands it over in [Presenting frames](edit-in-place.md#presenting-frames). A preview's page takes its window's string through `window.__wolfPager.paint(s, v)`, which names the body it shows ([A preview's page](preview-navigation.md#a-previews-page)).
