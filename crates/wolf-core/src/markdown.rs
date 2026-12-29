//! Pure, GUI-free, IO-free Markdown → themed-HTML rendering for the preview pane, and the
//! [`unit_table`] of an edit-in-place pane, whose units the rendered page tags.
//!
//! `wolf-core` owns the render: the front-end web view loads the page
//! [`preview_page`] composes and swaps in each later [`render_body`]. Like [`crate::rank`] this module touches
//! NO GUI toolkit and NO filesystem — it is pure,
//! headlessly unit-testable. The Markdown engine is [`pulldown_cmark`], chosen for
//! its [`pulldown_cmark::Parser::into_offset_iter`], which yields each event paired
//! with its SOURCE byte range — the basis of the forward-compatible marker scheme.
//!
//! ## The marker/anchor scheme (and the cursor-follow scroll that consumes it)
//!
//! The emitted HTML carries invisible per-line and per-100-column position markers
//! whose ids encode a position in the ORIGINAL Markdown source, so the front-end's
//! cursor-follow scroll can find and reveal the line the user is editing. Each
//! marker is an empty inline `<span class="wolf-src" id="wl-{L}-{C}"
//! data-line="{L}" data-col="{C}"></span>` (see [`marker_span`]): `L` is the
//! 1-based hard buffer line (matches nvim `line('.')`), `C` is the 0-based
//! CHARACTER column (a character offset, NOT a byte offset, so multibyte
//! lines resolve correctly). The `id` gives O(1) `getElementById`; the CSS
//! `.wolf-src` rule (in `markdown/base.css`) makes it a zero-size, invisible inline
//! anchor that never affects the rendered body.
//!
//! Marker set ([`desired_markers`]): for EVERY hard line `L` in `1..=line_count`, a
//! marker `(L, 0)`; ADDITIONALLY, for any line whose character length is
//! `>= MARKER_COLUMN_STRIDE`, markers `(L, 100)`, `(L, 200)`, … for each multiple
//! of [`MARKER_COLUMN_STRIDE`] strictly less than the line's character length.
//!
//! ## DOM placement (two tiers: block-top flush, and inline splitting)
//!
//! [`MarkerInjector`] walks the offset iterator and places each marker by one of
//! two rules. Marker ids, the id scheme, the CHARACTER-column semantics,
//! source ordering and [`MARKER_COLUMN_STRIDE`] are identical under both — only
//! DOM PLACEMENT differs.
//!
//! **Tier 1 — block-top flush (unchanged).** At a block-level `Start(tag)` whose
//! source range is `s..e`, the injector CLAIMS every marker with byte offset `< e`
//! and emits it (as an `Event::Html` raw span, in source order) immediately before
//! the opening tag, UNLESS the marker qualifies for tier 2. A marker is always
//! flushed here when its column is `0`, when its offset is `<= s`, when the block
//! is a `CodeBlock` / `HtmlBlock` / `Table` / `TableHead` / `TableRow`, or when
//! injection is suppressed (see the exclusions below). Any markers left after the
//! stream ends are flushed as trailing spans.
//!
//! **Tier 2 — inline splitting of a block's interior `col != 0` markers.** A
//! marker with `col != 0` whose offset is strictly inside a block that may hold it
//! (`Paragraph`, `Heading`, `BlockQuote`, `List`, `Item`, `FootnoteDefinition`) is
//! DEFERRED rather than flushed, and lands at the first of these, in stream order:
//!
//! 1. an incoming `Event::Text` whose range STARTS at or after the marker's offset
//!    — the marker is emitted immediately before that `Text` (this is how a marker
//!    that fell in a source region covered by no `Text` at all — `**`, `_`,
//!    `[`/`](url)`, a backslash byte, a link destination, an entity span, raw
//!    inline HTML — still lands inside its block);
//! 2. an incoming `Event::Text` that strictly CONTAINS the offset and passes the
//!    identity predicate below — that `Text` is SPLIT into `Text(prefix)`,
//!    `Html(marker)`, …, `Text(remainder)`, so the anchor sits at its true position
//!    in the rendered inline flow. Several markers inside one `Text` all split it,
//!    in order, at strictly increasing points, and empty slices are never emitted;
//! 3. a block-level `End` — the drain is BOUNDED by that `End`'s own `range.end`,
//!    so a deferred marker never escapes the INNERMOST block containing it and a
//!    sibling's marker is never dragged into the block that closes first (a
//!    container claims all of its items' markers at its own `Start`, so item two's
//!    `wl-L-100` must survive item one's `</li>`);
//! 4. the next block-level `Start` (markers with offset `<= s` are drained before
//!    that block's own flush), or the trailing flush at stream end.
//!
//! A marker is therefore never dropped and never emitted twice.
//!
//! **Identity predicate (why splitting is safe).** A `Text` is split only when
//! `source[range] == payload`, byte for byte. For a real text item the payload IS
//! the source slice of its reported range (pulldown-cmark 0.12.2,
//! `parse.rs:2113`), but `SynthesizeText`/`SynthesizeChar` items —
//! entity references (`&amp;` over 5 source bytes → the 1-byte `"&"`), code/HTML
//! indent padding — carry a payload UNRELATED to the range (`parse.rs:2115-2116`).
//! A LENGTH check is not sufficient: some HTML5 named entities expand to a
//! same-length string (`&nvap;`, 6 source bytes → `≍⃒`, 6 bytes). When the
//! predicate fails the `Text` is emitted verbatim and the marker simply waits for
//! rule 1/3/4. Splitting is escaping-neutral because pulldown-cmark-escape escapes
//! byte by byte with no cross-character state.
//!
//! The identity holds in the non-obvious cases too, which is what makes the
//! predicate usable rather than merely safe:
//!
//! - trailing intra-line whitespace is trimmed out of the text item's RANGE, not
//!   just its payload (`firstpass.rs:1218-1227` closes the item at
//!   `final_ix - trailing_whitespace`), so a paragraph ending in a space yields
//!   `Text@0..239` for a 240-byte line rather than `0..240`. Were the range to
//!   cover the trimmed byte, the predicate would reject EVERY such paragraph and
//!   inline anchoring would silently never happen;
//! - a backslash escape closes the current item and restarts the next one AFTER
//!   the backslash (`firstpass.rs:890-926`), so the backslash byte is covered by no
//!   event at all — a gap, not a mismatch;
//! - soft/hard breaks are their own items, so a `Text` never spans a `\n` outside a
//!   code block;
//! - adjacent text items `a..b` + `b..c` are merged into `a..c`
//!   (`parse.rs:1361-1376`), which preserves the identity.
//!
//! **Exclusions.** `CodeBlock`, `HtmlBlock`, `Table` and `Image`, tracked as a
//! depth counter. No marker is emitted, deferred or split INSIDE any of the four.
//!
//! Where the excluded marker goes instead differs between the three BLOCK-level
//! exclusions and the inline one:
//!
//! - `CodeBlock` / `HtmlBlock` / `Table` are block `Start`s, so every marker whose
//!   offset falls inside one is flushed immediately BEFORE its opening tag — the
//!   historical placement. That flush happens at the block's own `Start` for its
//!   still-unclaimed markers, AND, because a container
//!   (`List` / `Item` / `BlockQuote` / `FootnoteDefinition`) defers `col != 0`
//!   markers across its whole range at its own `Start`, that same `Start` also
//!   drains any of its interior markers the container already claimed. Both halves
//!   are required: without the second, a fence nested in a list item would have its
//!   deferred markers drained at the block's `End`, where the depth is back to 0 —
//!   landing them inside `<pre><code>`.
//! - `Image` is **not** a block start (it is inline, and `End(Image)` deliberately
//!   does not drain — see below), so a marker whose offset falls in an image's alt
//!   text is NOT flushed before the `<img …/>`. It simply stays deferred across the
//!   image and lands at the containing block's next placement point, i.e. AFTER the
//!   `<img …/>` — at the next splittable `Text`, or at that block's `End`. What the
//!   exclusion guarantees for an image is only that the marker never enters the
//!   element; it does not promise a before-the-tag position.
//!
//! - a PLAIN code block still yields `Event::Text`, and inside a fence one `Text`
//!   can span a whole line INCLUDING its `\n`, so an interior marker would
//!   otherwise be "strictly inside" it and would corrupt rendered code (a
//!   highlighted block's interior is already `InlineHtml`, and `CodeHighlighter`
//!   passes `Start`/`End(CodeBlock)` through, so the bracket holds either way);
//! - an HTML block yields only `Event::Html`, but a marker must not be emitted
//!   between two raw HTML lines either;
//! - a raw span between `<tbody>` and `<tr>` is FOSTER-PARENTED out of the table by
//!   the HTML parser;
//! - **images are the load-bearing case**: pulldown-cmark builds `alt="…"` with
//!   `raw_text()`, which DROPS `Event::Html` outright and escapes
//!   `Text`/`InlineHtml` INTO the attribute (`html.rs:471-509`). A marker leaking
//!   into an image would vanish from the document and break its id's existence
//!   guarantee — which is also why a marker span is emitted as `Event::Html` and
//!   must NEVER become `Event::InlineHtml` (`Html` fails safe).
//!
//! `Tag::MetadataBlock` is unreachable: neither metadata option is enabled in
//! `markdown_options`.
//!
//! **Snap (layout safety).** An inline split puts an inline-box boundary between
//! two characters. That introduces no soft-wrap opportunity (line breaking is
//! defined on text content, not inline-box edges) and `.wolf-src`'s
//! `font-size:0`/`line-height:0` keep it from contributing a line box — but it does
//! break glyph SHAPING across it, so a ligature or kern pair straddling the point
//! would be lost. The split point is therefore snapped to the nearest whitespace
//! word boundary within [`MARKER_SNAP_MAX_BYTES`] (ties pick the smaller offset);
//! with no boundary in the window it splits at the exact offset. The marker's `id`
//! / `data-line` / `data-col` always name the EXACT `(L, C)`.
//!
//! One accepted behavioral consequence: an inline anchor's
//! `getBoundingClientRect().top` is measured at its zero-height inline box, near
//! the text baseline of the line it sits on — a few pixels lower than the rect a
//! block-top anchor reported for the same `(L, C)`. The cursor-follow decision's
//! viewport-edge threshold absorbs that offset, so no front-end change is needed.
//!
//! **Ordering invariant, and its documented exception.** The col-0 markers are
//! still emitted in strictly ascending document order — the front-end's tier-4
//! fallback sweep walks `.wolf-src[data-col="0"]` backwards and depends on exactly
//! that, so it must never be widened to all `.wolf-src`. GLOBAL document order is
//! no longer ascending: within one block a col-0 marker belonging to a LATER hard
//! line is flushed at the block top before an earlier-offset `col != 0` marker
//! placed inline (a paragraph spanning lines 3–4 whose line 3 is 250 characters
//! emits `wl-3-0`, `wl-4-0`, then `wl-3-100`, `wl-3-200` inside the `<p>`). This is
//! harmless because tiers 1–3 of the front-end's `resolve()` are `getElementById`
//! lookups.
//!
//! **Remaining accepted limitation.** Only lines longer than
//! [`MARKER_COLUMN_STRIDE`] gain intra-block anchoring. A paragraph HARD-WRAPPED
//! into several short source lines still collapses all of its `wl-{L}-0` markers to
//! the block top, so cursor-follow is still paragraph-granular there; likewise a
//! code block, front matter included, a table and an image's alt text anchor to their
//! block top by construction. Every marker still EXISTS with a unique id in all of those cases.
//!
//! ## Who consumes the markers (all of it built, all of it OUTSIDE this module)
//!
//! The cursor-follow scroll is live. The chain, end to end:
//!
//! 1. `runtime/nvim/init.lua` emits the `wolf_markdown_cursor` notification
//!    (`[source_bufnr, line, char_col, win]`) from markdown-guarded `CursorMoved` /
//!    `CursorMovedI` / `BufEnter` / `BufWinEnter` autocmds, which send only for a
//!    buffer a preview or an edit-in-place window shows, and once when such a page of it
//!    opens. `win` is the window the cursor was read from. `line` is a 1-based
//!    `line('.')`; `char_col` is `charcol('.') - 1`, which is ALREADY a 0-based
//!    CHARACTER column — `charcol()` is `col()`'s character-index twin, so
//!    there is **no** byte→character conversion anywhere in the chain, and none is
//!    needed. Do NOT add one, and do not switch the Lua side to `col('.')`: that
//!    would silently mis-anchor every line containing a multibyte character.
//! 2. [`crate::redraw::fold`] upserts the `wolf_markdown_cursor` position
//!    into `Snapshot::markdown_cursors`, keyed by the SOURCE buffer number (the
//!    same key as `markdown_ticks`). No `seq` bump.
//! 3. `wolf-ffi` hands each preview window the cursor
//!    [`Snapshot::followed_cursor`](crate::render::Snapshot::followed_cursor) answers, as
//!    `FfiPreview::source_cursor_line()` / `source_cursor_col()`: the cursor-unknown sentinel
//!    while no editor pane shows the source.
//! 4. The macOS `WolfKeyMap.PreviewScrollSeam` builds the JS that resolves
//!    `#wl-{line}-{col}` (column rounded DOWN to a multiple of
//!    [`MARKER_COLUMN_STRIDE`]) → `#wl-{line}-0` → the nearest PRECEDING line's
//!    marker → raw `scrollY`, and scrolls it into view only when it crosses a
//!    viewport-edge threshold. On the paths that still navigate (first bind, a
//!    source switch, a pending cross-file `#fragment`, a load already in flight) it
//!    captures the anchor's viewport offset before the reload and restores it
//!    afterward. On the TYPING path it does not navigate at all: it patches the body
//!    core pushed ([`render_body`]) into the live page (`__wolfUpdate`) by the rule of
//!    [`PREVIEW_PATCH_JS`], so a block the edit left alone keeps its node, with its
//!    images, its math and the selection, and it re-anchors in the SAME JavaScript task,
//!    so typing neither jumps the preview to the top nor flickers. GNOME's typing path
//!    wraps the same rule in `wolf_gnome::pane_view::preview_patch_script`, which
//!    re-anchors the cursor's line in the same task as `__wolfUpdate` does, and follows
//!    no cursor. An edit-in-place page takes a body through the page logic of
//!    [`active_range::ACTIVE_RANGE_SCRIPT`] instead, by its `swap()` or its `patch()`.
//!
//!    That body-only update is sound because every page of a theme carries the one
//!    head [`preview_head`] builds once: the [`PREVIEW_CSP`] policy, the CSS, the
//!    inlined faces, and the HTML comment carrying
//!    [`crate::licenses::FONT_LICENSE_NOTICES`]. A colorscheme change reaches the page
//!    through its root element's style, never the head; only the body's inline
//!    `style="color:#…"` highlight spans change. The in-place update
//!    matters because a head inlines its woff2 faces as up to about 2.1 MiB of base64,
//!    Traditional's, which a navigation would re-ship and re-parse on every keystroke.
//!
//! This module's own guarantee is unchanged and is the whole contract it owes that
//! chain: the markers are present in the emitted HTML, their ids are stable, and `C`
//! is a CHARACTER column.
//!
//! ## Code-block syntax highlighting
//!
//! Code blocks, front matter included, render plain (`<pre><code>`) by default. When a
//! caller supplies per-block highlight data (via [`render_body`]),
//! this module rewrites each highlighted block's interior text into inline-styled
//! `<span style="color:#RRGGBB;font-weight:bold;…">` runs, leaving the plain
//! `<pre><code class="language-xxx">` wrapper untouched.
//!
//! The highlight data itself is produced OUTSIDE this pure module (in
//! [`crate::nvim`], by asking the captive Neovim's treesitter to highlight each
//! block). This module stays IO-free: it only enumerates the blocks
//! ([`code_blocks`]) so the caller can align highlight results back to them by
//! DOCUMENT ORDER, and applies whatever spans it is given ([`BlockHighlight`]).
//!
//! CRITICAL alignment contract: a code block, fenced or front matter, is
//! `Start(CodeBlock) → 1+ Text → End(CodeBlock)`. Both [`code_blocks`] (which the
//! caller uses to build the highlight request) and the internal `CodeHighlighter`
//! (which applies the results) concatenate the SAME `Event::Text` bodies —
//! INCLUDING the trailing `\n` pulldown-cmark yields — so Neovim's `(row,
//! byte-col)` indices align with `text.split('\n')` here. When a block has no
//! highlight data — the fence carries no language, or that language has no parser
//! and `highlights` query on Neovim's runtimepath — it falls back to the plain
//! output with zero change. That decision is per LANGUAGE, not per platform: the
//! producing Lua helper is module-level and runs everywhere.
//!
//! ## Front matter
//!
//! A document's front matter, which [`front_matter`] finds, renders exactly as a fence of its
//! lines would: a `yaml` block for `---` and a `toml` block for `+++`, its delimiter lines inside
//! it, so the preview shows it as typed and every source line through the closing delimiter maps
//! to the block. Its contents are never parsed. [`document_events`] yields the block ahead of the
//! rest of the document, which it parses on its own, so no pass reads the front matter as
//! Markdown. pulldown-cmark's metadata options stay off: they look for a block at any unindented
//! block start, refuse one that is empty or opens with a blank line, and take no byte-order mark.
//!
//! ## Paragraph classes
//!
//! A paragraph opens with the classes of the paragraph rule and the scene breaks of
//! `specs/markdown-stylesheet.md`: `wolf-follows-p` and `wolf-precedes-p` from the paragraphs
//! beside it, and `wolf-scene-marker` or `wolf-scene-end` from its own content, which
//! [`paragraph_kind`] reads. [`paragraph_neighbours`] decides them from a parse of its own,
//! because no selector can skip the unbounded marker run before a block or read a paragraph's
//! text, and [`ParagraphClasser`] writes them after [`MarkerInjector`].
//!
//! The same parse decides which footnote labels float, those of the definitions whose first
//! block is a paragraph, and [`FootnoteWriter`] opens each with `wolf-beside-p`: a selector that
//! finds that paragraph past the markers makes every change to the body's children cost time in
//! proportion to their count (specs/markdown-stylesheet.md#selector-cost).
//!
//! ## Unit tags
//!
//! The page tags every unit of [`unit_table`] so that a script finds a unit's rendered nodes
//! from its first and last line; the scheme is `specs/preview.md#unit-tags`. What a
//! later change must keep:
//!
//! - One step function, [`LeafWalk::step`], classifies events into leaves for both the table and
//!   the tags, so the page and the table cannot disagree by a line.
//! - [`UnitBounds`], which writes a run's spans and a raw-markup block's comments, runs before
//!   [`MarkerInjector`], whose markers would otherwise read as a run's inline content.
//!   [`ParagraphClasser`] and [`UnitAttributes`], which write the attributes, run after it,
//!   because they turn block `Start`s into raw HTML the injector would no longer flush at.
//! - Each raw start tag and footnote reference is pulldown-cmark's markup byte for byte but for
//!   the attribute, a footnote label's class and the newline before it, which
//!   `stripping_the_tags_reproduces_a_vanilla_render` in `tests/markdown_units.rs` pins.
//! - A unit span is an `Event::Html`, for the reason [`MarkerInjector::emit_marker`] gives,
//!   with the class `wolf-src` and never an `id`, `data-line` or `data-col`, so no lookup of a
//!   `wl-` marker can return it.
//! - Every tag names its unit with [`unit_key`], which the body's first node declares, so that
//!   no markup a document carries passes for a tag.
//!
//! The [`projection::Projection`] a body carries counts each unit's rendered text as the page
//! does (specs/edit-in-place-page.md#the-projection), so its offsets stay true only while:
//!
//! - [`Projector`] sits after [`MathRenderer`] and before [`CodeHighlighter`], so it sees math as
//!   the markup the page shows and a code block's text before it is hidden in markup;
//! - an adapter after it that adds, drops or rewrites text, or writes text in raw HTML, records
//!   that text in the projection too;
//! - core's own spans, the marker, unit and key spans, and the parts' tags hold no text;
//! - the page logic leaves out of a unit's rendered text exactly what core does not record: text
//!   under `math` or the slot, and the line ends between a table's rows.
//!
//! The [`preview_text::PreviewText`] the render builds beside it takes the same calls with the
//! same lengths (specs/preview-navigation.md#the-map), so its map holds while those offsets do.
//!
//! ## Parts
//!
//! Every top-level block of a body stands in a part, with the markers flushed before it, as
//! `specs/markdown-stylesheet.md#parts` specifies, so that a block that changes lays out its own
//! part and not every block below it. What a later change must keep:
//!
//! - [`parts::cuts`] ends a part only where it reads nothing of the document's raw markup open,
//!   and the last part takes its end tag only then, so that no part's end tag closes an element
//!   a document left open and no part starts inside one.
//! - [`parts::PartWriter`] runs after [`UnitBounds`] and before [`MarkerInjector`], so that the
//!   markers the injector flushes at a block's `Start` stand in the block's part; the adapters
//!   after it pass the parts' tags through.
//! - The renderer classes the first and the last part that holds an element, which the edge
//!   rules select, so that they reach the first and the last block past a part of comments
//!   alone, and no rule of `base.css` finds a part by its place among the body's children
//!   (specs/markdown-stylesheet.md#selector-cost).

use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::hash::BuildHasher;
use std::ops::Range;
use std::sync::OnceLock;

use pulldown_cmark::{html, CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd};
use pulldown_latex::{
    config::{DisplayMode, RenderConfig},
    mathml::push_mathml,
    Parser as LatexParser, Storage,
};

use crate::render::{PreviewColours, Rgb, UnderlineStyle};

pub mod active_range;
pub mod active_range_metrics;
pub mod call_metrics;
pub mod dom_metrics;
pub mod hit;
pub mod long_document;
pub mod pager;
pub mod part_metrics;
pub mod parts;
pub mod patch;
pub mod patch_metrics;
pub mod presentation;
pub mod preview_text;
pub mod projection;
pub mod raw_text;
pub mod slice;
pub mod swap_metrics;

/// The extensions of a Markdown file, compared case-insensitively: what content
/// search's Markdown-only mode searches. They are the extensions the pinned
/// Neovim's filetype detection names `markdown`.
pub const MARKDOWN_EXTENSIONS: &[&str] = &["md", "markdown", "mdown", "mkd", "mkdn", "mdwn"];

/// The column stride for the per-100-column markers: for any hard line whose
/// character length is `>= MARKER_COLUMN_STRIDE`, an extra marker is emitted at
/// each multiple of this value strictly less than the line's character length
/// (`100`, `200`, …). A named const so the "every 100 columns" rule is explicit
/// (no magic number).
pub const MARKER_COLUMN_STRIDE: usize = 100;

/// The preview's patch rule: the JavaScript that declares `same` and `patch`, and runs nothing,
/// for an in-place update of a preview pane's loaded page to wrap. `__wolfUpdate` in WolfKeyMap's
/// `PreviewScrollSeam` reads it through `wolf_ffi_preview_patch_js`, and
/// `wolf_gnome::pane_view::preview_patch_script` embeds it. An edit-in-place page takes core's
/// patch instead (`specs/edit-in-place-page.md#the-patch`).
///
/// `patch(live, next)` makes `live`, the page's body, equal `next`, the parsed body core pushed,
/// but for the cell's probe the page logic keeps in the key's span. That span stays when `next`'s
/// first node declares the same key. Of the nodes after it, the runs at each end of `live` that
/// equal `next`'s stay, the same nodes with their images, math and selection, and only the nodes
/// between them are removed and `next`'s moved into their place, which adopts them into the page.
///
/// Through `same(x, y)`, a node that differs from its partner only in the lines core writes in
/// it, as one below an added or removed line does, takes its partner's and stays. Each
/// `.wolf-src` element and each element with a `data-wolf-unit` takes the partner's `id`,
/// `data-line`, `data-col`, `data-wolf-unit` and `data-wolf-unit-end`, each set or absent as the
/// partner's is, and each unit comment the partner's text, so a node it mutates is either equal
/// to its partner or removed.
///
/// The loops index the live `childNodes` and never call `Function.prototype.apply` or
/// `Array.from`: a long README has thousands of top-level children, and `apply` with a very large
/// argument list can throw `RangeError` on exactly the documents where the patch matters most.
/// Nothing here reads or moves the viewport, which each wrapper measures before `patch` and
/// re-anchors after it. The measurements behind the rule are in `notes/preview-typing-path.md`.
pub const PREVIEW_PATCH_JS: &str = "var lined = function (x) {
  var all = x.matches('.wolf-src, [data-wolf-unit]') ? [x] : [];
  var inner = x.querySelectorAll('.wolf-src, [data-wolf-unit]');
  for (var k = 0; k < inner.length; k++) { all.push(inner[k]); }
  return all;
};
var unitComment = function (c) {
  return c.data.indexOf('wolf-unit ') === 0 || c.data.indexOf('/wolf-unit ') === 0;
};
var lineNames = ['id', 'data-line', 'data-col', 'data-wolf-unit', 'data-wolf-unit-end'];
var same = function (x, y) {
  if (x.isEqualNode(y)) { return true; }
  if (x.nodeType !== 1 || x.nodeName !== y.nodeName) { return false; }
  var xs = lined(x);
  var ys = lined(y);
  if (xs.length === 0 || xs.length !== ys.length) { return false; }
  for (var k = 0; k < xs.length; k++) {
    for (var n = 0; n < lineNames.length; n++) {
      var v = ys[k].getAttribute(lineNames[n]);
      if (v === null) { xs[k].removeAttribute(lineNames[n]); } else { xs[k].setAttribute(lineNames[n], v); }
    }
  }
  var cx = document.createTreeWalker(x, NodeFilter.SHOW_COMMENT);
  var cy = y.ownerDocument.createTreeWalker(y, NodeFilter.SHOW_COMMENT);
  for (var a = cx.nextNode(), b = cy.nextNode(); a && b; a = cx.nextNode(), b = cy.nextNode()) {
    if (unitComment(a) && unitComment(b)) { a.data = b.data; }
  }
  return x.isEqualNode(y);
};
var keyOf = function (x) {
  return x && x.nodeType === 1 && x.hasAttribute('data-wolf-key') ? x.getAttribute('data-wolf-key') : null;
};
var patch = function (live, next) {
  var a = live.childNodes;
  var b = next.childNodes;
  var n = a.length;
  var m = b.length;
  var i = keyOf(a[0]) !== null && keyOf(a[0]) === keyOf(b[0]) ? 1 : 0;
  var j = 0;
  while (i < n && i < m && same(a[i], b[i])) { i++; }
  while (j < n - i && j < m - i && same(a[n - 1 - j], b[m - 1 - j])) { j++; }
  for (var k = n - i - j; k > 0; k--) { live.removeChild(a[i]); }
  var frag = document.createDocumentFragment();
  for (k = m - i - j; k > 0; k--) { frag.appendChild(b[i]); }
  live.insertBefore(frag, a[i] || null);
};";

