// Pure rules and texts of the surface that says why a user action did not happen.

import Foundation

/// When a refused or failed user action shows in the message toast, and the texts it shows.
/// A namespace (`enum` with only static members).
public enum RefusalSeam {
  /// Whether a refusal shows in the toast of a tab whose Neovim is `liveness`. Only a live
  /// Neovim shows it: a stalled or dead one is under its overlay, which already says why, and
  /// an echo queued to it would survive a restart and show out of context.
  public static func showsInToast(_ liveness: NvimLiveness) -> Bool {
    switch liveness {
    case .alive:
      return true
    case .notResponding, .dead:
      return false
    }
  }

  /// Preview refused: core's `open_preview` answered `0`.
  public static let previewNotOpened = "Preview not opened: the active buffer is not Markdown"

  /// Edit Source refused: core's `edit_source` answered `0`.
  public static let sourceNotEdited = "Source not edited: the active pane is not a preview"

  /// Preview in Other Pane refused: the container resolved no target pane.
  public static let previewNoOtherPane =
    "Preview not opened in another pane: the active pane is not an editor pane of the pane tree"

  /// Preview in Other Pane refused: core's `preview_in_other` answered `0`.
  public static let previewNotOpenedInOtherPane =
    "Preview not opened in another pane: the active buffer is not Markdown"

  /// Edit in Other Pane refused: the container resolved no target pane.
  public static let sourceNoOtherPane =
    "Source not edited in another pane: the active pane is not an editor pane of the pane tree"

  /// Edit in Other Pane refused: core's `edit_in_other` answered `0`.
  public static let sourceNotEditedInOtherPane =
    "Source not edited in another pane: the active pane is not a preview"

  /// New Tab failed: the new tab's core did not start.
  public static let newTabNotOpened = "New tab not opened: its Neovim did not start"

  /// New Window failed: the new window's core did not start.
  public static let newWindowNotOpened = "New window not opened: its Neovim did not start"

  /// Show Terminal refused: core's `show_terminal` answered `false`.
  public static let terminalNotShown = "Terminal not shown: it has exited"

  /// Show Terminal refused: the tab's `terminal_list` was empty.
  public static let noTerminalToShow = "No terminal shown: this tab has no running terminal"

  /// Kill Terminal refused: the tab's `terminal_list` was empty.
  public static let noTerminalToKill = "No terminal killed: this tab has no running terminal"

  /// Rename Terminal refused: the tab's `terminal_list` was empty.
  public static let noTerminalToRename = "No terminal renamed: this tab has no running terminal"

  /// Rename Terminal refused: the terminal was not listed, or core's `rename_terminal` answered
  /// `false`.
  public static let terminalNotRenamed = "Terminal not renamed: it has exited"

  /// The workspace opened no application for `url`.
  public static func launchFailed(_ url: URL) -> String {
    "No application opened \(url.absoluteString)"
  }

  /// A session did not open or attach: `error` is why, as the registry or the attach gave it.
  public static func sessionNotOpened(_ dir: String, error: String) -> String {
    error.isEmpty
      ? "Session not opened for \(dir)" : "Session not opened for \(dir): \(error)"
  }

  /// The refusal of a `new-window` or `new-tab` whose `--session` names `session`, which runs
  /// inside the app and so shows in its own tab alone (`specs/wolf-command.md#3-commands`).
  public static func sessionRunsInside(_ session: String) -> String {
    "session \(session) runs inside Wolf, so only the tab it runs in shows it"
  }

  /// Open Remote Folder failed for `path` on `machine`: `error` is why, as `ssh` or the
  /// machine's broker gave it.
  public static func remoteFolderNotOpened(machine: String, path: String, error: String)
    -> String
  {
    "Remote folder not opened for \(machine):\(path): \(error)"
  }

  /// Open File in a tab on another machine refused its typed path: blank, or from `~`.
  public static let typedPathRefused =
    "File not opened: type a path from / or from the session's folder"

  /// What launch's toast says when it left out the tabs of `machines`, whose brokers it could not
  /// reach, keeping their references for the next launch: the machines sorted, `nil` for none.
  public static func machinesNotReached(_ machines: [String]) -> String? {
    guard !machines.isEmpty else { return nil }
    let named = machines.sorted().joined(separator: ", ")
    return "Tabs not restored: could not reach \(named); the next launch tries again"
  }

  /// End Session got no answer from the session's server.
  public static let sessionNotEnded = "Session not ended: its server gave no answer"

  /// Open Folder failed for `path`: the tab it would land in did not start its core.
  public static func folderNotOpened(_ path: String) -> String {
    "Open Folder opened nothing for \(path): its tab's Neovim did not start"
  }
}
