// Pure rules for the toolbar's pane mode control: its modes, its selection and its icons.

import Foundation

/// Namespace for the toolbar's three-segment pane mode control: Edit, Edit in Place, Preview.
///
/// The selected segment is derived from the active pane here, never set by the path that
/// changed the pane, so a command, a menu item and a click all leave the control right.
public enum PaneModeToolbarSeam {
  /// The control's `NSToolbarItem.Identifier` raw value.
  public static let identifier = "com.wolf.editor.toolbar.paneMode"

  /// How a document pane shows its Markdown file.
  public enum Mode: Equatable, CaseIterable {
    /// The source in the grid.
    case edit
    /// The page, edited in place.
    case editInPlace
    /// The page, read only.
    case preview
  }

  /// The modes in segment order, left to right.
  public static let modes: [Mode] = [.edit, .editInPlace, .preview]

  /// The mode of the active pane, or `nil` when it shows a terminal or a file that is not
  /// Markdown, which disables the control and selects nothing.
  public static func mode(terminal: Bool, markdown: Bool, preview: Bool, inPlace: Bool) -> Mode? {
    if terminal { return nil }
    if preview { return .preview }
    guard markdown else { return nil }
    return inPlace ? .editInPlace : .edit
  }

  /// The segment index of `mode`.
  public static func segment(of mode: Mode) -> Int {
    modes.firstIndex(of: mode) ?? 0
  }

  /// The mode at segment `segment`, or `nil` for an index out of range, `-1` included.
  public static func mode(atSegment segment: Int) -> Mode? {
    modes.indices.contains(segment) ? modes[segment] : nil
  }

  /// The name of `mode`, its command's title.
  public static func label(for mode: Mode) -> String {
    switch mode {
    case .edit: return "Edit"
    case .editInPlace: return "Edit in Place"
    case .preview: return "Preview"
    }
  }

  /// The bundled icon of `mode` for an appearance, `dark` for a dark one: a resource name with
  /// no extension.
  public static func iconName(for mode: Mode, dark: Bool) -> String {
    let stem: String
    switch mode {
    case .edit: stem = "pane-mode-edit"
    case .editInPlace: stem = "pane-mode-edit-in-place"
    case .preview: stem = "pane-mode-preview"
    }
    return stem + (dark ? "-dark" : "-light")
  }

  /// The SF Symbol shown for `mode` when the bundle holds no icon, as in a test binary.
  public static func fallbackSymbolName(for mode: Mode) -> String {
    switch mode {
    case .edit: return "text.alignleft"
    case .editInPlace: return "text.cursor"
    case .preview: return "eye"
    }
  }
}