/// How far (in BYTES, each way) an interior marker's inline split point may move
/// to land on a word boundary instead of mid-word.
///
/// A marker placed inside a paragraph's text splits one `Event::Text` into a
/// prefix and a remainder, which puts an inline box boundary between two
/// characters. Such a boundary introduces no soft-wrap opportunity (line breaking
/// is defined on text content, not inline-box edges) and `.wolf-src`'s
/// `font-size:0`/`line-height:0` keep it from contributing a line box — but it
/// DOES break glyph shaping across it, so a ligature or a kern pair straddling the
/// split point would be lost. Snapping the split to the
/// nearest whitespace boundary within this window avoids that; the marker's `id` /
/// `data-line` / `data-col` still name the EXACT `(L, C)` position.
///
/// The value must stay comfortably below HALF of [`MARKER_COLUMN_STRIDE`]: two
/// consecutive stride markers are at least `MARKER_COLUMN_STRIDE` CHARACTERS (so
/// at least that many bytes) apart, and `2 * 32 < 100` guarantees their snap
/// windows cannot overlap — snapped split points therefore stay strictly
/// ascending, and no two markers can ever snap onto the same point.
const MARKER_SNAP_MAX_BYTES: usize = 32;

/// The structural + marker CSS shared by every preview theme (the `.wolf-src`
/// marker rule plus the 24px-baseline-grid structural layout). Embedded BEFORE
/// the selected theme's CSS in the rendered document. See `markdown/base.css`
/// and `markdown/README.md`.
const BASE_CSS: &str = include_str!("markdown/base.css");

/// Source Serif 4's `@font-face` rules, upright and italic: Traditional's body face.
///
/// Every text face is inlined as a base64 `data:font/woff2` URI so the preview's text never
/// depends on a host-installed font. Each Source file is its family's variable font over the
/// `200 900` weight range, and Source Serif 4's keeps its optical-size axis. The single-line
/// base64 lives in each face's committed `.woff2.b64` sidecar (see `markdown/assets`); `concat!`
/// wraps it in its rule at compile time with zero runtime encoding.
const SOURCE_SERIF_FACES: &str = concat!(
    "@font-face{font-family:'Source Serif 4';font-weight:200 900;font-style:normal;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/source-serif-4-roman.woff2.b64"),
    "') format('woff2')}",
    "@font-face{font-family:'Source Serif 4';font-weight:200 900;font-style:italic;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/source-serif-4-italic.woff2.b64"),
    "') format('woff2')}"
);

/// Source Sans 3's `@font-face` rules, upright and italic, inlined as [`SOURCE_SERIF_FACES`]
/// inlines its family's: the headings' face, and Modern's body face.
const SOURCE_SANS_FACES: &str = concat!(
    "@font-face{font-family:'Source Sans 3';font-weight:200 900;font-style:normal;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/source-sans-3-upright.woff2.b64"),
    "') format('woff2')}",
    "@font-face{font-family:'Source Sans 3';font-weight:200 900;font-style:italic;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/source-sans-3-italic.woff2.b64"),
    "') format('woff2')}"
);

/// Source Code Pro's `@font-face` rules, upright and italic, inlined as [`SOURCE_SERIF_FACES`]
/// inlines its family's: the code face of Traditional and Modern.
const SOURCE_CODE_FACES: &str = concat!(
    "@font-face{font-family:'Source Code Pro';font-weight:200 900;font-style:normal;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/source-code-pro-upright.woff2.b64"),
    "') format('woff2')}",
    "@font-face{font-family:'Source Code Pro';font-weight:200 900;font-style:italic;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/source-code-pro-italic.woff2.b64"),
    "') format('woff2')}"
);

/// iA Writer Mono S's `@font-face` rules, Manuscript's one face, inlined as
/// [`SOURCE_SERIF_FACES`] inlines its family's: each of its four static files is one weight and
/// one style, 400 and 700, upright and italic.
const IA_WRITER_MONO_FACES: &str = concat!(
    "@font-face{font-family:'iA Writer Mono S';font-weight:400;font-style:normal;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/ia-writer-mono-s-regular.woff2.b64"),
    "') format('woff2')}",
    "@font-face{font-family:'iA Writer Mono S';font-weight:400;font-style:italic;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/ia-writer-mono-s-italic.woff2.b64"),
    "') format('woff2')}",
    "@font-face{font-family:'iA Writer Mono S';font-weight:700;font-style:normal;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/ia-writer-mono-s-bold.woff2.b64"),
    "') format('woff2')}",
    "@font-face{font-family:'iA Writer Mono S';font-weight:700;font-style:italic;\
     font-display:swap;src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/ia-writer-mono-s-bold-italic.woff2.b64"),
    "') format('woff2')}"
);

/// The `@font-face` rules of the families `theme` sets, in the order its head carries them.
fn text_faces(theme: PreviewTheme) -> &'static [&'static str] {
    match theme {
        PreviewTheme::Traditional => &[SOURCE_SERIF_FACES, SOURCE_SANS_FACES, SOURCE_CODE_FACES],
        PreviewTheme::Modern => &[SOURCE_SANS_FACES, SOURCE_CODE_FACES],
        PreviewTheme::Manuscript => &[IA_WRITER_MONO_FACES],
    }
}

/// The Latin Modern Math `@font-face`, inlined as a base64 `data:font/woff2` URI so
/// the MathML output is pinned to a bundled math font (carrying an OpenType `MATH`
/// table) rather than a host-installed one. The woff2 (GUST GFL) ships with
/// pulldown-latex and matches its `styles.css` family name; the single-line base64
/// lives in the committed `assets/latinmodern-math.woff2.b64` sidecar. `MATH_CSS`
/// pins all `<math>` content to this family.
const MATH_FONT_FACE: &str = concat!(
    "@font-face{font-family:'Latin Modern Math';src:url('data:font/woff2;base64,",
    include_str!("markdown/assets/latinmodern-math.woff2.b64"),
    "') format('woff2')}"
);

/// The MathML styling for pulldown-latex's `<math>` output, adapted from its
/// `styles.css` (@font-face rules dropped, `m|…` namespaced selectors rewritten to
/// plain elements, a final `Latin Modern Math` font pin appended, and the negation
/// slash drawn in `currentColor`). Embedded
/// AFTER [`BASE_CSS`] in the rendered document. See `markdown/math.css`.
const MATH_CSS: &str = include_str!("markdown/math.css");

/// The content security policy every preview page carries, first in [`preview_head`] after the
/// charset: no page script, frame, plugin, form action or `<base>`, inline style and
/// `data:` fonts only. See `specs/preview-trust.md`.
pub const PREVIEW_CSP: &str = concat!(
    "script-src 'none'; ",
    "object-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'; ",
    "style-src 'unsafe-inline'; font-src data:"
);

/// The preview's themes, each a sheet over [`BASE_CSS`] and the faces its head inlines, as
/// `specs/markdown-stylesheet.md` sets them out.
///
/// [`PreviewTheme::Traditional`] is the default, and what [`PreviewTheme::from_name`] answers for
/// a name no theme has. A pane that first shows a page takes the stored default, not
/// `PreviewTheme::default` (`specs/pane-model.md#preview-themes`). Every theme takes every colour
/// from the custom properties [`preview_colour_properties`] writes and a front-end puts on the
/// page's root element (see [`preview_page`]), and each colour of its palettes, a dark one and a
/// `prefers-color-scheme: light` one, applies only while the root carries none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PreviewTheme {
    /// Source Serif 4 body text on a 24px grid, where a paragraph after another is told apart by
    /// a first-line indent rather than by space.
    #[default]
    Traditional,
    /// Traditional with Source Sans 3 body text, no first-line indent and a line after every
    /// paragraph.
    Modern,
    /// Every element in iA Writer Mono S, at the editor's font size but in a superscript or a
    /// subscript, on lines of the editor's cell height, both read from the custom properties
    /// [`editor_cell_properties`] writes and a front-end puts on the page's root element.
    Manuscript,
}

impl PreviewTheme {
    /// Every theme, Traditional first.
    pub const ALL: [PreviewTheme; 3] = [
        PreviewTheme::Traditional,
        PreviewTheme::Modern,
        PreviewTheme::Manuscript,
    ];

    /// The theme's name, in lowercase: `traditional`, `modern` or `manuscript`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            PreviewTheme::Traditional => "traditional",
            PreviewTheme::Modern => "modern",
            PreviewTheme::Manuscript => "manuscript",
        }
    }

    /// The theme's display name, as a picker shows it: `Traditional`, `Modern` or `Manuscript`.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            PreviewTheme::Traditional => "Traditional",
            PreviewTheme::Modern => "Modern",
            PreviewTheme::Manuscript => "Manuscript",
        }
    }

    /// The theme whose [`name`](Self::name) is exactly `name`, or Traditional for any other name,
    /// so a source that names a theme this build lacks renders in Traditional.
    #[must_use]
    pub fn from_name(name: &str) -> PreviewTheme {
        PreviewTheme::ALL
            .into_iter()
            .find(|theme| theme.name() == name)
            .unwrap_or_default()
    }
}

/// Writes a theme as its [`PreviewTheme::name`], the string a saved pane and the session
/// protocol carry.
impl serde::Serialize for PreviewTheme {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

/// Reads a theme from its name through [`PreviewTheme::from_name`], and any value that is not a
/// string as Traditional, so a saved theme this build lacks, or a malformed one, never fails the
/// value around it. The format must be self-describing, as serde_json and the protocol's are.
impl<'de> serde::Deserialize<'de> for PreviewTheme {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Name(String),
            Other(serde::de::IgnoredAny),
        }
        Ok(match Raw::deserialize(deserializer)? {
            Raw::Name(name) => PreviewTheme::from_name(&name),
            Raw::Other(_) => PreviewTheme::Traditional,
        })
    }
}

/// Returns the CSS for `theme`, embedded after [`MATH_CSS`] in the rendered document: Traditional's
/// sheet, `markdown/themes/default.css`, whose colours every theme takes, then for Modern and
/// Manuscript their own, `markdown/themes/modern.css` and `markdown/themes/manuscript.css`.
#[must_use]
pub fn theme_css(theme: PreviewTheme) -> &'static str {
    match theme {
        PreviewTheme::Traditional => TRADITIONAL_CSS,
        PreviewTheme::Modern => MODERN_CSS,
        PreviewTheme::Manuscript => MANUSCRIPT_CSS,
    }
}

/// Traditional's sheet, whose colours every theme's CSS opens with.
const TRADITIONAL_CSS: &str = include_str!("markdown/themes/default.css");

/// Modern's CSS: [`TRADITIONAL_CSS`], then Modern's own sheet.
const MODERN_CSS: &str = concat!(
    include_str!("markdown/themes/default.css"),
    include_str!("markdown/themes/modern.css")
);

/// Manuscript's CSS: [`TRADITIONAL_CSS`], then Manuscript's own sheet.
const MANUSCRIPT_CSS: &str = concat!(
    include_str!("markdown/themes/default.css"),
    include_str!("markdown/themes/manuscript.css")
);

/// One code block enumerated from a Markdown source, in document order, by
/// [`code_blocks`]: a fenced or indented block, or the document's front matter.
///
/// The caller (see [`crate::nvim`]) takes each block's highlights by `lang` and
/// `text` from `crate::highlight_cache::HighlightCache`, which asks Neovim's
/// treesitter highlighter only for the blocks it does not hold, and threads the
/// per-block results back into [`render_body`], aligning them by
/// document-order index.
#[derive(Clone, Debug)]
pub struct CodeBlockInfo {
    /// The block's language: the first whitespace-delimited token of a fenced
    /// block's info string, lowercased, or `yaml` or `toml` for front matter. `None`
    /// for an indented block or a bare fence (empty info string).
    pub lang: Option<String>,
    /// The block's body: the in-order concatenation of the block's
    /// [`Event::Text`] events, byte-identical to what the render pipeline
    /// concatenates (INCLUDING the trailing newline pulldown-cmark yields). Front
    /// matter's holds its delimiter lines.
    pub text: String,
}

/// The visual style resolved for one highlight span: a foreground color plus the
/// three carried emphases (bold / italic / underline). No background color and no
/// other attributes are carried (locked decision 4).
#[derive(Clone, Copy, Debug)]
pub struct HighlightStyle {
    /// The foreground color as a packed `0xRRGGBB` integer (mirrors
    /// [`crate::render::Rgb::from_packed`]), or `None` for no explicit foreground.
    pub color: Option<u32>,
    /// Whether the span is bold.
    pub bold: bool,
    /// Whether the span is italic.
    pub italic: bool,
    /// Whether the span is underlined.
    pub underline: bool,
}

/// One highlighted run within a code block: a half-open `[start_col, end_col)`
/// BYTE-column range on a single 0-based `row` (relative to the block's
/// `text.split('\n')`), plus the [`HighlightStyle`] to apply.
///
/// Spans are single-line, non-overlapping, and sorted by `(row, start_col)` (the
/// Neovim-side helper guarantees this; [`render_body`] is
/// nonetheless defensive against malformed/overlapping input).
#[derive(Clone, Copy, Debug)]
pub struct HighlightSpan {
    /// The 0-based row within the block text (`text.split('\n')`).
    pub row: u32,
    /// The 0-based inclusive start BYTE column of the run.
    pub start_col: u32,
    /// The exclusive end BYTE column of the run (half-open `[start_col, end_col)`).
    pub end_col: u32,
    /// The style applied to the run.
    pub style: HighlightStyle,
}

/// All highlight spans for ONE code block (see [`HighlightSpan`]).
#[derive(Clone, Debug)]
pub struct BlockHighlight {
    /// The block's spans, single-line and (expected) non-overlapping.
    pub spans: Vec<HighlightSpan>,
}

/// The [`Options`] set used by every parse in this module (the Markdown feature
/// flags): tables, footnotes, strikethrough, task lists, explicit heading
/// attributes, and `$…$` math. Public so that a test that reads pulldown-cmark's
/// events parses as this module does.
#[must_use]
pub fn markdown_options() -> Options {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    // Honor explicit `{#custom-id}` heading attributes; the auto-slug pipeline
    // only assigns an id when the heading declares none.
    options.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    // Yield `Event::InlineMath` / `Event::DisplayMath` for `$…$` / `$$…$$`
    // LaTeX so `MathRenderer` can convert them to inline MathML.
    options.insert(Options::ENABLE_MATH);
    options
}

/// A document's front matter, as [`front_matter`] finds it.
struct FrontMatter {
    /// The language of its block: `yaml` for `---`, `toml` for `+++`.
    lang: &'static str,
    /// Its lines, the delimiters included, each ending in `\n` as a fenced block's text does.
    text: String,
    /// The byte offset just past its closing line, where the rest of the document begins.
    end: usize,
}

/// Finds the front matter of `source`: a first line, after an optional byte-order mark, of `---`
/// or `+++` with nothing after it but whitespace, through the first later line that closes it,
/// the same delimiter or, for `---`, `...`, with nothing after it but whitespace. `None` when the
/// first line opens none or no line closes it.
fn front_matter(source: &str) -> Option<FrontMatter> {
    let body = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut lines = body.split_inclusive('\n');
    let opening = lines.next()?;
    let (lang, closers): (&'static str, &[&str]) = match opening.trim_end() {
        "---" => ("yaml", &["---", "..."]),
        "+++" => ("toml", &["+++"]),
        _ => return None,
    };
    let mut len = opening.len();
    for line in lines {
        len += line.len();
        if closers.contains(&line.trim_end()) {
            let mut text = body[..len].replace("\r\n", "\n");
            if !text.ends_with('\n') {
                text.push('\n');
            }
            let end = source.len() - body.len() + len;
            return Some(FrontMatter { lang, text, end });
        }
    }
    None
}

/// The events of `source`'s parse under `options`, each with its byte range in `source`: its
/// front matter, when [`front_matter`] finds one, as a fenced block of its language over
/// `0..end`, then the events of the rest of the document, parsed on its own.
///
/// Every pass in this module reads the document through it, so each sees the same blocks.
fn document_events(
    source: &str,
    options: Options,
) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    let front = front_matter(source);
    let rest = front.as_ref().map_or(0, |front| front.end);
    let block = front.into_iter().flat_map(|front| {
        let range = 0..front.end;
        let lang = CodeBlockKind::Fenced(front.lang.into());
        [
            (Event::Start(Tag::CodeBlock(lang)), range.clone()),
            (Event::Text(front.text.into()), range.clone()),
            (Event::End(TagEnd::CodeBlock), range),
        ]
    });
    let parsed = Parser::new_ext(&source[rest..], options).into_offset_iter();
    block.chain(parsed.map(move |(event, range)| (event, range.start + rest..range.end + rest)))
}

/// Enumerates every code block in `source` in DOCUMENT ORDER: its front matter, when
/// it has one, then every fenced and indented block.
///
/// Runs a FRESH [`document_events`] pass with [`markdown_options`]. Each block's
/// `lang` is the lowercased first whitespace-token of a fenced info string
/// (`None` for an indented block or a bare fence), or front matter's `yaml` or
/// `toml`, and its `text` is the in-order concatenation of the block's
/// [`Event::Text`] bodies — byte-identical to what the render pipeline
/// concatenates, INCLUDING pulldown-cmark's trailing newline.
///
/// The i-th returned block ALIGNS with the i-th `Start(CodeBlock)` the internal
/// `CodeHighlighter` counts in [`render_body`], so a caller can key
/// per-block highlight data by index.
#[must_use]
pub fn code_blocks(source: &str) -> Vec<CodeBlockInfo> {
    let mut blocks = Vec::new();
    let mut current: Option<CodeBlockInfo> = None;

    for (event, _) in document_events(source, markdown_options()) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .map(str::to_lowercase)
                        .filter(|s| !s.is_empty()),
                    CodeBlockKind::Indented => None,
                };
                current = Some(CodeBlockInfo {
                    lang,
                    text: String::new(),
                });
            }
            Event::Text(t) => {
                if let Some(block) = current.as_mut() {
                    block.text.push_str(&t);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(block) = current.take() {
                    blocks.push(block);
                }
            }
            _ => {}
        }
    }

    blocks
}

/// One unit of a Markdown source: the smallest piece of the document that an edit-in-place pane
/// turns raw as a whole. [`unit_table`] lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Unit {
    /// The unit's first source line, 1-based.
    pub first_line: u32,
    /// The unit's last source line, 1-based and inclusive.
    pub last_line: u32,
}

/// The unit table of `source`: each [`Unit`]'s first and last source line, in document order.
///
/// A unit is a leaf block: a paragraph, a heading, a code block, a raw-markup block
/// (pulldown-cmark's `HtmlBlock`), a thematic break, a table, a list item's own text without its
/// nested lists, or an empty list item. Lists, list items, block quotes and footnote definitions
/// are containers and never units: the walk descends through them to the leaf. It never descends
/// into a table, which is one unit wherever it sits.
///
/// A list item is an empty item only when it has no child block at all; an item that holds
/// nothing but a container, as the outer item of `- - a` does, is no unit, and its line belongs
/// to the leaf inside. pulldown-cmark emits a tight item's text with no paragraph around it, and
/// each run of that text between the item's child blocks is a leaf.
///
/// The table is a partition: it covers every line of the source once, in order, with no gap, and
/// each unit is a range of whole lines. A unit owns the lines after its leaf up to the next unit,
/// both blank lines and lines that belong to no leaf, such as a link reference definition, and
/// the first unit also owns the lines before its leaf. A source with no leaf, such as an empty
/// one or one of blank lines only, is one unit that covers every line. A leaf that starts on a
/// line of the leaf before it joins that leaf's unit: a bare carriage return, which
/// pulldown-cmark reads as a line ending and Neovim does not, can put two leaves on one line.
///
/// Lines are counted as Neovim counts a file's: a final newline ends the last line and starts
/// no new one, and an empty source has one line. A caller that joins a buffer's lines with
/// newlines therefore ends the last line with one too, or a buffer whose last line is empty
/// counts one line short.
///
/// It parses `source` once with [`markdown_options`], as every parse in this module does, and
/// never panics.
#[must_use]
pub fn unit_table(source: &str) -> Vec<Unit> {
    unit_walk(source).units
}

impl Unit {
    /// The unit as its tags name it, `F-L K`, with `K` the process's [`unit_key`]
    /// (specs/preview.md#unit-tags).
    fn tag_name(&self) -> String {
        format!("{}-{} {}", self.first_line, self.last_line, unit_key())
    }
}

/// The key every unit tag of a body this process renders carries, which the body's first node
/// declares: 16 lowercase hexadecimal digits drawn at random once per process, so that a
/// document's author cannot know it (specs/preview.md#the-key).
#[must_use]
pub fn unit_key() -> &'static str {
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| format!("{:016x}", RandomState::new().hash_one(0_u8)))
}

/// The span that opens every body and declares [`unit_key`]. The `wbr` in it sets the HTML
/// parser's frameset-ok flag to "not ok", so a `<frameset>` in the document's markup cannot take
/// the body's place when the body is parsed with no `<body>` tag before it
/// (specs/preview.md#the-key).
fn key_span() -> String {
    format!(
        "<span class=\"wolf-src\" data-wolf-key=\"{}\"><wbr /></span>",
        unit_key()
    )
}

/// A source's unit table with the unit of each of its leaves: [`unit_walk`]'s one parse, from
/// which [`unit_table`] returns the table and [`render_body`] tags the page.
struct UnitWalk {
    /// The unit table, as [`unit_table`] gives it.
    units: Vec<Unit>,
    /// Each leaf's kind and the index of its unit in `units`, in document order. Leaves that
    /// share a line share a unit.
    leaves: Vec<(LeafKind, usize)>,
    /// For each list item, in document order, whether it is an empty-item leaf.
    empty_items: Vec<bool>,
}

impl UnitWalk {
    /// The `F-L` name of the unit of each leaf of `kind`, in document order.
    fn names(&self, kind: LeafKind) -> VecDeque<String> {
        self.leaves
            .iter()
            .filter(|(leaf, _)| *leaf == kind)
            .filter_map(|(_, unit)| self.units.get(*unit).map(Unit::tag_name))
            .collect()
    }
}

/// Walks `source` once with [`LeafWalk`] and folds its leaves into the unit table.
fn unit_walk(source: &str) -> UnitWalk {
    let lines = SourceLines::new(source);
    let mut walk = LeafWalk::default();
    let mut starts = UnitStarts::default();
    let mut leaves = Vec::new();
    let mut empty_items = Vec::new();

    for (event, range) in document_events(source, markdown_options()) {
        if matches!(event, Event::Start(Tag::Item)) {
            empty_items.push(false);
        }
        match walk.step(&event, &range) {
            WalkStep::Leaf(kind, leaf) => {
                starts.record(lines.of(&leaf));
                leaves.push((kind, starts.lines.len().saturating_sub(1)));
                if kind == LeafKind::EmptyItem {
                    if let Some(empty) = empty_items.last_mut() {
                        *empty = true;
                    }
                }
            }
            WalkStep::Extend(inline) => starts.extend(lines.of(&inline).1),
            WalkStep::Other => {}
        }
    }

    let Some((_, later)) = starts.lines.split_first() else {
        return UnitWalk {
            units: vec![Unit {
                first_line: 1,
                last_line: lines.count,
            }],
            leaves,
            empty_items,
        };
    };
    let mut units = Vec::with_capacity(starts.lines.len());
    let mut first_line = 1;
    for &next in later {
        units.push(Unit {
            first_line,
            last_line: next - 1,
        });
        first_line = next;
    }
    units.push(Unit {
        first_line,
        last_line: lines.count,
    });
    UnitWalk {
        units,
        leaves,
        empty_items,
    }
}

/// What a leaf is, which decides how [`render_body`] tags it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LeafKind {
    Paragraph,
    Heading,
    CodeBlock,
    /// A raw-markup block, pulldown-cmark's `HtmlBlock`.
    HtmlBlock,
    Table,
    /// A thematic break.
    Rule,
    /// A run of a list item's own inline content between its child blocks.
    Run,
    /// A list item with no child block.
    EmptyItem,
    /// A leaf only an option [`markdown_options`] leaves off yields, which nothing tags.
    Untagged,
}

/// What one event is to [`LeafWalk`].
enum WalkStep {
    /// A leaf of this kind starts at the event and covers this range.
    Leaf(LeafKind, Range<usize>),
    /// The event is inline content that extends the open run to this range.
    Extend(Range<usize>),
    /// Anything else: a container's tag, or an event inside a leaf.
    Other,
}

