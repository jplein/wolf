# Edit in place plan

Last verified at commit `e934140cc40f42c9e52beb713ea1b61fce6de6f0`.

A plan for editing Markdown in place: the document is shown rendered, and the block under the cursor is shown as raw source in a Neovim character grid. It is a planning report. No source file changes with it, and each claim about the code was checked against the commit above.

It records the decisions taken, the design that follows from them, the measurements behind them and what is still open. It names modules and not line numbers, and it names the specs to change but changes none.

## Goal

The view is the rendered page the preview shows. When the cursor is in a block, that block's source replaces its rendered form, in a monospaced grid that Neovim owns. Moving the cursor to another block renders the one it left and turns the one it entered raw.

## Terms

- **Unit**: the smallest piece of the document that turns raw as a whole. [Units](#units) defines it.
- **Active range**: the units shown raw. It is the cursor's unit, or in Visual mode every unit from the selection's start to the cursor.
- **Slot**: the vertical space the page reserves for the active range, in place of its rendered elements.
- **Unit window**: the Neovim window that shows the active range.
- **Slice**: the part of an active range taller than the viewport that the unit window shows.
- **Anchor**: the row of the active range that a frame's first grid row shows.
- **Retarget**: moving the unit window to a different active range.
- **Projection**: drawing a source range, such as a search match, on rendered text.

## Decisions

Each is settled. The sections after this one hold the design and the reasons.

1. The unit window is never taller than the viewport plus a few rows of overscan.
2. The page owns the scroll position. Neovim's view follows it.
3. Scrolling never changes the active range. Only a command or a click that moves the cursor does.
4. A unit is a leaf block. A table is one unit, wherever it sits, and is never split into rows or cells.
5. Core defines where units start and end. Neovim tracks them with extmarks between renders.
6. Neovim owns the slot's height. The page owns its width.
7. In Visual mode every selected unit is raw.
8. Search matches outside the active range are projected onto the rendered text.
9. `incsearch` is off, and Wolf shows the tentative match itself.
10. Underneath, editing in place is a third kind of content pane. To the user it is an edit pane in a mode.
11. One durable setting per machine, flipped by Toggle Edit in Place, decides the mode of an edit pane as it is made.
12. A click on rendered text moves the cursor to the best guess at the source position under it.
13. A click on a rendered link follows it, and Alt-click puts the cursor inside the link.

## What exists

- `runtime/nvim/init.lua` sends `wolf_markdown_cursor` with the source buffer, a 1-based line and a 0-based character column, from `CursorMoved`, `CursorMovedI`, `BufEnter` and `BufWinEnter`. Core folds it into `Snapshot::markdown_cursors`, and the preview scrolls to follow it.
- `wolf_core::markdown` renders the page with pulldown-cmark, whose offset iterator reports each event's source byte range. It places `wl-{L}-{C}` marker spans, one per line and one per `MARKER_COLUMN_STRIDE` columns, described in the module's doc comment.
- Core attaches to Neovim as an `ext_multigrid` UI, so each window has its own grid.
- Neovim highlights Markdown with treesitter. That is a second Markdown parser, separate from pulldown-cmark, and the two can disagree at the edges of a block.
- [Decision 5 of the architecture spec](../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-is-synthesized) gives scrolling to Neovim: gestures are forwarded as line steps and the grid is sized to the viewport.
- `init.lua` sets `wrap`, `linebreak` and `smoothscroll`.
- The preview swaps a new body into the live page and re-anchors its scroll in the same JavaScript task (`__wolfUpdate`).

## The pane

### What the user sees

To the user there are edit panes and preview panes. An edit pane either edits in place or shows the plain character grid, and that is a mode of the pane.

Underneath, an edit-in-place pane is a third kind of content pane, because it behaves so differently from the other kinds.

| Kind underneath | To the user    | Shows                                       |
| --------------- | -------------- | ------------------------------------------- |
| Plain edit      | an edit pane   | the Neovim character grid                   |
| Edit in place   | an edit pane   | the rendered page with the active range raw |
| Preview         | a preview pane | the rendered page                           |

### The setting and its command

One setting says whether an edit pane edits in place when it is made. It is durable state in `wolf.sqlite`, the database [the application state spec](../specs/application-state.md) describes, and not an entry in the configuration file. It starts off.

Each machine's `wolf.sqlite` holds the setting, which the application and every session server on that machine share. A session's panes follow its server's machine, so a tab of another machine's session follows that machine's setting.

Toggle Edit in Place is the only command for it. There is no Edit in Place command, and Edit, Preview and their other-pane flavors never change the setting.

- With an edit pane active, the command flips that pane's mode and sets the setting to the pane's mode after the flip.
- With no edit pane active, it flips the setting.

| Setting before | Active edit pane before | Pane after | Setting after |
| -------------- | ----------------------- | ---------- | ------------- |
| off            | plain                   | in place   | on            |
| on             | in place                | plain      | off           |
| on             | plain                   | in place   | on            |
| off            | in place                | plain      | off           |

The command changes the active pane only. With several edit panes open, turning the setting on does not turn the others to editing in place.

The command's menu item is checked when the active edit pane edits in place, or, with no edit pane active, when the setting is on. With no edit pane active the command changes nothing on screen, so a toast says what the setting became.

### Where the setting applies

[Edit in place](../specs/pane-model.md#edit-in-place) holds the rules. A pane made by splitting an edit pane, through the split commands, `<C-w>s`, `<C-w>v`, `:split`, `:vsplit` or `:new`, takes the mode of the pane it was split from, whatever the setting, unless its window first shows a preview or a terminal, when it inherits nothing. Every other pane takes the setting at the moment it becomes an edit pane:

- a new pane, such as the first pane of a new tab, or a pane that binds after a Neovim restart;
- a preview pane that becomes an edit pane, by the Edit command or by any other route;
- a terminal pane whose window comes to show a buffer that is no terminal.

Edit in Another Pane runs from a preview pane. When it binds into another pane, that pane takes the setting if it is a preview pane, and keeps its mode if it is an edit pane. On its split, the new pane keeps the preview and the pane it ran from edits, taking the setting as a preview pane that becomes an edit pane, so the model need not tell that split from the others ([why](wolf-core/pane-model.md#an-edit-panes-mode-is-settled-from-the-reports)).

The setting never changes a pane that is already an edit pane. Take the setting on, a plain edit pane on the left and a preview pane on the right. Edit in Another Pane from the preview opens the file in the left pane, which stays a plain edit pane.

A mode, once taken, stays with the pane:

- **A file that is not Markdown.** An edit pane that edits in place shows it as the plain grid and keeps its mode, so the next Markdown file opened there is edited in place. The setting is untouched.
- **A restored tab.** Each edit pane comes back in the mode it was saved in, whatever the setting.

### Opening a file

- With an edit pane active, the file opens there and the pane keeps its mode.
- With a preview pane active, the file is previewed there, as [the preview output section of the architecture spec](../specs/architecture.md#output-preview-core--front-end) describes. A file the pane cannot preview opens in it, which makes it an edit pane. A `wolf --wait` open is never previewed, and is placed as with neither active.
- With neither active, as when a terminal pane or the drawer is active or the tab has no pane, [the file-open spec](../specs/cli-and-file-open.md)'s list chooses the pane. An existing edit pane keeps its mode. A new pane, or a preview pane turned into an edit pane, takes the setting.

A file opened from the command line, as `wolf FILE`, follows the same rules as an open from a picker, an open dialog or a sidebar row. In the file-open spec, that replaces the preference for an editor pane over an active preview.

### What this touches

- **Pane mode.** A pane's mode is derived and never stored: it is in preview mode when its window appears in `Snapshot.previews`, and in edit mode otherwise. An edit pane's in-place mode outlives the file it shows, so the pane model has to hold it.
- **Saved state.** A saved pane's `kind` is one of `edit`, `preview` or `terminal`, and the in-place mode is the `edit` pane's `in_place` flag rather than a fourth kind. The setting is a row of the database's `settings` table.
- **A pane already showing the file.** The file-open spec focuses an editor pane that already shows the file and does not count a preview of it. An edit pane counts in either mode.

## Units

A unit is the innermost leaf block under the cursor. Lists, list items, blockquotes and footnote definitions are containers. They are never units, and Wolf descends through them to the leaf.

The leaves are:

- a paragraph, heading, code block, raw-markup block (pulldown-cmark's `HtmlBlock`) or thematic break;
- a table, which is a leaf because Wolf does not descend into it;
- a list item's own text, without its nested lists;
- an empty list item.

Container markers such as `- ` and `> ` are prefixes of a line, so two leaves seldom share one. A bare carriage return can put two on one line, since pulldown-cmark reads it as a line ending and Neovim does not, and the later leaf then joins the earlier leaf's unit. A unit is therefore a range of whole lines.

The units of this list are lines 1-2, 3, 4 and 5:

```text
- item one
  continued
  - nested a
  - nested b
- item two
```

Every line belongs to exactly one unit. A unit owns the blank lines after it, and the first unit owns any blank lines before it. A cursor on a blank line therefore always has an active range, and `o` followed by typing starts inside the unit above.

A line that belongs to no leaf, such as a link reference definition, is owned as a blank line is: by the unit before it, or by the first unit when none precedes it. A source with no leaf, such as an empty one or one of blank lines only, is one unit that covers every line, and an empty source is one unit on line 1, because a Neovim buffer always has one line.

A list item is the empty list item leaf only when it has no child block at all. An item that holds nothing but a nested container, as the outer item of `- - a` does, is no unit, and its line belongs to the leaf inside.

Lines are counted as Neovim counts a file's: a final newline ends the last line and starts no new one. A caller that joins a buffer's lines with newlines ends the last line with one too, or a buffer whose last line is empty counts one line short.

The unit window shows whole source lines, so an active list item appears with its marker and indentation, at its source column. Its rendered bullet is hidden and its siblings stay rendered. The raw text does not line up with the siblings' rendered indentation.

### The unit table

Core computes a unit table with every render: each unit's first and last source line. It is one function over the pulldown-cmark event stream, `wolf_core::markdown::unit_table`, and nothing in Neovim or a front-end depends on the rule it applies.

Core is the authority because it produces the elements the slot replaces. If the page and the unit window disagreed by a line, that line would be shown twice or not at all.

Points the function has to get right:

- **Tight list items.** pulldown-cmark 0.12.2, the version `Cargo.lock` pins, emits a tight item's text as inline events directly inside the `Item`, with no `Paragraph` around them, and a loose item's inside a `Paragraph`. Each run of that text between the item's child blocks is a leaf, so text that resumes after a nested block is a unit of its own.
- **Partition.** The table covers every line once, in order, with no gaps. A property test over generated Markdown in `crates/wolf-core/tests/markdown_units.rs` asserts it.

### Tagging the page

The page always holds every unit rendered. Making a unit active hides its rendered form and sizes the slot. Core renders nothing for it, because moving the cursor does not change the text.

The page needs to find a unit's rendered nodes from its line range. Wrapping each unit in an element would break child selectors in `markdown/base.css`. So `render_body` tags each unit as [Unit tags](../specs/markdown-stylesheet.md#unit-tags) specifies, from the walk that computes the unit table: `data-wolf-unit="F-L"` on a leaf's own element, a pair of zero-size `.wolf-src` spans around a tight list item's own text, and a pair of comments around a raw-markup block.

A tight list item has no element of its own to hide, so hiding it means hiding the run of sibling nodes between its spans. Each body core publishes carries the unit table of the text it renders, so the page's tags and the table always match.

### Tracking in Neovim

Core pushes each unit table to `init.lua`, which stores it as extmarks. Neovim moves extmarks as text is inserted and deleted, so the boundaries stay right between renders. Pressing Enter inside a table grows the active range at once.

`init.lua` accepts a table only when its `changedtick` equals the buffer's. A table computed for older text would put marks on the wrong lines. During fast typing tables are dropped, and the extmarks carry on until one matches.

### Retargeting

`init.lua` looks up the cursor's unit on `CursorMoved` and `CursorMovedI` and moves the unit window before Neovim draws. The lookup is local and synchronous.

With leaf units, retargeting is the hot path. Holding `j` down a list changes the active range on every key repeat: one item renders, the next turns raw, and the page shifts by the difference in height.

What the user sees when the structure changes:

- Typing a blank line inside a paragraph leaves both halves raw until the next table lands. The window then shrinks to the half with the cursor.
- Joining two paragraphs grows the window over both when the table lands.
- Typing an opening code fence makes everything below it one unit until the fence closes. The viewport cap absorbs that.
- Starting a new list item renders the item above once the table lands.

## The unit window

### Why it is capped at the viewport

A window as tall as its unit would make scrolling a matter of moving a drawn grid, with no round trip to Neovim. [The measurements](#a-tall-window-against-a-capped-one) rule it out: Neovim's treesitter highlighter does work for the rows a window shows, and the cost of an edit grows faster than the window's height.

The cap is the viewport's height in rows plus a few rows of overscan. A unit that fits is shown whole, which is the usual case.

### Height and width

Width flows from the page to Neovim. Wolf sets the window's width in columns from the page's content column.

Height flows from Neovim to the page. Neovim wraps the text and is the only side that knows how many rows the active range takes. `init.lua` refits the window on `TextChanged`, `TextChangedI`, `CursorMoved` and `CursorMovedI`:

1. it reads the active range from its extmarks;
2. it asks `nvim_win_text_height` for the range's rows;
3. it sets the window's height, up to the cap;
4. it pins the top line to the range's first line, or to the slice's;
5. it notifies core with the range and the row count.

The page sets the slot to the row count times the cell height when it presents that frame. [The refit measurement](#refitting-in-the-same-flush) shows that the new height, the resize and the redrawn rows arrive in one flush.

Until the unit window exists, each front-end sizes the slot as the unit's count of source lines times the height of one editor cell, as [Output: preview](../specs/architecture.md#output-preview-core--front-end) says, and the slot stays empty.

`nvim_win_text_height` is linear in the range's lines. A very large active range should cache its total and measure only the lines that changed.

### Page rules

[Page rules](../specs/markdown-stylesheet.md#page-rules) holds them, and core's page logic applies them:

- A change of the active range holds the scroll position, so everything above the change keeps its place on screen, and on an edit the slot grows or shrinks downward.
- A retarget scrolls only when the new slot is not wholly in view, and then by the least that shows it.
- A front-end that swaps a new body into the page applies the range again in the swap's own JavaScript task.

## Scrolling

### The model

The page reserves a slot as tall as the active range's raw source. The unit window covers the part of the slot that intersects the viewport. It is a slice of a virtual grid as tall as the slot.

When the active range fits in the viewport, the window is the whole range. Scrolling moves the drawn grid with the page and clips it at the viewport's edge, and Neovim takes no part.

This inverts [decision 5 of the architecture spec](../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-is-synthesized) for this kind of pane. Wheel and trackpad input goes to the page, and is not forwarded to Neovim as line steps.

### An active range taller than the viewport

1. The gesture scrolls the page at once.
2. Wolf computes which rows of the range the viewport covers and asks Neovim for that slice, through a Lua function that sets `topline` and `skipcol`.
3. Each frame carries its anchor. Wolf draws the grid at that anchor in the slot, and never where it expects the slice to be.

The third step keeps the display consistent. A late frame shows as blank rows at an edge once the overscan runs out, and text is never drawn at the wrong offset.

The grid sits at a pixel position in the page and only its content is quantised to rows, so the page scrolls smoothly.

### When Neovim scrolls

Pressing `j` on the slice's last row makes Neovim scroll the unit window. The frame carries the new anchor, so the grid is drawn in the right place. The page then scrolls to bring the cursor into view, which yields a slice request matching what Neovim shows.

This does not loop. The slice request depends only on the page's scroll position, and the page follows the cursor only when the cursor is outside the viewport.

### Scrolling leaves the active range alone

Scrolling by gesture or scrollbar never changes the active range. The alternative, the cursor following the viewport into the next unit, would flip units between raw and rendered during a scroll. Their heights differ, so the page would jump under the gesture.

Inside an active range taller than the viewport, scrolling does move the cursor within the range. Vim keeps the cursor inside its window and the window is the slice, so the cursor rides the slice's edge until it reaches the range's first or last line.

When the active range is scrolled out of view, the unit window stays alive and nothing of it is drawn. The slot keeps its height, so the page does not shift. A key that edits or moves the cursor scrolls the page back to it first.

### Vim's scroll commands

These commands are defined against Neovim's window, which is the unit and not the user's viewport. In a three-row unit `Ctrl-F` would move three lines. Wolf remaps them against the page's viewport, at every unit size.

| Commands                               | Meaning here                                            | Can change the active range |
| -------------------------------------- | ------------------------------------------------------- | --------------------------- |
| `Ctrl-E`, `Ctrl-Y`, `zz`, `zt`, `zb`   | scroll the page                                         | no                          |
| `Ctrl-D`, `Ctrl-U`, `Ctrl-F`, `Ctrl-B` | move the cursor by a viewport-sized step                | yes                         |
| `H`, `M`, `L`                          | move the cursor to the viewport's top, middle or bottom | yes                         |

`scrolloff` is zero in the unit window, and the page's cursor following supplies the margin.

## Clicks

A click inside the unit window goes to Neovim, as a click in any grid does.

A click on rendered text moves the cursor there, which makes the unit under it the active range. The page resolves the click to a position in its elements, and Wolf maps that to a position in the source. The mapping is a best guess: rendered text leaves out the markup around it, so a click beside a bold word can land on either side of its `**`.

[The projection](#search-highlight) maps source ranges to rendered text, and a click needs the same mapping read the other way.

A click on a rendered link follows the link as it does in a preview pane, but for a link to a local file, which is never previewed: it takes the fate [Preview trust §4](../specs/preview-trust.md#4-following-a-clicked-link) gives a file core declines to preview, which opens it in the pane, still an edit pane, on macOS, and refuses it on GNOME. Alt-click, which is Option-click on macOS, puts the cursor inside the link instead.

## Visual mode

The active range runs from the selection's start to the cursor, and every unit in it is raw. Leaving Visual mode collapses it to the cursor's unit.

Projection was considered and rejected for selections. A selection is acted on exactly, and on rendered text the user cannot see whether the `**` around a word is inside it. A blockwise selection is defined by columns, which rendered proportional text does not have.

The cost is that `ggVG` turns the whole document raw while the selection lasts. The viewport cap and the slice handle that.

## Search highlight

Neovim draws matches inside the active range. Outside it the text is rendered, so Wolf projects the matches.

1. **Neovim says what matches.** `matchbufline()` returns every match with its line and byte offset, under Vim's own regex rules. `init.lua` sends the list when the search pattern or the text changes.
2. **Core maps source ranges to rendered text.** pulldown-cmark reports each text run's source range, and `wolf_core::markdown` already relies on those bytes being identical to the rendered text. Core turns a match into a unit and character offsets in that unit's rendered text. The `wl-` markers are too coarse for this.
3. **The page paints without changing its elements.** The CSS Custom Highlight API styles text ranges with no added elements, so the stylesheet's selectors and the layout are untouched.

A match with no rendered text, such as one inside a link's address or one covering only `**`, shows nothing on the page. `n` still reaches it, and the unit turns raw when the cursor lands.

### Incremental search

With `incsearch` on, Neovim scrolls the window to the tentative match while the pattern is typed, and fires no `CursorMoved` until Enter. [The measurement](#the-view-during-incremental-search) confirms it. The unit window would show lines from elsewhere in the buffer, with nothing telling `init.lua` to retarget.

So `incsearch` is off, and Wolf shows the tentative match:

- On `CmdlineChanged`, `init.lua` runs `matchbufline()` on the pattern typed so far and sends the matches, with the first after the cursor marked as current.
- The page highlights them through the projection and scrolls to the current one.
- The cursor and the active range stay where they are until Enter. On `<Esc>` the page scrolls back.

Two costs follow. Matches inside the active range's grid are not highlighted while the pattern is typed, which a temporary window-local `matchadd()` can cover. Wolf has to read the pattern out of the command line for `/` and `?`, and a live preview for `:s` is left out.

## Measurements

All of these but [the commands typed in a float](#commands-typed-in-a-focused-float) ran against Neovim 0.12.6, the version `bazel/nvim` pins, started with `--clean --embed --headless` and driven through a msgpack-rpc client attached as an `ext_multigrid` and `ext_linegrid` UI. That is stock Neovim with its bundled parsers and queries, not Wolf's runtime with its vendored nvim-treesitter. The host was a shared Linux container, so the absolute times are indicative and the ratios are the finding.

### A grid taller than the editor

With the UI attached at 80 by 24 and a 3,000-line buffer of plain text:

- `nvim_ui_try_resize_grid` accepted 500, 2,000 and 20,000 rows, and Neovim drew into every row.
- `nvim_open_win` with `height = 500` returned a window 500 rows tall.
- After `nvim_ui_try_resize_grid`, `winheight()` still reported the layout's 22 rows, while a float created at 500 rows reported 500.
- One `j` in a 500-row grid redrew 3 rows, 5 with `cursorline`, and 503 with `relativenumber`.

### A tall window against a capped one

The buffer held 200 lines of prose around one block of N rows, with `filetype=markdown`, `nowrap` and treesitter started. `vim.g._ts_force_sync_parsing` was set, so each figure is the total work for one edit and not the latency a user would feel with asynchronous parsing. The figure is the median of three runs of typing one character mid-block and redrawing.

| Block      | Rows  | 50-row window | Window as tall as the block        |
| ---------- | ----- | ------------- | ---------------------------------- |
| Table      | 100   | 52 ms         | 131 ms                             |
| Table      | 500   | 71 ms         | 2,774 ms                           |
| Table      | 2,000 | 146 ms        | not finished after several minutes |
| Fenced Lua | 100   | 27 ms         | 42 ms                              |
| Fenced Lua | 500   | 74 ms         | 318 ms                             |
| Fenced Lua | 2,000 | 218 ms        | 4,221 ms                           |
| List       | 100   | 34 ms         | 45 ms                              |
| List       | 500   | 42 ms         | 363 ms                             |
| List       | 2,000 | 88 ms         | 4,591 ms                           |

Opening and deleting a line cost about the same as typing in every case. `j` stayed under 3 ms everywhere. The first paint of a tall window grew the same way: 2.1 s for the 500-row table and about 4.2 s for the 2,000-row list.

Going from 500 to 2,000 rows multiplied the cost by about 13 for code and lists. The cause was not isolated. Plain text in a 2,000-row window redrew in about 8 ms, which points at treesitter and not at grid drawing.

A separate finding applies to Wolf as it stands: in a 50-row window, an edit inside a 2,000-row block cost between 90 and 220 ms of parsing.

### Refitting in the same flush

A float 60 columns wide was sized to a three-line unit with `wrap` and `linebreak` on. The unit was tracked by an extmark whose end has right gravity, and the refit ran from the autocmds named in [Height and width](#height-and-width).

| Action                            | What arrived, in order                                         |
| --------------------------------- | -------------------------------------------------------------- |
| `o` on the unit's last line       | notification of 6 rows, grid resize to 6, changed lines, flush |
| Typing 70 characters, which wraps | notification of 7 rows, resize to 7, lines, flush              |
| `<CR>` in insert mode             | notification of 8 rows, resize to 8, lines, flush              |
| `dd`, then `u`                    | notification, resize, lines, flush for each                    |

In every case the `win_viewport` top line stayed on the unit's first line. Neovim sent no frame with the old height or a scrolled view.

`nvim_win_text_height` over wrapped lines took 4.6 ms for 2,000 lines and 40 ms for 20,000.

### Search matches

On a 6,000-line buffer `matchbufline()` returned 6,000 matches of a literal word in 5.4 ms, and 12,000 matches of a very-magic alternation in 36 ms.

### The view during incremental search

A three-row float showed lines 100 to 102 of a 2,000-line buffer, and the typed pattern matched only on line 900.

| Setting       | While the pattern is typed                                | After `<Esc>`                | After `<CR>`                       |
| ------------- | --------------------------------------------------------- | ---------------------------- | ---------------------------------- |
| `incsearch`   | the window's top line moves to 899, with no `CursorMoved` | the view returns to line 100 | cursor on 900, `CursorMoved` fires |
| `noincsearch` | no frame is sent                                          | unchanged                    | cursor on 900, `CursorMoved` fires |

### Commands typed in a focused float

This ran against Neovim 0.12.7 with `--clean --headless` and no UI attached. Two windows sat side by side on one file, and a focused float over one of them showed the same file. The results were the same with the float over either window.

| Typed in the float | Result                                                             |
| ------------------ | ------------------------------------------------------------------ |
| `:split`           | splits the last window that is not a float, and never the float    |
| `:edit other.md`   | the float shows `other.md`, and the window under it keeps its file |
| `:q`               | closes the float, and the window under it stays open               |

## Open questions

### Presentation

This is the main risk, and it applies at every unit size. The page scrolls inside the web view's own process. A natively drawn grid positioned from JavaScript scroll events trails the page by at least a frame, which would show as wobble at the slot's edges during momentum scrolling.

The same question covers a retarget and a slot resize, where the page's layout and the grid have to change in one displayed frame. Retargeting at key-repeat rate makes it visible.

There are two candidates, and choosing needs a prototype on both WebKit hosts:

- **Wolf drives the scroll.** It captures gestures natively and sets the grid's position and the page's scroll from one source.
- **The grid is a canvas in the page.** It is in step with the page by construction, at the cost of a second grid renderer in JavaScript.

Neither was tested. The measurements above ran without a GUI.

### Which window

The unit window can be a float, the pane's own window with its grid resized, or the pane's own window left at the viewport's size. Choosing needs each one driven through an attached UI.

- **A float.** It reports its own height through `winheight()`. Commands typed in it act on the float and not on the pane, as [the measurement](#commands-typed-in-a-focused-float) shows, so `:q`, `:edit` and `:split` each need handling. The pane model takes the active pane from Neovim's current window, and a float is a window no pane holds.
- **The pane's own window, with its grid resized.** Every command acts on the pane's window. `winheight()` reports the layout's rows and not the grid's.
- **The pane's own window, at the viewport's size.** Its top line is pinned to the active range's first line, and the front-end paints only the range's rows. Nothing is resized, every command acts on the pane's window, and the viewport cap holds by construction. Neovim also draws and highlights the rows below the range, which nobody sees.

### Smaller questions

- **Dragging.** Whether a drag across rendered text starts a Visual selection.
- **The cursor off screen.** Whether the page shows that the cursor is out of view, and in which direction.
- **Raw list items.** Whether the grid is shifted so a raw item's text lines up with its rendered siblings.
- **Wrapping in tables.** Whether the unit window sets `nowrap` for a table, and scrolls sideways.
- **Cursor in a tall range.** Keeping the cursor still while a tall active range scrolls needs a hidden window for the cursor and another for the slice. It is left out unless the moving cursor proves unwelcome.
- **Autocmd coverage.** `CursorMoved` does not fire for every cursor move. A frame whose anchor lies outside the active range should not be presented, as a guard.
- **The highlight API on Linux.** WKWebView has it at the macOS build's minimum OS. For WebKitGTK it is inferred from the pinned nixpkgs revision's age, and evaluating `'highlights' in CSS` in the preview would confirm it.
- **Projection through altered text.** Entities, math and image alt text render as something other than their source bytes, so a match inside one maps to the whole run or to nothing.

## Specs and docs to change

- `specs/architecture.md`: decision 5, and the preview output section for the third pane mode, the unit table, the slot and the anchor.
- `specs/init-lua-contract.md`: the unit table push, the refit notification, the slice request, the match list and the `incsearch` setting.
- `specs/markdown-stylesheet.md`: the unit markers, the slot and the highlight styles.
- `specs/pane-model.md`: the third kind of pane, its stored mode, and where an opened file is placed.
- `specs/application-state.md`: the saved pane's mode and the setting.
- `specs/cli-and-file-open.md`: the placement of `wolf FILE` by the active pane's kind, and the mode a pane takes.
- `specs/command-lifecycle.md`: the Toggle Edit in Place command.

## Order

Steps 2 to 4 are built. They depend on neither the presentation nor the choice of window. Step 5 waits for both choices.

1. Prototype presentation on both hosts, since it can change the shape of everything drawn, and measure the candidates for [the unit window's window](#which-window).
2. The unit table in core, with its partition property test.
3. The pane kind, the setting and the Toggle Edit in Place command, showing the rendered page with no unit raw.
4. Unit markers in the page and activation by line range, with each front-end activating the cursor's unit behind a slot of its lines in editor cells.
5. The unit window: extmark tracking, retargeting and the refit.
6. Page-owned scrolling, the slice and the remapped scroll commands.
7. Visual mode's active range.
8. Projection, then search highlight and the tentative match.
