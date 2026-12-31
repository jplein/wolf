// Pure, AppKit-free decode of the FFI command-kind discriminant.

import Foundation

/// A no-parameter, no-return user action, decoded from the FFI discriminant.
///
/// Each case is one `wolf_core::Command`, named the lowerCamelCase of its registry id
/// (`go_to_file` is `goToFile`). The arms of `init?(ffi:)` and of `ffi` are the Swift side's
/// two records of each discriminant: `CommandSeamTests` checks `init?(ffi:)` over the FFI
/// against `wolf-ffi`'s `mod command_kind`, its retired values included, and
/// `BridgeDiscriminantTests` checks `ffi` against that module.
public enum CommandKind: CaseIterable {
  /// Open a new editor window.
  case newWindow
  /// Close the focused window.
  case closeWindow
  /// Quit the whole application.
  case quitApplication
  /// Hide the application.
  case hideApplication
  /// Minimize the focused window.
  case minimizeWindow
  /// Open the file-picker overlay to jump to a file.
  case goToFile
  /// Open a native dialog to open a file anywhere.
  case openFile
  /// Open a native dialog to change the working directory to a folder.
  case openFolder
  /// Close the current split (the pane), not the buffer; on the tab's last pane, close the
  /// tab as `:q` does there.
  case closePane
  /// Open a new empty buffer in the current window.
  case newBuffer
  /// Reset the font size to the configured default.
  case resetFontSize
  /// Increase the font size by one point.
  case increaseFontSize
  /// Decrease the font size by one point.
  case decreaseFontSize
  /// Open the command-palette overlay.
  case commandPalette
  /// Copy the visual-mode selection to the system clipboard.
  case copy
  /// Paste from the system clipboard into the active document.
  case paste
  /// Open the buffer-picker overlay to fuzzy-switch among open buffers.
  case bufferPicker
  /// Open a new tab in the current window.
  case newTab
  /// Render the active Markdown buffer as HTML in a preview pane.
  case preview
  /// Navigate from a preview pane back to its source file (inverse of preview), or make a pane
  /// that edits in place a plain edit pane where it stands; nothing from any other pane
  /// (`specs/pane-model.md#the-edit-in-place-command`).
  case edit
  /// Toggle the terminal drawer.
  case terminal
  /// Toggle the active buffer between the default column cap,
  /// `PaneContainerView.maxGridCols`, and full pane width (`b:wolf_full_width`).
  case fullWidth
  /// Toggle the sidebar (collapse/expand).
  case toggleSidebar
  /// Reveal the sidebar showing the file/project tree.
  case sidebarShowProject
  /// Reveal the sidebar showing the search UI (and focus the search field).
  case searchInProject
  /// Preview the active pane's Markdown file in another pane (reuse or split
  /// right).
  case previewInOtherPane
  /// Edit the active preview's source, or the buffer of a pane that edits in place, in another
  /// pane (reuse or split, the edit pane lands left).
  case editInOtherPane
  /// Split the active pane into two stacked panes, as Vim's `:split`. The new pane is of
  /// the active pane's kind; the terminal drawer refuses it.
  case splitHorizontal
  /// Split the active pane into two side-by-side panes, as Vim's `:vsplit`. The new pane
  /// is of the active pane's kind; the terminal drawer refuses it.
  case splitVertical
  /// Toggle the active pane, the drawer included, between zoomed over the whole pane area
  /// and not; front-end geometry that never reaches Neovim.
  case zoomPane
  /// Close Tab: close the tab, and its window when that is the window's only tab, once the
  /// tab's Neovim finds nothing unsaved, or at once when the tab detaches from its session. It
  /// is also what the `:q` family sends, and the `:qa` family outside a session server.
  case closeTab
  /// Open a new terminal of the user's shell in the active pane, the terminal drawer included,
  /// as `:terminal` does there.
  case newTerminal
  /// Open the terminal picker to show one of the tab's terminals in the active pane, or in the
  /// drawer when the drawer is the active pane.
  case showTerminal
  /// Open the terminal picker to hang one of the tab's terminals up.
  case killTerminal
  /// Show Open Remote Folder's dialog, which asks for a machine and a path there and opens that
  /// folder.
  case openRemoteFolder
  /// Open the session picker over the running and saved sessions.
  case sessions
  /// End the tab's session, offering to end it anyway when its server refuses for an unsaved
  /// buffer or a running program, or close the tab as Close Tab does when its Neovim ends with
  /// it (`specs/application-state.md#ending-a-session`).
  case endSession
  /// Rename the focused pane's terminal, the drawer's included, or open the terminal picker to
  /// rename one of the tab's terminals when the focused pane is no terminal.
  case renameTerminal
  /// Set the active pane's theme to Traditional and make it the default.
  case previewThemeTraditional
  /// Set the active pane's theme to Modern and make it the default.
  case previewThemeModern
  /// Set the active pane's theme to Manuscript and make it the default.
  case previewThemeManuscript
  /// Edit in Place: make the active pane, a plain edit pane on Markdown or a preview pane, edit
  /// in place (`specs/pane-model.md#the-edit-in-place-command`).
  case editInPlace