/// The one classification of a source's events into leaves, which [`unit_walk`] folds into the
/// table and [`UnitBounds`] steps through again as it tags, so the two cannot disagree.
#[derive(Default)]
struct LeafWalk {
    /// The depth of tags inside the leaf block being passed over, 0 outside one.
    skip: usize,
    /// Whether the last event was inline content of a list item's own text.
    in_run: bool,
    /// The range of the item whose `Start` was the last event, until the next event shows whether
    /// the item is empty.
    pending_item: Option<Range<usize>>,
}

impl LeafWalk {
    /// Classifies `event`, which covers `range`, the next event of the stream.
    fn step(&mut self, event: &Event<'_>, range: &Range<usize>) -> WalkStep {
        if self.skip > 0 {
            match event {
                Event::Start(_) => self.skip += 1,
                Event::End(_) => self.skip -= 1,
                _ => {}
            }
            return WalkStep::Other;
        }
        if let Some(item) = self.pending_item.take() {
            if matches!(event, Event::End(TagEnd::Item)) {
                return WalkStep::Leaf(LeafKind::EmptyItem, item);
            }
        }
        let kind = match event {
            Event::Start(tag) => tag_kind(tag),
            Event::End(tag) => tag_end_kind(*tag),
            Event::Rule => BlockKind::Leaf,
            Event::Text(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::SoftBreak
            | Event::HardBreak
            | Event::TaskListMarker(_) => BlockKind::Inline,
        };
        match kind {
            BlockKind::Leaf => {
                self.in_run = false;
                if matches!(event, Event::Start(_)) {
                    self.skip = 1;
                }
                WalkStep::Leaf(leaf_kind(event), range.clone())
            }
            BlockKind::Container => {
                self.in_run = false;
                if matches!(event, Event::Start(Tag::Item)) {
                    self.pending_item = Some(range.clone());
                }
                WalkStep::Other
            }
            BlockKind::Inline if self.in_run => WalkStep::Extend(range.clone()),
            BlockKind::Inline => {
                self.in_run = true;
                WalkStep::Leaf(LeafKind::Run, range.clone())
            }
        }
    }
}

/// The [`LeafKind`] of an event [`LeafWalk`] reads as a leaf block.
fn leaf_kind(event: &Event<'_>) -> LeafKind {
    match event {
        Event::Start(Tag::Paragraph) => LeafKind::Paragraph,
        Event::Start(Tag::Heading { .. }) => LeafKind::Heading,
        Event::Start(Tag::CodeBlock(_)) => LeafKind::CodeBlock,
        Event::Start(Tag::HtmlBlock) => LeafKind::HtmlBlock,
        Event::Start(Tag::Table(_)) => LeafKind::Table,
        Event::Rule => LeafKind::Rule,
        _ => LeafKind::Untagged,
    }
}

/// How [`LeafWalk`] treats a tag: as a leaf block, a container it descends through, or inline
/// content.
#[derive(Clone, Copy)]
enum BlockKind {
    Leaf,
    Container,
    Inline,
}

/// The [`BlockKind`] of a `Start` event's tag. `TableHead`, `TableRow` and `TableCell` are reached
/// only inside a table, and `MetadataBlock` and the definition-list tags are not enabled.
fn tag_kind(tag: &Tag<'_>) -> BlockKind {
    // No wildcard arm: a tag that a pulldown-cmark upgrade adds is classified here or fails to build.
    match tag {
        Tag::Paragraph
        | Tag::Heading { .. }
        | Tag::CodeBlock(_)
        | Tag::HtmlBlock
        | Tag::Table(_)
        | Tag::TableHead
        | Tag::TableRow
        | Tag::TableCell
        | Tag::MetadataBlock(_)
        | Tag::DefinitionListTitle
        | Tag::DefinitionListDefinition => BlockKind::Leaf,
        Tag::BlockQuote(_)
        | Tag::List(_)
        | Tag::Item
        | Tag::FootnoteDefinition(_)
        | Tag::DefinitionList => BlockKind::Container,
        Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. } => {
            BlockKind::Inline
        }
    }
}

/// The [`BlockKind`] of an `End` event's tag, as [`tag_kind`] gives it for the `Start`.
fn tag_end_kind(tag: TagEnd) -> BlockKind {
    // No wildcard arm: a tag that a pulldown-cmark upgrade adds is classified here or fails to build.
    match tag {
        TagEnd::Paragraph
        | TagEnd::Heading(_)
        | TagEnd::CodeBlock
        | TagEnd::HtmlBlock
        | TagEnd::Table
        | TagEnd::TableHead
        | TagEnd::TableRow
        | TagEnd::TableCell
        | TagEnd::MetadataBlock(_)
        | TagEnd::DefinitionListTitle
        | TagEnd::DefinitionListDefinition => BlockKind::Leaf,
        TagEnd::BlockQuote(_)
        | TagEnd::List(_)
        | TagEnd::Item
        | TagEnd::FootnoteDefinition
        | TagEnd::DefinitionList => BlockKind::Container,
        TagEnd::Emphasis
        | TagEnd::Strong
        | TagEnd::Strikethrough
        | TagEnd::Link
        | TagEnd::Image => BlockKind::Inline,
    }
}

/// The fold of [`unit_table`]'s leaves into the first lines of its units.
#[derive(Default)]
struct UnitStarts {
    /// The first line of each unit, strictly increasing.
    lines: Vec<u32>,
    /// The furthest last line of any leaf so far, 0 before the first.
    covered: u32,
}

impl UnitStarts {
    /// Records a leaf over lines `first..=last`, which starts a unit unless it starts on a line
    /// an earlier leaf covers.
    fn record(&mut self, (first, last): (u32, u32)) {
        if first > self.covered {
            self.lines.push(first);
        }
        self.covered = self.covered.max(last).max(first);
    }

    /// Extends the leaf being recorded to `last`.
    fn extend(&mut self, last: u32) {
        self.covered = self.covered.max(last);
    }
}

/// A source's line arithmetic for [`unit_table`], counting lines as Neovim does.
struct SourceLines<'a> {
    bytes: &'a [u8],
    /// The byte offset of each `'\n'`, in order.
    newlines: Vec<usize>,
    /// The number of lines: those a `'\n'` ends, and one more when the source does not end in one.
    count: u32,
}

impl<'a> SourceLines<'a> {
    fn new(source: &'a str) -> Self {
        let bytes = source.as_bytes();
        let newlines: Vec<usize> = bytes
            .iter()
            .enumerate()
            .filter_map(|(offset, &byte)| (byte == b'\n').then_some(offset))
            .collect();
        let count = newlines.len() + usize::from(bytes.last() != Some(&b'\n'));
        Self {
            bytes,
            newlines,
            count: u32::try_from(count).unwrap_or(u32::MAX),
        }
    }

    /// The 1-based line of byte `offset`, clamped to the source's lines.
    fn line(&self, offset: usize) -> u32 {
        let before = self.newlines.partition_point(|&newline| newline < offset);
        u32::try_from(before + 1)
            .unwrap_or(u32::MAX)
            .min(self.count)
    }

    /// The first and last lines of `range`.
    fn of(&self, range: &Range<usize>) -> (u32, u32) {
        let end = range.end.min(self.bytes.len());
        let start = range.start.min(end);
        let text = self.bytes.get(start..end).unwrap_or_default();
        // A leaf's lines are those of its first and last bytes that are not whitespace: pulldown-cmark
        // starts a tab-indented item's range at the newline before it.
        let solid = |byte: &u8| !byte.is_ascii_whitespace();
        match (text.iter().position(solid), text.iter().rposition(solid)) {
            (Some(first), Some(last)) => (self.line(start + first), self.line(start + last)),
            _ => (self.line(start), self.line(start)),
        }
    }
}

/// Renders `source` Markdown to a complete, themed HTML page with the per-line /
/// per-100-column position markers embedded: [`preview_page`] of [`render_body`] with
/// no root style.
#[must_use]
pub fn render_html(source: &str, theme: PreviewTheme) -> String {
    render_html_with_highlights(source, theme, &[])
}

/// Renders `source` Markdown like [`render_html`], but with per-code-block treesitter
/// highlight data applied, as [`render_body`] applies it.
#[must_use]
pub fn render_html_with_highlights(
    source: &str,
    theme: PreviewTheme,
    code_highlights: &[Option<BlockHighlight>],
) -> String {
    preview_page(theme, &render_body(source, code_highlights), "")
}

/// Renders `source` Markdown to the inner HTML of a preview page's `<body>`, with the
/// position markers and the unit tags embedded and none of the page around it: no doctype,
/// head or body tag. See the module docs for the marker scheme and its DOM placement, and
/// for the unit tags, which name the units of [`unit_table`]`(source)`.
///
/// `code_highlights[i]` (indexed by DOCUMENT ORDER, aligned with [`code_blocks`])
/// carries the spans for the i-th code block: `Some(block)` rewrites that block's
/// interior text into inline-styled `<span>`s (see [`build_highlighted_html`]), while
/// `None` — or an index past the end of the slice — leaves it PLAIN (`<pre><code>`).
/// Passing `&[]` makes every block plain.
///
/// The render pipeline is `document_events → HeadingIdAssigner → MathRenderer → Projector →
/// CodeHighlighter → UnitBounds → PartWriter → MarkerInjector → ParagraphClasser →
/// UnitAttributes → FootnoteWriter → html::write_html_fmt` into a [`parts::PartSink`]:
/// `CodeHighlighter` runs BEFORE `MarkerInjector` so the injector still sees the
/// real block-level `Start(CodeBlock)` (its flush trigger). The highlighter passes
/// `Start`/`End` through untouched and swaps only interior `Text` for an
/// `Event::InlineHtml` of the highlighted markup, so the `<pre><code
/// class="language-xxx">` wrapper is unaffected and no marker ever lands inside
/// `<pre>`. `UnitBounds` adds the unit spans and comments before the injector, whose markers
/// would otherwise read as a run's inline content. [`parts::PartWriter`] writes the parts' tags
/// after `UnitBounds`, whose leaf walk would read them as a run, and before `MarkerInjector`, so
/// the markers it flushes at a block's `Start` follow the tag of the block's part.
/// `ParagraphClasser`, `UnitAttributes` and `FootnoteWriter` come last because they turn block
/// `Start`s into raw HTML, and `MarkerInjector` must still see each `Start` to flush and defer
/// markers at it. `Projector` records the projection after `MathRenderer`, so it sees math as
/// the markup the page shows, and before `CodeHighlighter`, which would hide a block's text in
/// markup.
///
/// A caller renders text whose final newline ends its last line, as [`unit_table`] counts
/// lines, so that the tags name the lines of the buffer the text holds.
///
/// The body opens with a `.wolf-src` span that declares [`unit_key`], which every unit tag in
/// it carries (specs/preview.md#the-key), and everything after it stands in the
/// body's parts ([`parts`]).
#[must_use]
pub fn render_body(source: &str, code_highlights: &[Option<BlockHighlight>]) -> String {
    render_body_with_projection(source, code_highlights).body
}

/// A body [`render_body_with_raw`] renders, with the unit table its tags name, its projection, its
/// parts table, its preview text and its raw-markup blocks.
#[derive(Clone, Debug)]
pub struct RenderedBody {
    /// The body, as [`render_body`] renders it.
    pub body: String,
    /// [`unit_table`] of the source.
    pub units: Vec<Unit>,
    /// The map from ranges of the source to the rendered text of the body's units.
    pub projection: projection::Projection,
    /// Where each of the body's parts starts.
    pub parts: parts::PartTable,
    /// The preview's text and its map to the body's page (specs/preview-navigation.md#the-text).
    pub text: preview_text::PreviewText,
    /// Each raw-markup block of the body, in document order.
    pub raw: Vec<raw_text::RawBlock>,
}

/// [`render_body`]'s body of `source` with [`unit_table`]`(source)`, the units its tags name,
/// its [`projection::Projection`], its [`parts::PartTable`] and its
/// [`preview_text::PreviewText`], from one walk of the source and the render's own events. It
/// renders no raw-markup block's text: [`render_body_with_raw`] with no text held.
#[must_use]
pub fn render_body_with_projection(
    source: &str,
    code_highlights: &[Option<BlockHighlight>],
) -> RenderedBody {
    render_body_with_raw(source, code_highlights, &raw_text::RawTexts::default())
}

/// [`render_body_with_projection`]'s render of `source` with `raw`, the text core holds for
/// raw-markup blocks by their source bytes: each such block's text is the text of its nodes,
/// which the projection lines up with the block's source by content
/// (specs/raw-markup-text.md#lining-up) and the preview text gives the lines its page shows
/// (specs/raw-markup-text.md#a-previews-lines). The projection's
/// [`pending`](projection::Projection::pending) lists the blocks with no text held, but a block
/// of HTML comments and white space alone. The body's HTML is the same whatever `raw` holds.
#[must_use]
pub fn render_body_with_raw(
    source: &str,
    code_highlights: &[Option<BlockHighlight>],
    raw: &raw_text::RawTexts,
) -> RenderedBody {
    let walk = unit_walk(source);
    let markers = desired_markers(source);
    let mut builder = projection::Builder::new(source, walk.units.len());
    let mut text = preview_text::Builder::new(walk.units.len());
    let mut blocks = Vec::new();

    let options = markdown_options();

    let slugs = heading_slugs(source, options);
    let offset_iter = document_events(source, options);
    let with_ids = HeadingIdAssigner::new(offset_iter, slugs);
    // Before MarkerInjector: math becomes `InlineHtml`, which `is_block_start` never matches, so
    // no marker is injected inside a math element.
    let with_math = MathRenderer::new(with_ids);
    // After MathRenderer and before CodeHighlighter: see `render_body`'s pipeline.
    let builders = Builders {
        projection: &mut builder,
        text: &mut text,
        raw,
        blocks: &mut blocks,
    };
    let projected = Projector::new(with_math, source, &walk, builders);
    // Before MarkerInjector, which still sees the real `Start(CodeBlock)` it flushes on: the
    // highlighter swaps only interior `Text`.
    let with_code = CodeHighlighter::new(projected, code_highlights);
    // Before MarkerInjector, whose markers would otherwise read as a run's inline content.
    let bounded = UnitBounds::new(with_code, &walk);
    let cuts = parts::cuts(source, options, &walk);
    // Before MarkerInjector, which flushes a block's markers at its `Start`, after the part's tag.
    let parted = parts::PartWriter::new(bounded, &cuts);
    let injector = MarkerInjector::new(parted, markers, source);
    let (neighbours, notes) = paragraph_neighbours(source, options);
    // After MarkerInjector, which flushes and defers markers at the real `Start(Paragraph)`.
    let classed = ParagraphClasser::new(injector, neighbours, walk.names(LeafKind::Paragraph));
    let tagged = UnitAttributes::new(classed, &walk);
    // After MarkerInjector too, which flushes and defers markers at `Start(FootnoteDefinition)`.
    let noted = FootnoteWriter::new(tagged, notes);

    let mut body = key_span();
    let mut sink = parts::PartSink::new(&mut body);
    // A `String` takes every write, so the render cannot fail.
    let _ = html::write_html_fmt(&mut sink, noted);
    let parts = sink.table();
    body.push_str(cuts.closing());
    let mut pending: Vec<u32> = blocks
        .iter()
        .filter(|block| !block.comment_only && !block.texted)
        .map(|block| u32::try_from(block.unit).unwrap_or(u32::MAX))
        .collect();
    pending.dedup();
    RenderedBody {
        body,
        units: walk.units,
        projection: builder.finish(pending),
        parts,
        text: text.finish(),
        raw: blocks,
    }
}

/// The `<head>…</head>` element of every preview page of `theme`, built once per theme per
/// process.
///
/// It is
/// `<head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="{PREVIEW_CSP}"><!--\n{FONT_LICENSE_NOTICES}\n--><style>{faces}{MATH_FONT_FACE}{BASE_CSS}{MATH_CSS}{theme_css}</style></head>`,
/// where `faces` are the `@font-face` rules of the families the theme sets. The comment carries
/// [`crate::licenses::FONT_LICENSE_NOTICES`], which is how the bundled fonts' attribution reaches
/// a reader of the preview. Every page of a theme shares this one string, so a front-end may
/// swap a pushed body into a page it loaded earlier in that theme.
#[must_use]
pub fn preview_head(theme: PreviewTheme) -> &'static str {
    static TRADITIONAL_HEAD: OnceLock<String> = OnceLock::new();
    static MODERN_HEAD: OnceLock<String> = OnceLock::new();
    static MANUSCRIPT_HEAD: OnceLock<String> = OnceLock::new();
    let head = match theme {
        PreviewTheme::Traditional => &TRADITIONAL_HEAD,
        PreviewTheme::Modern => &MODERN_HEAD,
        PreviewTheme::Manuscript => &MANUSCRIPT_HEAD,
    };
    head.get_or_init(|| build_head(theme)).as_str()
}

/// Builds [`preview_head`]'s string for `theme`.
fn build_head(theme: PreviewTheme) -> String {
    // Notices go in the head, never the body: see notes/wolf-core/preview.md#notices-in-the-head
    // The leading `\n` stops a notice starting with `>` or `->` from closing the `<!--` at once.
    format!(
        "<head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{PREVIEW_CSP}\">\
         <!--\n{licenses}\n-->\
         <style>{faces}{MATH_FONT_FACE}{BASE_CSS}{MATH_CSS}{theme}</style>\
         </head>",
        licenses = crate::licenses::FONT_LICENSE_NOTICES,
        faces = text_faces(theme).concat(),
        theme = theme_css(theme),
    )
}

/// The preview page of `theme` around `body`, a [`render_body`] output:
/// `<!doctype html><html style="{root_style}">{preview_head}<body class="wolf-markdown">{body}</body></html>`.
///
/// `root_style` is the front-end's style for the page's root: its content width, and the
/// page's colours as the custom properties [`preview_colour_properties`] writes, which the
/// theme reads (see [`PreviewTheme`]). It goes on the `<html>` tag alone with `&` and `"`
/// escaped; an empty one adds no attribute. Everything from the head on is the same for
/// every style.
#[must_use]
pub fn preview_page(theme: PreviewTheme, body: &str, root_style: &str) -> String {
    let root = if root_style.is_empty() {
        String::new()
    } else {
        let escaped = root_style.replace('&', "&amp;").replace('"', "&quot;");
        format!(" style=\"{escaped}\"")
    };
    format!(
        "<!doctype html><html{root}>{head}<body class=\"wolf-markdown\">{body}</body></html>",
        head = preview_head(theme),
    )
}

/// The custom properties of a preview page's root style that carry `colours`, as
/// `specs/markdown-stylesheet.md#colours` names them: `name:value` declarations joined by `;`,
/// with no spaces and no trailing `;`, each colour written `#rrggbb` in lowercase. The link's
/// weight and style are declared only for a bold or an italic link, so that any other keeps the
/// theme's own.
#[must_use]
pub fn preview_colour_properties(colours: &PreviewColours) -> String {
    let hex = |Rgb { r, g, b }: Rgb| format!("#{r:02x}{g:02x}{b:02x}");
    let [h1, h2, h3, h4, h5, h6] = colours.headings.map(hex);
    let link = &colours.link;
    let background = link
        .background
        .map_or_else(|| "transparent".to_string(), hex);
    let underline_colour = hex(link.underline_colour);
    let line = if link.strikethrough {
        "underline line-through"
    } else {
        "underline"
    };
    let style = match link.underline {
        UnderlineStyle::Solid => "solid",
        UnderlineStyle::Wavy => "wavy",
        UnderlineStyle::Double => "double",
        UnderlineStyle::Dotted => "dotted",
        UnderlineStyle::Dashed => "dashed",
    };
    let scheme = if colours.dark { "dark" } else { "light" };
    let mut properties = vec![
        format!("--wolf-normal-fg:{}", hex(colours.text)),
        format!("--wolf-normal-bg:{}", hex(colours.background)),
        format!("--wolf-h1:{h1}"),
        format!("--wolf-h2:{h2}"),
        format!("--wolf-h3:{h3}"),
        format!("--wolf-h4:{h4}"),
        format!("--wolf-h5:{h5}"),
        format!("--wolf-h6:{h6}"),
        format!("--wolf-link:{}", hex(link.text)),
        format!("--wolf-link-bg:{background}"),
    ];
    if link.bold {
        properties.push("--wolf-link-font-weight:bold".to_string());
    }
    if link.italic {
        properties.push("--wolf-link-font-style:italic".to_string());
    }
    properties.extend([
        format!("--wolf-link-decoration-line:{line}"),
        format!("--wolf-link-decoration-style:{style}"),
        format!("--wolf-link-decoration-color:{underline_colour}"),
        format!("--wolf-code-fg:{}", hex(colours.code_text)),
        format!("--wolf-code-bg:{}", hex(colours.code_background)),
        format!("--wolf-pre-bg:{}", hex(colours.block_background)),
        format!("--wolf-quote:{}", hex(colours.quote)),
        format!("--wolf-rule:{}", hex(colours.rule)),
        format!("--wolf-th-bg:{}", hex(colours.header_background)),
        format!("--wolf-search-fg:{}", hex(colours.search_text)),
        format!("--wolf-search-bg:{}", hex(colours.search_background)),
        format!("--wolf-cur-search-fg:{}", hex(colours.current_text)),
        format!("--wolf-cur-search-bg:{}", hex(colours.current_background)),
        format!("--wolf-color-scheme:{scheme}"),
    ]);
    properties.join(";")
}

/// The custom properties of a preview page's root style that carry the editor's cells to a page
/// in `theme`, as `specs/markdown-stylesheet.md#manuscript` names them: `font_size` and
/// `cell_height`, in px, as [`dom_metrics::EDITOR_FONT_SIZE`] and
/// [`dom_metrics::EDITOR_CELL_HEIGHT`], joined by `;` with no trailing `;`. Empty for a theme
/// that reads neither, and for a size that is not finite and positive, which leaves the page on
/// its theme's defaults.
#[must_use]
pub fn editor_cell_properties(theme: PreviewTheme, font_size: f64, cell_height: f64) -> String {
    let usable = |v: f64| v.is_finite() && v > 0.0;
    let size = dom_metrics::EDITOR_FONT_SIZE;
    let height = dom_metrics::EDITOR_CELL_HEIGHT;
    match theme {
        PreviewTheme::Manuscript if usable(font_size) && usable(cell_height) => {
            format!("{size}:{font_size}px;{height}:{cell_height}px")
        }
        PreviewTheme::Traditional | PreviewTheme::Modern | PreviewTheme::Manuscript => {
            String::new()
        }
    }
}

/// The invisible marker span for hard line `line` (1-based) and 0-based CHARACTER
/// column `col`, exactly as the scheme (and the deferred JS) expect:
/// `<span class="wolf-src" id="wl-{line}-{col}" data-line="{line}" data-col="{col}"></span>`.
/// Double-quoted `id`, with a real `</span>` close (NOT self-closing).
fn marker_span(line: u32, col: u32) -> String {
    format!(
        "<span class=\"wolf-src\" id=\"wl-{line}-{col}\" data-line=\"{line}\" data-col=\"{col}\"></span>"
    )
}

/// Computes the sorted (ascending byte offset) desired markers for `source`.
///
/// Each entry is `(byte_offset, line, col)`: `line` is the 1-based hard line,
/// `col` is the 0-based CHARACTER column, and `byte_offset` is that position's byte
/// offset into `source` (the line's start byte plus the byte length of the first
/// `col` characters of that line). Emits `(L, 0)` for every hard line, plus
/// `(L, k*MARKER_COLUMN_STRIDE)` for each `k*MARKER_COLUMN_STRIDE` strictly less
/// than the line's character length.
///
/// Hard lines are `source.split('\n')`, so a source whose final newline ends its last line,
/// as core's render of a buffer is, gets a marker for an empty line after it, which no cursor
/// reaches.
fn desired_markers(source: &str) -> Vec<(usize, u32, u32)> {
    let mut markers = Vec::new();
    let mut line_start = 0usize;
    for (idx, line) in source.split('\n').enumerate() {
        let line_no = (idx as u32) + 1;
        // Column-zero marker for every hard line.
        markers.push((line_start, line_no, 0));

        // One walk of the line finds every stride marker's byte offset: a walk from the line start
        // for each marker makes a long line, such as an inline base64 image, quadratic.
        let stride_chars = line.char_indices().enumerate().skip(MARKER_COLUMN_STRIDE);
        for (col, (byte_in_line, _)) in stride_chars.step_by(MARKER_COLUMN_STRIDE) {
            markers.push((line_start + byte_in_line, line_no, col as u32));
        }

        // Advance past this line and its trailing '\n'. The extra +1 for the final
        // line (which has no '\n') is harmless: no later line references it.
        line_start += line.len() + 1;
    }
    markers
}

