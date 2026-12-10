// Pure text of End Session's alert, from the server's answer to a refused end.

import Foundation

/// When a refused End Session offers to end the session anyway, and what its alert says. A
/// namespace (`enum` with only static members).
public enum EndSessionSeam {
  /// The alert's text.
  public struct Prompt: Equatable {
    /// The alert's message.
    public let message: String
    /// The alert's informative text.
    public let detail: String

    public init(message: String, detail: String) {
      self.message = message
      self.detail = detail
    }
  }

  /// The alert for an end the server answered: `nil` for one that ended, one refused because
  /// Neovim waits on the user, which the user must answer first, and one with no reason;
  /// otherwise the session `title` with the unsaved changes it would lose and the running
  /// `programs`.
  public static func prompt(
    ended: Bool, unsaved: Bool, waiting: Bool, programs: [String], title: String
  ) -> Prompt? {
    if ended || waiting { return nil }
    guard unsaved || !programs.isEmpty else { return nil }
    var lines: [String] = []
    if unsaved {
      lines.append("Its unsaved changes will be lost.")
    }
    if !programs.isEmpty {
      lines.append("Still running: \(programs.joined(separator: ", ")).")
    }
    return Prompt(
      message: "End the session \(title)?", detail: lines.joined(separator: "\n"))
  }
}
