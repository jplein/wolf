# wolf-core/src/markdown decisions: raw-markup text

Last verified at commit `f3b4f110f89554ffd2801298faa0a997b7014066`.

A part of [the decisions of `src/markdown/`](crates-wolf-core-src-markdown-decisions.md), the rationale behind the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) that concern the text of a raw-markup block, which [Raw-markup text](../specs/raw-markup-text.md) specifies.

## The engine reads the text

The person decided it: "Parsing the HTML feels like it has a lot of edge cases and like the wrong approach. Shouldn't WebKit be constructing a DOM and handing back a list of DOM elements and their text content?" What a block shows depends on the engine's parse and its computed styles: a closed `details`, `display: none`, a `script`'s or a `template`'s content, a `<div>` left open around a Markdown paragraph. Core could match that only by parsing HTML and resolving CSS as the engine does, and every case it got wrong would put the scratch's text and the page's apart.

So the page logic reads the DOM it already holds, with the engine's own nodes and computed styles, and core never reads the markup. Page script stays off: the reading is the app's script, and what it reads is the document's content, which core checks as untrusted input ([What core takes](../specs/raw-markup-text.md#what-core-takes)). The tests a node passes are measured in both engines ([measurement](raw-markup-text-measurements.md#what-a-page-lays-out)).

## Lining up by content

The person decided it too, asked whether a window that edits in place should line the page's text up with the block's source by its content and keep the marker where it cannot: "And yes, line it up by content". A DOM node carries no source offset, and finding one would mean parsing the markup again, so core seeks each node's text, byte for byte, in the block's source, from the end of the node before it that it found.

That maps the common case, text written as it shows, byte for byte, so a match on it is painted and a click on it lands on its byte. Text a character reference wrote is found nowhere and maps from no byte, so a match there falls to the marker, as any match on no rendered text does. The miss is accepted and stated in the spec: a word that also stands earlier in the block's source, as in an attribute, lines up there ([Lining up](../specs/raw-markup-text.md#lining-up)). Avoiding it would take reading the markup, which the person ruled out.

## What the page counts

The page and core must count a block's rendered text alike at every moment, or a page range core builds would name other text on the page. Core lists in its question every block of the body it holds no text for, so the page counts a block's reading only while the question for the body it shows does not list it. A page handed no question counts no raw-markup text, as core's projection of a body rendered with no text held holds none, so a page test that hands no question reads no raw-markup text either ([What the page counts](../specs/raw-markup-text.md#what-the-page-counts)).

The page never reads a block that shares a line with its active range, and keeps no reading for one, since that block's nodes stand in the holder [Hidden units](../specs/edit-in-place-page.md#hidden-units) makes and read empty there ([measurement](raw-markup-text-measurements.md#a-block-in-the-active-range)). A kept empty reading would stand once the range moved on.

A reading is kept with the block's opening comment, in a `WeakMap`, and holds while every node it read is in the document. Reading again at each call would let a node the engine shows or hides after the read, as a `details` the reader opens, shift every range after it in the block, while core's text, and so its ranges, stay as first answered. So text such a click reveals is not counted until the block's source changes, a limit the spec states.

The page keeps no record of the blocks it answered. A live preview's own front-end hands the question for its first body before a test's scenario hands its own, and with a record per body the scenario's `read` would answer `null`. A repeat is harmless: a front-end hands a question again only when its pair changes, and core refuses a block whose bytes it holds text for.

## The first answer stands

Several pages can answer for one block: a preview and an edit-in-place window on the same source, or the pages of several session clients. Core holds the first answer for a block's source bytes and refuses the rest, so the text, the scratch's lines and the bodies stop changing once one page has answered, whichever page it was. Holding by bytes rather than by unit keeps a block's text across a character typed elsewhere, which moves the block's lines but not its bytes, so that edit asks nothing ([The question](../specs/raw-markup-text.md#the-question)).

The cost is a limit the spec states: two blocks with the same bytes take one text, though a context that changes what one shows would read it otherwise. Core keeps, at each body it publishes, only the texts whose bytes a raw-markup block of that body holds, so what it holds is bounded by the newest body.

## An answer makes a new body

A preview's match string rests on the version of the body whose text core wrote to the scratch, and a page paints only a string for the body it shows ([The matches](../specs/preview-navigation.md#the-matches)). Changing the newest body's text and map under its own version would let a page paint a string mapped through a projection it does not hold. A new body at the same `changedtick`, with a new version, keeps every rule that rests on versions as it is: the write, the match string, the patch and the frames' move to it, as a body rendered again after a colour change does.

The cost is one render of the source and, on the page, a patch that changes nothing, which [the typing path](preview-typing-path.md) measured at 1 to 10 ms for each update of a 31-element body, once for each new block text. A block answered with no node is held, so that no later body asks, and brings no new body.