/// Converts accumulated heading text into a GitHub-style, Unicode-preserving URL
/// slug, deduplicating against the shared `seen` map so ids are unique in document
/// order. This is the source-of-truth implementation of the heading-id slug rule.
///
/// Algorithm (EXACT):
/// 1. Lowercase the whole string via [`str::to_lowercase`] (full Unicode — so
///    `"Café Ω"` lowercases to `"café ω"`, not just ASCII).
/// 2. Walk char-by-char with NO hyphen collapsing:
///    - [`char::is_alphanumeric`] (Unicode-aware) → push the char,
///    - `'-'` → push `'-'` (an existing hyphen is preserved verbatim),
///    - [`char::is_whitespace`] → push `'-'`,
///    - anything else (punctuation/symbols) → drop it.
///
///    Because whitespace maps 1:1 to a hyphen and nothing is collapsed,
///    `"C++ & Rust"` → `"c--rust"` and `"foo  bar"` → `"foo--bar"`.
/// 3. If the result is empty after stripping, fall back to the base `"section"`.
/// 4. Deduplicate against `seen` (a shared `base -> count` map, threaded across
///    every heading in document order): if `base` is unseen, use `base` and record
///    count `1`; otherwise the id is `"{base}-{n}"` where `n` is the current count,
///    and the count is incremented. Explicit `{#custom}` ids (see [`heading_slugs`])
///    are also registered in the same map, so a later auto-slug that would collide
///    with an explicit id suffixes around it. The rare literal `"{base}-{n}"`
///    heading-text collision (e.g. an actual `"foo-1"` heading clashing with the
///    dedup of a second `"foo"`) is documented and accepted.
fn slugify(text: &str, seen: &mut HashMap<String, u32>) -> String {
    let lowered = text.to_lowercase();
    let mut base = String::with_capacity(lowered.len());
    for c in lowered.chars() {
        if c.is_alphanumeric() {
            base.push(c);
        } else if c == '-' || c.is_whitespace() {
            // An existing hyphen is preserved verbatim; whitespace maps to '-'.
            base.push('-');
        }
        // else: drop punctuation/symbols.
    }
    if base.is_empty() {
        base = "section".to_string();
    }

    dedup(base, seen)
}

/// Deduplicates `base` against the shared `seen` map (`slugify` step 4): an unseen
/// `base` is used as-is (count → 1); a seen `base` becomes `"{base}-{n}"` for the
/// current count `n` (count → n+1). Shared by [`slugify`] and the explicit-id
/// registration in [`heading_slugs`].
fn dedup(base: String, seen: &mut HashMap<String, u32>) -> String {
    match seen.get(&base).copied() {
        None => {
            seen.insert(base.clone(), 1);
            base
        }
        Some(n) => {
            seen.insert(base.clone(), n + 1);
            format!("{base}-{n}")
        }
    }
}

/// Computes, in document order, the auto-slug id for every heading in `source`.
///
/// One entry per heading: `Some(slug)` when the heading declares no explicit id
/// (an auto-slug must be assigned), or `None` when the heading already carries an
/// explicit `{#custom}` id (nothing to assign — but the explicit id is still
/// REGISTERED in the shared `seen` map so later auto-slugs suffix around it).
///
/// This runs a FRESH [`document_events`] parse of `source` (the extra pre-pass is
/// accepted because renders are debounced). The accumulated heading text for
/// auto-slugs is the in-order concatenation of every [`Event::Text`] and
/// [`Event::Code`] between the heading's `Start` and `End`.
fn heading_slugs(source: &str, options: Options) -> Vec<Option<String>> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    let mut slugs: Vec<Option<String>> = Vec::new();
    let mut in_heading = false;
    let mut explicit = false;
    let mut acc = String::new();

    for (event, _) in document_events(source, options) {
        match event {
            Event::Start(Tag::Heading { id, .. }) => {
                in_heading = true;
                acc.clear();
                if let Some(id) = id {
                    // Explicit id: register it (verbatim) so later auto-slugs
                    // dedup around it, and mark this heading as needing no slug.
                    explicit = true;
                    let _ = dedup(id.to_string(), &mut seen);
                } else {
                    explicit = false;
                }
            }
            Event::End(TagEnd::Heading(_)) if in_heading => {
                if explicit {
                    slugs.push(None);
                } else {
                    slugs.push(Some(slugify(&acc, &mut seen)));
                }
                in_heading = false;
            }
            Event::Text(t) | Event::Code(t) if in_heading && !explicit => {
                acc.push_str(&t);
            }
            _ => {}
        }
    }

    slugs
}

/// An iterator adapter over [`document_events`]' events that rewrites each
/// heading `Start` tag with no explicit id to carry its auto-slug id from
/// [`heading_slugs`] (computed in the same document order).
///
/// `next_heading` advances on EVERY heading `Start` (both explicit-id and
/// auto-id headings), so it stays aligned with the one-entry-per-heading `slugs`
/// vector. A heading that already carries an explicit id (its slot is `None`) is
/// passed through untouched. All non-heading events pass through with their source
/// range intact, so [`MarkerInjector`] downstream still sees `(Event, Range)`.
struct HeadingIdAssigner<I> {
    inner: I,
    /// Per-heading auto-slug (document order); see [`heading_slugs`].
    slugs: Vec<Option<String>>,
    /// Index of the next heading `Start` to be seen.
    next_heading: usize,
}

impl<'a, I> HeadingIdAssigner<I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    fn new(inner: I, slugs: Vec<Option<String>>) -> Self {
        Self {
            inner,
            slugs,
            next_heading: 0,
        }
    }
}

impl<'a, I> Iterator for HeadingIdAssigner<I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    type Item = (Event<'a>, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        let (event, range) = self.inner.next()?;
        if let Event::Start(Tag::Heading {
            level,
            id: None,
            classes,
            attrs,
        }) = event
        {
            let slug = self.slugs.get(self.next_heading).cloned().flatten();
            self.next_heading += 1;
            let rebuilt = Event::Start(Tag::Heading {
                level,
                id: slug.map(Into::into),
                classes,
                attrs,
            });
            return Some((rebuilt, range));
        }
        if matches!(event, Event::Start(Tag::Heading { .. })) {
            // Explicit-id heading: still advance to keep alignment with `slugs`.
            self.next_heading += 1;
        }
        Some((event, range))
    }
}

/// What a paragraph is to the scene breaks of `specs/markdown-stylesheet.md`, as
/// [`paragraph_kind`] reads it from the paragraph's own content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ParagraphKind {
    /// A regular paragraph that ends no scene.
    #[default]
    Plain,
    /// A regular paragraph whose content ends in two or more line breaks.
    SceneEnd,
    /// A paragraph whose whole text is a scene marker, as [`is_scene_marker`] decides.
    SceneMarker,
}

/// Whether `text`, trimmed of whitespace, is a scene marker: the dinkus `***` or `* * *`, or one
/// character that [`is_scene_mark`] accepts.
fn is_scene_marker(text: &str) -> bool {
    let text = text.trim();
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(only), None) => is_scene_mark(only),
        _ => text == "***" || text == "* * *",
    }
}

/// Whether `c` alone is a scene marker: the asterism `⁂`, `#`, `*`, `§`, `☙`, or a character of
/// the Dingbats or the Ornamental Dingbats block, which hold the fleurons `❦` and `❧`.
fn is_scene_mark(c: char) -> bool {
    let dingbat =
        ('\u{2700}'..='\u{27bf}').contains(&c) || ('\u{1f650}'..='\u{1f67f}').contains(&c);
    dingbat || matches!(c, '⁂' | '#' | '*' | '§' | '☙')
}

/// Whether `html`, an inline HTML event, is a line-break tag: `<br>`, `<br/>` or `<br />`, in any
/// case.
fn is_br_tag(html: &str) -> bool {
    ["<br>", "<br/>", "<br />"]
        .iter()
        .any(|tag| html.eq_ignore_ascii_case(tag))
}

/// Whether `html`, the text of an HTML block, holds nothing but HTML comments and whitespace.
///
/// A comment is CommonMark's, which ends at the first `-->` after its `<!`, so `<!-->` and
/// `<!--->` are comments too.
fn is_comment_only(html: &str) -> bool {
    let mut rest = html.trim_start();
    while let Some(after) = rest.strip_prefix("<!") {
        let Some(end) = after.strip_prefix("--").and(after.find("-->")) else {
            return false;
        };
        rest = after[end + "-->".len()..].trim_start();
    }
    rest.is_empty()
}

/// Classifies a paragraph by its inline events, every event between its `Start` and its `End`.
///
/// It is a [`ParagraphKind::SceneMarker`] when it holds nothing but text, with or without
/// emphasis, strong emphasis or strikethrough around it, and that text passes
/// [`is_scene_marker`]; anything else in it, such as a link, code, math, raw HTML or a line
/// break, makes it a regular paragraph. A regular paragraph is a [`ParagraphKind::SceneEnd`] when
/// its content ends in two or more line breaks, each a hard break or an [`is_br_tag`] tag, with
/// nothing but whitespace between and after them.
fn paragraph_kind(inline: &[Event<'_>]) -> ParagraphKind {
    let mut text = String::new();
    let mut text_only = true;
    for event in inline {
        match event {
            Event::Text(t) => text.push_str(t),
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough) => {}
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {}
            _ => text_only = false,
        }
    }
    if text_only && is_scene_marker(&text) {
        return ParagraphKind::SceneMarker;
    }

    let mut breaks = 0;
    for event in inline.iter().rev() {
        match event {
            Event::HardBreak => breaks += 1,
            Event::InlineHtml(html) if is_br_tag(html) => breaks += 1,
            Event::SoftBreak => {}
            Event::Text(t) if t.trim().is_empty() => {}
            _ => break,
        }
    }
    if breaks >= 2 {
        ParagraphKind::SceneEnd
    } else {
        ParagraphKind::Plain
    }
}

/// The classes [`ParagraphClasser`] opens a paragraph with, from its [`ParagraphKind`] and the
/// sibling blocks beside it.
#[derive(Clone, Copy, Debug, Default)]
struct ParagraphNeighbours {
    /// `wolf-follows-p`: the sibling block before it is a [`ParagraphKind::Plain`] paragraph, and
    /// it is no scene marker.
    follows: bool,
    /// `wolf-precedes-p`: the sibling block after it is a paragraph, and either neither of the two
    /// is a scene marker or it ends a scene and the other is one.
    precedes: bool,
    /// Its kind, which gives `wolf-scene-marker` or `wolf-scene-end`.
    kind: ParagraphKind,
}

/// Computes, in document order, the [`ParagraphNeighbours`] of every paragraph in `source`, and
/// for each footnote definition whether its label takes `wolf-beside-p`: whether its first block
/// is a paragraph (specs/markdown-stylesheet.md#footnote-labels).
///
/// A fresh parse, as [`heading_slugs`] runs one. Siblings are the children of one element, so
/// a paragraph in a list item or a block quote has neighbours only inside it, and a thematic
/// break is a sibling block, but an HTML block that [`is_comment_only`] accepts is not: the
/// blocks either side of it are each other's neighbours, and a definition's first block is the
/// one after it. The position markers are added later, by [`MarkerInjector`], so however many
/// sit between two blocks, none of them is a sibling here, and none inside a paragraph reaches
/// [`paragraph_kind`].
fn paragraph_neighbours(source: &str, options: Options) -> (Vec<ParagraphNeighbours>, Vec<bool>) {
    let mut paragraphs: Vec<ParagraphNeighbours> = Vec::new();
    // Per paragraph, the index of the paragraph that is the sibling block before it.
    let mut previous: Vec<Option<usize>> = Vec::new();
    // Per open element, its last child so far, as an index into `paragraphs` when a paragraph.
    let mut last: Vec<Option<usize>> = vec![None];
    // Per footnote definition, whether its label takes `wolf-beside-p`.
    let mut notes: Vec<bool> = Vec::new();
    // Per open element, the index into `notes` of the definition it is until a block decides it.
    let mut undecided: Vec<Option<usize>> = vec![None];
    // The inline events of the open paragraph, which holds no block.
    let mut inline: Option<Vec<Event<'_>>> = None;
    // The text of the open HTML block, which holds no block either, so the next `End` is its own.
    let mut html: Option<String> = None;

    let events = document_events(source, options).map(|(event, _)| event);
    for event in events {
        if let Some(open) = inline.as_mut() {
            if !matches!(event, Event::End(TagEnd::Paragraph)) {
                open.push(event);
                continue;
            }
        }
        if let (Some(open), Event::Html(text)) = (html.as_mut(), &event) {
            open.push_str(text);
            continue;
        }
        match event {
            Event::Start(tag) => {
                if matches!(tag, Tag::Paragraph) {
                    previous.push(last.last().copied().flatten());
                    paragraphs.push(ParagraphNeighbours::default());
                    inline = Some(Vec::new());
                }
                if matches!(tag, Tag::HtmlBlock) {
                    html = Some(String::new());
                }
                let note = matches!(tag, Tag::FootnoteDefinition(_)).then_some(notes.len());
                if note.is_some() {
                    notes.push(false);
                }
                undecided.push(note);
                last.push(None);
            }
            Event::End(tag) => {
                last.pop();
                undecided.pop();
                if html.take().is_some_and(|text| is_comment_only(&text)) {
                    continue;
                }
                if let Some(note) = undecided.last_mut().and_then(Option::take) {
                    notes[note] = matches!(tag, TagEnd::Paragraph);
                }
                let closed = match tag {
                    TagEnd::Paragraph => paragraphs.len().checked_sub(1),
                    _ => None,
                };
                if let (Some(index), Some(open)) = (closed, inline.take()) {
                    paragraphs[index].kind = paragraph_kind(&open);
                }
                if let Some(slot) = last.last_mut() {
                    *slot = closed;
                }
            }
            _ => {
                if let Some(slot) = last.last_mut() {
                    *slot = None;
                }
                if let Some(note) = undecided.last_mut() {
                    *note = None;
                }
            }
        }
    }

    for (index, before) in previous.into_iter().enumerate() {
        let Some(before) = before else {
            continue;
        };
        let (kind, before_kind) = (paragraphs[index].kind, paragraphs[before].kind);
        let no_marker =
            kind != ParagraphKind::SceneMarker && before_kind != ParagraphKind::SceneMarker;
        let end_before_marker =
            before_kind == ParagraphKind::SceneEnd && kind == ParagraphKind::SceneMarker;
        paragraphs[index].follows = no_marker && before_kind == ParagraphKind::Plain;
        paragraphs[before].precedes = no_marker || end_before_marker;
    }

    (paragraphs, notes)
}

/// An iterator adapter over [`MarkerInjector`]'s events that writes every paragraph's start
/// tag itself, as a raw `p` start tag with the classes its [`ParagraphNeighbours`] give and
/// the tag of its unit, and passes every other event through.
///
/// `next_paragraph` advances on every paragraph `Start`, so it stays aligned with
/// [`paragraph_neighbours`] and [`unit_walk`], whose parses yield the same paragraphs in the
/// same order.
struct ParagraphClasser<I> {
    inner: I,
    /// Per-paragraph neighbours, in document order; see [`paragraph_neighbours`].
    neighbours: Vec<ParagraphNeighbours>,
    /// The `F-L` name of each paragraph's unit, in document order.
    units: VecDeque<String>,
    /// Index of the next paragraph `Start` to be seen.
    next_paragraph: usize,
}

impl<'a, I> ParagraphClasser<I>
where
    I: Iterator<Item = Event<'a>>,
{
    fn new(inner: I, neighbours: Vec<ParagraphNeighbours>, units: VecDeque<String>) -> Self {
        Self {
            inner,
            neighbours,
            units,
            next_paragraph: 0,
        }
    }
}

impl<'a, I> Iterator for ParagraphClasser<I>
where
    I: Iterator<Item = Event<'a>>,
{
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        let event = self.inner.next()?;
        if !matches!(event, Event::Start(Tag::Paragraph)) {
            return Some(event);
        }
        let neighbours = self
            .neighbours
            .get(self.next_paragraph)
            .copied()
            .unwrap_or_default();
        self.next_paragraph += 1;
        let classes: Vec<&str> = [
            (neighbours.follows, "wolf-follows-p"),
            (neighbours.precedes, "wolf-precedes-p"),
            (
                neighbours.kind == ParagraphKind::SceneMarker,
                "wolf-scene-marker",
            ),
            (neighbours.kind == ParagraphKind::SceneEnd, "wolf-scene-end"),
        ]
        .into_iter()
        .filter_map(|(on, class)| on.then_some(class))
        .collect();
        let mut tag = String::from("<p");
        if !classes.is_empty() {
            tag.push_str(&format!(" class=\"{}\"", classes.join(" ")));
        }
        if let Some(unit) = self.units.pop_front() {
            tag.push_str(&unit_attribute(&unit));
        }
        tag.push('>');
        Some(Event::Html(tag.into()))
    }
}

/// The attribute that tags an element with the unit named `unit`, with its leading space.
fn unit_attribute(unit: &str) -> String {
    format!(" data-wolf-unit=\"{unit}\"")
}

/// An iterator adapter over [`CodeHighlighter`]'s events that bounds the unit of each run of a
/// list item's own text with a pair of `.wolf-src` spans, and each raw-markup block with a pair
/// of comments (specs/preview.md#unit-tags).
///
/// It steps a [`LeafWalk`] through the events, as [`unit_walk`] stepped one through the parse
/// that gave `leaves`, so its leaves are those of `leaves` in order. Each event it adds is an
/// `Event::Html` with an empty range at the event beside it.
struct UnitBounds<'a, I> {
    inner: I,
    walk: LeafWalk,
    /// Each leaf's kind and its unit's `F-L` name, in document order, from [`unit_walk`].
    leaves: VecDeque<(LeafKind, String)>,
    /// The name of the unit whose run is open.
    open_run: Option<String>,
    /// The name of the unit whose raw-markup block is open.
    open_block: Option<String>,
    /// The name of a source's one unit when it has no leaf, until its comments are emitted.
    leafless: Option<String>,
    /// Buffered events to yield before pulling the next inner event.
    pending: VecDeque<(Event<'a>, Range<usize>)>,
}

impl<'a, I> UnitBounds<'a, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    fn new(inner: I, walk: &UnitWalk) -> Self {
        let leaves: VecDeque<(LeafKind, String)> = walk
            .leaves
            .iter()
            .filter_map(|&(kind, unit)| Some((kind, walk.units.get(unit)?.tag_name())))
            .collect();
        let leafless = match (walk.leaves.is_empty(), walk.units.as_slice()) {
            (true, [only]) => Some(only.tag_name()),
            _ => None,
        };
        Self {
            inner,
            walk: LeafWalk::default(),
            leaves,
            open_run: None,
            open_block: None,
            leafless,
            pending: VecDeque::new(),
        }
    }

    /// Buffers the two comments of the unit `unit` of a source with no leaf, at `at`.
    fn push_leafless(&mut self, unit: &str, at: usize) {
        for comment in [
            format!("<!--wolf-unit {unit}-->"),
            format!("<!--/wolf-unit {unit}-->"),
        ] {
            self.pending
                .push_back((Event::Html(comment.into()), at..at));
        }
    }
}

impl<'a, I> Iterator for UnitBounds<'a, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    type Item = (Event<'a>, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(buffered) = self.pending.pop_front() {
            return Some(buffered);
        }
        let Some((event, range)) = self.inner.next() else {
            let unit = self.leafless.take()?;
            self.push_leafless(&unit, 0);
            return self.pending.pop_front();
        };
        let at = range.start..range.start;
        if let Some(unit) = self.leafless.take() {
            self.push_leafless(&unit, range.start);
        }
        let step = self.walk.step(&event, &range);
        if !matches!(step, WalkStep::Extend(_)) {
            if let Some(unit) = self.open_run.take() {
                let span =
                    format!("<span class=\"wolf-src\" data-wolf-unit-end=\"{unit}\"></span>");
                self.pending
                    .push_back((Event::Html(span.into()), at.clone()));
            }
        }
        let mut after = None;
        if let WalkStep::Leaf(kind, _) = step {
            let unit = self.leaves.pop_front().map(|(_, unit)| unit);
            match (kind, unit) {
                (LeafKind::Run, Some(unit)) => {
                    let span = format!("<span class=\"wolf-src\"{}></span>", unit_attribute(&unit));
                    self.pending
                        .push_back((Event::Html(span.into()), at.clone()));
                    self.open_run = Some(unit);
                }
                (LeafKind::HtmlBlock, Some(unit)) => {
                    after = Some((format!("<!--wolf-unit {unit}-->"), at.clone()));
                    self.open_block = Some(unit);
                }
                _ => {}
            }
        }
        if matches!(event, Event::End(TagEnd::HtmlBlock)) {
            if let Some(unit) = self.open_block.take() {
                after = Some((format!("<!--/wolf-unit {unit}-->"), range.end..range.end));
            }
        }
        self.pending.push_back((event, range));
        if let Some((comment, at)) = after {
            self.pending.push_back((Event::Html(comment.into()), at));
        }
        self.pending.pop_front()
    }
}

/// An iterator adapter that passes [`MathRenderer`]'s events through unchanged and records in a
/// [`projection::Builder`] the rendered text each yields and the source bytes it comes from, as
/// specs/edit-in-place-page.md#mapping says, and in a [`preview_text::Builder`] the same text with
/// the same lengths.
///
/// It steps a [`LeafWalk`] through the events, as [`UnitBounds`] does, so each stretch's unit is
/// that of the leaf whose tags carry it. It records nothing inside an image, whose text becomes an
/// attribute, and of a raw-markup block only the text core holds for it, and numbers footnotes
/// with [`FootnoteNumbers`], as [`FootnoteWriter`] writes them.
struct Projector<'p, 's, I> {
    inner: I,
    source: &'s str,
    walk: LeafWalk,
    /// Each leaf's kind and its unit's index, in document order, from [`unit_walk`].
    leaves: VecDeque<(LeafKind, usize)>,
    /// The unit of the leaf being walked, `None` before the first or in an untagged leaf.
    unit: Option<usize>,
    /// The depth of images the walk is inside.
    images: usize,
    /// Whether the walk is inside a raw-markup block.
    html_block: bool,
    /// The markup of the raw-markup block the walk is inside.
    html: String,
    footnotes: FootnoteNumbers,
    builder: &'p mut projection::Builder,
    text: &'p mut preview_text::Builder,
    raw: &'p raw_text::RawTexts,
    blocks: &'p mut Vec<raw_text::RawBlock>,
}

/// What a [`Projector`] fills: the projection, the preview text and the list of raw-markup
/// blocks, with the text core holds for those blocks.
struct Builders<'p> {
    projection: &'p mut projection::Builder,
    text: &'p mut preview_text::Builder,
    raw: &'p raw_text::RawTexts,
    blocks: &'p mut Vec<raw_text::RawBlock>,
}

impl<'p, 's, 'a, I> Projector<'p, 's, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    fn new(inner: I, source: &'s str, walk: &UnitWalk, builders: Builders<'p>) -> Self {
        Self {
            inner,
            source,
            walk: LeafWalk::default(),
            leaves: walk.leaves.iter().copied().collect(),
            unit: None,
            images: 0,
            html_block: false,
            html: String::new(),
            footnotes: FootnoteNumbers::default(),
            builder: builders.projection,
            text: builders.text,
            raw: builders.raw,
            blocks: builders.blocks,
        }
    }

    /// Records raw-markup block `leaf` of `unit`: the text core holds for its bytes, each node
    /// lined up with the block's source from the end of the node before it, the first place it
    /// stands byte for byte, and mapping from no byte where it stands nowhere
    /// (specs/raw-markup-text.md#lining-up).
    fn raw_block(&mut self, unit: usize, leaf: Range<usize>) {
        let block = self.source.get(leaf.clone()).unwrap_or_default();
        let nodes = self.raw.get(block);
        if let Some(nodes) = nodes {
            let mut from = leaf.start;
            for node in nodes {
                let found = self
                    .source
                    .get(from..leaf.end)
                    .and_then(|rest| rest.find(&node.text))
                    .filter(|_| !node.text.is_empty());
                match found {
                    Some(at) => {
                        let start = from + at;
                        self.builder.exact(unit, start..start + node.text.len());
                        from = start + node.text.len();
                    }
                    None => self.builder.unmapped(unit, node.text.len()),
                }
            }
            self.text.raw(unit, nodes);
        }
        self.blocks.push(raw_text::RawBlock {
            unit,
            source: leaf,
            comment_only: false,
            texted: nodes.is_some(),
        });
    }

    /// Records the rendered text of `event`, which covers `range`, in `unit`.
    fn record(&mut self, unit: usize, event: &Event<'_>, range: &Range<usize>) {
        let slice = self.source.get(range.clone());
        match event {
            Event::Text(text) => {
                if !range.is_empty() && slice == Some(&**text) {
                    self.builder.exact(unit, range.clone());
                } else {
                    self.builder.whole(unit, range.clone(), text.len());
                }
                self.text.text(unit, text);
            }
            Event::Code(code) => {
                // The content is its source's bytes after the opening backticks, or not at all.
                let content = slice.and_then(|span| {
                    let ticks = span.len() - span.trim_start_matches('`').len();
                    span[ticks..].find(&**code).map(|at| ticks + at)
                });
                match content {
                    Some(at) if !code.is_empty() => {
                        let start = range.start + at;
                        self.builder.exact(unit, start..start + code.len());
                    }
                    _ => self.builder.whole(unit, range.clone(), code.len()),
                }
                self.text.text(unit, code);
            }
            Event::SoftBreak => {
                if slice == Some("\n") {
                    self.builder.exact(unit, range.clone());
                } else {
                    self.builder.whole(unit, range.clone(), 1);
                }
                self.text.soft_break(unit);
            }
            Event::HardBreak => {
                self.builder.whole(unit, range.clone(), 1);
                self.text.hard_break(unit);
            }
            // The writer puts a line feed after the checkbox, which no byte renders.
            Event::TaskListMarker(_) => {
                self.builder.whole(unit, range.end..range.end, 1);
                self.text.skip(unit, 1);
            }
            _ => {}
        }
    }
}

