// PaneContainerView's Edit in Place command and what it knows of the active pane's mode.

import AppKit
import WolfFFI

extension PaneContainerView {
  /// Whether the active pane hosts an edit-in-place page, read from `pageKinds` and so with no
  /// request to core.
  var activePaneEditsInPlace: Bool { pageKinds[activeWin] == .editInPlace }

  /// Edit in Place: core's pane model makes the active pane, an edit pane or a preview pane, an
  /// edit pane that edits in place. Core publishes the layout, which this reads at once, as an
  /// operation outside a render wake does; a preview pane's change arrives with a later wake.
  func toggleEditInPlace() {
    handle.toggle_edit_in_place()
    applyLayout()
    onRenderWake()
  }
}
