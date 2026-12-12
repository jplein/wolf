// Pure rows of the terminal pickers, which Show, Kill and Rename Terminal open, and Rename
// Terminal's target.

import Foundation

/// What the terminal pickers list of a tab's running terminals, how a typed query narrows them,
/// and what Rename Terminal… renames. A namespace (`enum` with only static members).
public enum TerminalPickerSeam {
  /// What choosing a row does.
  public enum Mode {
    /// Show Terminal: shows the chosen terminal in the active pane, the drawer included.
    case show
    /// Kill Terminal: hangs the chosen terminal up.
    case kill
    /// Rename Terminal: asks for the chosen terminal's new name.
    case rename

    /// The text of the empty search field.
    public var placeholder: String {
      switch self {
      case .show: "Show terminal…"
      case .kill: "Kill terminal…"
      case .rename: "Rename terminal…"
      }
    }
  }

  /// What Rename Terminal… renames.
  public enum RenameTarget: Equatable {
    /// The active pane's terminal, the drawer's included.
    case terminal(UInt64)
    /// The terminal the person picks from the Rename Terminal picker.
    case picker
  }

  /// What Rename Terminal… renames when the active pane shows `activeTerminal`, `nil` for a pane
  /// that shows none: that terminal, else the one picked.
  public static func renameTarget(activeTerminal: UInt64?) -> RenameTarget {
    guard let id = activeTerminal else { return .picker }
    return .terminal(id)
  }

  /// One running terminal, as `WolfCoreHandle.terminal_list` reports it.
  public struct Terminal: Equatable {
    /// The terminal's id.
    public let id: UInt64
    /// The terminal's name, as `terminal_list` reports it, such as `zsh (2)`.
    public let name: String
    /// The directory its shell is in; `""` when unknown.
    public let cwd: String
    /// Whether a program other than the shell holds its foreground.
    public let running: Bool

    /// A terminal from its fields.
    public init(id: UInt64, name: String, cwd: String, running: Bool) {
      self.id = id
      self.name = name
      self.cwd = cwd
      self.running = running
    }

    /// Reads one row of `WolfCoreHandle.terminal_list`.
    public init(_ info: FfiTerminalInfoRef) {
      self.init(
        id: info.id(), name: info.name().toString(), cwd: info.cwd().toString(),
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

  /// What separates a row's name from its directory.
  static let separator = "  "

  /// What ends the row of a terminal a program runs in.
  static let runningMarker = "  (running)"

  /// The row text of `terminal`: its name, then its directory with `home` shown as `~`, as
  /// `CwdTitleSeam` shows a window's, then `runningMarker` while a program runs in it. An
  /// unknown directory is left out.
  public static func title(_ terminal: Terminal, home: String) -> String {
    var text = terminal.name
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
