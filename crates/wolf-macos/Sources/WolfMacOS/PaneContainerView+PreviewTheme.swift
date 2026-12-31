// PaneContainerView's half of the toolbar's preview theme control: what it shows, and a choice.

import AppKit
import WolfKeyMap

extension PaneContainerView {
  /// What the toolbar's preview theme control shows, by
  /// `PreviewThemeToolbarSeam.state(themes:paneTheme:defaultTheme:showsPage:)` over the layout
  /// this view last read and the pages its last wake hosted, with no request to core: enabled
  /// while the active pane's window hosts a page, the windows core's Set Theme acts on.
  var previewThemeState: PreviewThemeToolbarSeam.State {
    PreviewThemeToolbarSeam.state(
      themes: published.themes, paneTheme: activePane.flatMap { published.paneThemes[$0] },
      defaultTheme: published.defaultTheme, showsPage: pageKinds[activeWin] != nil)
  }

  /// Runs Set Theme on the active pane with the theme named `name`, which core's pane model
  /// takes only for a pane that shows a page, then follows the layout it publishes, whose theme
  /// change reloads the page.
  func chooseActivePaneTheme(_ name: String) {
    guard let pane = activePane else { return }
    handle.pane_set_theme(pane, name)
    applyLayout()
  }
}
