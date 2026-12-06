# wolf-gnome/src/pane_view decisions

Last verified at commit `24af6404466d9cc099af52ccec8d7c89155bc6f5`.

The rationale behind the decisions of [`crates/wolf-gnome/src/pane_view/README.md`](../crates/wolf-gnome/src/pane_view/README.md). Those of `src/` itself are in [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md).

## The command line, the message toast and the completion popup

`ext_messages` empties grid 1 and forces `cmdheight=0`, so all three arrive as folded snapshot fields. The strip at the window's bottom is one grid row and stays one grid row. **A strip that grew with its content would resize the Neovim grid on every message**, because its height is subtracted from the pane area — a buffer reflow triggered by an `:echo`, and a `resize_grid` issued on the message path. The toast and the popup are therefore children of the window's existing `gtk::Overlay`, which consumes no layout space at all, and each is sized to its own content so it never covers more than it draws.

**Both are painted, for the two reasons that follow**: each surface's background is the editor's own, a per-frame snapshot value a theme-owned widget background cannot be, and their text is `hl_id`-styled chunks, which a widget would need a second Pango layout builder for. Each box is sized in grid cells and its text drawn on those same cells through `render::draw_cells`, because a Pango run's rounded advance would outgrow it ([`render.rs`](../crates/wolf-gnome/src/README.md#renderrs)). `adw::Toast` fails on its own terms as well: it is a timed single-label banner whose timeout self-dismissal contradicts core's dismissal contract.

**"Scrollable" is a height budget plus an offset, moved by a scroll gesture that is consumed rather than forwarded.** `gtk::ScrolledWindow` is refused for the reason `gtk::Scrollbar` is. Key-driven paging is not refused but impossible: `InputEvent::is_toast_dismissing` makes every `Key` dismiss a non-prompt toast, so a paging key would destroy what it paged. The toast takes pointer input and the popup does not, which is what makes the scroll exemption `specs/architecture.md` records structural here — a gesture landing on the toast never reaches a pane's controller, so it never reaches core.

**Nothing on this path blocks.** Every read is `read_snapshot()`, so the blocking calls [Crash and stall recovery](wolf-gnome/crash-and-stall-recovery.md) lists are still the whole inventory.

**Answering a `confirm` dialog needs both fields drawn at once.** Its question is a `confirm`-kind message and its options line is `Cmdline::prompt`; the strip draws the prompt and the toast draws the question, and a front-end showing only one of them leaves the dialog unanswerable. Dismissal belongs to core and must not be reproduced here — an invalid key re-prompts, so a front-end that hid the toast on the keypress would leave the user answering a question it had already erased.
