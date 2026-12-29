// PaneContainerView's theme label on a page's title strip, and the menu a press on it opens.

import AppKit
import WolfFFI
import WolfKeyMap

/// What a theme menu item chooses: the pane and the theme, by name.
struct ThemeMenuChoice {
  let pane: PaneId
  let name: String
}

extension PaneContainerView {
  /// The font of a theme label: the strip's, regular, at the file name's size. The
  /// regular and bold system faces share their line metrics, so both lines sit on one baseline.
  var themeLabelFont: NSFont { .systemFont(ofSize: CGFloat(statusbarPrimaryFontSize)) }

  /// The theme label of the pane showing `grid` at `paneRect`: the display name of its
  /// theme and `PreviewThemeLabel`'s layout of it over the strip's text span; `nil` for a pane
  /// that shows no page or has no theme yet.
  func previewThemeLabel(grid: UInt64, paneRect: CGRect) -> (
    title: String, layout: PreviewThemeLabel
  )? {
    guard let title = previewThemeTitlesByGrid[grid] else { return nil }
    let gRect = gridRect(ofPane: paneRect)
    let geo = geometry(for: gRect, fullWidth: fullWidth(forGrid: grid))
    let span = StatusbarTextSpan(
      gridLeft: Double(gRect.minX), gridWidth: Double(gRect.width),
      paintOffsetX: geo.paintOffsetX, kind: .preview)
    let width = (title as NSString).size(withAttributes: [.font: themeLabelFont]).width
    let lines = statusbarLayout
    let layout = PreviewThemeLabel(
      spanLeft: span.left, spanWidth: span.width,
      lineTop: Double(paneRect.minY) + lines.primaryLineTop,
      lineHeight: lines.primaryLineHeight, labelWidth: Double(width.rounded(.up)),
      fontSize: statusbarPrimaryFontSize)
    return (title, layout)
  }

  /// The theme label of shown pane `pane`, as its strip paints it; `nil` when the pane is not
  /// shown, shows no page or has no theme yet.
  func previewThemeLabel(ofPane pane: PaneId) -> (title: String, layout: PreviewThemeLabel)? {
    guard let paneRect = paneRects().first(where: { $0.0 == pane })?.1,
      let grid = panes[pane]?.boundGrid
    else { return nil }
    return previewThemeLabel(grid: grid, paneRect: paneRect)
  }

  /// Opens the theme menu of the shown pane whose label or chevron is at `point`, its
  /// top-left at the label's bottom-left, ending a drag whose release never came, as a new
  /// press does; `false` when no label is there, so the press is the strip's.
  func openThemeMenu(at point: CGPoint) -> Bool {
    guard let pane = paneRects().first(where: { $0.1.contains(point) })?.0,
      let label = previewThemeLabel(ofPane: pane)?.layout, let box = label.label,
      label.hit(x: Double(point.x), y: Double(point.y)) != .strip
    else { return false }
    resetPaneDrag()
    presentThemeMenu(themeMenu(for: pane), CGPoint(x: box.x, y: box.y + box.h), self)
    return true
  }

  /// The theme menu of pane `pane`: every theme core lists, by display name and in its
  /// order, with a check mark beside the pane's, each item choosing its theme for that pane.
  func themeMenu(for pane: PaneId) -> NSMenu {
    let menu = NSMenu(title: "Preview Theme")
    let current = published.paneThemes[pane]
    for choice in published.themes {
      let item = NSMenuItem(
        title: choice.title, action: #selector(chooseTheme(_:)), keyEquivalent: "")
      item.target = self
      item.representedObject = ThemeMenuChoice(pane: pane, name: choice.name)
      item.state = choice.name == current ? .on : .off
      menu.addItem(item)
    }
    return menu
  }

  /// The active pane's theme by name, or `nil` for a pane with none yet.
  var activePaneTheme: String? { activePane.flatMap { published.paneThemes[$0] } }

  /// Sets the active pane's theme to the one named `name`, and the default, as core's pane
  /// model decides; then follows the layout it publishes, whose theme change reloads a page.
  func chooseActivePaneTheme(_ name: String) {
    guard let pane = activePane else { return }
    handle.pane_set_theme(pane, name)
    applyLayout()
  }

  /// Sets the pane theme menu item `item` names to its theme, and the default, as core's pane
  /// model decides; then follows the layout it publishes, whose theme change reloads the page.
  @objc func chooseTheme(_ item: NSMenuItem) {
    guard let choice = item.representedObject as? ThemeMenuChoice else { return }
    handle.pane_set_theme(choice.pane, choice.name)
    applyLayout()
  }
}
