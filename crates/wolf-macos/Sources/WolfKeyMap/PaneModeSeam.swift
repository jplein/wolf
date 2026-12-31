// Pure per-pane preview-or-edit mode decision.

import Foundation

/// A pane's mode: editing a buffer, or previewing a Markdown source.
public enum PaneMode {
  case edit
  case preview
}

/// The pure per-pane mode decision.
public enum PaneModeSeam {
  /// The mode of the active pane. `activeWin` is the active pane's nvim window
  /// handle (`0` when unknown / no pane is bound yet); `previewWins` is the set
  /// of window handles currently carrying a preview (the keys of the
  /// `previews()` snapshot). The active pane is in preview mode iff its OWN
  /// window is in the set; `activeWin == 0` is always edit mode.
  public static func mode(activeWin: Int64, previewWins: Set<Int64>) -> PaneMode {
    if activeWin != 0, previewWins.contains(activeWin) {
      return .preview
    }
    return .edit
  }
}

/// The View menu's gates by the kind of the active pane
/// (`specs/pane-model.md#the-edit-in-place-command`).
extension PaneModeSeam {
  /// Whether Edit is offered: from a preview pane and from an edit pane that edits in place.
  public static func offersEdit(previewActive: Bool, editsInPlace: Bool) -> Bool {
    previewActive || editsInPlace
  }

  /// Whether Edit in Place is offered: from a preview pane and from a plain edit pane whose
  /// buffer is Markdown, which is no pane that edits in place.
  public static func offersEditInPlace(
    previewActive: Bool, markdownActive: Bool, editsInPlace: Bool
  ) -> Bool {
    previewActive || (markdownActive && !editsInPlace)
  }

  /// Whether Edit in Another Pane is offered: where Edit is, from a preview pane and from an edit
  /// pane that edits in place.
  public static func offersEditInOtherPane(previewActive: Bool, editsInPlace: Bool) -> Bool {
    offersEdit(previewActive: previewActive, editsInPlace: editsInPlace)
  }
}
