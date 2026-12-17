# wolf-macos/Sources/WolfMacOS/Pickers decisions

Last verified at commit `fc54a14746a9cc8f01248904bd12896f4e781a0c`.

The rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/Pickers/README.md`](../crates/wolf-macos/Sources/WolfMacOS/Pickers/README.md). Those of `WolfMacOS` itself are in [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md).

## Pickers are child windows

A picker is hosted in `PickerPanel`, a borderless child window of its main window, rather than as a `PaneContainerView` subview. That is what puts it above a Markdown preview's `WKWebView`, which otherwise draws over sibling views regardless of subview order, since the window server always composites a child window in front of its parent's content.

## One list for every overlay

The file picker, the buffer picker, the command palette, the terminal pickers and the session picker are each an `NSView` that embeds a [`PickerListView`](../crates/wolf-macos/Sources/WolfMacOS/Pickers/PickerListView.swift) and owns what its rows come from, a core session or a list taken at open.

Overlays written separately repeat their layout constants, search bar, key handling and selection verbatim, so a fix has to land in each copy, and a new overlay would copy them again. Each overlay keeps its own class and entry points, which `WolfWindowController`, the menus and the key bindings call, and the list stays behind them.

The list is generic over its row type, so an activation receives the row it was given rather than a string token to decode. Its layout constants live in the non-generic `PickerList`, because a generic type cannot hold a stored static.

## Row icons by type, for the shown rows

A refresh maps every ranked row the row source returns, while the table asks for a cell only for the rows it lays out. So the file picker resolves an icon in the display closure, never in the row source, and a refresh resolves none for rows off screen.

A Finder icon follows the file's type, so [`PickerIconCache`](../crates/wolf-macos/Sources/WolfKeyMap/PickerIconCache.swift) resolves one per lowercased extension and every row of that type shares it. The cost is that a file with a custom icon of its own shows its type's icon instead, and a file with no extension, an executable included, the generic data file's.

## The terminal pickers

Kill Terminal is its own picker rather than a second action in Show Terminal's. `PickerListView` has one activation, Enter or a double click, shared by every overlay, and a second action key would be new list behaviour for each of them and for the GTK overlay list.

Kill Terminal is a command with its own menu item and palette row in any case, and a destructive choice behind its own placeholder means Enter in Show Terminal never hangs a shell up. Rename Terminal is a picker of its own too, since the list has one activation and Rename Terminal is a command of its own. One `TerminalPickerView` class serves them all, its `mode` fixed at construction.

Rename Terminal's choice begins its name sheet on the next turn of the main queue. `PickerListView.activateSelection` calls the activation and then `close()`, whose focus return to the editor would land after a sheet begun inside the activation and could take the keyboard from its field.

Each picker lists `terminal_list()` once, at open, as the buffer picker takes its rows, and filters that list per keystroke with no wake bridge. A terminal that exits while the picker is open stays listed: Show Terminal refuses it with `RefusalSeam.terminalNotShown`, since `show_terminal` answers `false`, Rename Terminal with `RefusalSeam.terminalNotRenamed`, and Kill Terminal's `close_terminal` forgets it. A tab with no terminal refuses through the toast and opens nothing, because an empty list would say nothing the refusal does not.

Show Terminal's choice and New Terminal's terminal go where core binds them, Neovim's current window, which is the active pane on both front-ends, the drawer included ([The drawer](../specs/terminal-panes.md#the-drawer)).

So `showTerminal(_:)` and `newTerminal()` send `focus_win` for the active pane's window first, as core's pane model does for Close Pane and the splits, and the terminal lands in the pane the view shows active even while a focus move is in flight. macOS makes no routing decision of its own, which is why no `WolfKeyMap` seam holds one: `WolfMacOSTests` tests the routing over a real core.

## The session picker

Listing the sessions identifies each running server over its socket, and a wedged server answers only once `registry::IDENTIFY_TIMEOUT` has passed. So `WolfWindowController.openSessionPicker()` lists on a global queue, as plain `SessionPickerSeam.Session` values, and opens the picker on the main queue once the listing returns. Like the terminal pickers, it lists once, at open, and a choice that no longer attaches, as a session that ended while the picker was open, refuses in the toast.

A session a tab of this application shows is raised rather than attached again, so the picker never puts a second tab of one application on a session. What attaching to the others starts is [the sessions part's](crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#the-session-picker-attaches-without-starting-a-running-session).