impl<'a, I> Iterator for Projector<'_, '_, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    type Item = (Event<'a>, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        let (event, range) = self.inner.next()?;
        if let WalkStep::Leaf(kind, leaf) = self.walk.step(&event, &range) {
            self.unit = self
                .leaves
                .pop_front()
                .and_then(|(kind, unit)| (kind != LeafKind::Untagged).then_some(unit));
            self.text.block();
            if let (LeafKind::HtmlBlock, Some(unit)) = (kind, self.unit) {
                self.raw_block(unit, leaf);
            }
        }
        let shown = self.images == 0 && !self.html_block;
        match &event {
            Event::Start(Tag::TableCell) => self.text.block(),
            Event::Start(Tag::CodeBlock(_)) => self.text.code(true),
            Event::End(TagEnd::CodeBlock) => self.text.code(false),
            _ => {}
        }
        match &event {
            Event::Start(Tag::Image { .. }) => self.images += 1,
            Event::End(TagEnd::Image) => self.images = self.images.saturating_sub(1),
            Event::Start(Tag::HtmlBlock) => {
                self.html_block = true;
                self.html.clear();
            }
            Event::End(TagEnd::HtmlBlock) => {
                self.html_block = false;
                if let Some(block) = self.blocks.last_mut().filter(|b| b.source == range) {
                    block.comment_only = is_comment_only(&self.html);
                }
            }
            Event::Html(html) if self.html_block => self.html.push_str(html),
            Event::Start(Tag::FootnoteDefinition(label)) => {
                self.footnotes.number(label);
            }
            Event::FootnoteReference(label) => {
                let number = self.footnotes.number(label);
                if let (true, Some(unit)) = (shown, self.unit) {
                    let number = number.to_string();
                    self.builder.whole(unit, range.clone(), number.len());
                    self.text.text(unit, &number);
                }
            }
            _ => {
                if let (true, Some(unit)) = (shown, self.unit) {
                    self.record(unit, &event, &range);
                }
            }
        }
        Some((event, range))
    }
}

/// An iterator adapter over [`ParagraphClasser`]'s events that tags the element of each leaf
/// that has one but a paragraph: a heading through its attributes, and a code block, a table, a
/// thematic break and an empty list item by writing its start tag as raw HTML. A table's cells
/// are written too, since pulldown-cmark takes their alignment from the table's `Start`.
///
/// Each raw start tag is pulldown-cmark 0.12.2's markup, byte for byte, but for the attribute
/// and the newline pulldown-cmark writes before some tags, so the markup holds what it held.
struct UnitAttributes<I> {
    inner: I,
    headings: VecDeque<String>,
    code_blocks: VecDeque<String>,
    tables: VecDeque<String>,
    rules: VecDeque<String>,
    /// The unit of each empty item, in document order.
    empty_item_units: VecDeque<String>,
    /// For each list item, in document order, whether it is an empty-item leaf.
    empty_items: VecDeque<bool>,
    /// The alignments of the open table's columns.
    alignments: Vec<pulldown_cmark::Alignment>,
    /// Whether the open table's cells are header cells.
    in_head: bool,
    /// The index of the next cell of the open row.
    cell: usize,
}

impl<'a, I> UnitAttributes<I>
where
    I: Iterator<Item = Event<'a>>,
{
    fn new(inner: I, walk: &UnitWalk) -> Self {
        Self {
            inner,
            headings: walk.names(LeafKind::Heading),
            code_blocks: walk.names(LeafKind::CodeBlock),
            tables: walk.names(LeafKind::Table),
            rules: walk.names(LeafKind::Rule),
            empty_item_units: walk.names(LeafKind::EmptyItem),
            empty_items: walk.empty_items.iter().copied().collect(),
            alignments: Vec::new(),
            in_head: false,
            cell: 0,
        }
    }

    /// The raw start tag of a code block of `kind` tagged with `unit`.
    fn code_block_tag(kind: &CodeBlockKind<'_>, unit: &str) -> String {
        let mut tag = format!("<pre{}><code", unit_attribute(unit));
        let lang = match kind {
            CodeBlockKind::Fenced(info) => info.split(' ').next().unwrap_or_default(),
            CodeBlockKind::Indented => "",
        };
        if !lang.is_empty() {
            tag.push_str(" class=\"language-");
            escape_attribute_into(&mut tag, lang);
            tag.push('"');
        }
        tag.push('>');
        tag
    }

    /// The raw start tag of the open table's next cell.
    fn cell_tag(&mut self) -> String {
        let name = if self.in_head { "th" } else { "td" };
        let style = match self.alignments.get(self.cell) {
            Some(pulldown_cmark::Alignment::Left) => " style=\"text-align: left\"",
            Some(pulldown_cmark::Alignment::Center) => " style=\"text-align: center\"",
            Some(pulldown_cmark::Alignment::Right) => " style=\"text-align: right\"",
            Some(pulldown_cmark::Alignment::None) | None => "",
        };
        self.cell += 1;
        format!("<{name}{style}>")
    }
}

impl<'a, I> Iterator for UnitAttributes<I>
where
    I: Iterator<Item = Event<'a>>,
{
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        let event = self.inner.next()?;
        let raw = match event {
            Event::Start(Tag::Heading {
                level,
                id,
                classes,
                mut attrs,
            }) => {
                if let Some(unit) = self.headings.pop_front() {
                    // First, so that an author's own `data-wolf-unit` comes after it and loses.
                    attrs.insert(0, ("data-wolf-unit".into(), Some(unit.into())));
                }
                return Some(Event::Start(Tag::Heading {
                    level,
                    id,
                    classes,
                    attrs,
                }));
            }
            Event::Start(Tag::CodeBlock(kind)) => match self.code_blocks.pop_front() {
                Some(unit) => Self::code_block_tag(&kind, &unit),
                None => return Some(Event::Start(Tag::CodeBlock(kind))),
            },
            Event::Start(Tag::Table(alignments)) => {
                self.alignments = alignments;
                self.in_head = false;
                let unit = self.tables.pop_front();
                format!(
                    "<table{}>",
                    unit.as_deref().map(unit_attribute).unwrap_or_default()
                )
            }
            Event::Start(Tag::TableHead) => {
                self.in_head = true;
                self.cell = 0;
                return Some(event);
            }
            Event::End(TagEnd::TableHead) => {
                self.in_head = false;
                return Some(event);
            }
            Event::Start(Tag::TableRow) => {
                self.cell = 0;
                return Some(event);
            }
            Event::Start(Tag::TableCell) => self.cell_tag(),
            Event::Rule => match self.rules.pop_front() {
                Some(unit) => format!("<hr{} />\n", unit_attribute(&unit)),
                None => return Some(event),
            },
            Event::Start(Tag::Item) => {
                if !self.empty_items.pop_front().unwrap_or_default() {
                    return Some(event);
                }
                match self.empty_item_units.pop_front() {
                    Some(unit) => format!("<li{}>", unit_attribute(&unit)),
                    None => return Some(event),
                }
            }
            other => return Some(other),
        };
        Some(Event::Html(raw.into()))
    }
}

/// Each footnote label's number, as pulldown-cmark 0.12.2's `HtmlWriter` numbers them: in order
/// of first appearance among references and definitions, those in an image's alt text included.
#[derive(Default)]
struct FootnoteNumbers(HashMap<String, usize>);

impl FootnoteNumbers {
    /// The number of the footnote `label`, which its first appearance gives it.
    fn number(&mut self, label: &str) -> usize {
        let next = self.0.len() + 1;
        *self.0.entry(label.to_string()).or_insert(next)
    }
}

/// An iterator adapter over [`UnitAttributes`]' events that writes each footnote definition's
/// start tag and each footnote reference itself, and opens with the class `wolf-beside-p` the
/// label of each definition whose first block is a paragraph
/// (specs/markdown-stylesheet.md#footnote-labels).
///
/// Its markup is pulldown-cmark 0.12.2's byte for byte, but for the class and the newline the
/// writer puts before some definitions, and a reference in an image's alt text is the `[n]` the
/// writer writes there. The writer is left no footnote to number, so this numbers each with
/// [`FootnoteNumbers`], as [`Projector`] numbers the references it records; a label's number lies
/// in no unit's rendered text.
struct FootnoteWriter<I> {
    inner: I,
    /// For each footnote definition, in document order, whether its label takes `wolf-beside-p`,
    /// from [`paragraph_neighbours`], whose parse yields the same definitions in the same order.
    beside: VecDeque<bool>,
    numbers: FootnoteNumbers,
    /// The depth of images the events are inside.
    images: usize,
}

impl<'a, I> FootnoteWriter<I>
where
    I: Iterator<Item = Event<'a>>,
{
    fn new(inner: I, beside: Vec<bool>) -> Self {
        Self {
            inner,
            beside: beside.into(),
            numbers: FootnoteNumbers::default(),
            images: 0,
        }
    }
}

impl<'a, I> Iterator for FootnoteWriter<I>
where
    I: Iterator<Item = Event<'a>>,
{
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        let event = self.inner.next()?;
        match &event {
            Event::Start(Tag::Image { .. }) => self.images += 1,
            Event::End(TagEnd::Image) => self.images = self.images.saturating_sub(1),
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let beside = self.beside.pop_front().unwrap_or_default();
                let class = if beside { " wolf-beside-p" } else { "" };
                let mut tag = String::from("<div class=\"footnote-definition\" id=\"");
                escape_attribute_into(&mut tag, label);
                tag.push_str(&format!(
                    "\"><sup class=\"footnote-definition-label{class}\">{}</sup>",
                    self.numbers.number(label)
                ));
                return Some(Event::Html(tag.into()));
            }
            Event::FootnoteReference(label) => {
                let number = self.numbers.number(label);
                if self.images > 0 {
                    return Some(Event::Text(format!("[{number}]").into()));
                }
                let mut reference = String::from("<sup class=\"footnote-reference\"><a href=\"#");
                escape_attribute_into(&mut reference, label);
                reference.push_str(&format!("\">{number}</a></sup>"));
                return Some(Event::InlineHtml(reference.into()));
            }
            _ => {}
        }
        Some(event)
    }
}

/// Renders one LaTeX fragment to a MathML string via [`pulldown_latex`], in the
/// given [`DisplayMode`] (`Block` yields `<math display="block">`, `Inline` yields
/// `<math display="inline">`). Returns `Some(mathml)` on success, or `None` if the
/// renderer reports an I/O error (unreachable for the in-memory `String` writer,
/// but handled explicitly — never unwrapped — so a caller can degrade gracefully).
///
/// Note: malformed LaTeX does NOT surface here as `None`; pulldown-latex renders it
/// into an inline `<merror>` element and still returns `Ok`, so it degrades to a
/// visible error inside the MathML rather than a panic.
fn render_math(latex: &str, mode: DisplayMode) -> Option<String> {
    let storage = Storage::new();
    let parser = LatexParser::new(latex, &storage);
    let config = RenderConfig {
        display_mode: mode,
        ..RenderConfig::default()
    };
    let mut out = String::new();
    match push_mathml(&mut out, parser, config) {
        Ok(()) => Some(out),
        Err(_) => None,
    }
}

/// An iterator adapter over [`pulldown_cmark::OffsetIter`] that converts each
/// `$…$` inline-math and `$$…$$` display-math event (yielded once
/// [`Options::ENABLE_MATH`] is on) into an inline MathML span, preserving the
/// `(Event, Range)` shape [`MarkerInjector`] downstream expects.
///
/// Both inline and display math become an [`Event::InlineHtml`] carrying the
/// rendered `<math>` markup: math events are emitted at INLINE positions, so a
/// block-level replacement would corrupt paragraph nesting, and `InlineHtml`
/// passes through the HTML writer verbatim (never double-escaped). Display math
/// uses [`DisplayMode::Block`] (so its `<math>` carries `display="block"`), inline
/// math [`DisplayMode::Inline`]. If [`render_math`] reports failure the fragment
/// degrades to a plain [`Event::Text`] of its original `$…$` source — never a
/// panic. All non-math events pass through with their source range intact.
struct MathRenderer<I> {
    inner: I,
}

impl<'a, I> MathRenderer<I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    fn new(inner: I) -> Self {
        Self { inner }
    }
}

impl<'a, I> Iterator for MathRenderer<I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    type Item = (Event<'a>, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        let (event, range) = self.inner.next()?;
        let rebuilt = match event {
            Event::InlineMath(latex) => match render_math(&latex, DisplayMode::Inline) {
                Some(mathml) => Event::InlineHtml(mathml.into()),
                None => Event::Text(format!("${latex}$").into()),
            },
            Event::DisplayMath(latex) => match render_math(&latex, DisplayMode::Block) {
                Some(mathml) => Event::InlineHtml(mathml.into()),
                None => Event::Text(format!("$${latex}$$").into()),
            },
            other => other,
        };
        Some((rebuilt, range))
    }
}

/// An iterator adapter over the render pipeline that rewrites each HIGHLIGHTED
/// code block's interior [`Event::Text`] into an [`Event::InlineHtml`] of
/// inline-styled `<span>`s, leaving the block-level `Start`/`End` tags (and thus
/// the `<pre><code class="language-xxx">` wrapper) untouched.
///
/// Blocks are matched to `highlights` by DOCUMENT ORDER: `next_index` advances on
/// every `Start(CodeBlock)`, so the i-th code block consults `highlights[i]`. A
/// `None` slot (or an index past the slice) passes the block through verbatim
/// (plain fallback). Because this adapter preserves the real `Start(CodeBlock)`,
/// the downstream [`MarkerInjector`] still flushes markers BEFORE the block, never
/// inside `<pre>`; and because the highlighted markup is emitted as `InlineHtml`
/// it passes through the HTML writer verbatim (like [`MathRenderer`]'s MathML),
/// never double-escaped.
struct CodeHighlighter<'a, I> {
    inner: I,
    /// Per-block highlight data (document order); see [`render_body`].
    highlights: &'a [Option<BlockHighlight>],
    /// Index of the next code-block `Start` to be seen.
    next_index: usize,
    /// Buffered events to yield before pulling the next inner event.
    pending: VecDeque<(Event<'a>, Range<usize>)>,
}

impl<'a, I> CodeHighlighter<'a, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    fn new(inner: I, highlights: &'a [Option<BlockHighlight>]) -> Self {
        Self {
            inner,
            highlights,
            next_index: 0,
            pending: VecDeque::new(),
        }
    }
}

impl<'a, I> Iterator for CodeHighlighter<'a, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    type Item = (Event<'a>, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        // Drain any buffered (rewritten) events first.
        if let Some(buffered) = self.pending.pop_front() {
            return Some(buffered);
        }

        let (event, range) = self.inner.next()?;

        if matches!(event, Event::Start(Tag::CodeBlock(_))) {
            let idx = self.next_index;
            self.next_index += 1;
            let block = self.highlights.get(idx).and_then(Option::as_ref);
            let Some(block) = block else {
                // Plain passthrough: no highlight data for this block.
                return Some((event, range));
            };

            // Drain to this block's `End(CodeBlock)`, joining interior `Text` byte-identically to
            // `code_blocks`; any other interior event is buffered verbatim.
            let mut text = String::new();
            let mut end_range = range.clone();
            for (inner_event, inner_range) in self.inner.by_ref() {
                match inner_event {
                    Event::Text(t) => text.push_str(&t),
                    Event::End(TagEnd::CodeBlock) => {
                        end_range = inner_range;
                        break;
                    }
                    other => self.pending.push_back((other, inner_range)),
                }
            }

            let inner_html = build_highlighted_html(&text, block);
            self.pending
                .push_back((Event::InlineHtml(inner_html.into()), end_range.clone()));
            self.pending
                .push_back((Event::End(TagEnd::CodeBlock), end_range));

            // Emit the original `Start(CodeBlock)` now; the buffered rewritten
            // interior + `End` follow on subsequent calls.
            return Some((event, range));
        }

        Some((event, range))
    }
}

/// Builds the inline-styled HTML for one code block's interior `text`, applying
/// `block`'s spans.
///
/// The text is split on `'\n'`; each row after the first is preceded by a literal
/// `'\n'` (so line structure is preserved inside `<pre>`). The spans are sorted
/// once by `(row, start_col)`, spans with equal keys keeping their listed order,
/// and each row walks its own spans with a byte `cursor`: each span's
/// `[start, end)` byte range is DEFENSIVELY clamped to
/// `[cursor, line.len()]` and SKIPPED if it would be empty (`start >= end`) or
/// overlap an earlier span (`start < cursor`). The gap before a span and its body
/// are HTML-escaped ([`escape_html_into`]); the body is wrapped in
/// `<span style="{style_css}">…</span>`. Any trailing text after the last span is
/// escaped. This never panics: all slicing uses clamped indices on treesitter byte
/// columns (valid UTF-8 boundaries) via [`str::get`].
fn build_highlighted_html(text: &str, block: &BlockHighlight) -> String {
    let mut out = String::new();
    // Sorted once, so each row takes its spans off the front; filtering every span per row makes a
    // long block quadratic. The sort is stable, so spans starting together keep their listed order.
    let mut spans: Vec<&HighlightSpan> = block.spans.iter().collect();
    spans.sort_by_key(|s| (s.row, s.start_col));
    let mut rest = spans.as_slice();

    for (row_idx, line) in text.split('\n').enumerate() {
        if row_idx > 0 {
            out.push('\n');
        }
        let in_row = rest
            .iter()
            .take_while(|s| s.row as usize == row_idx)
            .count();
        let (row_spans, after) = rest.split_at(in_row);
        rest = after;

        let line_len = line.len();
        let mut cursor = 0usize;

        for span in row_spans {
            let start = (span.start_col as usize).min(line_len);
            let end = (span.end_col as usize).min(line_len);
            // Skip empty (after clamp) or overlapping spans.
            if start >= end || start < cursor {
                continue;
            }

            // Escaped gap before the span.
            if let Some(gap) = line.get(cursor..start) {
                escape_html_into(&mut out, gap);
            }

            out.push_str("<span style=\"");
            out.push_str(&style_css(&span.style));
            out.push_str("\">");
            if let Some(body) = line.get(start..end) {
                escape_html_into(&mut out, body);
            }
            out.push_str("</span>");

            cursor = end;
        }

        // Escaped trailing text after the last span.
        if let Some(rest) = line.get(cursor..) {
            escape_html_into(&mut out, rest);
        }
    }

    out
}

/// Appends `s` to `out`, escaping the three HTML-significant characters
/// (`&`→`&amp;`, `<`→`&lt;`, `>`→`&gt;`).
///
/// A local helper so the module does not depend on `pulldown_cmark::escape`
/// visibility. Order matters: `&` is escaped first so an already-escaped entity is
/// not double-escaped by a later pass — here each char is handled exactly once, so
/// a single left-to-right walk is correct.
fn escape_html_into(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
}

/// Appends `s` to `out` escaped for an attribute value as pulldown-cmark-escape 0.11.0's
/// `escape_html` escapes it: `&`, `<`, `>`, `"` and `'`.
fn escape_attribute_into(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
}

/// Renders a [`HighlightStyle`] to an inline CSS declaration string in a FIXED,
/// deterministic order: `color:#{:06x};` (when a color is set, masked to
/// `0x00FF_FFFF`), then `font-weight:bold;`, `font-style:italic;`,
/// `text-decoration:underline;` for each set flag.
fn style_css(style: &HighlightStyle) -> String {
    let mut css = String::new();
    if let Some(color) = style.color {
        css.push_str(&format!("color:#{:06x};", color & 0x00FF_FFFF));
    }
    if style.bold {
        css.push_str("font-weight:bold;");
    }
    if style.italic {
        css.push_str("font-style:italic;");
    }
    if style.underline {
        css.push_str("text-decoration:underline;");
    }
    css
}

/// Returns whether `event` is a block-level `Start` tag — where [`MarkerInjector`]
/// CLAIMS the markers whose offsets fall inside the block (flushing them before the
/// opening tag, or deferring them for inline placement — see
/// [`defers_interior_markers`]). Block-level tags: `Paragraph`, `Heading`,
/// `BlockQuote`, `CodeBlock`, `HtmlBlock`, `List`, `Item`, `FootnoteDefinition`,
/// `Table`, `TableHead`, `TableRow`. Inline tags (`Emphasis`/`Strong`/`Link`/…) and
/// `TableCell` are intentionally NOT claim points; the only other placement point
/// is an `Event::Text` in an unsuppressed context, so a marker still never lands
/// inside `<pre><code>` or an attribute.
fn is_block_start(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::Start(
            Tag::Paragraph
                | Tag::Heading { .. }
                | Tag::BlockQuote(..)
                | Tag::CodeBlock(..)
                | Tag::HtmlBlock
                | Tag::List(..)
                | Tag::Item
                | Tag::FootnoteDefinition(..)
                | Tag::Table(..)
                | Tag::TableHead
                | Tag::TableRow
        )
    )
}

/// Returns whether `event` is a block-level `Start` that may HOLD BACK its
/// interior `col != 0` markers for inline placement instead of flushing them
/// before its opening tag.
///
/// True for the blocks whose rendered body is ordinary inline content
/// (`Paragraph`, `Heading`, `BlockQuote`, `List`, `Item`, `FootnoteDefinition`).
/// False for `CodeBlock` / `HtmlBlock` / `Table` / `TableHead` / `TableRow` (see
/// [`opens_no_inject_region`]): those keep the historical flush-before-the-tag
/// placement EXACTLY, so no marker can reach a `<pre>`, an author's raw HTML, or a
/// table interior. Column-zero markers are never deferred regardless of this
/// predicate — [`MarkerInjector::claim_before`] decides that.
fn defers_interior_markers(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::Start(
            Tag::Paragraph
                | Tag::Heading { .. }
                | Tag::BlockQuote(..)
                | Tag::List(..)
                | Tag::Item
                | Tag::FootnoteDefinition(..)
        )
    )
}

/// Returns whether `event` OPENS a region in which no marker may be emitted,
/// deferred or split (see [`MarkerInjector::no_inject_depth`]).
///
/// - `CodeBlock`: a plain (unhighlighted) block still yields `Event::Text`, and
///   inside a fence one `Text` can span a whole line INCLUDING its `\n`, so an
///   interior marker would otherwise be "strictly inside" it and would corrupt the
///   rendered code. (A highlighted block's interior is already `InlineHtml`, but
///   `CodeHighlighter` passes `Start`/`End(CodeBlock)` through, so this bracket
///   still holds.)
/// - `HtmlBlock`: yields only `Event::Html`, so there is nothing to split — but a
///   marker must not be emitted BETWEEN two raw HTML lines either.
/// - `Table`: a raw span between `<tbody>` and `<tr>` is FOSTER-PARENTED out of the
///   table by the HTML parser, relocating the anchor.
/// - `Image`: pulldown-cmark builds `alt="…"` with `raw_text()`, which DROPS
///   `Event::Html` outright and escapes `Text`/`InlineHtml` INTO the attribute
///   (`html.rs:471-509`) — a marker leaking in would vanish from the document and
///   break its id's existence guarantee.
///
/// `Tag::MetadataBlock` is unreachable here: neither metadata option is enabled in
/// [`markdown_options`].
fn opens_no_inject_region(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::Start(Tag::CodeBlock(..) | Tag::HtmlBlock | Tag::Table(..) | Tag::Image { .. })
    )
}

/// Returns whether `event` CLOSES a region opened by [`opens_no_inject_region`].
fn closes_no_inject_region(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::End(TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::Table | TagEnd::Image)
    )
}

/// Returns whether `event` is a block-level `End` at which still-deferred markers
/// must be drained, so that **a deferred marker never escapes the INNERMOST block
/// that contains it**.
///
/// The drain is BOUNDED by the `End`'s own `range.end`
/// ([`MarkerInjector::drain_deferred_before`]): a container (a `List`) claims every
/// one of its items' markers at its own `Start`, so an unbounded drain at the first
/// `End(Item)` would flush item two's marker into item one's `<li>`. pulldown-cmark
/// reports the FULL tag range on an `End` (it is read from the same tree node that
/// produced the `Start` — `parse.rs:2051-2060` vs `:2066-2075`), which is what
/// makes the bound available.
///
/// Deliberately NOT `TagEnd::Image`: a raw `Event::Html` emitted before
/// `End(Image)` is still consumed and dropped by `html.rs`'s `raw_text`. The inline
/// ends (`Emphasis`/`Strong`/`Strikethrough`/`Link`/`TableCell`) are excluded to
/// keep the rule minimal, not because they are known-unsafe.
fn drains_deferred(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::End(
            TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::BlockQuote(_)
                | TagEnd::List(_)
                | TagEnd::FootnoteDefinition
                | TagEnd::CodeBlock
                | TagEnd::HtmlBlock
                | TagEnd::Table
                | TagEnd::TableHead
                | TagEnd::TableRow
        )
    )
}

/// The byte offset at which to split a `Text` event so an interior marker lands as
/// close as possible to `offset` WITHOUT breaking glyph shaping mid-word.
///
/// Snaps to the nearest WORD BOUNDARY within `MARKER_SNAP_MAX_BYTES` bytes either
/// way: a byte position `p` is a word boundary iff `source` has a char boundary at
/// `p` and either the char ENDING at `p` or the char STARTING at `p` is
/// [`char::is_whitespace`]. Ties (equal distance on both sides) pick the SMALLER
/// `p`, so the result is deterministic. With no boundary in the window — a `>= 32`
/// byte unbroken token — it splits at `offset` exactly; the body's
/// `word-wrap: break-word` already permits intra-word breaks there.
///
/// Preconditions (the caller, [`MarkerInjector::try_split_text`], checks all of
/// them): `min_exclusive < offset < range.end`, `range.start <= min_exclusive`, and
/// `source.is_char_boundary(offset)`. The result then always satisfies
/// `min_exclusive < result < range.end` and `source.is_char_boundary(result)`.
/// `min_exclusive` is the previous split point in the same `Text`, which keeps
/// split points strictly increasing even though [`MARKER_SNAP_MAX_BYTES`] already
/// makes overlapping snap windows impossible.
///
/// Never panics: every index goes through [`str::get`] / [`str::is_char_boundary`].
fn snap_split_point(
    source: &str,
    range: &Range<usize>,
    offset: usize,
    min_exclusive: usize,
) -> usize {
    // The window `[low, high)` is clamped into `(max(min_exclusive, range.start), range.end)`;
    // an empty one, possible only on violated preconditions, falls through to `offset`.
    let lower = min_exclusive.max(range.start).saturating_add(1);
    let low = offset.saturating_sub(MARKER_SNAP_MAX_BYTES).max(lower);
    let high = offset.saturating_add(MARKER_SNAP_MAX_BYTES).min(range.end);

    let boundary = (low..high)
        .filter(|p| is_word_boundary(source, *p))
        .min_by_key(|p| (p.abs_diff(offset), *p));

    boundary.unwrap_or(offset)
}

