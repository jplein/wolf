# Raw-markup text

This spec owns the text of a raw-markup block, such as `<div>foxtrot</div>`: what the page reads of the text such a block shows, when core asks, what a front-end carries between them, what core takes of the page's answer, the lines that text makes in a preview's scratch, and how core lines it up with the block's source, with the miss that leaves. Wolf parses no markup to learn that text: the engine's DOM is the one reading of it. A difference between this file and the code is a bug in one of the two.

It links what it does not own. The nodes a raw-markup block's tags bound are in [Hidden units](edit-in-place-page.md#hidden-units), the text a page range counts in [A unit's rendered text](edit-in-place-page.md#a-units-rendered-text), where a source range lands in [Mapping](edit-in-place-page.md#mapping), and the map from a preview's scratch to its page in [The map](preview-navigation.md#the-map).

## What the page reads

A raw-markup block's nodes are those [Hidden units](edit-in-place-page.md#hidden-units) bounds for its tags: the siblings after its opening comment, up to its closing comment, a node that holds another unit's tag, or the end of their parent. The page reads the text nodes under them, in document order, and keeps those it shows.

A text node is shown when it counts in a unit's rendered text as [A unit's rendered text](edit-in-place-page.md#a-units-rendered-text) says, has no `script`, `style`, `template` or `noscript` element above it, lies in no `details` element without `open` but in that element's first `summary`, and a range over it lays out a client rect with a width or a height ([measurement](../notes/raw-markup-text-measurements.md#what-a-page-lays-out)).

With each shown node the page reads its text as the DOM holds it, its `data`, so `&amp;` reads `&`. A line of the page starts at a node when it is the block's first shown node, or when a `br`, or an element that lays out a client rect and whose computed `display` is not `none`, `contents` or of the `inline` or `ruby` kinds, stands between it and the shown node before it. "Between" takes the ancestors of the node before that do not hold the node, and the elements after the node before and before the node in document order.

A node keeps its white space when its parent's computed `white-space` is `pre`, `pre-wrap` or `break-spaces`, or its `white-space-collapse` is `preserve` or `break-spaces`, as in a `pre`. Otherwise the page collapses it.

What the page cannot tell, it reads as the engine lays it out. Text clipped by its box, under `visibility: hidden`, placed out of view or transparent counts as shown. Text a form control shows through a box of its own, as a `textarea`'s or an `option`'s, lays out no rect of its own, so it is not shown. A `pre-line` node does not keep its white space, so its line feeds read as spaces.

## What the page counts

The page keeps the latest question it was handed. It counts a raw-markup block's reading as the block's rendered text only while that question names the version of the body the page shows and does not list the block; otherwise the block has none, as with no question at all. So the page and core count that text alike: core lists a block in the question of every body it holds no text for, and holds the text the page counts once it lists it no more ([measurement](../notes/raw-markup-text-measurements.md#a-block-in-the-active-range)).

The page reads a block when a question asks it to, or at the first call that needs the text of a block it counts: a paint, a marker, `hit()`, and a preview's `present()` and `view()`. It never reads a block that shares a line with its active range, and keeps no reading for one. It reads only the blocks a question names, those it asks to read and, by leaving them out, those core holds the text of ([measurement](../notes/raw-markup-text-measurements.md#the-reads-cost)).

A reading is kept with the block's opening comment, and holds while every node it read is in the document. So a node the engine comes to show or hide afterwards shifts no range of another node. A patch that keeps a block's nodes keeps its reading, and a block whose nodes went is read again.

Text a reader's click reveals, as in a `details` opened after the read, is not in the block's rendered text until the block's source changes. Two blocks with the same source bytes take one text, the first answer's, while each page counts its own reading of each, so a block whose context changes what it shows differs there.

## The question

Core asks a page about the raw-markup blocks of the body its window shows: a preview window's source's newest body, or an edit-in-place window's frame's body. The question lists, in unit order, each raw-markup block of that body for which core holds no text, by its unit's first and last line. Core never lists what [Paragraphs](markdown-stylesheet.md#paragraphs) calls "an HTML block that holds nothing but HTML comments and whitespace", whose page shows no text.

Each listed block carries `read`, true when the page is to read it. It is false in a body that is not its source's newest, and, in an edit-in-place window, for a block that shares a line with the frame's range. So core asks a block's text in each body that holds it until it holds an answer, and in no body of that source after, and every window that shows the body carries its question. A character typed elsewhere in the document asks nothing, since a body keeps the text of every block whose source bytes an earlier body held.

## The answer

Both kinds of page take the question through `window.__wolfInPlace.read(q, v)`, with `q` the question and `v` the version of the body its front-end last brought into the page, which the page takes as the version it shows, as a preview's `paint(s, v)` does. The question is `{"version":v,"asks":[[first,last,read],…]}`.

On each call the page reads each block the question asks to read that shares no line with its active range, while the question names the version it shows, and answers `{"version":v,"blocks":[[first,last,[[text,starts_line,kept],…]],…]}`, a block with no shown node holding an empty list. It answers `null` when it reads no block. After any question it paints and draws its markers again, since what it counts may have changed.

## What core takes

The answer is the document's content, so core takes it as untrusted input ([Preview trust](preview-trust.md#2-page-script-is-off)). When the input pump reaches it, core checks it against the question in the snapshot it publishes then. It refuses an answer that is not the JSON above, or that names another version than the question's, whole.

It then refuses each block on its own: one that is no raw-markup unit of that body by its first and last line, one the question did not list with `read` true, one whose source bytes core holds text for, since the first answer stands, and one past a bound. A block is past a bound with more nodes than its source has bytes, an empty node, or node text of more than `RAW_TEXT_GROWTH` times its source's bytes. A refused block changes nothing, and the answer's other blocks are held.

Core holds each source's texts by each block's source bytes, and at each body it publishes keeps only those whose bytes a raw-markup block of that body holds. So what it keeps is bounded by the newest body's blocks, each by `RAW_TEXT_GROWTH` times its bytes.

Nothing waits for an answer: no render, presentation or paint is held for one, and until a block's answer arrives the block has no rendered text. A block held with a node makes its source due, and core renders the source again with every text it holds and publishes the body at the same `changedtick` with a new version. A block answered with no node is held, so that later bodies do not ask, and brings no new body.

The new body moves the frames at its `changedtick`, and the marks, to it, as a body rendered again after a colour change does. A preview's scratch takes its text by [The buffer](preview-navigation.md#the-buffer)'s write, so only the block's lines change, and `init.lua` sends the scratch's matches at the `changedtick` that write leaves with no key typed ([measurement](../notes/raw-markup-text-measurements.md#the-list-after-a-write)).

An edit-in-place window's frame names the new body at once, so its matches map through the new projection. A page paints only a string for the body it shows, and counts the block once it shows the new body, whose question does not list it.

## A preview's lines

The scratch holds a raw-markup block's shown text as one line for each line of the page it makes. Each node that starts a line ends the line before. A kept node's text stands as it is, and each line feed in it ends its line at that line feed.

In collapsed text, each run of spaces, tabs, line feeds and carriage returns is one space between text on its line, across nodes, and none at a line's ends. A line with no byte is no line.

[The map](preview-navigation.md#the-map) takes a range of those lines to the page and covers there exactly the text the scratch shows for it: a space that stands for a run maps to its whole run, and each byte after it on its line that much further on. So `/foxtrot` in a preview lands on `<div>foxtrot</div>` and paints it, and the keys, the view and the search of a preview treat the block's lines as any block's.

## Lining up

Core lines each shown node of a block up with the block's source by content, and reads no markup to do it. It seeks the node's text, byte for byte, in the block's source from the end of the node before it that it found, or from the block's start, and the first place it stands is the node's source.

A node that is found maps byte for byte, as [Mapping](edit-in-place-page.md#mapping) says of rendered text that is its source's bytes. A node that is not found, such as text a character reference wrote, maps from no byte, so no source range covers it.

So a match that covers lined-up text is painted on it and gets no marker. A match in the block that covers none, as one in a tag's name, in a comment or in text that did not line up, maps to its point before the first lined-up text after it in the block, or after the last when none follows. A block with shown text of which none lined up puts every point at its start, and counts as having rendered text for the next unit's start that [Mapping](edit-in-place-page.md#mapping) gives a unit with none.

A word that also stands earlier in the block's source lines up with that earlier place: in `<div class="note">note</div>`, the match in the attribute paints the word and the match in the text gets a marker. No rule reads the markup to avoid it.

A click on lined-up text lands on its byte. A click on text that did not line up lands at the start of the next lined-up text, or at the end of the last, or on the block's first line's first byte when none lined up.

## Front-ends

Each front-end hands its page `read(q, v)`, with `q` the question core answers for the window and `v` the version of the body it last brought into the page, whenever that pair differs from the one it last handed. It hands it in the pass that presents and paints, after both: for a preview after its match string and before its pager's presentation, and for an edit-in-place page after the present, patch or swap, from the snapshot read of its frame.

It forwards a string answer unread as `InputEvent::RawText { win, answer }`, and reads nothing in either, as it hands a page its paint string. It forgets the pair where it forgets its records of the page. The input pump hands the answer to core's renderer, never to Neovim.

Through a session server, the answer is a `send_input` that claims nothing, so any client's page may answer and the server's core holds the text ([Sessions](sessions.md#the-driver)). The first answer for a block's source bytes stands, whichever page gave it.

## Tests

The fixture `raw-text.markdown` of wolf-core's `tests/testdata/active-range/` runs in both front-ends' active-range DOM tests. Its `raw` lines declare the nodes the page answers for each block, and `check` judges a `read` step's answer against them, naming [What the page reads](#what-the-page-reads) or [The answer](#the-answer).
