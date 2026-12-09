// Reads the tab a live core last saved, for the view tests that check what a tab's panes hold.

import WolfKeyMap

/// One leaf of the tab a core saved, as a view test compares it.
enum SavedLeaf: Equatable {
  /// An edit pane on `path`, `""` for an unnamed buffer, with the view core captured for it.
  case edit(path: String, view: SavedPaneView)
  /// A preview of `source`, with the scroll core captured for it.
  case preview(source: String, view: SavedPaneView)
  /// A terminal pane whose shell starts in `cwd`.
  case terminal(cwd: String)

  /// The path a leaf holds whatever its kind: the file, the preview's source or the shell's
  /// directory.
  var path: String {
    switch self {
    case .edit(let path, _): return path
    case .preview(let source, _): return source
    case .terminal(let cwd): return cwd
    }
  }

  /// The view core captured for the leaf; empty for a terminal pane.
  var view: SavedPaneView {
    switch self {
    case .edit(_, let view), .preview(_, let view): return view
    case .terminal: return SavedPaneView()
    }
  }
}

/// `pane_kind`, mirroring the bridge's private table.
private enum SavedPaneKind: UInt8 {
  case edit = 0
  case preview = 1
  case terminal = 2
}

/// `orientation`: `0` stacks the children, `1` places them side by side.
private let verticalOrientation: UInt8 = 1

/// Gives `handle`'s core a tab ID, as `TabCore` does for every tab, so the core saves its tab to
/// the process's app-state store and `saved_tab()` answers. Returns the ID.
@discardableResult
func attachSavedTab(_ handle: WolfCoreHandle) -> String {
  handle.assign_tab_id("").toString()
}

/// The leaves of the tab `handle`'s core last saved, depth-first; empty when it saved none, or a
/// tab with no root.
func savedLeaves(_ handle: WolfCoreHandle) -> [SavedLeaf] {
  guard handle.has_saved_tab() else { return [] }
  let tab = handle.saved_tab()
  guard tab.has_root() else { return [] }
  var leaves: [SavedLeaf] = []
  collectSavedLeaves(tab.root(), into: &leaves)
  return leaves
}

/// The tree of the tab `handle`'s core last saved, written as `v[…]` and `h[…]` of each leaf's
/// kind, `buffer`, `preview` or `terminal`; `""` when it saved none, or a tab with no root.
func savedShape(_ handle: WolfCoreHandle) -> String {
  guard handle.has_saved_tab() else { return "" }
  let tab = handle.saved_tab()
  return tab.has_root() ? savedNodeShape(tab.root()) : ""
}

private func collectSavedLeaves(_ node: FfiAppNodeRef, into leaves: inout [SavedLeaf]) {
  guard node.is_pane() else {
    for index in 0..<node.child_count() {
      collectSavedLeaves(node.child(index), into: &leaves)
    }
    return
  }
  let path = node.path().toString()
  let cursor =
    node.has_cursor()
    ? SavedPaneView.Cursor(line: node.cursor_line(), col: node.cursor_col()) : nil
  let topLine = node.has_top_line() ? node.top_line() : nil
  let scroll = node.has_scroll() ? node.scroll() : nil
  switch SavedPaneKind(rawValue: node.kind()) {
  case .preview:
    leaves.append(.preview(source: path, view: SavedPaneView(scroll: scroll)))
  case .terminal:
    leaves.append(.terminal(cwd: path))
  case .edit, nil:
    leaves.append(.edit(path: path, view: SavedPaneView(cursor: cursor, topLine: topLine)))
  }
}

private func savedNodeShape(_ node: FfiAppNodeRef) -> String {
  guard node.is_pane() else {
    let children = (0..<node.child_count()).map { savedNodeShape(node.child($0)) }
    let tag = node.orientation() == verticalOrientation ? "v" : "h"
    return "\(tag)[\(children.joined(separator: ", "))]"
  }
  switch SavedPaneKind(rawValue: node.kind()) {
  case .preview: return "preview"
  case .terminal: return "terminal"
  case .edit, nil: return "buffer"
  }
}
