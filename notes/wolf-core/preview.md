# wolf-core/src decisions: preview

Last verified at commit `1abfb83b013b22dd42b5e13ae533b4f0346c99cd`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

## Browser preview security

The `browser_preview` server's guards each look removable and are not. [Preview trust](../../specs/preview-trust.md#6-the-browser-preview-server) states its rules; these are the reasons.

- The listener binds `127.0.0.1:0`, loopback only. Never `0.0.0.0`.
- The `Host` check is what stops a rebound name. A page whose owner points its name at `127.0.0.1` reaches the loopback port through the user's own browser, so the bind alone does not stop it.
- The random first path segment is what stops another local process, which can find the port by scanning. It comes from `/dev/urandom`, so it cannot be worked out from the time the server started.
- Every request path is checked against the canonical root, and anything escaping it is refused. The bind being loopback-only is not a reason to drop the traversal guard.
- No root is `None`, never an empty path. `Path::starts_with` is true for an empty root, so an empty root would turn the traversal guard off, and `resolve_path` refuses any root that is not absolute for the same reason.
- Only Markdown and the image and font types are served, and no path with a dot segment, in the request or once canonical. Every file under the root shares the origin of a page that renders untrusted Markdown, so serving them all would put `.git/config` and `.env` one fetch away from any script that runs there.

The reload script reads the path segment from its page's location rather than from its text, so the text, and the hash `PREVIEW_CSP` admits it by, stays constant.

Each connection clones the current target under a short lock dropped before any `.await`, so no lock is held across an await. The `browser_preview` lock is never held across an nvim RPC.

## The preview position-marker contract

`render_html` seeds every rendered document with position markers — `<span class="wolf-src" id="wl-{L}-{C}" data-line="{L}" data-col="{C}"></span>` — one per hard source line at column zero, plus one every `MARKER_COLUMN_STRIDE` characters along a longer line. `L` is a 1-based hard buffer line and `C` a 0-based character column, matching what `wolf_markdown_cursor` reports, so nothing along the path converts between bytes and characters. pulldown-cmark is chosen for `Parser::into_offset_iter`, which pairs each event with its source byte range; the placement rules are built on those ranges, so a plain event iterator is not a substitute.

Placement has two tiers. A column-zero marker is flushed as a raw span before the opening tag of the block that claims it, which for a list is the outermost container rather than the item. A `col != 0` marker inside a paragraph, heading, blockquote, list or footnote definition is deferred to its true position in the rendered inline flow: it splits the `Event::Text` that contains it when there is one, and otherwise lands before the next `Text` or at the block's end rather than collapsing to the block top.

Three properties are load-bearing on consumers and must survive any rewrite. Every marker the rule predicts exists exactly once, because a marker is deferred rather than dropped. Only the column-zero markers are guaranteed to appear in ascending document order — a block's inline markers follow a later line's column-zero marker — so a consumer sweeping the document must filter on `data-col="0"`. And `MARKER_COLUMN_STRIDE` is mirrored in Swift as `PreviewScrollSeam.markerColumnStride`; neither side reads the other, so the Swift assertion pins only its own literal and a change here must be mirrored by hand.

A `Text` is split only when `source[range]` matches the payload byte for byte: a length check passes a same-length entity such as `&nvap;` and then corrupts it, and a failed match defers the marker instead of dropping it. The split point snaps to the nearest word boundary within `MARKER_SNAP_MAX_BYTES`, because an inline-box edge breaks glyph shaping across it and a mid-word cut loses a ligature or kern pair; with no boundary in the window it splits at the exact offset. The id and `data-*` attributes always name the exact `(L, C)`.

Injection is suppressed inside four regions: code blocks, HTML blocks, tables and image alt text. The three block-level regions keep the before-the-tag placement. An image is inline, so its alt-text marker stays deferred across the element and lands at the block's next placement point, after the `<img>` — the exclusion promises only that no marker enters the element, never a before-the-tag position.

A raw span between `<tbody>` and `<tr>` is foster-parented out of the table by the HTML parser. An `alt` attribute is built by pulldown-cmark's `raw_text`, which drops an `Event::Html` outright — which is also why a marker is emitted as `Event::Html` and never as `Event::InlineHtml`, so a leak loses one anchor instead of corrupting the attribute.

Below the block, anchoring is coarse by design: a paragraph hard-wrapped into several shorter source lines resolves every `wl-{L}-0` marker to its opening tag. Generalizing the before-the-tag placement is rejected rather than pending, because of the foster-parenting above, and because an anchor between `<ul>` and `<li>` is invalid.

What the markers cost the stylesheet is in [the decisions of `src/markdown/`](../crates-wolf-core-src-markdown-decisions.md).

## Notices in the head

The font licence notices go in the document head, as an HTML comment before `<style>`, never in the body. An element child of `body.wolf-markdown` would take `:last-child` and satisfy `:not(.wolf-src)`, so the real last block would start matching `:has(~ *:not(.wolf-src))` and lose its bottom-margin reset; prepending one breaks the first-block rule the same way ([the edge rules](../../specs/markdown-stylesheet.md#edge-rules)).

It is measured, not reasoned: moving the comment into the body reddens `first_child_margin_reset_reaches_the_opening_heading`, `first_child_margin_reset_survives_a_multi_anchor_leading_run` and `last_child_margin_reset_reaches_the_closing_block` in [`markdown_render.rs`](../../crates/wolf-core/tests/markdown_render.rs).

## The code-block highlight cache

Neovim's answer for a code block depends on the block's language and text, the highlight groups and the runtimepath. The cache keys on the language and text, and drops every answer when core sees the groups change. It does not see the runtimepath, nor a group change that fires no `ColorScheme` and leaves the default colours alone ([Present limitations](../crates-wolf-core-src-decisions.md#present-limitations)).

`init.lua` sends `wolf_theme` from a `ColorScheme` autocmd, which fires at `:colorscheme`, at a background flip under a named colorscheme such as Lighthouse, and at `:doautocmd ColorScheme`. Neovim's built-in colorscheme, which a checkout without the vendored Lighthouse runs, recolours its groups at a background flip and fires no `ColorScheme`: this was measured on the pinned Neovim with `tools/nvim-probe.sh`. The only sign core gets of that flip is a `default_colors_set` with new colours, so the cache drops at that too.

The redraw fold reports every `default_colors_set`, changed or not, so the cache compares its colours with the last ones and drops only on a difference. Dropping at every one would re-ask Neovim for every block after an event that recoloured nothing.

A render reads the cache, asks Neovim for its misses outside the lock, then stores. A drop can land while it waits, and the answer it gets may be in the old colours, so each drop advances an epoch, and a render whose epoch is stale stores nothing.

A block whose language Neovim cannot highlight is answered `false`, and that answer is kept as `None` too, so such a block is not re-asked at every render. A block with no language is never asked, since the helper answers `false` for an empty language.

A render keeps only its own blocks' answers, which bounds the cache to one document. The cost is that when any two of a core's previews, in-app windows or the browser preview, render different documents in turn, each render asks again for every block of its own.
