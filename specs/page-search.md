# Page search

This spec owns one part of what passes between [`runtime/nvim/init.lua`](../runtime/nvim/init.lua), core and a front-end for a window of an edit pane that edits in place: the search matches its page paints and the command lines entered from it. A difference between this file and the code is a bug in one of the two.

[Edit in place](edit-in-place.md) owns the rest of what passes between them, and [Edit-in-place page](edit-in-place-page.md) the page itself.

## Search matches

For each buffer that a window [`wolf_set_in_place`](edit-in-place.md#which-windows-edit-in-place) lists shows, named and with the `filetype` `markdown`, as the last window scan of [`wolf_setup_window_tracking`](init-lua-contract.md#wolf_setup_window_trackingchan) found them, `init.lua` notifies **`wolf_search_matches`** with `(buf, tick, matches)`: the buffer's `changedtick` and the matches of the search pattern, as one flat list of a 1-based line, a 0-based byte offset and a byte length for each match.

It notifies the same for each [preview scratch](preview-navigation.md#the-matches) a window shows, as that scan found them, and for no other buffer.

The pattern is the last search pattern, `@/`, and the list holds the matches Neovim highlights while `'hlsearch'` is on and `v:hlsearch` is `1`, and is empty otherwise, as after `:nohlsearch` until `n` or a new search. While a `/` or `?` command line that holds text is open with `'incsearch'` and `'hlsearch'` both on, in any window and on any buffer, the pattern is [the one typed in it](#a-typed-pattern), whose matches Neovim highlights whatever `v:hlsearch` is.

`matchbufline()` finds the matches, each within one line, and applies `'ignorecase'`, so a pattern whose every match spans lines, typed or not, sends an empty list. `init.lua` adds `'smartcase'`, which `matchbufline()` leaves out: while both options are on, a pattern that holds an upper-case letter, as Neovim's own test reads it, matches with case.

The list differs from Neovim's own highlight where it reads every pattern with `'magic'` on, where after `*`, `#`, `g*` or `g#` it applies `'smartcase'`, which Neovim's highlight then leaves out, where `matchbufline()` ends a line's matches at its first match of no text, so that `two\|` finds only a `two` that starts its line ([measurement](../notes/edit-in-place-measurements-typed-search.md#a-match-of-no-text)), and for a typed line in the cases [A typed pattern](#a-typed-pattern) names.

A match of no text is left out, so a pattern that matches only the empty string, such as `\zs`, sends an empty list, and so does one that does not compile, whose error the user never sees.

A list holds at most `MATCH_LIMIT` matches, a constant of `init.lua`, those of no text counted before they are left out: those on the lines nearest the cursor's line, the current window's when it shows the buffer and otherwise the first listed window's that does, or for a scratch the first window's that shows it, so that one send stays short ([measurement](../notes/edit-in-place-measurements-search.md#search-matches)).

### A typed pattern

`init.lua` reads the pattern typed so far at each `CmdlineChanged` of the line, from the line's text, since `@/` holds the last search's pattern until `<CR>` runs the line ([why](../runtime/nvim/README.md#decisions)). It reads the pattern as Neovim's incremental search does:

- The pattern runs to the first terminator, the line's `/` or `?`, that no backslash escapes and that lies outside a `[]` collection, so `/a\/b` searches for `a\/b` and `/x[/]y` for `x[/]y`. A collection runs to the `]` that closes it, or to the line's end, as Neovim's `skip_regexp_ex()` reads one.
- In a `?` line an escaped `?` stands for itself, so `?a\?b` searches for `a?b`.
- An offset may follow the terminator, as in `/alp/e`, and a `;` after the offset chains a search for another pattern, which is then the one read, so `/alp/;/two` reads `two`.
- An empty pattern, as in `//e`, is the one searched for before it: `@/`, or in a chain the pattern before it.
- A line Neovim takes to match everything, such as one that ends in `\|`, sends an empty list, since Neovim then highlights none.

While the line holds nothing, as it opens or once what was typed is deleted, the buffer's own list stands, though Neovim highlights none once a typed pattern is deleted. A chain whose earlier search finds nothing ends there in Neovim, which highlights that search's pattern, where the list reads the chain's last.

The state belongs to the line's `v:event.cmdlevel`: a line opened inside it, as by `<C-r>=`, neither reads its text as the pattern nor ends the state. A `:` line sends nothing for a typed key, nor does a `/` or `?` line while either option is off, since Neovim then highlights no other match.

Neovim's incremental search moves the current window's cursor to the match the line would land on at each key that comes with no other key pending, and at none that comes with others, as each key of the pattern in `/alpha<CR>` sent at once does ([measurement](../notes/edit-in-place-measurements-typed-search.md#the-cursor-while-keys-are-pending)). The [bound](#search-matches) on a typed list of that window's buffer is taken around the line the cursor stands on at the key, and the close [sends such a list again](#when-the-matches-are-sent) where it reached `MATCH_LIMIT`.

### When the matches are sent

`init.lua` checks each such buffer on `SafeState`, which Neovim triggers after each of `/`, `?`, `*`, `#`, `n`, `:let @/`, `:nohlsearch`, an option set and an edit, and in Insert mode after each typed key ([measurement](../notes/edit-in-place-measurements-search.md#search-matches)), and at each `CmdlineChanged` of a line whose [pattern it reads](#a-typed-pattern).

It sends a buffer's list when what the list is found from differs from what it was found from at the last send: while Neovim highlights matches, the pattern, `'ignorecase'`, `'smartcase'` and the `changedtick`, and while it highlights none, only that, so an edit then sends nothing.

A cursor move changes none of these, so it sends nothing, and a list cut at `MATCH_LIMIT` stays as it was found. A buffer the window scan drops forgets its last send, so it sends again when it comes back.

As the line closes, its pattern stops standing for `@/`, so the `SafeState` after it, whether `<Esc>` or another way out abandoned the line or `<CR>` ran it, sends each buffer's own list where what it is found from differs from what the typed list was found from: that of `@/` as Neovim puts it back, or as the search set it.

Where a buffer's last list was sent while the line was open and reached `MATCH_LIMIT`, those of no text counted, that `SafeState` sends its list again whether or not what it is found from differs, cut around the cursor's line as the line leaves it ([A typed pattern](#a-typed-pattern)).

### What core answers

Core keeps each buffer's latest list, its matches in buffer order, with its tick as `Snapshot.search_matches`, keyed by buffer, for a buffer an `in_place` entry shows or a scratch a `previews` entry's window shows, and drops it with the buffer's last such entry. A session client folds the notification as its server does.

For a window with a [frame](edit-in-place.md#the-frame), [`projection::search_paint`](../crates/wolf-core/src/markdown/projection.rs) answers the string the page's [`paint()`](edit-in-place-page.md#painting) takes: its buffer's matches, mapped through the projection of the body the frame names, in the set `wolf-search`. It maps them only against a body rendered at their own tick, so a highlight never lands on text an edit has moved: while that body is at another tick it answers none, and the page keeps the string it was given before.

A buffer with no match answers the body's string with no range at any tick, so `:nohlsearch` clears the page at once. The string depends on nothing but the matches and that body, so a cursor move leaves it as it was. It holds no current match, since the match under the cursor lies in the active range, whose rows draw Neovim's own `CurSearch`.

An `in_place` window with no frame has none, and a preview window's string is [its scratch's](preview-navigation.md#the-matches), with its current match.

### A match with no rendered text

A match of the list the page paints that covers no rendered text, as one wholly in a link's address, an HTML comment, markup such as `**`, an image's alt text, math or a checkbox does, maps to a point ([Mapping](edit-in-place-page.md#mapping)) that the string carries, and the page draws a marker there.

A match that covers any rendered text gets none, since that text is painted, the text core [lines up](raw-markup-text.md#lining-up) in a raw-markup block included. Nor does one while the unit that holds it shares a line with the active range, whose rows show it, or while the unit its point lies in does, whose text the slot hides.

The marker starts at the caret before the first character after the point, or after the last one when none follows. It is one em wide, the computed `font-size` of the element whose text holds that character, and as tall as the caret the engine draws there. Its background is the search matches' ([Colours](markdown-stylesheet.md#colours)). The page draws one marker at a point, however many matches stand there.

Each marker is a `div.wolf-mark` that names its point as `data-wolf-at="F-L O"`, its unit's lines and its offset, placed absolutely in one `div.wolf-marks` that the page keeps in the [key's span](preview.md#the-key) while a marker stands, so no node joins the body's children. A marker lays out no box: no unit's box, line break or position changes when one is added, moved or removed, and no pointer event reaches it.

The layer stacks below the document's text and every background the document paints, so the text a marker overlaps stays readable, and a marker in a code block or a table's header cell is hidden.

The page draws only the markers of points in the parts that reach from a viewport's height above the viewport to one below it, or every one in a body whose children are not all parts, so a paint costs the markers near the viewport ([measurement](../notes/crates-wolf-core-src-markdown-decisions-projection.md#a-match-with-no-rendered-text)). In the task of each `swap()`, `patch()`, `activate()`, `deactivate()`, `reapply()`, `present()` and `paint()`, it draws them again for the page as that call leaves it, so a marker below a slot whose height changes moves with its text.

A resize of the viewport draws them again, and so does a scroll of more than half the viewport's height from where the page last drew them, each in the task of its event.

## A search command line

A `/` or `?` command line entered from a window that shows its page, one that [`wolf_set_in_place`](edit-in-place.md#which-windows-edit-in-place) lists whose buffer took a [unit table](edit-in-place.md#the-unit-marks), frames the match the search would land on when `'incsearch'` is on as it opens ([The landing range](#the-landing-range)), and a `:` line entered from it shows the window whole from the change that [turns it](#a-colon-line). Each is a search line here.

The page places a `/` or `?` line's range by Neovim's own view of the window, moves only when it has to, and goes back to where it stood when the search finds nothing or is abandoned, as [Page rules](edit-in-place-page.md#page-rules) says.

Neovim's own incremental search and preview move the window's view and cursor and draw what they show, and Wolf sets neither `'incsearch'` nor `'inccommand'`, sets no view and adds no match, and for a typed key sends only the refits this section gives and each buffer's list of [the typed pattern's matches](#a-typed-pattern) ([why](../runtime/nvim/README.md#decisions)). A view set in `CmdlineEnter` would not stand, since `'incsearch'` puts back at each typed key the view it saved before `CmdlineEnter` ran ([measurement](../notes/edit-in-place-measurements-search.md#a-search-line-shown-whole)).

A search line holds its window from the moment a `/` or `?` line opens, or a `:` line turns, to the first refit after it ran ([Where the line lands](#where-the-line-lands)). The state belongs to the line's `v:event.cmdlevel`: a line opened inside it, as by `<C-r>=`, neither ends it nor starts one. A `/` or `?` line entered from any other window, or while `'incsearch'` is off, changes nothing, and `<CR>` then retargets as any cursor move does. One entered in Visual or Operator-pending mode is framed the same way.

### The landing range

While a `/` or `?` line holds the window, nothing pins it, [`wolf_show_slice`](edit-in-place.md#the-slice) does nothing for it, and each refit of it sends a frame whose `search` is set and whose `whole` is not, so a page tells from its frame alone that the line is open.

A `SafeState` refit also follows the line's opening, and `<C-g>` and `<C-t>`, keys that move to another match with no `CmdlineChanged`. Neovim sends the rows its search draws for a key only after `CmdlineChanged` and `SafeState` run, so the key's frame reaches core before them, in the flush that carries them ([measurement](../notes/edit-in-place-measurements-landing.md#a-frame-and-the-rows-of-a-key)).

Its active range is every unit that covers a line from the first line of the match the search would land on to the cursor's line, and for a line entered in Visual mode the selection's other end, `line("v")`, and every line between, as [The refit](edit-in-place.md#the-refit) reads a selection. At a key it searches at, Neovim puts the cursor at the end of that match, on its last line, and with no match where the line opened ([measurement](../notes/edit-in-place-measurements-landing.md#the-cursor-and-the-view-at-a-key)).

Neovim searches at no key typed with others pending, so there the cursor and the view stand as the last key it searched at left them, on that key's match, or where the line opened before any. The refit sends nothing while the window stands as its last refit left it ([The refit](edit-in-place.md#the-refit)), so the range stands until a key Neovim searches at, or the line's end ([measurement](../notes/edit-in-place-measurements-landing.md#a-key-typed-with-others-pending)).

The match's first line is that of the nearest match of the pattern [read in the line](#a-typed-pattern) that starts before the cursor, searching back from it. While the cursor stands where the line opened, or the line reads no pattern Neovim highlights, the range is the cursor's own, which with no match is the one the line opened from.

The scalar `search_row` of such a frame is the window row the cursor stands on in Neovim's own view, `0` for the first, or `-1` while the cursor stands where it stood as the line opened, and every other frame's is `-1`. Core carries it in the frame and its [presentation](edit-in-place-page.md#the-presentation), and the page places the range by it ([Page rules](edit-in-place-page.md#page-rules)), since the presentation's cursor stands where it stood as the line opened.

Neovim's view stands, so the range can start below the window's first row, its `anchor` then below `0`, and rows of it can lie outside the window, which the page leaves empty ([The rows](edit-in-place-page.md#the-rows)). Neovim draws its incremental match in the range's rows, and the page paints the typed pattern's matches on the units outside the range ([Painting](edit-in-place-page.md#painting)).

### The window shown whole

From the refit that shows the window whole to the first refit after the line ran, the page draws every row of the window's grid as Neovim draws it, and no rendered unit ([Page rules](edit-in-place-page.md#page-rules)). That refit sends a frame whose `whole` is set, naming the active range the line opened from, with the window's height as its `rows` and an `anchor` of `0`, and flushes. It pins nothing, so the window shows the view Neovim has then.

While the window is shown whole, nothing pins it, [`wolf_show_slice`](edit-in-place.md#the-slice) does nothing for it and every other refit of it sends nothing, so each redraw reaches the page as the grid's rows ([Presenting frames](edit-in-place.md#presenting-frames)).

### A colon line

A `:` line entered from a window that shows its page turns to the window shown whole at the first change of its text, as `CmdlineChanged` reports it, after which these hold, and stays so until it closes, whatever is typed or deleted after:

- `nvim_parse_cmd` reads the text as a command whose typing Neovim follows with the view while `'incsearch'` is on, `:substitute`, `:smagic`, `:snomagic`, `:global`, `:vglobal`, `:sort`, `:vimgrep`, `:vimgrepadd`, `:lvimgrep` or `:lvimgrepadd`, with that option on, or as one it previews while `'inccommand'` is set, the first three or a user command defined with a preview, with that option set. One of the commands named turns only once something follows its name, which could still grow into another command, as `:s` grows into `:so`.
- The lines its range names reach outside those of the active range that the window shows. With no range typed, the substitute commands, and a user command whose default range is the cursor's line, take the cursor's line, and the others the whole buffer.

So `:w`, `:e name`, `:set list`, `:10` and `:%d` never turn it, nor does `:s/a/b` on the cursor's line, whose preview Neovim draws in the range's rows where they stand, and while `'incsearch'` is off and `'inccommand'` is empty no `:` line does. `:%s/a/b`, `:g/pat/` and a `:'<,'>s` whose marks reach past the active range turn it. So does a command on lines of a range taller than the window that the window does not show, since Neovim moves the view to them ([measurement](../notes/edit-in-place-measurements-search.md#a-colon-line-shown-whole)).

Neovim previews the text and moves the view before `CmdlineChanged` runs, but flushes the rows they draw after it, so the frame that turns the page reaches core before the first rows that draw a line outside the range ([measurement](../notes/edit-in-place-measurements-search.md#a-colon-line-shown-whole)). A `:` line that never turned closes as any line does, and the frame that follows an edit it made is the refit's own.

As every such `:` line closes, before it runs, the cursor goes back to where it stood when the line opened, whether or not the line turned. The slice of a range taller than the window can move the cursor while the line is open, before any turn, since in Command-line mode a redraw takes a window's view back to its cursor ([measurement](../notes/edit-in-place-measurements-search.md#the-view-during-incremental-search)), so the line runs from where it opened.

### Where the line lands

The state ends at the first refit after the line closed, but for the one `ModeChanged` runs as Command-line mode ends, which sends nothing: it runs before the line does, with the cursor and view put back to where the line opened ([measurement](../notes/edit-in-place-measurements-search.md#a-search-line-shown-whole)). When no other refit runs, as after `<Esc>`, a search or substitute that finds nothing and a search that lands on its own start, which move no cursor, the refit `SafeState` runs ends it.

The refit that ends the state pins the window and sends its frame with `whole` and `search` unset, its range as [The refit](edit-in-place.md#the-refit) reads it, a selection's after `v/word<CR>` and the edit's after `d/word<CR>`.

The scalars `land` and `land_row` are the window's running count of the search lines that ended, and the window row that the cursor stands on in Neovim's own view after the last one ran, read before the refit pins the window, or `-1` when the cursor stands where it stood as that line opened, so after `:%s/a/b/<CR>` the row of the last line the command changed.

Core carries them in the frame and its [presentation](edit-in-place-page.md#the-presentation), and the page follows each landing once ([Page rules](edit-in-place-page.md#page-rules)): back to the position it recorded for the line, or with the cursor's row where Neovim's own view puts it, which after a `/` or `?` line it does only when that row is not wholly in view. Neovim itself puts the cursor back where the line opened before the line runs, so `<CR>` searches from there.

### A preview's rows

A window that [`wolf_set_in_place`](edit-in-place.md#which-windows-edit-in-place) lists and that is not shown whole sends its last refit's frame again when its redraw starts with its range taking other rows than the last frame it sent says, while a `:` line is open and after, until a frame says its last refit's rows again.

The frame says the range's rows as they are then, and its `last_line` moves by the lines the text gained or lost, which are taken to lie in the range. So a preview that wraps a line of the range onto one more row, or one fewer, grows or shrinks the slot by that row while it stands.

A decoration provider's `on_win` measures the rows, since a preview's text stands only while Neovim redraws it, and Neovim takes it back before `CmdlineChanged` runs ([measurement](../notes/edit-in-place-measurements-search.md#a-colon-line-shown-whole)). It reads the range's lines from that frame, since a preview's edits move the unit marks.
