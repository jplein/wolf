// An edit-in-place page in its pane's theme, the toolbar's theme control and the commands, live.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The page of an edit pane that edits in place renders in its pane's theme
/// (specs/pane-model.md#preview-themes, specs/preview.md#edit-in-place-pages): a pane that never
/// showed a page loads its first in the stored default, a theme chosen through the toolbar's
/// control or by a Preview Theme command loads the page again in full in that theme
/// (specs/preview.md#loading-a-page), after which the page stands as after any full load: its
/// cell is the theme's, the grid fits it, the frame and the search matches are presented again
/// and a typed character reaches it (specs/edit-in-place.md#presenting-frames,
/// specs/edit-in-place.md#the-panes-grid, specs/page-search.md#search-matches). Typing presents
/// frames with no full load, the pane keeps its theme as a preview and back, and the toolbar's
/// control is enabled exactly while the pane shows a page
/// (specs/window-toolbar.md#the-preview-theme-control).
///
/// Each test starts from `EditInPlaceViewFixture.loaded(source:)`: its lone pane P edits in place
/// on `probe.md`, its page loaded in Traditional, the stored default. The target's tests share one
/// state directory, and with it the default theme, which an edit-in-place page follows, so a test
/// that sets a theme sets a pane that shows a page back to Traditional before it shuts down.
///
/// A navigation gives the page a new `window` in every world, so `window.__wolfThemeProbe`, set in
/// `PaneContainerView.previewWorld`, is gone after a full load and kept across a swap or a
/// present. A page's theme is read from its body's computed `fontFamily`, which names that
/// theme's face first.
///
/// The fixture's window has no toolbar, so a test chooses a theme through
/// `PaneContainerView.chooseActivePaneTheme(_:)`, which the toolbar control's action calls, and
/// reads what the control shows from `PaneContainerView.previewThemeState`, which the control is
/// set from. `PreviewThemeToolbarTests` covers the control itself.
///
/// ## Premises
///
/// - P2: under the test config Traditional's cell height, `base.css`'s 24 px `--wolf-baseline`,
///   differs from the editor's cell height, which Manuscript's cell takes. ET2 reads both before
///   it chooses Manuscript and fails as a premise when they are equal.
/// - P3: each theme's sheet names its body face first: Traditional's `Source Serif 4`
///   (`crates/wolf-core/src/markdown/base.css`), Modern's `Source Sans 3`
///   (`crates/wolf-core/src/markdown/themes/modern.css`) and Manuscript's `iA Writer Mono S`
///   (`crates/wolf-core/src/markdown/themes/manuscript.css`), and no theme's body `font-family`
///   names another's.
/// - P4: a split of a pane that edits in place edits in place on the same file, as core's IT2 in
///   `crates/wolf-core/tests/in_place_theme.rs` asserts. ET1 checks it first.
///
/// | ID | Test |
/// | --- | --- |
/// | ET1 | `testANewPaneLoadsItsFirstPageInTheStoredDefault` |
/// | ET2 | `testAThemeChosenThroughTheControlLoadsThePageInThatTheme` |
/// | ET3 | `testTypingInModernTakesNoFullLoad` |
/// | ET4 | `testThePaneKeepsItsThemeAsAPreviewAndBack` |
/// | ET5 | `testTheControlIsEnabledExactlyWhileThePaneShowsItsPage` |
/// | ET6 | `testAPreviewThemeCommandLoadsThePageAsTheControlDoes` |
@MainActor
final class EditInPlaceThemeTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The line of the paragraph the search starts on, the first of three that hold its word.
  private static let searchLine: UInt32 = 123

  /// The fixture's source: a heading, sixty one-line paragraphs, then three paragraphs that each
  /// hold `quagga` once, the first on `searchLine`, below the first viewport.
  private static let source =
    "# Theme probe\n\n"
    + (1...60).map { "Paragraph \($0) of the theme probe, one line of plain prose." }
    .joined(separator: "\n\n") + "\n\nThe quagga stands here.\n\nA quagga again.\n\n"
    + "The last quagga.\n"

  /// The unit of the paragraph on `searchLine`, and its rows.
  private static let searchUnit = "123-124"
  private static let searchRows = ["The quagga stands here.", ""]

  /// The search's matches outside `searchUnit`, as `registryScript` answers them.
  private static let paintedOutside = [["125-126", "quagga"], ["127-127", "quagga"]]

  /// The heading's unit, where the cursor starts, and its first row.
  private static let headingUnit = "1-2"
  private static let heading = "# Theme probe"

  /// Each theme's body face, by its name in core (P3).
  private static let faces = [
    "traditional": "Source Serif 4", "modern": "Source Sans 3", "manuscript": "iA Writer Mono S",
  ]

  /// The script that answers whether the page holds the probe, `kept` or `gone`.
  private static let probeScript =
    "return window.__wolfThemeProbe === undefined ? 'gone' : 'kept';"

  /// The script that answers the body's computed `fontFamily`.
  private static let faceScript = "return getComputedStyle(document.body).fontFamily;"

  /// The script that answers the `wolf-search` highlight's ranges as JSON, each as the `F-L` of
  /// its start's closest tagged element, `?` for none, and its text, sorted.
  private static let registryScript = """
    const h = window.CSS && CSS.highlights ? CSS.highlights.get('wolf-search') : undefined;
    const unitOf = (r) => {
      const n = r.startContainer;
      const e = n.nodeType === Node.ELEMENT_NODE ? n : n.parentElement;
      const tagged = e ? e.closest('[data-wolf-unit]') : null;
      const m = tagged ? /^(\\d+-\\d+) /.exec(tagged.getAttribute('data-wolf-unit')) : null;
      return m ? m[1] : '?';
    };
    const reader = document.createRange();
    const textOf = (r) => {
      reader.setStart(r.startContainer, r.startOffset);
      reader.setEnd(r.endContainer, r.endOffset);
      return reader.toString();
    };
    return JSON.stringify(h ? Array.from(h, (r) => [unitOf(r), textOf(r)]).sort() : []);
    """

  // MARK: - Helpers

  /// The pane showing window `win`; `nil`, with the test failed as a premise, when none does.
  private func pane(
    _ fixture: Fixture, _ win: Int64, file: StaticString = #filePath, line: UInt = #line
  ) -> PaneId? {
    guard let pane = fixture.container.paneForWin(win) else {
      XCTFail("premise: window \(win) is bound to a pane", file: file, line: line)
      return nil
    }
    return pane
  }

  /// Pane `pane`'s theme name as core's layout lists it, `nil` when it has none.
  private func coreTheme(_ fixture: Fixture, of pane: PaneId) -> String? {
    let layout = fixture.handle.pane_layout()
    let ids = Array(layout.pane_ids())
    let themes = layout.pane_themes().map { $0.as_str().toString() }
    guard let index = ids.firstIndex(of: pane), index < themes.count, !themes[index].isEmpty
    else { return nil }
    return themes[index]
  }

  /// Runs `script` in window `win`'s page as `EditInPlaceViewFixture.evaluateInPage` runs it;
  /// `nil`, with the test failed as a premise, when the window hosts no web view or the script
  /// answers no string.
  private func evaluate(
    _ fixture: Fixture, _ win: Int64, _ script: String, file: StaticString = #filePath,
    line: UInt = #line
  ) -> String? {
    guard let web = fixture.container.previewWebViews[win] else {
      XCTFail("premise: window \(win) hosts no web view", file: file, line: line)
      return nil
    }
    return evaluateInLoadedPage(script, in: web, file: file, line: line)
  }

  /// Window `win`'s registry as `registryScript` answers it, `nil` when it answers none.
  private func registry(_ fixture: Fixture, _ win: Int64) -> [[String]]? {
    guard let web = fixture.container.previewWebViews[win],
      case .success(let raw) = runInPage(Self.registryScript, in: web)
    else { return nil }
    return try? JSONDecoder().decode([[String]].self, from: Data(raw.utf8))
  }

  /// Sets the probe in window `win`'s page; `false`, with the test failed, when it does not land.
  private func setProbe(
    _ fixture: Fixture, _ win: Int64, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    evaluate(fixture, win, "window.__wolfThemeProbe = 1; return 'set';", file: file, line: line)
      == "set"
  }

  /// The themes whose body face window `win`'s page's computed `fontFamily` names, sorted, and
  /// that `fontFamily`.
  private func facesOf(_ fixture: Fixture, _ win: Int64) -> (themes: [String], font: String) {
    let font = evaluate(fixture, win, Self.faceScript) ?? "(no answer)"
    return (Self.faces.filter { font.contains($0.value) }.map(\.key).sorted(), font)
  }

  /// Runs render wakes until window `win`'s page has loaded in `theme`, with no navigation in
  /// flight, and has been presented a frame; answers whether it did within
  /// `PreviewViewFixture.pageTimeout`.
  private func waitForPage(_ fixture: Fixture, _ win: Int64, in theme: String) -> Bool {
    let container = fixture.container
    return fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      return container.previewLiveDocuments[win]?.theme == theme
        && container.previewNavigations[win] == nil && container.presentedFrames[win] != nil
    }
  }

  /// What the container holds of window `win`'s page, for a failure message.
  private func pageState(_ fixture: Fixture, _ win: Int64) -> String {
    let container = fixture.container
    return "its live document \(String(describing: container.previewLiveDocuments[win])), its"
      + " last load \(String(describing: container.lastPreviewLoads[win])), a navigation in"
      + " flight \(container.previewNavigations[win] != nil), a frame presented"
      + " \(container.presentedFrames[win] != nil), its kind"
      + " \(String(describing: container.pageKinds[win]))"
  }

  /// What the toolbar control shows over the active pane, for a failure message.
  private func shownState(_ fixture: Fixture) -> String {
    let shown = fixture.container.previewThemeState
    return "enabled \(shown.enabled) on \(String(describing: shown.selected))"
  }

  /// The window of the split `<C-w>v` made from P, which edits in place on `probe.md` (P4), once
  /// its page has loaded; `nil`, with the test failed as a premise, when either does not happen.
  private func split(_ fixture: Fixture, file: StaticString = #filePath, line: UInt = #line)
    -> Int64?
  {
    let container = fixture.container
    let handle = fixture.handle
    fixture.base.neovimChord("v")
    var other: Int64 = 0
    let published = fixture.base.wake(until: {
      other = 0
      // `in_place()` yields borrowed refs valid only in the loop body, so copy the scalar out.
      for row in handle.in_place()
      where row.win() != fixture.win && row.source_path().toString() == fixture.probePath {
        other = row.win()
      }
      return other != 0 && container.paneLayout?.leaves().count == 2
        && container.paneForWin(other) != nil
    })
    guard published else {
      XCTFail(
        "premise: <C-w>v over P, window \(fixture.win), makes a second pane that edits in place"
          + " on probe.md (P4): leaves \(String(describing: container.paneLayout?.leaves())),"
          + " the other window \(other)", file: file, line: line)
      return nil
    }
    return other
  }

  // MARK: - ET1

  /// ET1. With the default set to Modern on P, a split Q, a pane that never showed a page, loads
  /// its first page in Modern; Manuscript chosen for Q, the active pane, as the toolbar's control
  /// chooses, loads Q's page in it and leaves P's page in Modern, unreloaded.
  func testANewPaneLoadsItsFirstPageInTheStoredDefault() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let pWin = fixture.win
    guard let p = pane(fixture, pWin) else { return }
    defer { handle.pane_set_theme(p, "traditional") }

    handle.pane_set_theme(p, "modern")
    guard coreTheme(fixture, of: p) == "modern" else {
      XCTFail(
        "premise: pane_set_theme(P, modern) sets P's theme in core: core lists"
          + " \(String(describing: coreTheme(fixture, of: p)))")
      return
    }
    guard let qWin = split(fixture), let q = pane(fixture, qWin) else { return }

    let qLoaded = waitForPage(fixture, qWin, in: "modern")
    XCTAssertTrue(
      qLoaded,
      "Q, window \(qWin), which never showed a page, must load its first page in the stored"
        + " default, Modern, and present a frame; \(pageState(fixture, qWin)). A traditional"
        + " live document means the page ignored its pane's theme")
    guard qLoaded else { return }
    let qFace = facesOf(fixture, qWin)
    XCTAssertEqual(
      qFace.themes, ["modern"],
      "Q's first page must set its body in Modern's face, Source Sans 3; left is the themes whose"
        + " face its fontFamily \(qFace.font) names")

    guard waitForPage(fixture, pWin, in: "modern") else {
      XCTFail("premise: P's page loads in Modern, its theme; \(pageState(fixture, pWin))")
      return
    }
    guard setProbe(fixture, pWin) else { return }

    guard container.activePaneId == q else {
      XCTFail(
        "premise: Q, the split's new pane, is the active pane; the active pane is"
          + " \(String(describing: container.activePaneId))")
      return
    }
    container.chooseActivePaneTheme("manuscript")
    XCTAssertTrue(
      waitForPage(fixture, qWin, in: "manuscript"),
      "Manuscript chosen for Q, the active pane, must load Q's page in Manuscript;"
        + " \(pageState(fixture, qWin))")

    // A reload of P's page would put a navigation in flight or a new live document at some wake.
    var seen: [String] = []
    _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
      container.onRenderWake()
      if container.previewNavigations[pWin] != nil
        || container.previewLiveDocuments[pWin]?.theme != "modern"
      {
        seen.append(pageState(fixture, pWin))
      }
      return false
    }
    XCTAssertEqual(
      seen, [],
      "a theme chosen on Q must leave P's page alone: no navigation and no live document other"
        + " than Modern at any wake of a settle; left is P's page at each wake that broke it")
    XCTAssertEqual(
      evaluate(fixture, pWin, Self.probeScript), "kept",
      "a theme chosen on Q must not reload P's page: gone means P's page took a full load")
    XCTAssertEqual(
      coreTheme(fixture, of: p), "modern",
      "a theme chosen on Q must leave P's theme in core Modern; left is P's theme")
  }

  // MARK: - ET2

  /// ET2. With the cursor below the first viewport and a search's matches painted, the toolbar's
  /// control shows P's theme, enabled, and Manuscript chosen for P as the control chooses loads
  /// P's page in full in Manuscript; the page then answers the
  /// editor's cell, the grid fits it, the frame's rows and the matches are drawn, the cursor's
  /// row is in view and a typed character is presented. Rests on P2 and P3.
  func testAThemeChosenThroughTheControlLoadsThePageInThatTheme() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let p = pane(fixture, win) else { return }
    defer { handle.pane_set_theme(p, "traditional") }

    guard fixture.moveCursor(to: Self.searchLine) else { return }
    fixture.type("/quagga")
    fixture.pressReturn()
    let searched = fixture.read {
      fixture.presents($0, unit: Self.searchUnit, rows: Self.searchRows)
    }
    if let why = fixture.notPresented(searched, unit: Self.searchUnit, rows: Self.searchRows) {
      XCTFail(
        "premise: after /quagga from line \(Self.searchLine), P's page presents"
          + " \(Self.searchUnit): \(why)")
      return
    }
    fixture.settle()
    let before = registry(fixture, win)
    guard before == Self.paintedOutside else {
      XCTFail(
        "premise: in Traditional the page paints the matches outside \(Self.searchUnit),"
          + " \(Self.paintedOutside); its registry reads \(String(describing: before))")
      return
    }
    let editorHeight = Double(container.metrics.cellHeight)
    guard let traditional = fixture.readOnce().reading?.cell else {
      XCTFail("premise: P's page in Traditional answers its cell: \(fixture.readOnce().summary)")
      return
    }
    guard abs(traditional.height - editorHeight) > Fixture.tolerance else {
      XCTFail(
        "premise (P2): Traditional's cell height \(traditional.height) px must differ from the"
          + " editor's \(editorHeight) px, or Manuscript's cell cannot be told from it")
      return
    }
    guard setProbe(fixture, win) else { return }

    let shown = container.previewThemeState
    XCTAssertTrue(
      shown.enabled && shown.selected == "traditional",
      "over P, which shows its page, the toolbar's control must be enabled on P's theme,"
        + " Traditional; it is \(shownState(fixture))")
    container.chooseActivePaneTheme("manuscript")

    let loaded = waitForPage(fixture, win, in: "manuscript")
    XCTAssertTrue(
      loaded,
      "Manuscript chosen for P must load P's page in Manuscript and present a frame;"
        + " \(pageState(fixture, win)). A traditional live document means the page ignored its"
        + " pane's theme")
    guard loaded else { return }
    let face = facesOf(fixture, win)
    XCTAssertEqual(
      [evaluate(fixture, win, Self.probeScript) ?? "(no answer)"] + face.themes,
      ["gone", "manuscript"],
      "the page in Manuscript must be a new document, its probe gone, setting its body in iA"
        + " Writer Mono S; left is the probe and the themes whose face fontFamily \(face.font)"
        + " names. kept means the theme reached the page by no full load")

    let cell = fixture.read { $0.cell != nil }
    let height = cell.reading?.cell?.height ?? .nan
    XCTAssertEqual(
      height, editorHeight, accuracy: Fixture.tolerance,
      "in Manuscript the page's metrics() must answer the editor's cell height,"
        + " \(editorHeight) px; Traditional's was \(traditional.height) px, and nan means it"
        + " answered none: \(cell.summary)")

    var grids: (neovim: Fixture.GridCells?, page: Fixture.GridCells?) = (nil, nil)
    _ = fixture.base.wake(until: {
      grids = (fixture.gridCells(), fixture.pageGrid())
      return grids.page != nil && grids.neovim == grids.page
    })
    XCTAssertTrue(
      grids.page != nil && grids.neovim == grids.page,
      "once the resize settles, the grid Neovim holds for P, \(String(describing: grids.neovim)),"
        + " must be the one the Manuscript page's metrics() fits,"
        + " \(String(describing: grids.page)); nil for the page means it answered none")

    let presented = fixture.read {
      fixture.presents($0, unit: Self.searchUnit, rows: Self.searchRows)
    }
    XCTAssertNil(
      fixture.notPresented(presented, unit: Self.searchUnit, rows: Self.searchRows),
      "after the full load in Manuscript the page must present \(Self.searchUnit) in one slot"
        + " holding its rows, as tall as core's frame's rows in the page's cell")

    var painted: [[String]]?
    _ = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      container.onRenderWake()
      painted = registry(fixture, win)
      return painted == Self.paintedOutside
    }
    XCTAssertEqual(
      painted, Self.paintedOutside,
      "after the full load in Manuscript the page must paint the matches outside"
        + " \(Self.searchUnit) again, \(Self.paintedOutside); left is its registry as"
        + " [unit, text], [] for none")

    let view = fixture.readOnce()
    if let reading = view.reading, let slot = reading.slot, let cell = reading.cell {
      let top = slot.top - reading.scroll
      XCTAssertTrue(
        top >= -Fixture.tolerance && top + cell.height <= reading.viewport + Fixture.tolerance,
        "after the full load the cursor's row, the slot's first, must lie in the viewport: its"
          + " top is \(top) px and its bottom \(top + cell.height) px in a viewport"
          + " \(reading.viewport) px tall")
    } else {
      XCTFail("after the full load the page must answer its slot and cell: \(view.summary)")
    }

    fixture.type("iZ")
    let typed = ["The Zquagga stands here.", ""]
    let afterTyping = fixture.read { fixture.presents($0, unit: Self.searchUnit, rows: typed) }
    XCTAssertNil(
      fixture.notPresented(afterTyping, unit: Self.searchUnit, rows: typed),
      "a character typed after the full load in Manuscript must be presented in the slot's row")
    fixture.pressEscape()
  }

  // MARK: - ET3

  /// ET3. In Modern, five characters typed one at a time are each presented with no full load of
  /// the page, and the reload gate still holds the page's own load in Modern.
  func testTypingInModernTakesNoFullLoad() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let p = pane(fixture, win) else { return }
    defer { handle.pane_set_theme(p, "traditional") }

    handle.pane_set_theme(p, "modern")
    let loaded = waitForPage(fixture, win, in: "modern")
    XCTAssertTrue(
      loaded,
      "pane_set_theme(P, modern) must load P's page in Modern and present a frame;"
        + " \(pageState(fixture, win))")
    guard loaded, fixture.waitForCursorLine(1) else { return }
    fixture.settle()
    guard setProbe(fixture, win) else { return }

    fixture.type("A")
    var typed = Self.heading
    for char in "vwxyz" {
      fixture.type(String(char))
      typed.append(char)
      let rows = [typed, ""]
      let read = fixture.read { fixture.presents($0, unit: Self.headingUnit, rows: rows) }
      if let why = fixture.notPresented(read, unit: Self.headingUnit, rows: rows) {
        XCTFail("premise: the character \(char) typed in Modern is presented in its row: \(why)")
        fixture.pressEscape()
        return
      }
    }
    fixture.pressEscape()
    fixture.settle()

    XCTAssertEqual(
      evaluate(fixture, win, Self.probeScript), "kept",
      "typing in Modern must take no full load of the page: gone means a navigation replaced the"
        + " document while the frames were presented")
    XCTAssertEqual(
      container.lastPreviewLoads[win]?.theme, "modern",
      "after typing, the reload gate must hold the theme of the load the page holds, Modern;"
        + " left is the theme it holds")
  }

  // MARK: - ET4

  /// ET4. In Modern, P's page renders in Modern as an edit-in-place page, as a preview after
  /// `open_preview()` and as an edit-in-place page again after `editInPlace()`, in one window.
  func testThePaneKeepsItsThemeAsAPreviewAndBack() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let p = pane(fixture, win) else { return }
    defer { handle.pane_set_theme(p, "traditional") }

    handle.pane_set_theme(p, "modern")
    let loaded = waitForPage(fixture, win, in: "modern")
    XCTAssertTrue(
      loaded,
      "pane_set_theme(P, modern) must load P's edit-in-place page in Modern;"
        + " \(pageState(fixture, win))")
    guard loaded else { return }
    let first = facesOf(fixture, win)
    XCTAssertEqual(
      first.themes, ["modern"],
      "P's edit-in-place page in Modern must set its body in Source Sans 3; left is the themes"
        + " whose face its fontFamily \(first.font) names")

    // The page holds its own load once nothing is in flight and the live document is that load's.
    let settledAs = { (kind: PageHostSeam.Kind) in
      container.pageKinds[win] == kind && container.previewNavigations[win] == nil
        && container.lastPreviewLoads[win] != nil
        && container.previewLiveDocuments[win]?.theme == container.lastPreviewLoads[win]?.theme
    }
    for (step, kind) in [
      ("open_preview()", PageHostSeam.Kind.preview), ("editInPlace()", .editInPlace),
    ] {
      if kind == .preview {
        guard handle.open_preview() > 0 else {
          XCTFail("premise: open_preview() turns P into its preview")
          return
        }
      } else {
        container.editInPlace()
      }
      // The reload is debounced, so a load in another theme shows at some wake of the wait or of
      // the settle after it, in the load the page was last handed or in its live document.
      var other: [String] = []
      let sample = {
        if container.lastPreviewLoads[win].map({ $0.theme != "modern" }) ?? false
          || container.previewLiveDocuments[win].map({ $0.theme != "modern" }) ?? false
        {
          other.append(self.pageState(fixture, win))
        }
      }
      let settled = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
        container.onRenderWake()
        sample()
        return settledAs(kind)
          && (kind == .preview || container.presentedFrames[win] != nil)
      }
      guard settled, container.paneForWin(win) == p else {
        XCTFail(
          "premise: after \(step) window \(win) is still P's and its page settles as \(kind);"
            + " \(pageState(fixture, win)), its pane"
            + " \(String(describing: container.paneForWin(win)))")
        return
      }
      _ = fixture.base.live.waitFor(timeout: Fixture.settle) {
        container.onRenderWake()
        sample()
        return false
      }
      let face = facesOf(fixture, win)
      XCTAssertEqual(
        [container.previewLiveDocuments[win]?.theme ?? "(none)"] + face.themes,
        ["modern", "modern"],
        "after \(step) P's page must stay in its pane's theme, Modern: left is its live"
          + " document's theme and the themes whose face its fontFamily \(face.font) names")
      XCTAssertEqual(
        other, [],
        "after \(step) no load of P's page may be in a theme other than Modern at any wake;"
          + " left is the page at each wake that broke it")
    }
  }

  // MARK: - ET5

  /// ET5. The toolbar's control is enabled on P's theme while P shows its page, and disabled when
  /// P turns plain and when P's window shows a file that is not Markdown, still showing P's
  /// theme, and enabled again with the page each time.
  func testTheControlIsEnabledExactlyWhileThePaneShowsItsPage() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard let p = pane(fixture, fixture.win) else { return }
    guard coreTheme(fixture, of: p) == "traditional" else {
      XCTFail(
        "premise: core lists P in Traditional, the stored default every test leaves:"
          + " \(String(describing: coreTheme(fixture, of: p)))")
      return
    }
    let notePath = (fixture.probePath as NSString).deletingLastPathComponent + "/note.txt"
    do {
      try "A plain text note.\n".write(toFile: notePath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(notePath): \(error)")
      return
    }
    let steps: [(name: String, act: () -> Bool, enabled: Bool)] = [
      ("P shows its page", { true }, true),
      (
        "Edit turns P plain",
        {
          container.editSource()
          return true
        }, false
      ),
      (
        "Edit in Place turns P back in place",
        {
          container.editInPlace()
          return true
        }, true
      ),
      ("P's window edits note.txt", { fixture.base.edit(notePath) }, false),
      ("P's window edits probe.md again", { fixture.base.edit(fixture.probePath) }, true),
    ]
    for step in steps {
      guard step.act() else { return }
      _ = fixture.base.wake(until: { container.previewThemeState.enabled == step.enabled })
      let shown = container.previewThemeState
      XCTAssertTrue(
        shown.enabled == step.enabled && shown.selected == "traditional",
        "once \(step.name), the toolbar's control must be"
          + " \(step.enabled ? "enabled" : "disabled") on P's theme, Traditional, since it is"
          + " enabled exactly while the pane shows a page; it is \(shownState(fixture))")
    }
  }

  // MARK: - ET6

  /// ET6. Preview Theme: Modern on P, which edits in place, sets P's theme in core, loads its page
  /// in full in Modern and has the toolbar's control show Modern, as a choice on the control does.
  func testAPreviewThemeCommandLoadsThePageAsTheControlDoes() {
    guard let fixture = Fixture.loaded(source: Self.source) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    let win = fixture.win
    guard let p = pane(fixture, win) else { return }
    defer { handle.pane_set_theme(p, "traditional") }
    guard container.activePaneId == p, setProbe(fixture, win) else {
      XCTFail("premise: P is the active pane and its page takes the probe")
      return
    }

    container.applyPreviewTheme(.previewThemeModern)
    XCTAssertEqual(
      coreTheme(fixture, of: p), "modern",
      "Preview Theme: Modern on P, which edits in place, must set P's theme in core; left is P's"
        + " theme, traditional meaning the command reached no pane")
    let loaded = waitForPage(fixture, win, in: "modern")
    XCTAssertTrue(
      loaded,
      "Preview Theme: Modern must load P's page in Modern and present a frame;"
        + " \(pageState(fixture, win))")
    guard loaded else { return }
    let face = facesOf(fixture, win)
    XCTAssertEqual(
      [evaluate(fixture, win, Self.probeScript) ?? "(no answer)"] + face.themes,
      ["gone", "modern"],
      "the page in Modern must be a new document, its probe gone, setting its body in Source Sans"
        + " 3; left is the probe and the themes whose face fontFamily \(face.font) names")
    let shown = container.previewThemeState
    XCTAssertTrue(
      shown.enabled && shown.selected == "modern",
      "after Preview Theme: Modern, the toolbar's control must be enabled on Modern; it is"
        + " \(shownState(fixture))")
  }
}
