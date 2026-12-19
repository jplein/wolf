# wolf-macos/Sources/WolfMacOS/Pickers

The overlays a tab opens over its editor: the file picker, the buffer picker, the command palette, the terminal pickers and the session picker, the `PickerListView` each is built on, the panel, chrome and rows they share, and the file picker's wake bridge. These files are folders of the `WolfMacOS` module, whose [README](../README.md) holds the rules of the window controller that opens them.

The rationale for the decisions below is in [the pickers' decisions](../../../../../notes/crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md).

## Decisions

- A picker is hosted in `PickerPanel`, a child window of its main window, never as a `PaneContainerView` subview, so it draws above a preview's web view ([why](../../../../../notes/crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md#pickers-are-child-windows)).
- An overlay's list is a `PickerListView`, the one way to build one. The overlay gives it a row source, a display closure and an activation closure, and owns what its rows come from, never the list's layout, search bar, keys or selection ([why](../../../../../notes/crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md#one-list-for-every-overlay)).
- A row's icon is resolved in the list's display closure, which the table calls only for the rows it lays out, never in the row source. The file picker's goes through `WolfKeyMap`'s `PickerIconCache`, once per file type ([why](../../../../../notes/crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md#row-icons-by-type-for-the-shown-rows)).
- The file picker lists the files [Project files](../../../../../specs/project-files.md) defines, the set the sidebar's file tree lists, and hides no name for its leading period.
- Show Terminal, Kill Terminal and Rename Terminal each open their own `TerminalPickerView`, never one picker with other actions, over `terminal_list()` as it stands at open. Rename Terminal's choice begins its name sheet on the next turn of the main queue, once the list has closed ([why](../../../../../notes/crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md#the-terminal-pickers)).
- Show Terminal's choice and New Terminal's terminal go into the active pane, the drawer included, unlike a picked file. `PaneContainerView.showTerminal(_:)` and `newTerminal()` focus that pane's window first ([why](../../../../../notes/crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md#the-terminal-pickers)).
- The session picker, Sessions…, lists `wolf_ffi_list_sessions()` off the main queue and opens once the listing returns. Its choice raises the tab that shows the session, else attaches a tab to it through `AppDelegate.openSession(_:from:restarted:)` ([why](../../../../../notes/crates-wolf-macos-Sources-WolfMacOS-Pickers-decisions.md#the-session-picker)).