/// Whether byte position `p` is a word boundary in `source`: a char boundary with
/// whitespace on at least one side. See [`snap_split_point`].
fn is_word_boundary(source: &str, p: usize) -> bool {
    if !source.is_char_boundary(p) {
        return false;
    }
    let before_is_space = source
        .get(..p)
        .and_then(|s| s.chars().next_back())
        .is_some_and(char::is_whitespace);
    let after_is_space = source
        .get(p..)
        .and_then(|s| s.chars().next())
        .is_some_and(char::is_whitespace);
    before_is_space || after_is_space
}

/// An iterator adapter over [`pulldown_cmark::OffsetIter`] that injects the marker
/// spans (as raw `Event::Html`) at their DOM position: column-zero markers (and the
/// interior markers of the non-deferrable blocks) immediately before a block-level
/// `Start` tag, and a block's interior `col != 0` markers inside the rendered
/// inline flow, by splitting the `Event::Text` that contains them. Any markers left
/// after the stream ends are flushed as trailing spans.
///
/// See the module docs for the full placement rule, the identity predicate that
/// gates splitting, the exclusion contexts, and the ordering invariant.
struct MarkerInjector<'a, I> {
    inner: I,
    /// The ORIGINAL Markdown source the inner events' ranges index into. Used for
    /// the `source[range] == payload` identity predicate, for the word-boundary
    /// snap, and as the owner of the borrowed prefix/remainder slices a split
    /// emits.
    source: &'a str,
    /// Desired markers, ascending byte offset (from [`desired_markers`]).
    markers: Vec<(usize, u32, u32)>,
    /// Index of the next un-emitted marker in `markers`. Invariant: every marker
    /// below this index has been either emitted or moved to `deferred`, exactly
    /// once.
    next_marker: usize,
    /// Markers CLAIMED by a block (so `next_marker` has passed them) but not yet
    /// placed: they are waiting for the `Event::Text` that contains them. FIFO,
    /// always ascending by offset.
    deferred: VecDeque<(usize, u32, u32)>,
    /// `> 0` while inside a code block, an HTML block, a table or an image, where
    /// no marker may be emitted, deferred or split. See
    /// [`opens_no_inject_region`].
    no_inject_depth: u32,
    /// Buffered events to yield before pulling the next inner event (a block
    /// `Start` expands to its flushed markers followed by the `Start` itself; a
    /// split `Text` expands to prefix/marker/remainder).
    pending: VecDeque<Event<'a>>,
    /// Set once the inner iterator is exhausted, so the trailing-marker flush runs
    /// exactly once.
    inner_done: bool,
}

impl<'a, I> MarkerInjector<'a, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    fn new(inner: I, markers: Vec<(usize, u32, u32)>, source: &'a str) -> Self {
        Self {
            inner,
            source,
            markers,
            next_marker: 0,
            deferred: VecDeque::new(),
            no_inject_depth: 0,
            pending: VecDeque::new(),
            inner_done: false,
        }
    }

    /// Buffers ONE marker span for output.
    ///
    /// The event MUST stay `Event::Html` and must never become
    /// `Event::InlineHtml`: `html.rs:471-509`'s `raw_text` (which builds an image's
    /// `alt="…"` attribute) DROPS `Html` but escapes `InlineHtml` INTO the
    /// attribute. Emitting `Html` is therefore fail-safe — a marker that ever leaks
    /// into an image loses its anchor rather than corrupting the rendered markup.
    fn emit_marker(&mut self, line: u32, col: u32) {
        self.pending
            .push_back(Event::Html(marker_span(line, col).into()));
    }

    /// Buffers every UNCLAIMED marker with byte offset `< end` as a raw-HTML span,
    /// in source order. Used only by the trailing flush at stream end.
    fn flush_before(&mut self, end: usize) {
        while self.next_marker < self.markers.len() && self.markers[self.next_marker].0 < end {
            let (_, line, col) = self.markers[self.next_marker];
            self.emit_marker(line, col);
            self.next_marker += 1;
        }
    }

    /// Claims every marker whose offset falls before `block.end` as this block's,
    /// at the block's opening tag.
    ///
    /// A claimed marker is either EMITTED right away (today's behavior — the flush
    /// that collapses it to the block top) or moved to `deferred` for inline
    /// placement. It is deferred only when all of these hold:
    ///
    /// - `deferrable` — the block may hold interior markers back
    ///   ([`defers_interior_markers`]);
    /// - `no_inject_depth == 0` — not inside an excluded region;
    /// - `col != 0` — column-zero markers ALWAYS keep their block-top placement
    ///   (the front-end's tier-4 sweep filters on `[data-col="0"]` and depends on
    ///   their document order);
    /// - `offset > block.start` — a marker at or before the tag has nothing to sit
    ///   inside.
    ///
    /// `next_marker` advances either way, so a marker is claimed exactly once.
    fn claim_before(&mut self, block: &Range<usize>, deferrable: bool) {
        while self.next_marker < self.markers.len() && self.markers[self.next_marker].0 < block.end
        {
            let (offset, line, col) = self.markers[self.next_marker];
            if deferrable && self.no_inject_depth == 0 && col != 0 && offset > block.start {
                self.deferred.push_back((offset, line, col));
            } else {
                self.emit_marker(line, col);
            }
            self.next_marker += 1;
        }
    }

    /// Emits every deferred marker whose offset is `<= limit`. Used at a block
    /// `Start` (with the block's `range.start`) and before a `Text` event (with the
    /// text's `range.start`), so a marker that fell in a gap covered by no `Text`
    /// still lands inside its block.
    fn drain_deferred_at_or_before(&mut self, limit: usize) {
        while self.deferred.front().is_some_and(|(o, _, _)| *o <= limit) {
            if let Some((_, line, col)) = self.deferred.pop_front() {
                self.emit_marker(line, col);
            }
        }
    }

    /// Emits every deferred marker whose offset is STRICTLY `< end`. Two call
    /// sites, both passing the range of the block they are placing markers for:
    ///
    /// - a block `End`, with that `End`'s own `range.end` — so a deferred marker
    ///   never escapes the innermost block containing it, and, equally important, a
    ///   SIBLING block's marker (a container claims all of its items' markers at its
    ///   own `Start`) is not dragged into the block that happens to close first. See
    ///   [`drains_deferred`];
    /// - an EXCLUDED block's `Start` ([`opens_no_inject_region`]), with that
    ///   block's `range.end` — flushing the interior markers a container already
    ///   claimed ahead of the opening tag, since nothing may place them once the
    ///   block is open and its `End` would place them inside it.
    ///
    /// The bound is strict in both cases: `claim_before` only defers markers with
    /// `offset > block.start`, so an offset can never equal the range end of the
    /// block that owns it.
    fn drain_deferred_before(&mut self, end: usize) {
        while self.deferred.front().is_some_and(|(o, _, _)| *o < end) {
            if let Some((_, line, col)) = self.deferred.pop_front() {
                self.emit_marker(line, col);
            }
        }
    }

    /// Emits every remaining deferred marker. Used ONLY at stream end, before the
    /// trailing [`flush_before`](Self::flush_before), so nothing is ever dropped.
    fn drain_deferred_all(&mut self) {
        self.drain_deferred_before(usize::MAX);
    }

    /// Tries to place the deferred markers that fall STRICTLY inside `range` by
    /// splitting this `Text` event into `Text(prefix), Html(marker), …,
    /// Text(remainder)`.
    ///
    /// Returns `false` — the caller then emits the `Text` verbatim and the markers
    /// stay deferred for a later placement point — when:
    ///
    /// - injection is suppressed (`no_inject_depth > 0`), or
    /// - no deferred marker lies in `(range.start, range.end)`, or
    /// - the IDENTITY PREDICATE fails: `source[range] != payload`. A `Text` payload
    ///   is the source slice of its range for a real text item
    ///   (`parse.rs:2113`), but `SynthesizeText`/`SynthesizeChar` items — entity
    ///   references (`&amp;` → `"&"`), code/HTML indent padding — carry a payload
    ///   UNRELATED to the range (`parse.rs:2115-2116`). A length check is not
    ///   enough: some HTML5 named entities expand to a same-LENGTH string, so the
    ///   bytes are compared.
    ///
    /// Splitting is escaping-neutral: pulldown-cmark-escape escapes byte by byte
    /// with no cross-character state, so `escape(prefix) ++ escape(remainder)` is
    /// `escape(prefix ++ remainder)`.
    fn try_split_text(&mut self, text: &CowStr<'a>, range: &Range<usize>) -> bool {
        if self.no_inject_depth > 0 {
            return false;
        }
        // Is there anything to place, and is the range's payload trustworthy?
        if !self
            .deferred
            .front()
            .is_some_and(|(o, _, _)| *o > range.start && *o < range.end)
        {
            return false;
        }
        if self.source.get(range.start..range.end) != Some(text.as_ref()) {
            return false;
        }

        let mut cut = range.start;
        while let Some(&(offset, line, col)) = self.deferred.front() {
            if offset <= cut || offset >= range.end || !self.source.is_char_boundary(offset) {
                break;
            }
            let point = snap_split_point(self.source, range, offset, cut);
            if let Some(prefix) = self.source.get(cut..point) {
                if !prefix.is_empty() {
                    self.pending.push_back(Event::Text(prefix.into()));
                }
            }
            self.emit_marker(line, col);
            self.deferred.pop_front();
            cut = point;
        }

        if let Some(remainder) = self.source.get(cut..range.end) {
            if !remainder.is_empty() {
                self.pending.push_back(Event::Text(remainder.into()));
            }
        }
        true
    }

    /// Places every marker due at `event` and buffers `event` itself, expanding a
    /// `Text` that contains deferred markers into its split form. The whole
    /// placement rule lives here so [`Iterator::next`] stays a dispatcher.
    fn place(&mut self, event: Event<'a>, range: &Range<usize>) {
        // 1. Leave an excluded region BEFORE any drain, so a marker due right after
        //    a `</pre>` is emittable.
        if closes_no_inject_region(&event) {
            self.no_inject_depth = self.no_inject_depth.saturating_sub(1);
        }

        // 2. A block `End` drains the deferred markers that belong to THIS block
        //    (bounded by its own `range.end`), so none escapes it.
        if drains_deferred(&event) && self.no_inject_depth == 0 {
            self.drain_deferred_before(range.end);
        }

        // 3. A block `Start` first lets through anything due at or before its tag,
        //    then claims its own interior markers.
        if is_block_start(&event) {
            let opens_exclusion = opens_no_inject_region(&event);
            self.drain_deferred_at_or_before(range.start);
            if opens_exclusion {
                // Drain markers a container already deferred, ahead of the excluded block's tag; not
                // gated on `no_inject_depth`. See notes/crates/wolf-core/src/markdown.rs.md#nested-excluded-blocks
                self.drain_deferred_before(range.end);
            }
            self.claim_before(range, defers_interior_markers(&event));
            if opens_exclusion {
                self.no_inject_depth += 1;
            }
            self.pending.push_back(event);
            return;
        }

        // 4. An unsuppressed `Text` is the inline placement point: drain the markers due at or
        //    before it, then try to split it.
        if let Event::Text(text) = &event {
            if self.no_inject_depth == 0 && !self.deferred.is_empty() {
                self.drain_deferred_at_or_before(range.start);
                if self.try_split_text(text, range) {
                    return;
                }
            }
        }

        // 5. `Start(Image)` is not a block start, so its exclusion opens here.
        if opens_no_inject_region(&event) {
            self.no_inject_depth += 1;
        }

        self.pending.push_back(event);
    }
}

