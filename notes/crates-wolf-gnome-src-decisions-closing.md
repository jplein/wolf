# wolf-gnome/src decisions: closing tabs and windows

Last verified at commit `24af6404466d9cc099af52ccec8d7c89155bc6f5`.

A part of [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md).

## Closing a tab asks its Neovim

A user's close of a tab must not drop unsaved changes, and only the tab's own Neovim knows of them. So the `close-page` veto asks [`tabs_ui::close_page_now`](../crates/wolf-gnome/src/tabs_ui.rs) before it answers, and an unconfirmed close of a live tab refuses the page and asks through `WolfCore::request_close_tab`, which runs `:qa`'s check. The veto selects the page first: commands drain from the selected tab only, so a background tab's `close_tab` could not drain otherwise, and its E37 or E162 must show. `Closing` keeps the page too, since the tab closes on its drained `close_tab`.

A drained `close_tab` is Neovim's own verdict, sent only once its check passed or a `!` forced the quit, so the drain confirms the tab's close and the veto does not ask again. The drain closes that tab through `TabsHandle::close`, not `dispatch_command`, whose Close Tab closes the selected tab, which a New Tab earlier in the batch changes. The palette and the menu reach `UiAction::CloseTab` unconfirmed, so they ask. `TabsHandle::replace` confirms the tab it replaces, since a replacement is not a user's close.

A dead, stalled or gone core, or an ask with no answer within core's RPC timeout, closes unchecked, and `TabHandle::shutdown` kills its Neovim rather than quitting it with `qa!`, which a Neovim that was only busy would obey once free. A wedged tab must stay closable, and its swap files, which the kill leaves, keep its edits recoverable. A stalled core is not asked at all, since a call has already outlasted the timeout and asking again would stall the UI for another.

A Neovim that waits on the user, on a half-typed command or at a prompt, answers `Waiting` at once, unasked, and the veto keeps the page it selected, which shows what Neovim waits on. A drained `close_tab`, Neovim's own verdict, a `!` included, clears the unchecked mark, so that tab's Neovim quits with `qa!` rather than being killed.

## A tab on a session detaches

Closing a tab attached to a session's daemon loses nothing, since the session goes on with its unsaved buffers and running programs, so it asks nothing: `close_page_now` closes and `tab_unsaved` counts clean a tab that `detaches`, before any liveness gate, for Close Tab, Close Window and Quit alike. Its `TabCore::close` detaches, checked or not, and never ends or kills the session. The asks and liveness gates stay for a tab whose Neovim ends with it, an empty tab's in a server of the app's included ([Sessions](crates-wolf-gnome-src-decisions-sessions.md#modes)).

## Closing a window and quitting ask every tab

Close Window and Quit refuse on a tab's unsaved changes ([§9](../specs/application-state.md#9-closing-a-window-and-quitting)), and each tab's Neovim is asked in turn. [`tabs_ui`](../crates/wolf-gnome/src/tabs_ui.rs)'s `tab_unsaved`, `window_close` and `quit` make the decision, and they pull the answers lazily, so no tab after the first unsaved one is asked, and a wedged one there costs no RPC timeout.

A dead, stalled or gone core, or one with no answer, counts as clean, as for Close Tab, and `TabHandle::unsaved_answer` marks it so its shutdown kills its Neovim. A tab whose Neovim waits on the user refuses as an unsaved one does, selected without an echo, since core answers its `show_unsaved` with `false` at once.

The ask is silent, `WolfCore::request_unsaved`. Only the tab chosen is then selected and asked to echo, through `show_unsaved`, so the message shows in the tab it names, as Close Tab selects first. An echoing ask would echo in every unsaved tab, background ones included.

The window's check sits in its `close-request` handler, ahead of `on_window_closing`, so the close button, Close Window, `:WolfCloseWindow` and the last tab's close all take it. A refusal returns `Propagation::Stop` before anything is committed or any core taken. The check is skipped once `Coordinator::is_quitting`, because the quit asked every window before it latched.

While a tab moves between windows, Quit and the last window's close are refused and nothing is raised, through `tabs_ui::close_waits_for_move`. The tab is in no window, so no window's ask reaches it, and only a close that ends the app would take it along unasked. Another window's close is not refused: a tab that lands on a closing window is killed unasked, `Attached::ShutDown`, and keeps its swap files. `SharedTabs::kill_all` stays behind each as a backstop, killing any tab still in transit so its swap files survive.

A tab whose own close is confirmed counts as clean unasked, and keeps its unchecked mark. The last page's close confirms its tab before it closes the window, which spares that tab a second ask from the window's check; when the window refuses, the confirmation is cleared again, so the tab's next close asks. A tab that answered `NoAnswer` closes unchecked, as Close Tab closes it, and one whose check passed is not asked twice.

Quit asks the windows in stacking order, frontmost first, and each window's tabs in page order, which `TabsHandle::entries` is not. On a refusal it selects the tab, has it echo and presents its window, and latches nothing. `present()` is best effort, and `cage` declines it, so the raise is unobservable in the smokes. Every quit route reaches `Coordinator::quit`, and `AppShell::quit_application` without a coordinator closes its own window, which that window's check covers.