  /// Maps an FFI command-kind discriminant to its case, or `nil` for any value no case
  /// holds, a retired one included, which is reported, so no command runs. Guards the
  /// contract shared with `wolf-ffi`'s `mod command_kind`.
  public init?(ffi: UInt8) {
    switch ffi {
    case 0: self = .newWindow
    case 1: self = .closeWindow
    case 2: self = .quitApplication
    case 3: self = .hideApplication
    case 4: self = .minimizeWindow
    case 5: self = .goToFile
    case 6: self = .openFile
    case 7: self = .openFolder
    case 8: self = .closePane
    case 9: self = .newBuffer
    case 10: self = .resetFontSize
    case 11: self = .increaseFontSize
    case 12: self = .decreaseFontSize
    case 13: self = .commandPalette
    case 14: self = .copy
    case 15: self = .paste
    case 16: self = .bufferPicker
    case 17: self = .newTab
    case 18: self = .preview
    case 19: self = .edit
    case 20: self = .terminal
    case 22: self = .fullWidth
    case 23: self = .toggleSidebar
    case 24: self = .sidebarShowProject
    case 25: self = .searchInProject
    case 26: self = .previewInOtherPane
    case 27: self = .editInOtherPane
    case 28: self = .splitHorizontal
    case 29: self = .splitVertical
    case 30: self = .zoomPane
    case 31: self = .closeTab
    case 32: self = .newTerminal
    case 33: self = .showTerminal
    case 34: self = .killTerminal
    case 35: self = .openRemoteFolder
    case 36: self = .sessions
    case 37: self = .endSession
    case 38: self = .renameTerminal
    case 39: self = .previewThemeTraditional
    case 40: self = .previewThemeModern
    case 41: self = .previewThemeManuscript
    case 43: self = .editInPlace
    default:
      UnknownDiscriminant.report(UInt64(ffi), table: "command_kind")
      return nil
    }
  }

  /// This command's FFI command-kind discriminant, the one `init?(ffi:)` decodes to it. A menu
  /// item carries it in its tag; `BridgeDiscriminantTests` checks it against `mod command_kind`.
  public var ffi: UInt8 {
    switch self {
    case .newWindow: 0
    case .closeWindow: 1
    case .quitApplication: 2
    case .hideApplication: 3
    case .minimizeWindow: 4
    case .goToFile: 5
    case .openFile: 6
    case .openFolder: 7
    case .closePane: 8
    case .newBuffer: 9
    case .resetFontSize: 10
    case .increaseFontSize: 11
    case .decreaseFontSize: 12
    case .commandPalette: 13
    case .copy: 14
    case .paste: 15
    case .bufferPicker: 16
    case .newTab: 17
    case .preview: 18
    case .edit: 19
    case .terminal: 20
    case .fullWidth: 22
    case .toggleSidebar: 23
    case .sidebarShowProject: 24
    case .searchInProject: 25
    case .previewInOtherPane: 26
    case .editInOtherPane: 27
    case .splitHorizontal: 28
    case .splitVertical: 29
    case .zoomPane: 30
    case .closeTab: 31
    case .newTerminal: 32
    case .showTerminal: 33
    case .killTerminal: 34
    case .openRemoteFolder: 35
    case .sessions: 36
    case .endSession: 37
    case .renameTerminal: 38
    case .previewThemeTraditional: 39
    case .previewThemeModern: 40
    case .previewThemeManuscript: 41
    case .editInPlace: 43
    }
  }
}
