# wolf-gnome/src/pane_view decisions

Last verified at commit `673b149116aa9ede8b1ef2fe3ba575f2af837a55`.

The rationale behind the decisions of [`crates/wolf-gnome/src/pane_view/README.md`](../crates/wolf-gnome/src/pane_view/README.md). Those of `src/` itself are in [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md).

## The command line, the message toast and the completion popup

`ext_messages` empties grid 1 and forces `cmdheight=0`, so all three arrive as folded snapshot fields. The strip at the window's bottom is one grid row and stays one grid row. **A strip that grew with its content would resize the Neovim grid on every message**, because its height is subtracted from the pane area — a buffer reflow triggered by an `:echo`, and a `resize_grid` issued on the message path.

The toast and the popup are therefore children of the tab page's existing `gtk::Overlay`, which consumes no layout space at all, and each is sized to its own content so it never covers more than it draws.

**Both are painted, for the two reasons that follow**: each surface's background, the editor's own for the popup and `NormalFloat`'s else the editor's for the toast, is a per-frame snapshot value a theme-owned widget background cannot be, and their text is `hl_id`-styled chunks, which a widget would need a second Pango layout builder for. Each box is sized in grid cells and its text drawn on those same cells through `render::draw_cells`, because a Pango run's rounded advance would outgrow it ([`render.rs`](../crates/wolf-gnome/src/render.rs)).

`adw::Toast` fails on its own terms as well: it is a timed single-label banner whose timeout self-dismissal contradicts core's dismissal contract.

**The strip draws on its cells too, and scrolls rather than grows.** `render::draw_cmdline_row` draws its text through `draw_cells` and its caret on the cell of the character after it, since a Pango run advances by its own rounded glyph widths, which a caret counted in cells does not follow. A command line wider than the strip scrolls so the caret sits on the last cell, by `cmdline_ui::cmdline_view`, which reads only the line, the caret and the strip's width. With no offset carried between frames, the strip's paint and the popup's command-line anchor scroll alike.

**"Scrollable" is a height budget plus an offset, moved by a scroll gesture that is consumed rather than forwarded.** `gtk::ScrolledWindow` is refused for the reason `gtk::Scrollbar` is. Key-driven paging is not refused but impossible: `InputEvent::is_toast_dismissing` makes every `Key` dismiss a non-prompt toast, so a paging key would destroy what it paged. The toast takes pointer input and the popup does not, which is what makes the scroll exemption `specs/architecture.md` records structural here — a gesture landing on the toast never reaches a pane's controller, so it never reaches core.

**Nothing on this path blocks.** Every read is `read_snapshot()`, so the blocking calls [Crash and stall recovery](wolf-gnome/crash-and-stall-recovery.md) lists are still the whole inventory.

**Answering a `confirm` dialog needs both fields drawn at once.** Its question is a `confirm`-kind message and its options line is `Cmdline::prompt`; the strip draws the prompt and the toast draws the question, and a front-end showing only one of them leaves the dialog unanswerable. Dismissal belongs to core and must not be reproduced here — an invalid key re-prompts, so a front-end that hid the toast on the keypress would leave the user answering a question it had already erased.

## A press on the page

A press on a page is its web view's, so the view carries a primary-button `gtk::GestureClick` in the capture phase, which runs the pane's focus path and never claims the sequence ([Window structure](wolf-gnome/window-structure.md)). WebKit's own gesture owns the sequence, so no gesture of the pane follows a press over the page with its drag or release, and the gesture sends Neovim nothing.

The page's own capture listeners see all three, so an edit-in-place page's script posts them and the pane hands core what the page's `hit()` answers under each ([A press on an edit-in-place page](crates-wolf-gnome-src-preview-decisions.md#a-press-on-an-edit-in-place-page)). The capture gesture sees the press first, so the pane's focus request is queued before the press reaches core.

## A cell of the page

The page draws an edit-in-place pane's rows in its own cells, `anchor + row` page cells below the slot's top, so the grid's own cell arithmetic puts a cell where the plain grid would draw it, which may be pages away. Only the page knows the box, and its answer is asynchronous, as every script a web view evaluates is.

Until the answer arrives, the popup stays where the last answer for the same cell put it, so typing that keeps the anchor, as filtering the menu does, moves nothing. With no answer yet for a new cell it is hidden rather than placed at a guess, which would jump once the answer came.

A failed ask is taken as an answer of none, which hides the popup, even under the cell the last answer placed it at, until a later ask answers a box. The last box may be a cell of a frame the page has since replaced, and macOS takes a failed ask the same way ([A cell of the page](crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#a-cell-of-the-page)), so the two front-ends share one rule.

Each ask raises a token and only the latest ask's answer is taken, because an earlier answer may name a cell of a frame the page has since replaced. A web view runs scripts in the order given, so an ask sent after a present reads the page that present drew. The box of a cell moves only when its anchor changes, the page is presented a frame or scrolled, or a font size change moves the cell or the view's zoom level, so those are the asks, and a `null` answer sets off no other.

A box scrolled out of the view places the popup as under a cell on the view's nearest row, so it stays on screen beside the page's edge; only the vertical axis is clamped, since a page does not scroll sideways.

Over a plain grid the popup keeps its place, its top edge on the anchor row's top edge. Neovim's `row` is the completed word's own row, measured with a UI client attached with `ext_popupmenu`, so that popup covers the word, where the page's opens under it.