impl<'a, I> Iterator for MarkerInjector<'a, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Some(event);
            }
            match self.inner.next() {
                Some((event, range)) => {
                    // Every event goes through `pending`; returning one directly can reorder markers.
                    // See notes/crates/wolf-core/src/markdown.rs.md#every-event-goes-through-pending
                    self.place(event, &range);
                }
                None => {
                    if self.inner_done {
                        return None;
                    }
                    self.inner_done = true;
                    // Nothing is ever dropped: place what is still deferred, then
                    // flush every remaining marker as a trailing span.
                    self.drain_deferred_all();
                    self.flush_before(usize::MAX);
                    // Loop back to drain `pending`; if empty, the next pass returns
                    // None (inner_done is set).
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// [`super::render_html`] with the parts taken out, as every test here reads a page: none is
    /// of the parts, which `tests/markdown_parts.rs` covers.
    fn render_html(source: &str, theme: PreviewTheme) -> String {
        parts::without_parts(&super::render_html(source, theme))
    }

    /// [`super::render_html_with_highlights`] with the parts taken out, as [`render_html`].
    fn render_html_with_highlights(
        source: &str,
        theme: PreviewTheme,
        code_highlights: &[Option<BlockHighlight>],
    ) -> String {
        parts::without_parts(&super::render_html_with_highlights(
            source,
            theme,
            code_highlights,
        ))
    }

    /// `desired_markers` emits one column-zero marker per hard line, in ascending
    /// byte order, for a simple three-line source.
    #[test]
    fn desired_markers_one_per_line() {
        let markers = desired_markers("# Title\n\nHello");
        let zero_cols: Vec<_> = markers
            .iter()
            .filter(|(_, _, c)| *c == 0)
            .map(|(_, l, _)| *l)
            .collect();
        assert_eq!(zero_cols, vec![1, 2, 3], "one wl-L-0 marker per hard line");
        // Ascending byte offset.
        let offsets: Vec<_> = markers.iter().map(|(b, _, _)| *b).collect();
        let mut sorted = offsets.clone();
        sorted.sort_unstable();
        assert_eq!(offsets, sorted, "markers must be in ascending byte order");
    }

    /// A line of exactly `MARKER_COLUMN_STRIDE` characters earns no `-100` marker
    /// (100 is not strictly `< 100`); a longer line does.
    #[test]
    fn per_hundred_marker_only_past_the_stride() {
        let at_stride = "a".repeat(MARKER_COLUMN_STRIDE);
        let markers = desired_markers(&at_stride);
        assert!(
            !markers
                .iter()
                .any(|(_, _, c)| *c as usize == MARKER_COLUMN_STRIDE),
            "a line of exactly {MARKER_COLUMN_STRIDE} chars earns no -100 marker"
        );

        let past_stride = "a".repeat(MARKER_COLUMN_STRIDE + 1);
        let markers = desired_markers(&past_stride);
        assert!(
            markers
                .iter()
                .any(|(_, _, c)| *c as usize == MARKER_COLUMN_STRIDE),
            "a line longer than {MARKER_COLUMN_STRIDE} chars earns a -100 marker"
        );
    }

    /// The per-100-column byte offset is a CHARACTER offset: for a line of
    /// 2-byte characters the `-100` marker's byte offset is `200`, not `100`.
    #[test]
    fn per_hundred_marker_uses_character_columns() {
        // 120 two-byte characters (U+00E9 é = 0xC3 0xA9): char_len 120 > stride.
        let line = "é".repeat(120);
        let markers = desired_markers(&line);
        let hundred = markers
            .iter()
            .find(|(_, _, c)| *c as usize == MARKER_COLUMN_STRIDE)
            .expect("a 120-char line earns a -100 marker");
        assert_eq!(
            hundred.0,
            MARKER_COLUMN_STRIDE * 2,
            "the -100 char column sits at byte 200 on a 2-byte-per-char line"
        );
    }

    /// `render_html` wraps the body and renders the Markdown.
    #[test]
    fn render_html_smoke() {
        let html = render_html("# Hi\n\ntext", PreviewTheme::Traditional);
        assert!(html.to_ascii_lowercase().contains("<!doctype html"));
        assert!(html.contains(r#"class="wolf-markdown""#));
        assert!(html.contains("<h1"));
        assert!(html.contains(r#"id="wl-1-0""#));
    }

    /// A fresh, empty dedup map, so each `slugify` case starts from a clean
    /// `seen` count (except the dedup test, which threads one map across calls).
    fn fresh_seen() -> HashMap<String, u32> {
        HashMap::new()
    }

    /// The common case: lowercase and space→hyphen (`slugify` steps 1-2).
    #[test]
    fn slugify_basic() {
        let mut seen = fresh_seen();
        assert_eq!(slugify("Hello World", &mut seen), "hello-world");
    }

    /// Punctuation is DROPPED (not hyphenated); whitespace becomes a hyphen and
    /// is NOT collapsed, so `"Foo, Bar!"` → `"foo-bar"` and `"C++ & Rust"` →
    /// `"c--rust"` (the comma/`+`/`&`/`!` drop, the surrounding spaces stay).
    #[test]
    fn slugify_drops_punctuation() {
        let mut seen = fresh_seen();
        assert_eq!(slugify("Foo, Bar!", &mut seen), "foo-bar");

        let mut seen = fresh_seen();
        assert_eq!(slugify("C++ & Rust", &mut seen), "c--rust");
    }

    /// An existing hyphen in the source text is preserved verbatim (`slugify` step 2: `'-'`
    /// → push `'-'`), never doubled or collapsed.
    #[test]
    fn slugify_keeps_existing_hyphens() {
        let mut seen = fresh_seen();
        assert_eq!(slugify("multi-word title", &mut seen), "multi-word-title");
    }

    /// Code-span text participates in the slug (the accumulator includes
    /// `Event::Code`), so the accumulated `"foo"` slugs to `"foo"`.
    #[test]
    fn slugify_code_span() {
        let mut seen = fresh_seen();
        assert_eq!(slugify("foo", &mut seen), "foo");
    }

    /// Unicode is RETAINED and lowercased (full Unicode `to_lowercase`), so
    /// `"Café Ω"` → `"café-ω"` (slugs are Unicode-preserving by design).
    #[test]
    fn slugify_unicode() {
        let mut seen = fresh_seen();
        assert_eq!(slugify("Café Ω", &mut seen), "café-ω");
    }

    /// A heading that strips to nothing (all punctuation) falls back to the base
    /// `"section"` (`slugify` step 3).
    #[test]
    fn slugify_empty_after_strip() {
        let mut seen = fresh_seen();
        assert_eq!(slugify("!!!", &mut seen), "section");
    }

    /// Duplicate headings dedup against the SHARED `seen` map in document order:
    /// the first `"Intro"` → `"intro"`, the second → `"intro-1"`, the third →
    /// `"intro-2"` (`slugify` step 4).
    #[test]
    fn slugify_dedup() {
        let mut seen = fresh_seen();
        assert_eq!(slugify("Intro", &mut seen), "intro");
        assert_eq!(slugify("Intro", &mut seen), "intro-1");
        assert_eq!(slugify("Intro", &mut seen), "intro-2");
    }

    /// `render_html` emits a computed slug `id` on the heading (with
    /// `ENABLE_HEADING_ATTRIBUTES` on and the auto-slug pipeline wired in).
    #[test]
    fn render_html_heading_has_id() {
        let html = render_html("# Alpha Heading\n", PreviewTheme::Traditional);
        assert!(
            html.contains(r#"id="alpha-heading""#),
            "a heading must carry its computed slug id: {html}"
        );
    }

    /// An explicit `{#custom}` id is honored verbatim; it is also REGISTERED
    /// in `seen`, so a later auto-slug that would collide suffixes around it
    /// (`"# Custom"` → `id="custom-1"`).
    #[test]
    fn render_html_explicit_heading_id() {
        let html = render_html("# Title {#custom}\n", PreviewTheme::Traditional);
        assert!(
            html.contains(r#"id="custom""#),
            "an explicit {{#custom}} id must be honored verbatim: {html}"
        );

        let html = render_html("# Title {#custom}\n\n# Custom\n", PreviewTheme::Traditional);
        assert!(
            html.contains(r#"id="custom""#),
            "the explicit id stays verbatim: {html}"
        );
        assert!(
            html.contains(r#"id="custom-1""#),
            "the later auto-slug colliding with the explicit id must suffix to custom-1: {html}"
        );
    }

    /// The heading-slug id and the invisible `wl-{L}-{C}` source marker coexist:
    /// adding heading ids must not displace the marker injector's spans.
    #[test]
    fn render_html_marker_still_present() {
        let html = render_html("# Alpha Heading\n", PreviewTheme::Traditional);
        assert!(
            html.contains(r#"id="alpha-heading""#),
            "the heading slug id must be present: {html}"
        );
        assert!(
            html.contains(r#"id="wl-1-0""#),
            "the source marker must still be present alongside the heading id: {html}"
        );
    }

    /// Inline `$...$` LaTeX math is rendered to inline MathML (`<math`…`</math>`),
    /// and the raw `$e=mc^2$` source literal no longer appears in the output.
    /// Assertions key off the STABLE MathML contract (`<math`/`</math>`), not the
    /// exact markup pulldown-latex emits.
    #[test]
    fn inline_math_renders_mathml() {
        let html = render_html("$e=mc^2$\n", PreviewTheme::Traditional);
        assert!(
            html.contains("<math"),
            "inline math must render a <math> element: {html}"
        );
        assert!(
            html.contains("</math>"),
            "inline math must close its <math> element: {html}"
        );
        assert!(
            !html.contains("$e=mc^2$"),
            "the raw `$e=mc^2$` LaTeX literal must not survive into the output: {html}"
        );
    }

    /// Display `$$...$$` math renders a BLOCK-mode `<math display="block">` element.
    #[test]
    fn display_math_is_block() {
        let html = render_html("$$\\int_0^1 x\\,dx$$\n", PreviewTheme::Traditional);
        assert!(
            html.contains("display=\"block\""),
            "display math must render `display=\"block\"` on its <math> element: {html}"
        );
    }

    /// The generated MathML passes through as RAW HTML — a literal `<math`, not the
    /// escaped `&lt;math` — proving the math events are emitted verbatim and not
    /// double-escaped by the HTML writer.
    #[test]
    fn math_not_double_escaped() {
        let html = render_html("$e=mc^2$\n", PreviewTheme::Traditional);
        assert!(
            html.contains("<math"),
            "the MathML must appear as raw HTML (`<math`), not escaped: {html}"
        );
        assert!(
            !html.contains("&lt;math"),
            "the MathML must NOT be double-escaped into `&lt;math`: {html}"
        );
    }

    /// Each Source family is inlined as an upright and an italic `@font-face` over the `200 900`
    /// variable weight range, and iA Writer Mono S as its four static faces, each as a base64
    /// `data:` woff2 URI, so preview rendering never depends on a host-installed font.
    #[test]
    fn text_font_faces_present() {
        let source = [
            ("SOURCE_SERIF_FACES", SOURCE_SERIF_FACES, "Source Serif 4"),
            ("SOURCE_SANS_FACES", SOURCE_SANS_FACES, "Source Sans 3"),
            ("SOURCE_CODE_FACES", SOURCE_CODE_FACES, "Source Code Pro"),
        ];
        let mut heads = Vec::new();
        for (name, faces, family) in source {
            for style in ["normal", "italic"] {
                heads.push((name, faces, family, "200 900", style));
            }
        }
        for weight in ["400", "700"] {
            for style in ["normal", "italic"] {
                let faces = IA_WRITER_MONO_FACES;
                heads.push((
                    "IA_WRITER_MONO_FACES",
                    faces,
                    "iA Writer Mono S",
                    weight,
                    style,
                ));
            }
        }
        for (name, faces, family, weight, style) in heads {
            let head = format!(
                "@font-face{{font-family:'{family}';font-weight:{weight};font-style:{style};\
                 font-display:swap;src:url('data:font/woff2;base64,"
            );
            assert!(
                faces.contains(&head),
                "{name} must carry the rule head `{head}`"
            );
        }
    }

    /// The bundled Latin Modern Math font is inlined as a base64 `data:` woff2 URI so
    /// MathML rendering is pinned to a bundled math font (no host-installed font).
    #[test]
    fn math_font_present() {
        let html = render_html("$e=mc^2$\n", PreviewTheme::Traditional);
        assert!(
            html.contains("Latin Modern Math"),
            "the document must pin MathML to the bundled `Latin Modern Math` font: {html}"
        );
        assert!(
            html.contains("data:font/woff2;base64,"),
            "the math font must be inlined as a base64 data:font/woff2 URI: {html}"
        );
    }

    /// Malformed LaTeX (here, a `\frac` missing its second argument) degrades
    /// gracefully: `pulldown-latex` does not error but renders a `<merror>` MathML
    /// node, so `render_html` must NOT panic and must still emit a valid full
    /// document containing a `<math` element.
    #[test]
    fn malformed_latex_degrades_without_panic() {
        let html = render_html("$\\frac{1}$\n", PreviewTheme::Traditional);
        assert!(
            html.to_ascii_lowercase().contains("<!doctype html"),
            "malformed math must still yield a valid full document: {html}"
        );
        assert!(
            html.contains(r#"class="wolf-markdown""#),
            "malformed math must still yield the wolf-markdown body wrapper: {html}"
        );
        assert!(
            html.contains("<math"),
            "malformed math must still render a MathML `<math` element: {html}"
        );
    }

    /// A source marker (`wolf-src`) is never injected INSIDE a `<math>` element,
    /// which would corrupt the MathML. Checked robustly by scanning the substring
    /// between the first `<math` and the following `</math>` for any `wolf-src` span.
    #[test]
    fn marker_not_inside_math() {
        let html = render_html("$x=1$ and text\n", PreviewTheme::Traditional);
        let math_start = html
            .find("<math")
            .unwrap_or_else(|| panic!("missing <math> element in: {html}"));
        let after_start = &html[math_start..];
        let math_end = after_start
            .find("</math>")
            .unwrap_or_else(|| panic!("missing </math> close in: {html}"));
        let math_span = &after_start[..math_end];
        assert!(
            !math_span.contains("wolf-src"),
            "no `wolf-src` marker span may appear inside the <math> element: {math_span}"
        );
    }

    // Code-block highlighting. `start_col`/`end_col` are half-open byte columns; `row` is
    // 0-based within `text.split('\n')`.

    /// A single fenced ```` ```go ```` block enumerates to one `CodeBlockInfo` whose
    /// `lang` is the lowercased info-string token and whose `text` is the block body
    /// INCLUDING the trailing newline pulldown-cmark yields.
    #[test]
    fn code_blocks_enumerates_lang_and_text() {
        let blocks = code_blocks("# H\n\n```go\npackage main\n```\n");
        assert_eq!(blocks.len(), 1, "exactly one fenced code block: {blocks:?}");
        assert_eq!(
            blocks[0].lang.as_deref(),
            Some("go"),
            "the fenced info-string language, lowercased: {blocks:?}"
        );
        assert_eq!(
            blocks[0].text, "package main\n",
            "the block text is the concatenated body incl. the trailing newline: {blocks:?}"
        );
    }

    /// `code_blocks` enumerates every fenced AND indented block in DOCUMENT ORDER;
    /// an indented block (no info string) carries `lang == None`.
    #[test]
    fn code_blocks_document_order_and_indented() {
        // A fenced go block, a 4-space indented block, then a fenced rust block.
        let source = "```go\na\n```\n\n    indented\n\n```rust\nb\n```\n";
        let blocks = code_blocks(source);
        let langs: Vec<Option<&str>> = blocks.iter().map(|b| b.lang.as_deref()).collect();
        assert_eq!(
            langs,
            vec![Some("go"), None, Some("rust")],
            "blocks enumerate in document order; the indented block has no lang: {blocks:?}"
        );
    }

    /// A bare fence (no info string) has `lang == None`.
    #[test]
    fn code_blocks_bare_fence_is_none() {
        let blocks = code_blocks("```\nplain text\n```\n");
        assert_eq!(blocks.len(), 1, "one bare fenced block: {blocks:?}");
        assert_eq!(
            blocks[0].lang, None,
            "a bare fence carries no language: {blocks:?}"
        );
    }

    /// With highlight data for the block, the interior code is emitted as inline
    /// styled `<span>`s in the EXACT `style_css` order, still wrapped in the plain
    /// `<pre><code class="language-go">`.
    #[test]
    fn render_html_with_highlights_emits_styled_spans() {
        let src = "```go\npackage foo\n```\n";
        let block = BlockHighlight {
            spans: vec![HighlightSpan {
                row: 0,
                start_col: 0,
                end_col: 7,
                style: HighlightStyle {
                    color: Some(0x00FF_8800),
                    bold: true,
                    italic: false,
                    underline: false,
                },
            }],
        };
        let html = render_html_with_highlights(src, PreviewTheme::Traditional, &[Some(block)]);
        assert!(
            html.contains(r#"<span style="color:#ff8800;font-weight:bold;">package</span>"#),
            "the `package` token must render as an inline-styled span (color + bold): {html}"
        );
        assert!(
            html.contains("<pre"),
            "the highlighted block must still be wrapped in <pre>: {html}"
        );
        assert!(
            html.contains(r#"class="language-go""#),
            "the highlighted block must keep its `class=\"language-go\"`: {html}"
        );
    }

    /// The highlighted interior text is HTML-ESCAPED — both the span-covered token
    /// and the surrounding gap text — so `<`/`&`/`>` become `&lt;`/`&amp;`/`&gt;`
    /// and never survive raw.
    #[test]
    fn render_html_with_highlights_escapes_text() {
        let src = "```go\nx < y & z > w\n```\n";
        // A span over the leading `x`, so both the span body and the gap text pass
        // through the escaper.
        let block = BlockHighlight {
            spans: vec![HighlightSpan {
                row: 0,
                start_col: 0,
                end_col: 1,
                style: HighlightStyle {
                    color: Some(0x0000_FF00),
                    bold: false,
                    italic: false,
                    underline: false,
                },
            }],
        };
        let html = render_html_with_highlights(src, PreviewTheme::Traditional, &[Some(block)]);
        assert!(
            html.contains("&lt;"),
            "`<` must be escaped to `&lt;`: {html}"
        );
        assert!(
            html.contains("&amp;"),
            "`&` must be escaped to `&amp;`: {html}"
        );
        assert!(
            html.contains("&gt;"),
            "`>` must be escaped to `&gt;`: {html}"
        );
        assert!(
            !html.contains("x < y"),
            "the raw `<` must not survive unescaped: {html}"
        );
        assert!(
            !html.contains("z > w"),
            "the raw `>` must not survive unescaped: {html}"
        );
    }

    /// A `None` highlight slot for a block renders it PLAIN — byte-identical body to
    /// the 3-arg `render_html`, with no inline `<span style=` anywhere.
    #[test]
    fn render_html_with_highlights_none_is_plain() {
        let src = "```go\npackage foo\n```\n";
        let plain = render_html(src, PreviewTheme::Traditional);
        let with = render_html_with_highlights(src, PreviewTheme::Traditional, &[None]);
        assert_eq!(
            with, plain,
            "a `None` highlight slot must reproduce the plain render exactly"
        );
        assert!(
            !with.contains("<span style="),
            "a `None` highlight slot must emit no inline-styled span: {with}"
        );
    }

    /// An EMPTY highlight slice makes every block plain — `render_html_with_highlights`
    /// with `&[]` is byte-for-byte identical to `render_html` for a doc with a code
    /// block (the delegation contract that gives existing call sites zero churn).
    #[test]
    fn render_html_empty_highlights_matches_render_html() {
        let src = "# H\n\n```go\npackage main\nfunc f() {}\n```\n";
        let empty = render_html_with_highlights(src, PreviewTheme::Traditional, &[]);
        let plain = render_html(src, PreviewTheme::Traditional);
        assert_eq!(
            empty, plain,
            "render_html_with_highlights(src, .., &[]) must byte-equal render_html(src, ..)"
        );
    }

    /// A highlighted block still carries NO `wolf-src` marker inside its `<pre>`
    /// (markers collapse to before the block), while the line's `wl-1-0` anchor
    /// still exists elsewhere in the document.
    #[test]
    fn highlighted_block_has_no_marker_inside_pre() {
        let src = "# H\n\n```go\npackage main\nfunc f() {}\n```\n";
        let block = BlockHighlight {
            spans: vec![HighlightSpan {
                row: 0,
                start_col: 0,
                end_col: 7,
                style: HighlightStyle {
                    color: Some(0x0000_FF00),
                    bold: false,
                    italic: false,
                    underline: false,
                },
            }],
        };
        let html = render_html_with_highlights(src, PreviewTheme::Traditional, &[Some(block)]);
        let pre_start = html
            .find("<pre")
            .unwrap_or_else(|| panic!("missing <pre> for the highlighted block in: {html}"));
        let pre_end = html
            .find("</pre>")
            .unwrap_or_else(|| panic!("missing </pre> in: {html}"));
        let inside = &html[pre_start..pre_end];
        assert!(
            !inside.contains("wolf-src"),
            "no `wolf-src` marker span may appear inside the highlighted <pre>: {inside}"
        );
        assert!(
            html.contains(r#"id="wl-1-0""#),
            "the first hard line's `wl-1-0` anchor must still exist elsewhere: {html}"
        );
    }

    /// Deliberately MALFORMED highlight data — overlapping and out-of-range spans —
    /// must not panic and must still emit well-formed, NON-NESTED spans (the
    /// defensive clamp/overlap guard in `build_highlighted_html`).
    #[test]
    fn render_html_with_highlights_defensive_overlap() {
        let src = "```go\npackage foo\n```\n";
        // Row 0 is "package foo" (len 11). These spans overlap each other and the
        // last runs past the line end — the renderer must cope.
        let block = BlockHighlight {
            spans: vec![
                HighlightSpan {
                    row: 0,
                    start_col: 0,
                    end_col: 7,
                    style: HighlightStyle {
                        color: Some(0x0000_FF00),
                        bold: false,
                        italic: false,
                        underline: false,
                    },
                },
                HighlightSpan {
                    row: 0,
                    start_col: 3,
                    end_col: 10,
                    style: HighlightStyle {
                        color: Some(0x00FF_0000),
                        bold: false,
                        italic: false,
                        underline: false,
                    },
                },
                HighlightSpan {
                    row: 0,
                    start_col: 5,
                    end_col: 999,
                    style: HighlightStyle {
                        color: Some(0x0000_00FF),
                        bold: false,
                        italic: false,
                        underline: false,
                    },
                },
            ],
        };
        // Must not panic.
        let html = render_html_with_highlights(src, PreviewTheme::Traditional, &[Some(block)]);
        let pre_start = html
            .find("<pre")
            .unwrap_or_else(|| panic!("missing <pre> in: {html}"));
        let pre_end = html
            .find("</pre>")
            .unwrap_or_else(|| panic!("missing </pre> in: {html}"));
        let inside = &html[pre_start..pre_end];

        // `match_indices("<span")` never matches the `</span>` close (its char after
        // `<` is `/`), so opens counts only span openings.
        let opens = inside.matches("<span").count();
        let closes = inside.matches("</span>").count();
        assert_eq!(
            opens, closes,
            "every highlight <span> must be closed (well-formed): {inside}"
        );

        // Non-nested: walking the interleaved open/close tags in position order, the
        // depth must never exceed 1 and must return to 0.
        let mut events: Vec<(usize, i32)> = Vec::new();
        events.extend(inside.match_indices("<span").map(|(i, _)| (i, 1)));
        events.extend(inside.match_indices("</span>").map(|(i, _)| (i, -1)));
        events.sort_by_key(|(i, _)| *i);
        let mut depth = 0i32;
        for (_, delta) in events {
            depth += delta;
            assert!(
                (0..=1).contains(&depth),
                "highlight spans must not nest (depth {depth}): {inside}"
            );
        }
        assert_eq!(depth, 0, "highlight spans must balance: {inside}");
    }

    // Inline-level marker anchoring.
    // See notes/wolf-core/preview.md#the-preview-position-marker-contract

    /// The rendered document's `<body …>` INNER html: the slice between the body
    /// start tag's `>` and the closing `</body>`.
    ///
    /// Every assertion in this section goes through it, because the `<style>`
    /// block mentions `.wolf-src`, `p`, `pre`, `table`, … and would otherwise
    /// poison a bare `contains`/`find` on the whole document.
    fn body_of(html: &str) -> &str {
        let open = html
            .find("<body")
            .unwrap_or_else(|| panic!("the rendered document must contain a <body>: {html}"));
        let open_end = html[open..]
            .find('>')
            .unwrap_or_else(|| panic!("the <body> start tag must be closed: {html}"));
        let start = open + open_end + 1;
        let end = html[start..]
            .find("</body>")
            .unwrap_or_else(|| panic!("the <body> must be closed: {html}"));
        &html[start..start + end]
    }

    /// `s` with every `<span class="wolf-src" …></span>` anchor removed, leaving
    /// only the markup the anchors are woven into.
    ///
    /// The whole point of inline anchoring is that it changes DOM PLACEMENT and
    /// nothing else, so stripping the anchors must reproduce a vanilla render.
    fn strip_marker_spans(s: &str) -> String {
        const OPEN: &str = "<span class=\"wolf-src\"";
        const CLOSE: &str = "</span>";

        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(at) = rest.find(OPEN) {
            out.push_str(&rest[..at]);
            let after = &rest[at..];
            let close = after
                .find(CLOSE)
                .unwrap_or_else(|| panic!("an anchor span must be closed by `</span>`: {after}"));
            rest = &after[close + CLOSE.len()..];
        }
        out.push_str(rest);
        out
    }

    /// `s` without its unit comments and `data-wolf-unit` attributes; [`strip_marker_spans`]
    /// strips the unit spans and the key's span with the position markers.
    fn strip_unit_tags(s: &str) -> String {
        let mut out = s.to_owned();
        for (open, close) in [
            ("<!--wolf-unit ", "-->"),
            ("<!--/wolf-unit ", "-->"),
            (" data-wolf-unit=\"", "\""),
        ] {
            let mut kept = String::with_capacity(out.len());
            let mut rest = out.as_str();
            while let Some(at) = rest.find(open) {
                kept.push_str(&rest[..at]);
                let after = &rest[at + open.len()..];
                let len = after
                    .find(close)
                    .unwrap_or_else(|| panic!("a unit tag must be closed by `{close}`: {after}"));
                rest = &after[len + close.len()..];
            }
            kept.push_str(rest);
            out = kept;
        }
        out
    }

    /// A single-line paragraph longer than two strides puts its `wl-1-100` and
    /// `wl-1-200` anchors INSIDE the `<p>` (in source order), while `wl-1-0` keeps
    /// its block-top placement before the `<p>`. This is what an interior anchor is
    /// for: a cursor near the end of the line must resolve to a rect deep in the
    /// paragraph, not to the paragraph's top.
    #[test]
    fn column_marker_lands_inside_the_paragraph() {
        // `"lorem ipsum "` is 12 characters, so this is one 240-character hard line.
        let source = "lorem ipsum ".repeat(20);
        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let p_open = body
            .find(&format!("<p data-wolf-unit=\"1-1 {}\">", unit_key()))
            .unwrap_or_else(|| panic!("the long line must render one <p> tagged 1-1: {body}"));
        let p_close = body
            .find("</p>")
            .unwrap_or_else(|| panic!("the <p> must be closed: {body}"));
        let zero = body
            .find(r#"id="wl-1-0""#)
            .unwrap_or_else(|| panic!("missing the `wl-1-0` anchor: {body}"));
        let hundred = body
            .find(r#"id="wl-1-100""#)
            .unwrap_or_else(|| panic!("missing the `wl-1-100` anchor: {body}"));
        let two_hundred = body
            .find(r#"id="wl-1-200""#)
            .unwrap_or_else(|| panic!("missing the `wl-1-200` anchor: {body}"));

        assert!(
            zero < p_open,
            "the column-ZERO anchor keeps its block-top placement: `wl-1-0` at \
             {zero} must precede the <p> at {p_open}: {body}"
        );
        assert!(
            p_open < hundred && hundred < p_close,
            "`wl-1-100` (at {hundred}) must sit INSIDE the paragraph's inline \
             content (<p> at {p_open}, </p> at {p_close}): {body}"
        );
        assert!(
            p_open < two_hundred && two_hundred < p_close,
            "`wl-1-200` (at {two_hundred}) must sit INSIDE the paragraph's inline \
             content (<p> at {p_open}, </p> at {p_close}): {body}"
        );
        assert!(
            hundred < two_hundred,
            "the interior anchors must stay in source order: `wl-1-100` at \
             {hundred} must precede `wl-1-200` at {two_hundred}: {body}"
        );
    }

    /// The split point SNAPS to the nearest word boundary (so no glyph-shaping
    /// pair is broken by the inline box), while the anchor's `id` / `data-line` /
    /// `data-col` stay at the EXACT `(L, C)`.
    ///
    /// Fixture arithmetic for `"lorem ipsum ".repeat(20)` (12 ASCII characters per
    /// repeat, so byte offset == character column):
    ///
    /// - Repeat #9 covers bytes `96..108` = `l o r e m ␠ i p s u m ␠`. Column 100 is
    ///   therefore the `m` that ENDS `lorem`. The nearest word boundary is byte 101
    ///   (the space starts there), 1 byte away — the alternatives are 102 (distance
    ///   2), 96 and 95 (distances 4 and 5). So the split snaps FORWARD to 101 and
    ///   the anchor lands between `lorem` and `␠ipsum`.
    /// - Repeat #17 covers bytes `192..204`. Column 200 is the `s` of `ipsum`
    ///   (`i`=198, `p`=199, `s`=200). The nearest boundary is byte 198 (the space at
    ///   197 ends there), 2 bytes away; 197 and 203 are both 3 away. So the split
    ///   snaps BACKWARD to 198 and the anchor lands between `lorem␠` and `ipsum`.
    ///
    /// The two directions are asserted together on purpose: a splitter that only
    /// ever scanned forward (or only backward) would pass one and fail the other.
    #[test]
    fn split_snaps_to_the_nearest_word_boundary() {
        let source = "lorem ipsum ".repeat(20);
        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let snapped_forward = format!("lorem{} ipsum", marker_span(1, 100));
        assert!(
            body.contains(&snapped_forward),
            "the `wl-1-100` anchor must snap FORWARD from column 100 (the `m` \
             ending `lorem`) to the word boundary one byte later, landing between \
             `lorem` and ` ipsum` — expected the substring `{snapped_forward}` \
             in: {body}"
        );

        let snapped_backward = format!("lorem {}ipsum", marker_span(1, 200));
        assert!(
            body.contains(&snapped_backward),
            "the `wl-1-200` anchor must snap BACKWARD from column 200 (the `s` of \
             `ipsum`) to the word boundary two bytes earlier, landing between \
             `lorem ` and `ipsum` — expected the substring `{snapped_backward}` \
             in: {body}"
        );
    }

    /// With no word boundary anywhere in the snap window, the split happens at
    /// the EXACT byte offset. A 300-`a` paragraph therefore renders as three
    /// 100-character runs separated by the two interior anchors — asserted as an
    /// exact body, so nothing else may be inserted, duplicated or dropped.
    ///
    /// The `\n` after `</p>` is pulldown-cmark's: `TagEnd::Paragraph` (`html.rs:394-396`)
    /// always writes `"</p>\n"`, anchors or not.
    #[test]
    fn unbroken_token_splits_at_the_exact_offset() {
        const RUNS: usize = 3;
        let chunk = "a".repeat(MARKER_COLUMN_STRIDE);
        let source = chunk.repeat(RUNS);

        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let expected = format!(
            "{key}{zero}<p data-wolf-unit=\"1-1 {k}\">{chunk}{hundred}{chunk}{two_hundred}{chunk}</p>\n",
            key = key_span(),
            zero = marker_span(1, 0),
            k = unit_key(),
            hundred = marker_span(1, 100),
            two_hundred = marker_span(1, 200),
        );
        assert_eq!(
            body, expected,
            "a 300-character unbroken token has no word boundary within the snap \
             window, so each interior anchor must split the text at its EXACT \
             column offset (100 and 200), leaving three untouched 100-character \
             runs and the column-zero anchor still ahead of the <p>, after the key's \
             span that opens every body"
        );
    }

    /// Several markers inside ONE `Event::Text` all get placed — each exactly
    /// once, at strictly increasing positions, all within the paragraph. This is
    /// the split loop's guard against emitting a marker twice, dropping the tail of
    /// the queue, or letting two markers collapse onto the same point.
    #[test]
    fn markers_in_one_text_event_stay_ordered_and_unique() {
        const RUNS: usize = 4;
        const TAIL: usize = 50;
        let source = "a".repeat(RUNS * MARKER_COLUMN_STRIDE + TAIL);

        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let p_open = body
            .find(&format!("<p data-wolf-unit=\"1-1 {}\">", unit_key()))
            .unwrap_or_else(|| panic!("the long line must render one <p> tagged 1-1: {body}"));
        let p_close = body
            .find("</p>")
            .unwrap_or_else(|| panic!("the <p> must be closed: {body}"));

        let mut previous = p_open;
        for col in 1..=RUNS {
            let id = format!(r#"id="wl-1-{}""#, col * MARKER_COLUMN_STRIDE);
            assert_eq!(
                body.matches(&id).count(),
                1,
                "`{id}` must be emitted EXACTLY once: {body}"
            );
            let idx = body
                .find(&id)
                .unwrap_or_else(|| panic!("missing the `{id}` anchor: {body}"));
            assert!(
                previous < idx && idx < p_close,
                "`{id}` (at {idx}) must sit inside the paragraph and after the \
                 previous anchor (at {previous}, </p> at {p_close}): {body}"
            );
            previous = idx;
        }
    }

    /// Column-ZERO markers keep their block placement — a three-hard-line
    /// paragraph still collapses all three `wl-{L}-0` anchors to before the single
    /// `<p>`. The front-end's tier-4 sweep filters on `[data-col="0"]` and depends
    /// on exactly this.
    #[test]
    fn column_zero_markers_keep_block_placement() {
        let html = render_html("foo\nbar\nbaz", PreviewTheme::Traditional);
        let body = body_of(&html);

        let p_open = body
            .find(&format!("<p data-wolf-unit=\"1-3 {}\">", unit_key()))
            .unwrap_or_else(|| panic!("the three lines must render one <p> tagged 1-3: {body}"));
        for line in 1..=3u32 {
            let id = format!(r#"id="wl-{line}-0""#);
            let idx = body
                .find(&id)
                .unwrap_or_else(|| panic!("missing the `{id}` anchor: {body}"));
            assert!(
                idx < p_open,
                "`{id}` (at {idx}) must still collapse to before the <p> (at \
                 {p_open}): {body}"
            );
        }
    }

    /// A PLAIN (unhighlighted) fenced code block still yields `Event::Text`, and
    /// inside a fence one `Text` event can span a whole line including its `\n` — so
    /// without the code-block exclusion an interior column marker would be "strictly
    /// inside" it and would corrupt the rendered code. Nothing may land in `<pre>`,
    /// and the marker must still exist elsewhere (never dropped).
    #[test]
    fn plain_code_block_takes_no_inline_marker() {
        let code_line = "x".repeat(2 * MARKER_COLUMN_STRIDE);
        // Hard lines: 1 = "```", 2 = the 200-character body line, 3 = "code two",
        // 4 = "```", 5 = "" (the trailing newline).
        let source = format!("```\n{code_line}\ncode two\n```\n");

        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let pre_start = body
            .find("<pre")
            .unwrap_or_else(|| panic!("missing <pre> for the fenced block: {body}"));
        let pre_end = body
            .find("</pre>")
            .unwrap_or_else(|| panic!("missing </pre>: {body}"));
        let inside = &body[pre_start..pre_end];
        assert!(
            !inside.contains("wolf-src"),
            "no `wolf-src` anchor may be split into a plain <pre><code>: {inside}"
        );
        assert!(
            !inside.contains("wl-"),
            "no `wl-` anchor id may appear inside a plain <pre><code>: {inside}"
        );
        assert!(
            body.contains(r#"id="wl-2-100""#),
            "the code line's `wl-2-100` anchor must still EXIST outside the <pre> \
             (excluded from the block, not dropped): {body}"
        );
    }

    /// The HIGHLIGHTED path is the other half of the code-block exclusion.
    /// `CodeHighlighter` rewrites the block interior to a single `Event::InlineHtml`
    /// (never splittable) but passes `Start`/`End(CodeBlock)` through, so the
    /// exclusion depth still brackets the block.
    #[test]
    fn highlighted_code_block_takes_no_inline_marker() {
        const HIGHLIGHT_END_COL: u32 = 10;
        let code_line = "x".repeat(2 * MARKER_COLUMN_STRIDE);
        let source = format!("```go\n{code_line}\ncode two\n```\n");
        let block = BlockHighlight {
            spans: vec![HighlightSpan {
                row: 0,
                start_col: 0,
                end_col: HIGHLIGHT_END_COL,
                style: HighlightStyle {
                    color: Some(0x0000_FF00),
                    bold: false,
                    italic: false,
                    underline: false,
                },
            }],
        };

        let html = render_html_with_highlights(&source, PreviewTheme::Traditional, &[Some(block)]);
        let body = body_of(&html);

        let pre_start = body
            .find("<pre")
            .unwrap_or_else(|| panic!("missing <pre> for the highlighted block: {body}"));
        let pre_end = body
            .find("</pre>")
            .unwrap_or_else(|| panic!("missing </pre>: {body}"));
        let inside = &body[pre_start..pre_end];
        assert!(
            !inside.contains("wolf-src"),
            "no `wolf-src` anchor may land inside a HIGHLIGHTED <pre><code>: {inside}"
        );
        assert!(
            !inside.contains("wl-"),
            "no `wl-` anchor id may appear inside a HIGHLIGHTED <pre><code>: {inside}"
        );
        assert!(
            inside.contains("<span style="),
            "fixture sanity: the block must actually be highlighted (inline-styled \
             spans present): {inside}"
        );
        assert!(
            body.contains(r#"id="wl-2-100""#),
            "the code line's `wl-2-100` anchor must still EXIST outside the <pre>: {body}"
        );
    }

    /// Image alt text is a VERIFIED corruption hazard. `html.rs`'s `raw_text()`
    /// (used to build the `alt` attribute) DROPS `Event::Html` outright and escapes
    /// `Event::Text`/`InlineHtml` into the attribute — so a marker leaking into an
    /// image would either vanish (breaking its id's existence guarantee) or be
    /// baked into `alt="…"`. Neither may happen: the anchor must stay out of the
    /// `<img …/>` tag AND still exist in the document.
    #[test]
    fn image_alt_text_keeps_its_marker_out_of_the_attribute() {
        // `"alt word "` is 9 characters, so the alt text spans source bytes
        // 2..182 and character column 100 falls well inside it.
        let source = format!("![{}](i.png)", "alt word ".repeat(20));
        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let img_start = body
            .find("<img")
            .unwrap_or_else(|| panic!("missing the <img> element: {body}"));
        let img_len = body[img_start..]
            .find("/>")
            .unwrap_or_else(|| panic!("the <img> element must be closed with `/>`: {body}"));
        let img_tag = &body[img_start..img_start + img_len + "/>".len()];
        assert!(
            !img_tag.contains("wolf-src"),
            "no `wolf-src` anchor may be escaped into the image's alt attribute: {img_tag}"
        );
        assert!(
            !img_tag.contains("wl-"),
            "no `wl-` anchor id may appear inside the <img> tag: {img_tag}"
        );
        assert!(
            body.contains(r#"id="wl-1-100""#),
            "the anchor must still exist in the document — if it is missing, it \
             leaked into the image and `raw_text()`'s `Html(_) => {{}}` arm \
             silently dropped it: {body}"
        );
    }

    /// A marker must never reach a table interior. A raw span between `<tbody>`
    /// and `<tr>` is foster-parented out of the table by the HTML parser, so a table
    /// takes no inline marker: every interior marker is flushed BEFORE the opening
    /// `<table>`.
    #[test]
    fn table_interior_takes_no_inline_marker() {
        // Hard line 3 is `| {130 w's} | y |` — 138 characters, so it earns a
        // `wl-3-100` marker whose offset is inside the table's source range.
        let long_cell = "w".repeat(130);
        let source = format!("| a | b |\n| --- | --- |\n| {long_cell} | y |\n| c | d |\n");

        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let table_start = body
            .find("<table")
            .unwrap_or_else(|| panic!("missing the <table>: {body}"));
        let table_end = body
            .find("</table>")
            .unwrap_or_else(|| panic!("missing </table>: {body}"));
        let inside = &body[table_start..table_end];
        assert!(
            !inside.contains("wolf-src"),
            "no `wolf-src` anchor may be placed inside a <table> (it would be \
             foster-parented out of the table by the HTML parser): {inside}"
        );

        let marker = body
            .find(r#"id="wl-3-100""#)
            .unwrap_or_else(|| panic!("missing the `wl-3-100` anchor: {body}"));
        assert!(
            marker < table_start,
            "the long cell's `wl-3-100` anchor (at {marker}) must keep its \
             flush-before-the-block placement, ahead of the <table> at \
             {table_start}: {body}"
        );
    }

    /// An HTML block yields only `Event::Html`, so there is nothing to split —
    /// but the exclusion also has to stop a deferred marker from being emitted
    /// BETWEEN two raw HTML lines, which would inject a span into the author's own
    /// markup.
    #[test]
    fn html_block_is_not_split() {
        const RUN_LEN: usize = 150;
        let run = "h".repeat(RUN_LEN);
        let source = format!("<div>\n{run}\n</div>\n");

        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let div_start = body
            .find("<div>")
            .unwrap_or_else(|| panic!("the HTML block must pass through verbatim: {body}"));
        let div_end = body
            .find("</div>")
            .unwrap_or_else(|| panic!("missing the HTML block's </div>: {body}"));
        let inside = &body[div_start..div_end];
        assert!(
            !inside.contains("wolf-src"),
            "no `wolf-src` anchor may be placed inside a raw HTML block: {inside}"
        );
        assert!(
            body.contains(&run),
            "the HTML block's {RUN_LEN}-character run must survive verbatim: {body}"
        );
    }

    /// Character column 100 falls inside a LINK DESTINATION, a source region
    /// covered by no `Event::Text` at all. The marker must not be dropped and must
    /// not end up inside the `href` attribute; it lands at the next legal point
    /// inside the containing paragraph.
    #[test]
    fn link_destination_gap_marker_lands_inside_the_paragraph() {
        // `[text](https://example.com/` is 27 bytes, so the 150-`p` path occupies
        // bytes 27..177 and character column 100 sits inside the URL.
        let source = format!("[text](https://example.com/{})", "p".repeat(150));
        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let marker = body
            .find(r#"id="wl-1-100""#)
            .unwrap_or_else(|| panic!("missing the `wl-1-100` anchor: {body}"));
        let a_close = body
            .find("</a>")
            .unwrap_or_else(|| panic!("missing the link's </a>: {body}"));
        let p_close = body
            .find("</p>")
            .unwrap_or_else(|| panic!("missing the paragraph's </p>: {body}"));
        assert!(
            a_close < marker && marker < p_close,
            "a marker whose offset falls in the link DESTINATION (a gap covered by \
             no Text event) must land after the </a> (at {a_close}) and before the \
             </p> (at {p_close}), not be dropped — found at {marker}: {body}"
        );

        let href_start = body
            .find("href=\"")
            .unwrap_or_else(|| panic!("missing the link's href: {body}"));
        let href_rest = &body[href_start + "href=\"".len()..];
        let href_end = href_rest
            .find('"')
            .unwrap_or_else(|| panic!("the href attribute must be closed: {body}"));
        let href = &href_rest[..href_end];
        assert!(
            !href.contains("wolf-src") && !href.contains("wl-"),
            "the href attribute must never receive an anchor span: {href}"
        );
    }

    /// An entity reference is a `SynthesizeText` item whose payload
    /// (`"&"`) is UNRELATED to its 5-byte source range (`"&amp;"`), so the exact
    /// `source[range] == payload` identity predicate must reject it and the marker
    /// must fall through to the next legal point rather than slicing the entity in
    /// half (or double-escaping it).
    #[test]
    fn entity_reference_is_not_split() {
        // 98 filler characters put `&amp;` at bytes 98..103, so character column
        // 100 (the `m`) is STRICTLY inside the entity's source span.
        let source = format!("{}&amp;{}", "a".repeat(98), "a".repeat(60));
        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        assert!(
            body.contains("a&amp;"),
            "the rendered entity must stay intact and un-split, directly following \
             the filler text: {body}"
        );
        assert_eq!(
            body.matches("&amp;").count(),
            1,
            "the source's single `&amp;` must render exactly once: {body}"
        );
        assert!(
            !body.contains("&amp;amp;"),
            "the entity must not be double-escaped: {body}"
        );
        assert!(
            body.contains(r#"id="wl-1-100""#),
            "a marker that cannot be placed by splitting must still be emitted \
             somewhere (never dropped): {body}"
        );
    }

    /// A backslash escape closes the current text item and starts the next one
    /// AFTER the backslash, so the backslash byte is covered by no event at all.
    /// A marker landing on that seam must not resurrect the escape (turning
    /// `\*stars\*` into `<em>stars</em>`) or split the escaped run.
    #[test]
    fn backslash_escape_is_not_corrupted() {
        // 99 filler characters, then `\*stars\*` at bytes 99..108: the backslash is
        // byte 99 and character column 100 is the escaped `*` that opens the run.
        let source = format!("{}\\*stars\\*{}", "a".repeat(99), "a".repeat(60));
        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        assert!(
            body.contains("*stars*"),
            "the escaped `\\*stars\\*` must render as the literal `*stars*`, \
             uninterrupted by an anchor span: {body}"
        );
        assert!(
            !body.contains("<em>"),
            "the backslash escapes must still suppress emphasis (no <em>): {body}"
        );
        assert!(
            body.contains(r#"id="wl-1-100""#),
            "the marker must still be emitted: {body}"
        );
    }

    /// A deliberately hostile single fixture for [`stripping_marker_spans_reproduces_a_vanilla_render`]:
    /// a >300-character paragraph carrying strong/emphasis, a code span, a long
    /// link, an image with long alt text, backslash escapes, an entity reference, a
    /// multibyte run and a hard break, followed by a fenced code block with a
    /// 150-character line, a table with a long cell, and a raw HTML block.
    ///
    /// It deliberately contains NO heading and NO math: `HeadingIdAssigner` adds
    /// slug ids and `MathRenderer` rewrites math to MathML, so either one would make
    /// the render legitimately differ from a vanilla `html::push_html` for reasons
    /// that have nothing to do with markers.
    fn marker_stress_fixture() -> String {
        let filler = "lorem ipsum dolor sit amet ".repeat(6);
        let link_path = "q".repeat(60);
        let alt = "alt word ".repeat(12);
        let multibyte = "é".repeat(40);
        let code_line = "z".repeat(150);
        let long_cell = "w".repeat(130);
        let html_run = "h".repeat(120);

        let mut source = String::new();
        source.push_str(&filler);
        source.push_str("**bold** and _em_ and `code span` and ");
        source.push_str(&format!("[link](https://example.com/{link_path}) and "));
        source.push_str(&format!("![{alt}](pic.png) and "));
        source.push_str("\\*escapes\\* and &amp; and ");
        source.push_str(&multibyte);
        // Two trailing spaces: a HARD break, so this paragraph spans two hard lines.
        source.push_str(" tail  \n");
        source.push_str("second hard line of the same paragraph\n\n");
        source.push_str(&format!("```text\n{code_line}\n```\n\n"));
        source.push_str(&format!(
            "| a | b |\n| --- | --- |\n| {long_cell} | y |\n\n"
        ));
        source.push_str(&format!("<div>\n{html_run}\n</div>\n"));
        source
    }

    /// The strongest guard. Stripping every anchor span and unit tag out of the rendered
    /// body must reproduce a VANILLA `html::push_html` render byte for byte — i.e.
    /// inline anchoring changes DOM placement and nothing else: no text is
    /// duplicated, dropped, re-escaped, or moved.
    #[test]
    fn stripping_marker_spans_reproduces_a_vanilla_render() {
        let source = marker_stress_fixture();
        let rendered = render_html(&source, PreviewTheme::Traditional);

        let mut vanilla = String::new();
        html::push_html(&mut vanilla, Parser::new_ext(&source, markdown_options()));

        // Required: pulldown-cmark writes some block tags after a raw span as `\n<ul>`, and the
        // renderer writes tagged ones with no `\n`; both sides are normalized.
        let stripped = strip_unit_tags(&strip_marker_spans(body_of(&rendered))).replace('\n', "");
        let expected = vanilla.replace('\n', "");
        assert_eq!(
            stripped, expected,
            "with the anchor spans stripped, the rendered body must be identical \
             to a vanilla pulldown-cmark render — inline anchoring may change DOM \
             PLACEMENT only, never the rendered content"
        );
    }

    /// The HTML5 named entity `&nvap;`, whose expansion is **the same byte length
    /// as its source**: 6 source bytes (`&`, `n`, `v`, `a`, `p`, `;`) expand to
    /// `U+224D U+20D2`, two 3-byte UTF-8 characters — 6 bytes.
    ///
    /// Verified in the vendored engine: `pulldown-cmark-0.12.2/src/entities.rs:1547`
    /// maps `b"nvap"` to `"\u{224D}\u{20D2}"`, and `scanners.rs:901-928`'s
    /// `scan_entity` returns `(end + 1, Some(value))` — i.e. the item range spans
    /// the full `&nvap;`, while the payload is the expansion.
    const SAME_LENGTH_ENTITY_SOURCE: &str = "&nvap;";

    /// What [`SAME_LENGTH_ENTITY_SOURCE`] renders to: `≍` (U+224D) immediately
    /// followed by its combining overlay (U+20D2). They must stay ADJACENT — an
    /// anchor span wedged between a base character and its combining mark breaks
    /// the grapheme.
    const SAME_LENGTH_ENTITY_RENDERED: &str = "\u{224D}\u{20D2}";

    /// The identity predicate must be an EXACT byte compare of
    /// `source[range]` against the payload, not the `range.len() == text.len()`
    /// heuristic.
    ///
    /// `&amp;` (`entity_reference_is_not_split`) cannot tell the two apart: 5
    /// source bytes → 1 payload byte fails a length check just as it fails a byte
    /// check. `&nvap;` can — its
    /// source and payload are both 6 bytes, so ONLY the byte compare rejects it.
    ///
    /// The consequence of getting this wrong is concrete, not theoretical.
    /// [`MarkerInjector::try_split_text`] slices **`self.source`**, not the payload,
    /// so a length-gated variant would accept this range and then cut the SOURCE at
    /// the split point — emitting `Text("&nv")`, the anchor, `Text("ap;")`. The HTML
    /// writer escapes both halves, so the document ends up carrying a literal
    /// `&amp;nvap;` and the rendered `≍⃒` grapheme never appears at all.
    #[test]
    fn same_length_entity_is_not_split() {
        assert_eq!(
            SAME_LENGTH_ENTITY_SOURCE.len(),
            SAME_LENGTH_ENTITY_RENDERED.len(),
            "fixture sanity: this test only distinguishes the byte predicate from a \
             length check while the entity's source and expansion are the SAME byte \
             length; pick another same-length entity if this ever changes"
        );

        // 97 filler characters put `&nvap;` at bytes 97..103, so character column
        // 100 (the `a` of `nvap`) is STRICTLY inside the entity's source span.
        let source = format!(
            "{}{SAME_LENGTH_ENTITY_SOURCE}{}",
            "a".repeat(97),
            "a".repeat(60)
        );
        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        assert!(
            body.contains(SAME_LENGTH_ENTITY_RENDERED),
            "`{SAME_LENGTH_ENTITY_SOURCE}` must render as an intact grapheme — its \
             base character and combining mark ADJACENT, with no anchor span \
             between them. A splitter gated on `range.len() == text.len()` instead \
             of the exact `source[range] == payload` compare accepts this range \
             (both sides are 6 bytes) and then slices the SOURCE, emitting `&nv` + \
             the anchor + `ap;` — which the HTML writer escapes into a literal \
             `&amp;nvap;`, so the grapheme is gone entirely: {body}"
        );
        assert!(
            body.contains(&format!("a{SAME_LENGTH_ENTITY_RENDERED}")),
            "nothing may be inserted between the filler text and the rendered \
             entity: {body}"
        );
        assert!(
            !body.contains(SAME_LENGTH_ENTITY_SOURCE),
            "fixture sanity: the entity must actually be EXPANDED by the parser (if \
             the raw `{SAME_LENGTH_ENTITY_SOURCE}` survives, the fixture is not \
             exercising the `SynthesizeText` path at all): {body}"
        );
        assert!(
            body.contains(r#"id="wl-1-100""#),
            "a marker that cannot be placed by splitting must still be emitted \
             somewhere (never dropped): {body}"
        );
    }

    /// Length of the multibyte run in [`snap_split_point_honors_its_contract`]:
    /// 40 × `あ` (3 UTF-8 bytes each) = 120 bytes, comfortably more than two
    /// [`MARKER_SNAP_MAX_BYTES`] windows, so the whitespace at either end of the
    /// fixture is out of reach of a split point in the middle.
    const MULTIBYTE_RUN_CHARS: usize = 40;

    /// [`snap_split_point`]'s contract, pinned directly rather than inferred
    /// from a rendered document.
    ///
    /// Its documented postcondition is
    /// `min_exclusive < result < range.end && source.is_char_boundary(result)`;
    /// every case below asserts that in addition to the exact expected offset. The
    /// cases are the adversarial ones the contract exists for: a `min_exclusive`
    /// one byte below the offset (both when a boundary is reachable and when the
    /// only nearby one is excluded by it), whitespace only at `range.start`,
    /// whitespace only at `range.end - 1`, `range.end` ITSELF as the nearest
    /// boundary, a distance tie, a sub-range that is not the whole source, and a
    /// multibyte run where nothing in the window qualifies.
    #[test]
    fn snap_split_point_honors_its_contract() {
        // A space, 40 × `あ`, a space: 122 bytes. Byte 61 is 61 and 60 bytes from the spaces,
        // outside the ±32-byte window, so the split stays at the offset.
        let multibyte_run = format!(" {} ", "あ".repeat(MULTIBYTE_RUN_CHARS));
        let multibyte_len = multibyte_run.len();
        assert!(
            multibyte_run.is_char_boundary(61),
            "fixture sanity: byte 61 must be a char boundary in the multibyte run"
        );

        // `(case, source, range, offset, min_exclusive, expected)`; the numbers are byte offsets.
        let cases = [
            (
                "snaps to the word boundary at the offset itself",
                "ab cdefgh",
                0..9,
                3,
                2,
                3,
            ),
            (
                "min_exclusive excludes the only nearby boundary, so it falls back \
                 to the exact offset",
                "ab cdefghij",
                0..11,
                4,
                3,
                4,
            ),
            (
                "whitespace only at range.start",
                " abcdefghij",
                0..11,
                5,
                0,
                1,
            ),
            (
                "whitespace only at range.end - 1",
                "abcdefghij ",
                0..11,
                5,
                0,
                10,
            ),
            // Byte 11 == `range.end` is the nearest boundary but leaves an empty remainder, so it is
            // rejected; without the `min(.., range.end)` clamp this returns 11.
            (
                "range.end is never a candidate, even when it is the nearest boundary",
                "abcdefghijk lm",
                0..11,
                9,
                0,
                9,
            ),
            (
                "a distance tie picks the SMALLER offset",
                "ab cd ef",
                0..8,
                4,
                0,
                3,
            ),
            (
                "candidates are clamped to the given sub-range, not the whole source",
                "aaa bbb ccc ddd",
                4..11,
                6,
                4,
                7,
            ),
            (
                "no word boundary anywhere in the window of a multibyte run",
                multibyte_run.as_str(),
                0..multibyte_len,
                61,
                0,
                61,
            ),
        ];

        for (case, source, range, offset, min_exclusive, expected) in &cases {
            let result = snap_split_point(source, range, *offset, *min_exclusive);
            assert_eq!(
                result, *expected,
                "snap_split_point({source:?}, {range:?}, {offset}, {min_exclusive}) \
                 must be {expected} — {case}"
            );
            assert!(
                *min_exclusive < result,
                "the split point must stay STRICTLY above `min_exclusive` \
                 ({min_exclusive}), or two markers could share a point / the prefix \
                 could be empty; got {result} — {case}"
            );
            assert!(
                result < range.end,
                "the split point must stay STRICTLY below `range.end` ({}), or the \
                 remainder slice would be empty; got {result} — {case}",
                range.end
            );
            assert!(
                source.is_char_boundary(result),
                "the split point must be a char boundary, or slicing the `Text` \
                 payload would panic; got {result} in {source:?} — {case}"
            );
        }
    }

    /// A split lands INSIDE an inline element. Both the module docs and
    /// `notes/wolf-core/preview.md#the-preview-position-marker-contract` state that an
    /// interior anchor is placed within the rendered inline flow — including inside
    /// `<em>` / `<strong>` / `<a>` text — and nothing else in the suite pins it.
    ///
    /// Fixture: `*{240 chars}end*` — one emphasized run spanning both stride
    /// columns. The trailing `end` matters: a closing `*` preceded by whitespace is
    /// not right-flanking, so `*lorem ipsum *` would NOT produce emphasis at all.
    #[test]
    fn split_lands_inside_an_inline_element() {
        let inner = format!("{}end", "lorem ipsum ".repeat(20));
        let source = format!("*{inner}*");

        let html = render_html(&source, PreviewTheme::Traditional);
        let body = body_of(&html);

        let em_open = body
            .find("<em>")
            .unwrap_or_else(|| panic!("fixture sanity: the run must render an <em>: {body}"));
        let em_close = body
            .find("</em>")
            .unwrap_or_else(|| panic!("the <em> must be closed: {body}"));

        let mut previous = em_open;
        for stride in 1..=2u32 {
            let col = stride * (MARKER_COLUMN_STRIDE as u32);
            let id = format!(r#"id="wl-1-{col}""#);
            let idx = body
                .find(&id)
                .unwrap_or_else(|| panic!("missing the `{id}` anchor: {body}"));
            assert!(
                previous < idx && idx < em_close,
                "`{id}` (at {idx}) must sit INSIDE the <em> element (<em> at \
                 {em_open}, </em> at {em_close}), after the previous anchor at \
                 {previous} — an interior marker is placed in the rendered inline \
                 flow, which includes the interior of an inline element: {body}"
            );
            previous = idx;
        }

        // …and splitting the emphasis text must not disturb it.
        let em_inner = &body[em_open + "<em>".len()..em_close];
        assert_eq!(
            strip_marker_spans(em_inner),
            inner,
            "with its anchors stripped, the <em> element's text must be byte-identical \
             to the source's emphasized run"
        );
    }

    /// The maximum number of characters of an offending stylesheet line to quote
    /// back in a failure. The inlined `@font-face` rules are single lines of up to
    /// several hundred KiB of base64, so an untruncated excerpt would be unusable.
    const CSS_EXCERPT_CHARS: usize = 120;

    /// The first `<` followed by an ASCII letter or `/` in `css`, as a 1-based line
    /// number plus a truncated excerpt of that line. `None` when the stylesheet
    /// carries nothing that an HTML scanner could mistake for a tag.
    fn first_markup_like_sequence(css: &str) -> Option<(usize, String)> {
        for (idx, line) in css.lines().enumerate() {
            let bytes = line.as_bytes();
            for (i, b) in bytes.iter().enumerate() {
                if *b != b'<' {
                    continue;
                }
                if bytes
                    .get(i + 1)
                    .is_some_and(|next| next.is_ascii_alphabetic() || *next == b'/')
                {
                    return Some((idx + 1, line.chars().take(CSS_EXCERPT_CHARS).collect()));
                }
            }
        }
        None
    }

    /// The failure message for [`embedded_stylesheets_carry_no_markup_like_text`].
    /// Spelled out at length on purpose: the hazard is invisible at the edit site
    /// (it is "just a comment"), so the failure has to carry the whole argument.
    fn markup_in_stylesheet_failure(what: &str, line: usize, excerpt: &str) -> String {
        format!(
            "{what} line {line} contains a `<` followed by a letter or `/`:\n\n  \
             {excerpt}\n\n\
             This is NOT a style nit. Every one of these stylesheets is \
             `include_str!`'d VERBATIM into the `<style>` block of each rendered \
             document, so an element name in angle brackets — even inside a CSS \
             COMMENT — becomes literal text in the emitted HTML, ahead of the real \
             `<body>`. The integration tests in `tests/markdown_render.rs` scan \
             for `<p>`, `<pre`, `<table`, `<ul>`, `<li>`, `<em>` … over the whole \
             document; a match inside the stylesheet makes them assert against CSS \
             instead of rendered content.\n\n\
             Fix: write the element name as prose (`the code element`) or without \
             the angle brackets (`code`). Do not \"fix\" the scanners."
        )
    }

    /// The rendered document's `<style>` block contents. Deliberately does NOT dump
    /// the document on failure: it is about two megabytes of inlined base64 fonts.
    fn style_block_of(html: &str) -> &str {
        const OPEN: &str = "<style>";
        const CLOSE: &str = "</style>";
        let open = html
            .find(OPEN)
            .unwrap_or_else(|| panic!("the rendered document must embed a <style> block"));
        let start = open + OPEN.len();
        let end = html[start..]
            .find(CLOSE)
            .unwrap_or_else(|| panic!("the <style> block must be closed"));
        &html[start..start + end]
    }

    /// No stylesheet that reaches the rendered `<style>` block may contain anything
    /// an HTML scanner could mistake for a tag — see
    /// [`markup_in_stylesheet_failure`] for the full argument and the consumers it
    /// protects.
    ///
    /// Scope: EVERY constant `preview_head` concatenates into the
    /// `<style>` block, not just `base.css` — `MATH_CSS`, the theme CSS, the
    /// inlined `@font-face` rules all ship through the same
    /// path and would cause the same corruption. The named-constant pass names the
    /// exact file to fix; the rendered-document pass then re-scans the real emitted
    /// `<style>` block so anything ADDED to that concatenation later is covered
    /// without touching this test.
    #[test]
    fn embedded_stylesheets_carry_no_markup_like_text() {
        // Exhaustive by construction: adding a `PreviewTheme` variant breaks this
        // `match`, which is the reminder to add its CSS to `sheets` below.
        match PreviewTheme::Traditional {
            PreviewTheme::Traditional | PreviewTheme::Modern | PreviewTheme::Manuscript => {}
        }

        let sheets = [
            ("markdown/base.css (BASE_CSS)", BASE_CSS),
            ("markdown/math.css (MATH_CSS)", MATH_CSS),
            (
                "markdown/themes/default.css (theme_css(PreviewTheme::Traditional))",
                theme_css(PreviewTheme::Traditional),
            ),
            (
                "markdown/themes/default.css + modern.css (theme_css(Modern))",
                theme_css(PreviewTheme::Modern),
            ),
            (
                "markdown/themes/default.css + manuscript.css (theme_css(Manuscript))",
                theme_css(PreviewTheme::Manuscript),
            ),
            ("the SOURCE_SERIF_FACES rules", SOURCE_SERIF_FACES),
            ("the SOURCE_SANS_FACES rules", SOURCE_SANS_FACES),
            ("the SOURCE_CODE_FACES rules", SOURCE_CODE_FACES),
            ("the IA_WRITER_MONO_FACES rules", IA_WRITER_MONO_FACES),
            ("the MATH_FONT_FACE rule", MATH_FONT_FACE),
        ];

        for (name, css) in &sheets {
            if let Some((line, excerpt)) = first_markup_like_sequence(css) {
                panic!("{}", markup_in_stylesheet_failure(name, line, &excerpt));
            }
        }

        // The same scan over each theme's REAL emitted `<style>` block.
        for theme in PreviewTheme::ALL {
            let html = render_html("# H\n\ntext\n", theme);
            if let Some((line, excerpt)) = first_markup_like_sequence(style_block_of(&html)) {
                let what = format!("the rendered <style> block of {}", theme.name());
                panic!("{}", markup_in_stylesheet_failure(&what, line, &excerpt));
            }
        }
    }
}
