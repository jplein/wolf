# wolf-core/src decisions: preview

Last verified at commit `e38d3ae5b233067a1d6955f5561305139067cec4`.

A part of [the decisions of wolf-core's `src/`](../crates-wolf-core-src-decisions.md).

## The preview position-marker contract

`render_body` seeds every body it renders with position markers — `<span class="wolf-src" id="wl-{L}-{C}" data-line="{L}" data-col="{C}"></span>` — one per hard source line at column zero, plus one every `MARKER_COLUMN_STRIDE` characters along a longer line.

`L` is a 1-based hard buffer line and `C` a 0-based character column, matching what `wolf_markdown_cursor` reports, so nothing along the path converts between bytes and characters. pulldown-cmark is chosen for `Parser::into_offset_iter`, which pairs each event with its source byte range; the placement rules are built on those ranges, so a plain event iterator is not a substitute.

Placement has two tiers. A column-zero marker is flushed as a raw span before the opening tag of the block that claims it, which for a list is the outermost container rather than the item. A `col != 0` marker inside a paragraph, heading, blockquote, list or footnote definition is deferred to its true position in the rendered inline flow: it splits the `Event::Text` that contains it when there is one, and otherwise lands before the next `Text` or at the block's end rather than collapsing to the block top.

Three properties are load-bearing on consumers and must survive any rewrite. Every marker the rule predicts exists exactly once, because a marker is deferred rather than dropped.

Only the column-zero markers are guaranteed to appear in ascending document order — a block's inline markers follow a later line's column-zero marker — so a consumer sweeping the document must filter on `data-col="0"`. And Swift's `PreviewScrollSeam.markerColumnStride` reads `MARKER_COLUMN_STRIDE` through the bridge's `wolf_ffi_marker_column_stride`, so a front-end rounds a cursor column to a marker core emits with no copy of the constant.

A `Text` is split only when `source[range]` matches the payload byte for byte: a length check passes a same-length entity such as `&nvap;` and then corrupts it, and a failed match defers the marker instead of dropping it. The split point snaps to the nearest word boundary within `MARKER_SNAP_MAX_BYTES`, because an inline-box edge breaks glyph shaping across it and a mid-word cut loses a ligature or kern pair; with no boundary in the window it splits at the exact offset. The id and `data-*` attributes always name the exact `(L, C)`.

Injection is suppressed inside four regions: code blocks, HTML blocks, tables and image alt text. The three block-level regions keep the before-the-tag placement. An image is inline, so its alt-text marker stays deferred across the element and lands at the block's next placement point, after the `<img>` — the exclusion promises only that no marker enters the element, never a before-the-tag position.

A raw span between `<tbody>` and `<tr>` is foster-parented out of the table by the HTML parser. An `alt` attribute is built by pulldown-cmark's `raw_text`, which drops an `Event::Html` outright — which is also why a marker is emitted as `Event::Html` and never as `Event::InlineHtml`, so a leak loses one anchor instead of corrupting the attribute.

Below the block, anchoring is coarse by design: a paragraph hard-wrapped into several shorter source lines resolves every `wl-{L}-0` marker to its opening tag. Generalizing the before-the-tag placement is rejected rather than pending, because of the foster-parenting above, and because an anchor between `<ul>` and `<li>` is invalid.

What the markers cost the stylesheet is in [the decisions of `src/markdown/`](../crates-wolf-core-src-markdown-decisions.md).

## Notices in the head

The font licence notices go in the document head, as an HTML comment before `<style>`, never in the body. An element child of `body.wolf-markdown` would take `:last-child` and satisfy `:not(.wolf-src)`, so the real last block would start matching `:has(~ *:not(.wolf-src))` and lose its bottom-margin reset; prepending one breaks the first-block rule the same way ([the edge rules](../../specs/markdown-stylesheet.md#edge-rules)).

It is measured, not reasoned: moving the comment into the body reddens `first_child_margin_reset_reaches_the_opening_heading`, `first_child_margin_reset_survives_a_multi_anchor_leading_run` and `last_child_margin_reset_reaches_the_closing_block` in [`markdown_render.rs`](../../crates/wolf-core/tests/markdown_render.rs).

## The code-block highlight cache

Neovim's answer for a code block depends on the block's language and text, the highlight groups and the runtimepath. The cache keys on the language and text, and drops every answer when core sees the groups change. It does not see the runtimepath, nor a group change that sends no `wolf_theme` and leaves the default colours alone ([Present limitations](../crates-wolf-core-src-decisions.md#present-limitations)).

`init.lua` sends `wolf_theme` from a `ColorScheme` autocmd, which fires at `:colorscheme`, at a background flip under a named colorscheme such as Lighthouse, and at `:doautocmd ColorScheme`, and from an `OptionSet` autocmd for `background`. Neovim's built-in colorscheme, which a checkout without the vendored Lighthouse runs, recolours its groups at a background flip and fires only `OptionSet`: this was measured on the pinned Neovim with `tools/nvim-probe.sh`.

At a markdown buffer's `FileType` it sends one only when the payload differs from the last one sent: orlando links `OrlandoCodeBlock` as it attaches, and an unchanged send would drop the cache for nothing. The cache also drops at a `default_colors_set` with new colours, which a plain `:hi Normal` sends with no `wolf_theme`.

The redraw fold reports every `default_colors_set`, changed or not, so the cache compares its colours with the last ones and drops only on a difference. Dropping at every one would re-ask Neovim for every block after an event that recoloured nothing.

A render reads the cache, asks Neovim for its misses outside the lock, then stores. A drop can land while it waits, and the answer it gets may be in the old colours, so each drop advances an epoch, and a render whose epoch is stale stores nothing.

A block whose language Neovim cannot highlight is answered `false`, and that answer is kept as `None` too, so such a block is not re-asked at every render. A block with no language is never asked, since the helper answers `false` for an empty language.

A render keeps only its own blocks' answers, which bounds the cache to one document. The cost is that when any two of a core's preview windows render different documents in turn, each render asks again for every block of its own.

## Front matter

`markdown.rs` finds a document's front matter itself, because pulldown-cmark's `ENABLE_YAML_STYLE_METADATA_BLOCKS` and `ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS` do not give its rule. Read in the source of 0.12.2, they look for a block at every unindented block start rather than at the file's first line, refuse one that is empty or opens with a blank line, and read a byte-order mark as text; the block they yield holds only the lines between the delimiters.

The block holds its delimiter lines, as the person chose, so the preview shows the front matter as typed, as a `yaml` or `toml` fence of the same lines would, and every source line from the first through the closing delimiter maps to the block. Measured on the pinned Neovim with Wolf's `init.lua` and the vendored parsers, the YAML parser gives `---` and `...` spans of their own, and the TOML parser leaves `+++` plain, so a TOML block highlights only what lies between its delimiters.

The rest of the document is parsed on its own, from the line after the closing delimiter, with its ranges moved back into the source, so no pass reads the front matter as Markdown: its lines open no heading or paragraph, and a heading after it takes the slug it would take with no front matter.

## The pushed body

Core renders the body of each buffer a page shows, a previewed source or an edit-in-place window's own buffer, itself and publishes it in `Snapshot.preview_bodies`, rather than answering a front-end's request for a whole document ([Previews and their bodies](../../specs/preview.md#previews-and-their-bodies)).

A theme's head, which inlines up to about 2.2 MB of fonts, Traditional's, is built once per theme, so it never crosses the bridge on a change, and neither front-end scans the document's bytes for `<body` or edits its `<html>` tag. A full load loads the page `markdown::preview_page` composes around the body, which puts the front-end's root style on that tag. `render_html` is that page with no style, so the goldens over `render_html` cover it.

A body carries `units`, the unit table of the text it renders, from the same walk that tags its page ([Unit tags](../../specs/preview.md#unit-tags)), so a reader of one body always holds the table its tags name. It carries its `projection` and its `text_map` too, from the same render ([The projection](../../specs/edit-in-place-page.md#the-projection), [The map](../../specs/preview-navigation.md#the-map)). The newest body is one per buffer, and a preview and an edit-in-place pane can share it, so every body carries each of them, whichever page shows it.

`render_source_body` ends every line of the buffer with `\n`, the last included, because `unit_table` counts lines as Neovim counts a file's, and a buffer whose last line is empty would otherwise count one line short. The page then holds a position marker for an empty line after the last, at the body's end, which no cursor reaches, since every front-end lookup asks for a line that exists.

A body's `version` rises with every publish, for any source, and a front-end keys its reload on `(source bufnr, version)` and its pane's theme, never the tick: a colour change renders again at the same `changedtick`. The body also records the highlight cache's epoch, read just before its render, so an invalidation that lands while the render runs leaves the source due.

A body's `tick` is its text's own: `render_source_body` reads the `changedtick` and the lines in one `nvim_exec_lua` request, so the tick can run ahead of `Snapshot.markdown_ticks`. Measured on the pinned Neovim with `tools/nvim-probe.sh`, an edit to a buffer that is not current fires no `TextChanged` until the buffer is current again, so no `wolf_markdown_dirty` reports it, and a render that a colour change starts reads text newer than the report. A body labelled with the report's tick would label a unit table older than its text, and Neovim would drop it.

A source is therefore due when the report is later than its body's tick, not when the two differ. A body ahead of a report that never comes would otherwise render again on every pass. A tick only rises and a restart resets the snapshot's bodies and ticks, so the rule leaves no stale body, and `:write` raises the tick before `BufWritePost` reads it, so a write leaves the report equal to the text's tick.

A render runs on core's runtime, its RPCs bounded by `tokio::time::timeout` at the RPC timeout and its pure part under `spawn_blocking`, and never through `block_on_rpc`. So a slow render never marks the tab not responding, and nothing on a front-end's thread waits for it. It reads Neovim outside the input pump, so a render can miss input still queued; that input moves the tick, which makes the source due again.

A failed or timed-out render publishes nothing, so the pane keeps the body it shows rather than blanking. The source stays due and is tried again, at most `PREVIEW_RENDER_ATTEMPTS` times for one restart generation, tick and epoch, so a source that always fails stops until one of them moves.

A pass holds an async mutex, so passes never overlap, and a publish writes nothing when the restart generation read at the pass's start has passed or no page shows the buffer, so a pass that straddles a restart or a closed page leaves no body behind. A publish also drops the bodies of buffers no page shows, and so does the publish of a `wolf_windows` report that changes the windows, so a body goes with its last page rather than at the next render.

A pass requests again after its closing `rendered()`, because a request that arrives during a pass arms a fire that `rendered()` disarms, so an edit typed during a render would otherwise wait for the next edit. With nothing due the request returns at once. `attach_rpc` requests once too, so a source a notification made due before the Neovim handle existed still renders.

## The unit table offer

A pass ends by offering `init.lua` the unit table of each body of a buffer an edit-in-place window shows, through [`wolf_set_unit_table`](../../specs/edit-in-place.md#the-unit-marks), once per buffer and only when the body's version is not the one last offered. A request starts a pass when an offer is due and no source is, so a pane flipped in place, a buffer switched into one and the rebind after a restart each get the current body's table with no render. A dropped table is not offered again, since the edit that moved the tick brings a new body.

Nor is a body rendered again at the tick of the table Neovim holds, which has that table ([why](#a-frame-names-its-body)).

The renderer records, per buffer, the version it last offered and the version whose table the marks hold. A version is the record rather than a tick, because versions rise across restarts, so a record from a dead Neovim never matches a new body and needs no generation.

A body is left out as having the table Neovim holds only while the renderer records a take for its buffer and the snapshot's `in_place_bodies` names the body as the buffer's marks. Both are needed: the renderer's record goes with the forget under the offer lock, so a take written to the snapshot after that forget never suppresses an offer, and a restart empties the snapshot's.

`Effects::perform` calls `PreviewRenderer::windows_reported` after it publishes each windows report, which forgets the offers of buffers no in-place window shows. `init.lua` clears a buffer's marks at exactly the window scan that report carried ([why](../runtime-nvim-decisions-edit-in-place.md#unit-tables)), so a buffer that leaves and comes back is offered again even when two reports land between two passes, which a pass reading only the latest snapshot would miss.

It also counts a showing of each source a preview window shows that the report before showed in none, and a write of the source's scratch made before its latest showing gives the next pass no lines to diff against, so that pass writes the scratch whole ([The buffer](../../specs/preview-navigation.md#the-buffer)). That holds too when the source's previews close and open again between two passes.

The offer lock is taken before a snapshot read and never while a snapshot guard is held, so a pass reads the windows and records its offers with no forget between them. The lock on the scratch texts core keeps for [its writes](../../specs/preview-navigation.md#the-buffer) is taken in the same order, so no path takes it and a snapshot guard the other way round.

Taking a table sets one extmark per unit in Neovim's main loop. On an Apple M4 Pro, one `wolf_set_unit_table` call on a buffer of 20,000 lines in 5,000 units, with one listed window showing it, took 3.4 to 5.4 ms in each of 21 calls over three runs, timed inside Neovim and so without decoding the call's arguments. The probe, run from the repository root:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/x.XXXXXX")
cat > "$p/setup.lua" <<EOF
dofile("$PWD/runtime/nvim/init.lua")
local sink = vim.fn.jobstart({ "sh", "-c", "cat > /dev/null" }, { rpc = true })
_G.wolf_setup_window_tracking(sink)
_G.wolf_setup_preview(sink)
local lines = {}
for u = 1, 5000 do
  vim.list_extend(lines, { "Paragraph " .. u .. " opens here.", "Its second line.", "Its third line.", "" })
end
vim.api.nvim_buf_set_lines(0, 0, -1, false, lines)
vim.api.nvim_buf_set_name(0, "$p/doc.md")
vim.bo.filetype = "markdown"
_G.wolf_set_in_place({ vim.api.nvim_get_current_win() })
EOF
cat > "$p/time.lua" <<'EOF'
local buf, units, ms = vim.api.nvim_get_current_buf(), {}, {}
for u = 1, 5000 do
  units[u] = { 4 * u - 3, 4 * u }
end
for i = 1, 7 do
  local t0 = vim.uv.hrtime()
  assert(_G.wolf_set_unit_table(buf, vim.api.nvim_buf_get_changedtick(buf), units))
  ms[i] = (vim.uv.hrtime() - t0) / 1e6
end
return ms
EOF
nix develop --command tools/nvim-probe.sh --lua "$p/setup.lua" --lua "$p/time.lua"
```

## Raw-markup text

The renderer holds the text pages answer for each source's raw-markup blocks, keyed by each block's source bytes, never by its unit or its lines. A character typed elsewhere in the document moves a block's unit and lines but leaves its bytes, so the next body renders with the block's text and its question lists nothing ([The question](../../specs/raw-markup-text.md#the-question)). Its rationale beside the page's is in [Raw-markup text](../crates-wolf-core-src-markdown-decisions-raw-text.md#the-first-answer-stands).

Each publish keeps only the texts whose bytes a raw-markup block of the body it publishes holds, and drops every source's texts once no page shows it. So what the renderer holds is bounded by each shown source's newest body, each block by `RAW_TEXT_GROWTH` times its bytes, and a block edited away and typed back is asked again.

An answer is checked against the question `raw_text::asked` reads from the published snapshot, and its blocks against the blocks of the body that question names. `publish` records a body's blocks, under the version it takes, before it writes the snapshot, and the renderer keeps the blocks of a source's latest bodies, `RAW_BODIES` of them. So whether the published snapshot names the old body or the new one when the pump reaches an answer, the renderer holds its blocks.

A source is due when an answer brought it text with a node since its newest body's render, which the renderer tells by a count of such answers and the count each render read with its texts. A render therefore takes the texts and the count together, and one that an answer overtakes leaves the source due. The raw-text lock is taken before a snapshot read and never while a snapshot guard is held, as the offer lock is ([The unit table offer](#the-unit-table-offer)), and each refused block is logged at `debug`.

## The in-place entry comes from the windows report

The fold makes `Snapshot.in_place` from the `wolf_windows` report alone, which carries the window's listing as in place, its buffer's filetype and its cursor, never from the pane layout. A session client's replica folds the same records, so it holds the entries with no message of its own, where the pane layout reaches a client only in the session state, which the fold never reads.

The cursor rides the report too, so a pane that becomes in place, or a window that first shows the buffer, has its cursor with no cursor move. A `wolf_markdown_cursor` moves only the entry of the window it names, since two panes on one buffer each keep their own cursor.

## A frame is published at a flush

A frame describes its window's grid rows, so it is published with them: the fold keeps each `wolf_refit` in its working copy, and `flush` publishes it with the redraw state, where a facet would publish it at once beside the rows of the moment before. `init.lua`'s refit runs before Neovim draws the change that fired it, or makes Neovim flush, so its notification precedes the flush that carries its rows ([why](../runtime-nvim-decisions-edit-in-place.md#the-refit)).

The fold takes a frame only for a window whose `in_place` entry shows the frame's buffer, so a snapshot never holds a frame for a window `in_place` lacks. `init.lua` refits every listed window after each `wolf_windows` report, so a frame dropped for arriving before the report that lists its window is replaced. A report that drops an entry, or shows another buffer in its window, drops the frame from the fold and the published snapshot at once, as it drops a body, and a restart starts both over with none until the next table's refit.

A buffer switch in a listed window that leaves its `wolf_windows` report to `vim.schedule` is drawn and flushed before the report is sent ([why](../runtime-nvim-decisions.md#buffer-emits)): an `:edit` typed there, core's `wolf_switch_buffer`, whose `BufEnter` schedules the report, and the history moves `wolf_history_set_buf` and `wolf_history_open`, which switch through it and schedule the report too. So the publish that first shows the new buffer's rows still holds the entry and frame of the buffer the window showed, and the report's own publish replaces the entry and drops the frame.

## A frame names its body

A frame's lines are lines of the table Neovim's marks came from. Neovim drops a table whose tick is not the buffer's ([unit tables](../runtime-nvim-decisions-edit-in-place.md#unit-tables)), so while the user types the newest body's table is often another, which can number the units differently. A page that made the frame's lines active in the newest body would hide the wrong blocks, so each frame names, by `body_version`, the body whose table numbers its lines: the newest core holds at the frame's tick.

Core holds that body in `Snapshot.in_place_bodies` while a frame names it, so a reader gets a frame and its body from one snapshot. It also holds the body whose table Neovim took, the marks: the take's refits reach core as notifications the redraw handler folds, while the answer reaches the renderer, which can publish a newer body before the refit's flush, and that flush must still find the taken table's body.

A frame with no body at its tick is not published, and its window keeps the frame it had, since a frame is presented with its body. A body goes once no frame names it and it is not the marks, and a buffer's held bodies go with its last `in_place` entry.

A body rendered again at the marks' tick, as a colour change renders one, has the same table. So its publish re-points the frames at that tick and the marks to it, and it is not offered: an offer would clear and set every mark and refit every window for nothing, and with no refit a page restyles its text all the same.

A take changes the published snapshot outside the fold, so the renderer records it under the write guard and taps it as `published` there ([why](../crates-wolf-core-src-session-decisions.md#taps-under-their-guards)), and a client's replica holds the same bodies. A take that lands after a restart is not recorded.

## The render's budget

Rendering on every keystroke is the largest single cost GNOME measured on its typing path ([The measured reading](../wolf-gnome/frame-time-instrumentation.md#the-measured-reading)). A burst collapses instead into these renders and no others: one on the first edit after a quiet gap, one whenever the burst has run `PREVIEW_MAX_STALENESS` unrendered, and one after the burst ends. The rule is a pure seam, [`coalescer.rs`](../../crates/wolf-core/src/preview/coalescer.rs), which owns why the leading edge needs both of its conjuncts and why nothing cancels an armed fire.

The leading edge is the half a reader feels: opening a preview, or touching a document after a pause, puts the change on screen at once rather than after a debounce nobody asked for. A pause qualifies only when it exceeds roughly `PREVIEW_TRAILING_DELAY` plus `PREVIEW_LEADING_IDLE`, measured from the last keystroke, because the idle threshold is measured from the last render and a burst's trailing fire lands one trailing delay after its last key.

The trailing edge is a timer rather than the next notification, and that is the sharp half of the design: after the last keystroke there may be no further notification at all, so a notification-driven trailing edge is precisely the droppable one. The cap covers what a trailing debounce structurally cannot, since a user who never pauses would otherwise see no render until they stopped.

Sustained typing therefore renders on a period of `PREVIEW_MAX_STALENESS` plus the interval to the next request, never the cap alone: the cap render fires once the burst has been pending that long, recording it clears the pending burst, and the clock restarts only at the next keystroke, about 535 ms at a 35 ms inter-key interval. Measured through GNOME's preview, under the same rule and constants, an uninterrupted 300-key burst over 10.343 s paid twenty renders, one leading edge, eighteen cap renders and one trailing fire, and a 60-key burst over 2.704 s paid six.

The budget is core's, so both front-ends render on it, where a throttle in each would let them make opposite trade-offs that nothing records ([P8](../recommendations-2026-11-27/races-and-scale.md#p8-the-markdown-preview)). Each core has its own renderer, so a fire armed before a tab switch renders against its own tab's Neovim.

## Link classification

Core classifies a link clicked in a preview for both front-ends, under [Preview trust §4](../../specs/preview-trust.md#4-following-a-clicked-link)'s rules, so one table answers both ([S3](../recommendations-2026-11-27/security-and-correctness.md#s3-a-click-in-the-preview-can-launch-local-files-and-any-url-scheme)). GNOME calls `link::classify` and then `link::require_gesture`, since only WebKitGTK reports a gesture ([why](../wolf-gnome/following-a-link-in-the-preview.md)). macOS reaches `classify` through `wolf_ffi_classify_preview_link` and refuses a classification it cannot decode.

A `wolf-preview:` link is read as a `file:` one is: a page's base is a `wolf-preview:` URI, so a relative link in it resolves to one. What a front-end does with a local file core declines to preview stays its own (Preview trust §4).

## The image root and its guard

A preview page's base is a `wolf-preview:` URI rather than the source's `file:` URI, because a `file:` origin lets a previewed document load any image on disk by absolute path: `wolf_core::markdown` passes raw HTML through and the content security policy leaves images unrestricted. Under the `wolf-preview:` base WebKitGTK loads no `file:` image, as `preview_images_load_through_the_scheme_under_cage` measures, so an image reaches the page only through core's guard ([Preview trust §5](../../specs/preview-trust.md#5-the-image-url-scheme)).

The root is the source's repository root, as [Preview trust §5](../../specs/preview-trust.md#5-the-image-url-scheme) defines it, so a document anywhere in a repository reaches the repository's images. The tab's working directory plays no part: it can be the home directory, and a root there would let a previewed document load any image under it.

The root keeps the source path's own spelling, because the request path comes from the base, which is spelt the same, and a canonical root would not prefix a request spelt through a symlink, such as macOS's `/var`. A source with no absolute path has no root at all, and is served nothing: an empty root joined onto a request and compared by prefix admits every path ([S5](../recommendations-2026-11-27/security-and-correctness.md#s5-the-path-traversal-guard-passes-everything-when-the-root-is-empty)).

The guard refuses an absolute request and any `..` component before it resolves anything, a `..` that lands inside the root included, and then compares the canonical target with the canonical root, which is what refuses a symlink out of the project. It serves only a regular file of an image type, at most `PREVIEW_ASSET_MAX_BYTES`, read on the scheme handler's thread.
