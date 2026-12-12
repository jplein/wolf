// Pure decisions of a route whose tab's attach met a session server of another version of Wolf.

import Foundation

/// When a route restarts the session its tab's attach met a server of another version of Wolf
/// in, and what it does with the restart's answer (`specs/sessions.md#versions`). A namespace
/// (`enum` with only static members).
public enum RestartSeam {
  /// The prompt's button that restarts the session forced.
  public static let restartButton = "Restart Session"

  /// What a restart's answer leads a route to.
  public enum Step: Equatable {
    /// The session ended and started again: the route attaches its tab.
    case attach
    /// Ask whether to restart the session anyway, forced.
    case prompt(EndSessionSeam.Prompt)
    /// Open nothing, and refuse with this text.
    case refuse(String)
  }

  /// Why a session of another version opens no tab once the person cancelled its restart.
  static let otherVersion = "it runs another version of Wolf"

  /// Why a session of another version opens no tab while its Neovim waits on an answer.
  static let otherVersionWaiting =
    "it runs another version of Wolf, and its Neovim waits on an answer"

  /// Why a session of another version opens no tab when its server did not end.
  static let otherVersionNotEnded = "it runs another version of Wolf, and it did not end"

  /// The prompt's line that says why it asks.
  static let otherVersionLine = "It was started by another version of Wolf."

  /// Whether a route restarts the session after its tab's attach failed: when the server speaks
  /// another version and the route has not `restarted` it, so a route restarts a session once.
  public static func restarts(otherVersion: Bool, restarted: Bool) -> Bool {
    otherVersion && !restarted
  }

  /// The step for the answer to a restart of the session of `folder`: `error` is why no answer
  /// came, `""` for one, and `forced` whether the restart was forced.
  public static func step(
    ended: Bool, unsaved: Bool, waiting: Bool, programs: [String], error: String, forced: Bool,
    folder: String
  ) -> Step {
    if !error.isEmpty {
      return .refuse(
        RefusalSeam.sessionNotOpened(folder, error: "restarting it failed: \(error)"))
    }
    if ended {
      return .attach
    }
    if waiting {
      return .refuse(RefusalSeam.sessionNotOpened(folder, error: otherVersionWaiting))
    }
    if forced || (!unsaved && programs.isEmpty) {
      return .refuse(RefusalSeam.sessionNotOpened(folder, error: otherVersionNotEnded))
    }
    var lines = [otherVersionLine]
    if unsaved {
      lines.append("Its unsaved changes will be lost.")
    }
    if !programs.isEmpty {
      lines.append("Still running: \(programs.joined(separator: ", ")).")
    }
    return .prompt(
      EndSessionSeam.Prompt(
        message: "Restart the session \(folder)?", detail: lines.joined(separator: "\n")))
  }

  /// The refusal of a route whose restart of the session of `folder` the person cancelled.
  public static func cancelled(_ folder: String) -> String {
    RefusalSeam.sessionNotOpened(folder, error: otherVersion)
  }
}
