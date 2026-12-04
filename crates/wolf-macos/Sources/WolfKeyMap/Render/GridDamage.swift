// Pure choice of what of the editor panes a render wake repaints.

import Foundation

/// Decides what a render wake repaints of the editor panes, from what the previous wake
/// sampled of them and what this one samples.
public enum GridDamage {
  /// One pane as a wake samples it: `key`, everything its paint reads besides its rows and
  /// the cursor, and its grid frame's stamp and row versions.
  public struct Pane<Key: Equatable>: Equatable {
    public let key: Key
    public let stamp: UInt64
    public let rowVersions: [UInt64]

    public init(key: Key, stamp: UInt64, rowVersions: [UInt64]) {
      self.key = key
      self.stamp = stamp
      self.rowVersions = rowVersions
    }
  }

  /// The view as a wake samples it: `key`, what every pane's paint reads, such as the
  /// editor's default colours, and each shown pane.
  public struct View<ViewKey: Equatable, Key: Equatable>: Equatable {
    public let key: ViewKey
    public let panes: [PaneId: Pane<Key>]

    public init(key: ViewKey, panes: [PaneId: Pane<Key>]) {
      self.key = key
      self.panes = panes
    }
  }

  /// What a wake repaints of one pane.
  public enum Region: Equatable {
    /// The whole pane.
    case pane
    /// These grid rows, ascending.
    case rows([Int])
  }

  /// What a wake repaints: `nil`, the whole view, when nothing was sampled before or the
  /// view's key or its set of panes changed; else each pane's region, leaving out a pane
  /// with nothing to repaint.
  public static func damage<ViewKey, Key>(
    painted: View<ViewKey, Key>?, current: View<ViewKey, Key>
  ) -> [PaneId: Region]? {
    guard let painted, painted.key == current.key,
      Set(painted.panes.keys) == Set(current.panes.keys)
    else { return nil }
    var out: [PaneId: Region] = [:]
    for (id, pane) in current.panes {
      if let region = region(painted: painted.panes[id], current: pane) {
        out[id] = region
      }
    }
    return out
  }

  /// What a wake repaints of one pane: all of it when nothing was sampled before or its
  /// key changed, else the rows whose version changed, or `nil` for none. A pane whose
  /// stamp did not move repaints no row.
  public static func region<Key>(painted: Pane<Key>?, current: Pane<Key>) -> Region? {
    guard let painted, painted.key == current.key else { return .pane }
    guard painted.stamp != current.stamp else { return nil }
    let changed = rows(painted: painted.rowVersions, current: current.rowVersions)
    return changed.isEmpty ? nil : .rows(changed)
  }

  /// The rows of `current` whose version differs from `painted`'s, ascending, and every
  /// row past `painted`'s count. Unequal rather than newer, so the rule holds whatever order
  /// versions come in: a respawn publishes its fresh outer grid at version 0.
  public static func rows(painted: [UInt64], current: [UInt64]) -> [Int] {
    current.indices.filter { $0 >= painted.count || painted[$0] != current[$0] }
  }

  /// The cursor marks a wake repaints: none when the mark did not change, else the previous
  /// and the current, each that exists. A cursor move stamps no grid, so rows miss it.
  public static func cursorMarks<Mark: Equatable>(previous: Mark?, current: Mark?) -> [Mark] {
    guard previous != current else { return [] }
    return [previous, current].compactMap { $0 }
  }
}
