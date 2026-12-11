// Pure window-title computation from a working directory, with `~` for home.
// The exact contract is the comments in displayTitle(cwd:home:).

import Foundation

/// Computes the window/tab title text from a working-directory path, abbreviating
/// the home directory to `~` (see the file header for the exact contract). A
/// namespace (`enum` with only static members).
public enum CwdTitleSeam {
  /// Returns the display title for `cwd`, abbreviating the `home` prefix to `~`.
  public static func displayTitle(cwd: String, home: String) -> String {
    // Empty / all-whitespace cwd => empty (caller substitutes an app-name).
    if cwd.trimmingCharacters(in: .whitespaces).isEmpty {
      return ""
    }

    // An empty home disables abbreviation; strip ONE trailing "/" otherwise.
    guard !home.isEmpty else { return cwd }
    let normalizedHome = home.hasSuffix("/") ? String(home.dropLast()) : home
    guard !normalizedHome.isEmpty else { return cwd }

    // cwd exactly equals home => "~".
    if cwd == normalizedHome {
      return "~"
    }

    // cwd under home (segment-boundary match only) => "~/" + remainder.
    let homePrefix = normalizedHome + "/"
    if cwd.hasPrefix(homePrefix) {
      return "~/" + cwd.dropFirst(homePrefix.count)
    }

    // Otherwise: verbatim full absolute path.
    return cwd
  }

  /// The window title for `cwd`: its `displayTitle`, or `"Wolf"` for no directory. On another
  /// `machine` it is `locatedDirectory(cwd, machine:)` with the directory in full, since this
  /// Mac's `home` says nothing of that machine's paths.
  public static func windowTitle(cwd: String, home: String, machine: String = "") -> String {
    guard machine.isEmpty else {
      return cwd.trimmingCharacters(in: .whitespaces).isEmpty
        ? "Wolf" : locatedDirectory(cwd, machine: machine)
    }
    let title = displayTitle(cwd: cwd, home: home)
    return title.isEmpty ? "Wolf" : title
  }

  /// `directory` named with its `machine`, as `<machine>:<directory>`, or as given for this
  /// machine, `""`.
  public static func locatedDirectory(_ directory: String, machine: String) -> String {
    machine.isEmpty ? directory : machine + ":" + directory
  }

  /// The directory a window's title was last set for, so a render pass sets the title only when
  /// it changed: AppKit redraws the title bar, and the tab bar of its group, on every set.
  public struct TitleCache {
    /// The directory last answered; `nil` before the first update.
    private var applied: String?

    public init() {}

    /// The window title for `cwd` on `machine`, by `windowTitle(cwd:home:machine:)`, when `cwd`
    /// differs from the last update's; `nil` for a repeat. A tab's machine never changes.
    public mutating func update(cwd: String, home: String, machine: String = "") -> String? {
      guard cwd != applied else { return nil }
      applied = cwd
      return CwdTitleSeam.windowTitle(cwd: cwd, home: home, machine: machine)
    }
  }
}
