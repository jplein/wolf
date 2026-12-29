// Pure rules for the toolbar's preview theme pop-up: what it lists, shows and whether it is enabled.

import Foundation

/// Namespace for the toolbar's preview theme pop-up, which shows the active pane's theme and
/// lists every theme, the pane's checked.
public enum PreviewThemeToolbarSeam {
  /// The pop-up's `NSToolbarItem.Identifier` raw value.
  public static let identifier = "com.wolf.editor.toolbar.previewTheme"

  /// The pop-up's tooltip.
  public static let toolTip = "Preview theme"

  /// The pop-up's name where a toolbar item is named.
  public static let label = "Preview Theme"

  /// What the pop-up shows.
  public struct State: Equatable {
    /// Every theme, in the menu's order.
    public let themes: [PreviewThemeChoice]
    /// The name of the theme shown and checked, or `nil` with no theme to show.
    public let selected: String?
    /// Whether the pop-up is enabled.
    public let enabled: Bool

    /// Creates a state from its components.
    public init(themes: [PreviewThemeChoice], selected: String?, enabled: Bool) {
      self.themes = themes
      self.selected = selected
      self.enabled = enabled
    }
  }

  /// The pop-up's state over core's `themes`: it shows the active pane's theme `paneTheme`, or,
  /// for a pane with none yet, the default `defaultTheme` that pane would take, or the first
  /// theme. It is enabled while the active pane shows a Markdown document, as `document` says.
  public static func state(
    themes: [PreviewThemeChoice], paneTheme: String?, defaultTheme: String?, document: Bool
  ) -> State {
    func known(_ name: String?) -> String? {
      name.flatMap { name in themes.contains { $0.name == name } ? name : nil }
    }
    let selected = known(paneTheme) ?? known(defaultTheme) ?? themes.first?.name
    return State(themes: themes, selected: selected, enabled: document && !themes.isEmpty)
  }
}
