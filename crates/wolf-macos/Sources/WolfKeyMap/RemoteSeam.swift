// Pure input rules of a tab on another machine: Open Remote Folder's fields, and Open File's
// typed path.

import Foundation

/// What Open Remote Folder takes from its fields, and what Open File in a tab on another machine
/// takes from its typed path. A namespace (`enum` with only static members).
public enum RemoteSeam {
  /// A folder on another machine: the machine, by the name given to `ssh`, and the path as
  /// typed, which that machine's broker checks.
  public struct Folder: Equatable {
    public let machine: String
    public let path: String
  }

  /// The folder Open Remote Folder opens for its fields: each trimmed of spaces and line breaks,
  /// as a pasted path ends with one, and `nil` when either is blank.
  public static func folder(machine: String, path: String) -> Folder? {
    let machine = machine.trimmingCharacters(in: .whitespacesAndNewlines)
    let path = path.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !machine.isEmpty, !path.isEmpty else { return nil }
    return Folder(machine: machine, path: path)
  }

  /// The path Open File in a tab on another machine opens, trimmed: absolute, or relative to the
  /// session's folder. `nil` when blank, or when it starts with `~`, which the session's Neovim
  /// opens as a file named `~` under its folder rather than the home directory.
  public static func typedPath(_ typed: String) -> String? {
    let path = typed.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !path.isEmpty, !path.hasPrefix("~") else { return nil }
    return path
  }
}
