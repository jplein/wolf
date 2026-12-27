// The single funnel every Wolf command flows through.

import AppKit
import WolfKeyMap

/// Maps a decoded `CommandKind` to its native AppKit action. A namespace (`enum`
/// with only static members).
enum CommandDispatcher {
  /// Performs `kind`'s native action.
  ///
  /// `window` is the command's target window (the menu path passes
  /// `NSApp.keyWindow`; the nvim-drained path passes the originating controller's
  /// own window, so a command from window A acts on window A). `coordinator`
  /// opens new windows, and Open Remote Folder's dialog and the session picker for
  /// `controller`. `originatingCwd` is the originating window's LIVE working
  /// directory, inherited by `.newWindow` so a drained `:WolfNewWindow` / the New
  /// Window menu item root the new window at the same place Cmd-N does (empty
  /// falls back to the home dir in `makeNewWindow`). It is ignored by the other
  /// commands. `controller` is the command's target window controller (the menu
  /// path finds the key window's controller; the nvim-drained path passes the
  /// originating controller itself), through which the file commands reach that
  /// window's picker / core handle; `nil` when no controller owns the window.
  static func dispatch(
    _ kind: CommandKind, window: NSWindow?, coordinator: AppDelegate?, originatingCwd: String,
    controller: WolfWindowController?
  ) {
    switch kind {
    case .newWindow:
      coordinator?.makeNewWindow(originatingCwd: originatingCwd)
    case .closeWindow:
      // Asks every tab of the window's group, then closes the group with close(), unasked again.
      if let window { coordinator?.closeWindow(window) }
    case .quitApplication:
      NSApp.terminate(nil)
    case .hideApplication:
      NSApp.hide(nil)
    case .minimizeWindow:
      window?.miniaturize(nil)
    case .goToFile:
      controller?.openFilePicker()
    case .openFile:
      controller?.presentOpenFileDialog()
    case .openFolder:
      controller?.presentOpenFolderDialog()
    case .closePane:
      controller?.closePane()
    case .newBuffer:
      controller?.newBuffer()
    case .resetFontSize:
      controller?.resetFontSize()
    case .increaseFontSize:
      controller?.increaseFontSize()
    case .decreaseFontSize:
      controller?.decreaseFontSize()
    case .commandPalette:
      controller?.openCommandPalette()
    case .copy:
      controller?.copy()
    case .paste:
      controller?.paste()
    case .bufferPicker:
      controller?.openBufferPicker()
    case .newTab:
      controller.map { coordinator?.makeNewTab(from: $0) }
    case .preview:
      controller?.openPreview()
    case .edit:
      controller?.editSource()
    case .terminal:
      controller?.toggleTerminal()
    case .fullWidth:
      controller?.toggleFullWidth()
    case .toggleSidebar:
      controller?.toggleSidebar()
    case .sidebarShowProject:
      controller?.showSidebar(panel: .tree)
    case .searchInProject:
      controller?.showSidebar(panel: .search)
    case .previewInOtherPane:
      controller?.previewInOtherPane()
    case .editInOtherPane:
      controller?.editInOtherPane()
    case .splitHorizontal:
      controller?.splitPane(.horizontal)
    case .splitVertical:
      controller?.splitPane(.vertical)
    case .zoomPane:
      controller?.zoomPane()
    case .toggleEditInPlace:
      controller?.toggleEditInPlace()
    case .newTerminal:
      controller?.newTerminal()
    case .showTerminal:
      controller?.openTerminalPicker(.show)
    case .killTerminal:
      controller?.openTerminalPicker(.kill)
    case .renameTerminal:
      controller?.renameTerminal()
    case .previewThemeTraditional, .previewThemeModern, .previewThemeManuscript:
      controller?.applyPreviewTheme(kind)
    case .openRemoteFolder:
      coordinator?.presentOpenRemoteFolder(from: controller)
    case .sessions:
      coordinator?.presentSessionPicker(from: controller)
    case .endSession:
      controller?.endSession()
    case .closeTab:
      // windowShouldClose decides whether to ask the tab's Neovim; a drained close_tab arrives
      // confirmed, so it is let through unasked.
      window?.performClose(nil)
    }
  }
}
