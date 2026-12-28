# A person's walk of the edit-in-place page on macOS

Last verified at commit `48aa995fd99e7d7ae49279d051ed8bf4da5d3d87`.

The edit-in-place page's part of [what only a person checks](../../../../../crates/wolf-macos/Tests/WolfMacOSTests/README.md#what-only-a-person-checks) beside `WolfMacOSTests`, in the order a person walks it on a display:

- toggling: the page shown on a Markdown file and the grid on toggling back or on another file, the pane keeping the focus; Toggle Edit in Place's checkmark in the real View menu as it opens, following the key tab's active edit pane and the setting; and its toast, an empty tab's above its empty state;
- typing: in insert and normal mode and in Modern and Manuscript, changing the page at core's cadence and feeling immediate, with nothing flashing at the slot; the command line and a toast above the page; the completion popup following a trackpad scroll of the page; and a real window's key change reaching `windowKeyChanged()`;
- a long document of their own: typing in a paragraph, splitting one, joining two and deleting one each showing at once, the page not jumping when a body arrives, and a selection made in rendered text outside the edited block surviving a pause in typing;
- moving through blocks: holding `j` and `k` through them feeling immediate;
- scrolling a tall block: a wheel and a trackpad, momentum included, scrolling the page and a tall code block smoothly, never changing the active range, with empty rows at most briefly at an edge;
- the scroll commands: holding `Ctrl-E` scrolling smoothly, and `Ctrl-U` moving about half a page;
- a Visual selection: extending one by holding `j`, and holding `k` after `ggVG` on a long document, feeling immediate;
- searching: a match on the rendered text reading as the same highlight as one in the raw rows, in light and dark, and the matches of `/word` and `<CR>` with `'hlsearch'` set highlighted on the rendered text, and still after a typed edit brings a new body;
- a search line: on a long document, typing `/` and a pattern feeling immediate, and at each key the blocks of the match it would land on showing raw, in Neovim's own rows and colours, with the page rendered around them, as [The landing range](../../../../../specs/page-search.md#the-landing-range) says; a match far below moving the page once, to where Neovim's window shows it, further keys on that match leaving it still, and `<Esc>` bringing it back where it stood and `<CR>` leaving it there, as [Page rules](../../../../../specs/edit-in-place-page.md#page-rules) says;
- a `:` line: `:s` on the cursor's line previewing where the line stands, `:%s` turning to the window shown whole and back without reading as a jump, and the slot growing or shrinking by a row as a preview wraps a line, as [A preview's rows](../../../../../specs/page-search.md#a-previews-rows) says;
- clicking: a click focusing the pane, with keys after it editing the buffer; a click on rendered text, even a shaky one, putting the cursor at or beside the character, the text staying put; in the rows, a double click selecting a word, a drag selecting in Neovim and no page text, even past the slot, and the text pointer; a drag on rendered text selecting for Copy; an `https` link and an anchor followed; and Option-click editing a link, not following it.
