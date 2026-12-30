// PaneContainerView's Edit in Place command and what the layout says of the active pane's mode.

import AppKit
import WolfFFI
import WolfKeyMap

extension PaneContainerView {
  /// Whether the active pane is an edit pane that edits in place, by the layout last applied, so
  /// with no request to core.
  var activePaneEditsInPlace: Bool {
    published.active.map { published.inPlace.contains($0) } ?? false
  }

  /// Edit in Place: core's pane model makes the active pane edit in place, a plain edit pane on
  /// Markdown where it stands and a preview pane once it edits its source, and does nothing over
  /// any other pane (`specs/pane-model.md#the-edit-in-place-command`). Core publishes the layout,
  /// which this reads at once, as an operation outside a render wake does; a preview pane's
  /// change follows on the render wake of the flush that shows its source.
  func editInPlace() {
    _ = handle.edit_in_place()
    applyLayout()
  }
}
