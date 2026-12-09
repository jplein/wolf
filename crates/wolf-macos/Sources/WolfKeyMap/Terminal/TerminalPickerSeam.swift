// Pure rows of the terminal picker, which Show Terminal and Kill Terminal open.

import Foundation

/// What the terminal picker lists of a tab's running terminals, and how a typed query narrows
/// them. A namespace (`enum` with only static members).
public enum TerminalPickerSeam {
  /// What choosing a row does.
  public enum Mode {
    /// Show Terminal: shows the chosen terminal in the active pane, the drawer included.
    case show
    /// Kill Terminal: hangs the chosen terminal up.
    case kill

    /// The text of the empty search field.
    public var placeholder: String {
      switch self {
      case .show: "Show terminal…"
      case .kill: "Kill terminal…"
      }
    }
  }

  /// One running terminal, as `WolfCoreHandle.terminal_list` reports it.
  public struct Terminal: Equatable {
    /// The terminal's id.
    public let id: UInt64
    /// The basename of its program, such as `zsh`.
    public let program: String
    /// The directory its shell is in; `""` when unknown.
    public let cwd: String
    /// Whether a program other than the shell holds its foreground.
    public let running: Bool

    /// A terminal from its fields.
    public init(id: UInt64, program: String, cwd: String, running: Bool) {
      self.id = id
      self.program = program
      self.cwd = cwd
      self.running = running
    }

    /// Reads one row of `WolfCoreHandle.terminal_list`.
    public init(_ info: FfiTerminalInfoRef) {
      self.init(
        id: info.id(), program: info.program().toString(), cwd: info.cwd().toString(),
        running: info.running())
    }
  }

  /// One row of the picker: the terminal it names and the text it shows.
  public struct Row: Equatable {
    /// The terminal the row names.
    public let id: UInt64
    /// The row's text, by `title(_:home:)`.
    public let title: String
  }

  /// What separates a row's program from its directory.
  static let separator = "  "

  /// What ends the row of a terminal a program runs in.
  static let runningMarker = "  (running)"

  /// The row text of `terminal`: its program, then its directory with `home` shown as `~`, as
  /// `CwdTitleSeam` shows a window's, then `runningMarker` while a program runs in it. An
  /// unknown directory is left out.
  public static func title(_ terminal: Terminal, home: String) -> String {
    var text = terminal.program
    let dir = CwdTitleSeam.displayTitle(cwd: terminal.cwd, home: home)
    if !dir.isEmpty {
      text += separator + dir
    }
    if terminal.running {
      text += runningMarker
    }
    return text
  }

  /// The rows for `query`, in `terminals`' order: each terminal whose title holds every
  /// whitespace-separated word of `query`, ignoring case. A blank query keeps them all.
  public static func rows(_ terminals: [Terminal], query: String, home: String) -> [Row] {
    let words = query.split(whereSeparator: \.isWhitespace)
    return terminals.compactMap { terminal in
      let text = title(terminal, home: home)
      let kept = words.allSatisfy { text.range(of: $0, options: .caseInsensitive) != nil }
      return kept ? Row(id: terminal.id, title: text) : nil
    }
  }
}
