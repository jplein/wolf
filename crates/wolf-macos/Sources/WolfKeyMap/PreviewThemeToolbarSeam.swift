// Pure rules for the toolbar's preview theme control: the theme it shows, and when it is enabled.

import Foundation

/// Namespace for the toolbar's preview theme control (`specs/window-toolbar.md`), a pop-up of
/// every theme a pane may take that shows the active pane's theme.
///
/// What the control shows is read from the active pane here, never set by the path that changed
/// the pane, so a choice, a command and a click on another pane all leave the control right.
public enum PreviewThemeToolbarSeam {
  /// The control's `NSToolbarItem.Identifier` raw value.
  public static let identifier = "com.wolf.editor.toolbar.previewTheme"

  /// What the control shows.
  public struct State: Equatable {
    /// Every theme, in the menu's order.
    public let themes: [PreviewThemeChoice]
    /// The name of the theme shown and checked, `nil` with no theme to show.
    public let selected: String?
    /// Whether the control is enabled.
    public let enabled: Bool

    /// Creates a state from its components.
    public init(themes: [PreviewThemeChoice], selected: String?, enabled: Bool) {
      self.themes = themes
      self.selected = selected
      self.enabled = enabled
    }
  }

  /// The control's state over core's `themes`: it shows the active pane's theme `paneTheme`, or
  /// for a pane with none the default `defaultTheme`, or else the first theme, a name `themes`
  /// does not hold counting as none. It is enabled while the active pane shows a page, as
  /// `showsPage` says, and there is a theme to choose.
  public static func state(
    themes: [PreviewThemeChoice], paneTheme: String?, defaultTheme: String?, showsPage: Bool
  ) -> State {
    func listed(_ name: String?) -> String? {
      name.flatMap { name in themes.contains { $0.name == name } ? name : nil }
    }
    let selected = listed(paneTheme) ?? listed(defaultTheme) ?? themes.first?.name
    return State(themes: themes, selected: selected, enabled: showsPage && !themes.isEmpty)
  }
}
