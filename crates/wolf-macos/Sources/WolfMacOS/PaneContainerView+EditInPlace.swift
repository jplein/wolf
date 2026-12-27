// PaneContainerView's Toggle Edit in Place: an edit pane's mode and the edit-in-place setting.

import AppKit
import WolfFFI

extension PaneContainerView {
  /// Toggle Edit in Place: core's pane model flips the active edit pane's mode and sets the
  /// edit-in-place setting to it, or, with no edit pane active, flips the setting and shows what
  /// it became in the toast (`specs/pane-model.md#toggle-edit-in-place`). Core publishes the
  /// layout, which this reads at once, as an operation outside a render wake does.
  func toggleEditInPlace() {
    handle.toggle_edit_in_place()
    applyLayout()
  }
}
