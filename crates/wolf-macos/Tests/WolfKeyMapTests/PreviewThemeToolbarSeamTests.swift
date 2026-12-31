// Checks the toolbar preview theme control's state: the theme it shows, and when it is enabled.

import XCTest

@testable import WolfKeyMap

/// `PreviewThemeToolbarSeam.state(themes:paneTheme:defaultTheme:showsPage:)` over the active
/// pane's theme, the default, a name core does not list and an empty list
/// (`specs/window-toolbar.md`).
///
/// | ID | Test |
/// | --- | --- |
/// | TS1 | `testTheControlShowsThePanesThemeElseTheDefaultElseTheFirst` |
/// | TS2 | `testTheControlIsEnabledExactlyWhileThePaneShowsAPage` |
final class PreviewThemeToolbarSeamTests: XCTestCase {
  private typealias Seam = PreviewThemeToolbarSeam

  /// Core's themes, Traditional first, as `PaneLayout::themes` lists them.
  private static let themes = [
    PreviewThemeChoice(name: "traditional", title: "Traditional"),
    PreviewThemeChoice(name: "modern", title: "Modern"),
    PreviewThemeChoice(name: "manuscript", title: "Manuscript"),
  ]

  /// TS1. The control shows the pane's theme, else the default, else the first theme, a name
  /// the list does not hold counting as none, and with no theme listed it shows none. It lists
  /// every theme whatever it shows.
  func testTheControlShowsThePanesThemeElseTheDefaultElseTheFirst() {
    let rows: [(name: String, pane: String?, fallback: String?, shown: String?)] = [
      ("a pane's theme over the default", "manuscript", "modern", "manuscript"),
      ("the default for a pane with none", nil, "modern", "modern"),
      ("the first theme with neither", nil, nil, "traditional"),
      ("the default for an unknown pane theme", "sepia", "modern", "modern"),
      ("the first theme for an unknown default", nil, "sepia", "traditional"),
      ("the first theme for both unknown", "sepia", "sepia", "traditional"),
    ]
    for row in rows {
      for showsPage in [true, false] {
        let state = Seam.state(
          themes: Self.themes, paneTheme: row.pane, defaultTheme: row.fallback,
          showsPage: showsPage)
        XCTAssertEqual(
          state.selected, row.shown,
          "\(row.name), showing a page \(showsPage), the control must show"
            + " \(String(describing: row.shown))")
        XCTAssertEqual(state.themes, Self.themes, "\(row.name): the control lists every theme")
      }
    }
    let empty = Seam.state(themes: [], paneTheme: "modern", defaultTheme: "modern", showsPage: true)
    XCTAssertNil(empty.selected, "with no theme listed the control must show none")
  }

  /// TS2. The control is enabled exactly while the active pane shows a page and core lists a
  /// theme, whichever theme it shows.
  func testTheControlIsEnabledExactlyWhileThePaneShowsAPage() {
    let rows: [(name: String, themes: [PreviewThemeChoice], showsPage: Bool, enabled: Bool)] = [
      ("a pane showing a page", Self.themes, true, true),
      ("a pane showing no page", Self.themes, false, false),
      ("a page with no theme listed", [], true, false),
      ("no page and no theme listed", [], false, false),
    ]
    for row in rows {
      for (pane, fallback) in [("modern", "modern"), (nil, "manuscript"), (nil, nil)] {
        let state = Seam.state(
          themes: row.themes, paneTheme: pane, defaultTheme: fallback, showsPage: row.showsPage)
        XCTAssertEqual(
          state.enabled, row.enabled,
          "over \(row.name), with pane theme \(String(describing: pane)) and default"
            + " \(String(describing: fallback)), the control must be"
            + " \(row.enabled ? "enabled" : "disabled")")
      }
    }
  }
}
