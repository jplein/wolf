// Pure rows of the session picker, and what choosing a row does.

import Foundation

/// What the session picker lists of the running and saved sessions, how a typed query narrows
/// them, and what choosing one does. A namespace (`enum` with only static members).
public enum SessionPickerSeam {
  /// One session, as `wolf_ffi_list_sessions` lists it.
  public struct Session: Equatable, Sendable {
    /// The session's ID.
    public let id: String
    /// Its directory.
    public let dir: String
    /// Whether a server runs it; `false` for a saved session.
    public let running: Bool

    public init(id: String, dir: String, running: Bool) {
      self.id = id
      self.dir = dir
      self.running = running
    }
  }

  /// One row of the picker: its text and the session it names.
  public struct Row: Equatable {
    /// The row's text: the directory, home as `~`, and `" (saved)"` for a saved session.
    public let title: String
    /// The session the row names.
    public let session: Session
  }

  /// What marks the row of a saved session.
  static let savedMarker = " (saved)"

  /// The rows for `query`, in `sessions`' order: each session whose title holds every
  /// whitespace-separated word of `query`, ignoring case, as `TerminalPickerSeam.rows` filters.
  public static func rows(_ sessions: [Session], query: String, home: String) -> [Row] {
    let words = query.split(whereSeparator: \.isWhitespace)
    return sessions.compactMap { session in
      let place = CwdTitleSeam.displayTitle(cwd: session.dir, home: home)
      let text = session.running ? place : place + savedMarker
      let kept = words.allSatisfy { text.range(of: $0, options: .caseInsensitive) != nil }
      return kept ? Row(title: text, session: session) : nil
    }
  }

  /// What choosing a row does.
  public enum Activation: Equatable {
    /// Raise the tab with this ID, which shows the session.
    case raise(tab: Int)
    /// Attach to the session, starting its server when none runs.
    case open(Session)
  }

  /// The activation of `row`, `openTabs` mapping the session each open tab shows to the tab.
  public static func activation(_ row: Row, openTabs: [String: Int]) -> Activation {
    if let tab = openTabs[row.session.id] {
      return .raise(tab: tab)
    }
    return .open(row.session)
  }
}
