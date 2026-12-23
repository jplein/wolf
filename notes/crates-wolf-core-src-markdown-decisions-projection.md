# wolf-core/src/markdown decisions: the projection

Last verified at commit `7c3829f53339cfcc1f3dda66039d1ab6e58fd2d4`.

A part of [the decisions of `src/markdown/`](crates-wolf-core-src-markdown-decisions.md#the-projection), the rationale behind the decisions of [`crates/wolf-core/src/markdown/README.md`](../crates/wolf-core/src/markdown/README.md) that concern the projection of a body and its painting.

## Offsets and stretches

Offsets count UTF-8 bytes, as a source range does, so core maps a byte for byte stretch with arithmetic and keeps no text: byte `b` of a stretch from source byte `start` lies at `at + (b - start)`. The page converts as it walks each text node's `data`, and `paint.markdown` puts non-ASCII text before a match so that a count of UTF-16 units fails.

Consecutive byte for byte stretches of one unit that are contiguous in the source merge into one, so a fenced block, plain or highlighted, is one stretch whatever its length. The line table, one offset per line Neovim counts, is what lets a range given by its line find its bytes.

## Where it rides

The projection rides beside the body in the snapshot, as `PreviewBody.projection`, so the body's HTML string, and so what a page receives, is unchanged. A session client receives it inside every `Published::PreviewBody` and in the bodies of its attach's snapshot, so a client's replica can build a paint string from its snapshot as `presentation::build` builds a presentation. A field map with no projection reads as the empty one, which maps every range to nothing.

Measured on the Linux worker in a debug build, the median of five renders of each input, with the `Projector` taken out of the pipeline for the last column; the line table is built either way, and the wire sizes are `wire::to_value`'s:

| Input                                        | Body         | Projection on the wire | Render   | Without the `Projector` |
| -------------------------------------------- | ------------ | ---------------------- | -------- | ----------------------- |
| A 600,028-byte image line                    | 1,072,015 B  | 24 B                   | 26.3 ms  | 26.9 ms                 |
| A 100,000-row highlighted block              | 11,778,187 B | 473,762 B              | 132.3 ms | 133.5 ms                |
| 10,000 paragraphs with bold, code and a link | 3,744,578 B  | 1,265,356 B            | 228.4 ms | 213.4 ms                |

The block's projection is almost all line table, its text one stretch. Prose pays a stretch per run of text, about a third of its body on the wire, and the `Projector` costs it about 7% of its render. `markdown_render_scale`, which renders the first two inputs, read 29.40 and 127.82 ms on macOS without the projection and 32.15 and 129.58 ms with it.

## How each kind maps

Text maps byte for byte where pulldown-cmark's payload is its source slice, which `markdown.rs` relies on for every text run. A character reference, a hard break's line end, a soft break's line end from `\r\n`, a footnote reference's number and inline code whose content is not its source slice, as one across a line end, render text that is not their bytes, so a range over any of their bytes covers all of it.

Math renders MathML, which the page leaves out of a unit's text, and a failed render the `Text` the page shows, which maps. An image's alt text becomes an attribute, which holds no text node, and a raw-markup block is the author's markup, which core does not parse, so neither maps. pulldown-cmark gives the line end after a task list's checkbox and a tab's spaces in a code block's indentation an empty source range, so each sits at a point and is covered only by a range across it.

The `Projector` numbers footnotes as pulldown-cmark 0.12.2's `HtmlWriter` does, in order of first appearance among references, definitions and references in an image's alt text, because the number is the writer's state and no event carries it. A bump of pulldown-cmark checks that order against its `html.rs`.

## The adapter's place

The `Projector` sits after `MathRenderer`, so it sees math as the `InlineHtml` the page shows, and before `CodeHighlighter`, which replaces a block's `Text` events with one `InlineHtml`. It steps a `LeafWalk` through the events as `UnitBounds` does, so a stretch's unit comes from the classification the tags come from, for the reason [The unit tags](crates-wolf-core-src-markdown-decisions.md#the-unit-tags) gives.

Core's own spans, the marker, unit and key spans, hold no text, so the page leaves out no `.wolf-src` element. It leaves out text under `math`, which core records nothing for, under the slot, which is the page's own, and the children of a table's structure elements, which hold only the line ends pulldown-cmark's writer puts between rows.

Authored markup inside a unit that writes a `math` element, or a raw-text element such as `style`, around text shifts that unit's later offsets, since the page then leaves out text core records, or counts as text markup core parsed. That residual is accepted, and no test holds it.

## The page's ranges

`paint()` finds a unit by its keyed tags, as `activate()` does, so authored markup that copies a unit's tag without the key takes no highlight ([The key in each tag](crates-wolf-core-src-markdown-decisions.md#the-key-in-each-tag)); `paint.markdown` holds such a `div`. Its ranges are live `Range`s from `document.createRange()`, never `StaticRange`s, because the check reads each registered range's `toString()`, which a `StaticRange` lacks.

The page keeps the latest string and paints it again in the task of every call that changes the body or the active range, so a released unit is painted with no string from core, and no frame shows a swapped body without its ranges. `present()` skips that repaint when the body it shows and its active range are those it painted last, since it would paint the same ranges.

## One swap

Both front-ends and the active-range check's scenario swap a pushed body in through the page logic's `swap()`, macOS's `__wolfUpdate` and GNOME's `preview_swap_script` among them, because a parse per caller can part from the others with no test noticing, and a fixture proves a swap only when it swaps as the front-ends do. `swap()` also tells the page its body changed, so the version it shows resets until the next `present()`.

It moves the parsed body's children into one fragment in a loop and commits one `replaceChildren`, because passing a long body's thousands of children as arguments, through `apply` or a spread, can throw `RangeError`.

## The search colours

Core reads `Search` and `CurSearch` from Neovim's `hl_group_set` events, which name the highlight each group draws in, and resolves each id as the grid does, so the page paints a match as the grid beside it does: a `reverse` group's colours swapped and a cleared `CurSearch` in `Normal`'s colours. Among its events this printed `hl_group_set ["Search",36]` and `hl_group_set ["CurSearch",19]` at attach, and after the `:hi` an `hl_attr_define` of id 59 with both colours before `hl_group_set ["Search",59]`:

```sh
nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only hl_group_set,hl_attr_define --eval '"mark"' --ex 'hi Search guifg=#123456 guibg=#abcdef' --eval '"after-search"'
```

With `CurSearch` cleared, this defined id 38 with neither colour, and the same keys under `--hl --only grid_line` drew `grid_line 2 0 0 [["foo",38],[" bar ",0],["foo",36]]` after `n`, the current match in 38 and the other in `Search`'s 36:

```sh
nix develop --command tools/nvim-probe.sh --ui 30x4 --wolf --only hl_attr_define --ex 'call setline(1, ["foo bar foo"])' --ex 'set hlsearch' --keys '/foo<CR>' --ex 'hi clear CurSearch' --keys 'n' --eval '"x"'
```

The palettes' fallbacks follow the vendored Lighthouse at its pinned `d3dc28fd`, which sets only a background for each group, so the text takes the palette's foreground. `colors/lighthouse.lua` gives `Search` `{ bg = search2BG }` and links `CurSearch` to `IncSearch`, `{ bg = search1BG }`.
