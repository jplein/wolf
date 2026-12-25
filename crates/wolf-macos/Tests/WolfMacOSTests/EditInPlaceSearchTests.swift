// The search matches an edit-in-place page paints, in a real web view over a core.

import AppKit
import WebKit
import XCTest

@testable import WolfMacOS

/// The search matches the page of an edit pane that edits in place paints
/// (`specs/edit-in-place.md#search-matches`, `specs/edit-in-place-page.md#painting`): after a
/// search the page's highlight registry holds the matches outside the active range and the
/// slot's rows draw the one inside it, `n` into another unit moves which matches are painted,
/// `:nohlsearch` clears them, a page that becomes a preview's paints none and one that comes back
/// paints them again, and a preview beside the pane paints none.
///
/// Each test builds an `EditInPlaceViewFixture` over `source`, nine lines whose units are 1-2,
/// 3-4, 5-6, 7-8 and 9-9, which fits the viewport unscrolled, and types `/alpha` and Return from
/// line 1, which lands on line 3, so the unit 3-4 is active. Each settles after its waits through
/// the fixture's `settle()`. "The registry" is `CSS.highlights.get('wolf-search')`, read as each
/// range's unit, the `F-L` of its start's closest tagged element, and its text, sorted.
///
/// ## Premises about the components
///
/// - Neovim draws the match under the cursor in `CurSearch` and another in `Search`, whose
///   backgrounds differ, so ES1 reads `Search` on the unit's second match, at column 14, and reads
///   its colour live. `nix develop --command tools/nvim-probe.sh --ui 30x3 --wolf --hl --only
///   grid_line --ex 'call setline(1, ["Alpha alpha"])' --ex 'set ignorecase smartcase' --keys
///   '/Alpha<CR>' --eval '"after /Alpha"' --keys '0*' --eval '"after *"'` printed
///   `[["Alpha",36],[" ",0],["alpha",19]]` after `*`, the cursor's match in its own id; the same
///   command with `--only '' --eval "[synIDattr(synIDtrans(hlID('Search')),'bg#'),
///   synIDattr(synIDtrans(hlID('CurSearch')),'bg#')]"` printed `["#6b5300","#fce094"]`.
///
/// | ID | Test |
/// | --- | --- |
/// | ES1 | `testASearchPaintsTheMatchesOutsideTheRangeAndTheRowsDrawTheOneInside` |
/// | ES2 | `testNIntoAnotherUnitPaintsTheUnitLeftAndNotTheUnitEntered` |
/// | ES3 | `testNohlsearchClearsTheRegistry` |
/// | ES4 | `testAPageThatBecomesAPreviewsPaintsNoneAndOneThatComesBackPaintsAgain` |
/// | ES5 | `testAPreviewBesideThePanePaintsNone` |
@MainActor
final class EditInPlaceSearchTests: XCTestCase {

  typealias Fixture = EditInPlaceViewFixture

  /// The fixture's source: a heading, then one-line paragraphs, `alpha` in three of them.
  private static let source =
    "# Search\n\nalpha one and alpha two\n\nThe second unit holds alpha.\n\nalpha three\n\n"
    + "A last unit without the word.\n"

  /// The registry's ranges while the unit 3-4 is active, as `registryScript` answers them.
  private let paintedOn34 = [["5-6", "alpha"], ["7-8", "alpha"]]

  /// The registry's ranges while the unit 5-6 is active.
  private let paintedOn56 = [["3-4", "alpha"], ["3-4", "alpha"], ["7-8", "alpha"]]

  /// The script that answers the registry as JSON: each range of the `wolf-search` highlight as
  /// its unit, `F-L` or `?` when its start lies in no tagged element, and its text, sorted.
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

  /// The script that answers each slot row's `data-row` and its runs, each as its first column,
  /// its text and its computed background, as JSON.
  private static let runsScript = """
    const logic = window.__wolfInPlace;
    const m = logic ? logic.metrics() : null;
    const col = (run) => m ? String(Math.round(parseFloat(run.style.left) / m.width)) : '?';
    return JSON.stringify(Array.from(document.querySelectorAll('.wolf-slot .wolf-row'),
      (row) => [row.getAttribute('data-row'), Array.from(row.children,
        (run) => [col(run), run.textContent, getComputedStyle(run).backgroundColor])]));
    """

  // MARK: - Helpers

  /// A fixture over `source` whose page has loaded, with `/alpha` and Return typed and the page
  /// presenting the unit 3-4, settled; `nil`, with the test failed as a premise, when any of it
  /// does not happen. `before` runs first, while no command line ends the search's highlight.
  private func searched(
    before: (Fixture) -> Void = { _ in }, file: StaticString = #filePath, line: UInt = #line
  ) -> Fixture? {
    guard let fixture = Fixture.loaded(source: Self.source, file: file, line: line) else {
      return nil
    }
    guard fixture.waitForCursorLine(1, file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    before(fixture)
    fixture.type("/alpha")
    fixture.pressReturn()
    guard awaitHidden(fixture, ["3-4"], "after /alpha and Return", file: file, line: line) else {
      fixture.shutdown()
      return nil
    }
    return fixture
  }

  /// Runs render wakes until the pane's page hides exactly `units`, then settles; fails the test
  /// as a premise and answers `false` when it never does.
  private func awaitHidden(
    _ fixture: Fixture, _ units: [String], _ step: String, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    let read = fixture.read { $0.hidden == units && $0.slots == 1 }
    guard read.reading?.hidden == units, read.reading?.slots == 1 else {
      XCTFail(
        "premise: \(step), the page must hide exactly \(units) behind one slot; the reading is"
          + " \(read.summary)", file: file, line: line)
      return false
    }
    fixture.settle()
    return true
  }

  /// One reading of window `win`'s registry, the pane's own when `nil`, with no render wake: its
  /// ranges, `nil` when it answers none, and a description of the reading or of why there is none.
  private func registry(_ fixture: Fixture, _ win: Int64? = nil) -> (
    ranges: [[String]]?, described: String
  ) {
    guard let web = fixture.container.previewWebViews[win ?? fixture.win] else {
      return (nil, "(no web view)")
    }
    switch runInPage(Self.registryScript, in: web) {
    case .success(let raw):
      guard let ranges = try? JSONDecoder().decode([[String]].self, from: Data(raw.utf8)) else {
        return (nil, "(the registry read \(raw))")
      }
      return (ranges, ranges.description)
    case .failure(let error):
      return (nil, "(\(error))")
    }
  }

  /// Runs render wakes until window `win`'s registry, the pane's own when `nil`, reads `want` or
  /// `PreviewViewFixture.pageTimeout` passes, then settles and answers the registry after the
  /// settle, described.
  private func settledRegistry(_ fixture: Fixture, _ win: Int64? = nil, want: [[String]])
    -> String
  {
    _ = fixture.base.live.waitFor(timeout: PreviewViewFixture.pageTimeout) {
      fixture.container.onRenderWake()
      return registry(fixture, win).ranges == want
    }
    fixture.settle()
    return registry(fixture, win).described
  }

  /// A highlight group's background as the page computes a run's, `rgb(r, g, b)`, read from
  /// Neovim through a typed `writefile`; `nil`, with the test failed as a premise, when it never
  /// lands or is no `#rrggbb`. It types a command line, so it runs before the search.
  private func background(of group: String, _ fixture: Fixture) -> String? {
    let path = (fixture.probePath as NSString).deletingLastPathComponent + "/\(group).txt"
    try? FileManager.default.removeItem(atPath: path)
    fixture.base.typeEx(
      "call writefile([synIDattr(synIDtrans(hlID('\(group)')), 'bg#')], '\(path)')")
    var hex = ""
    _ = fixture.base.wake(until: {
      hex =
        (try? String(contentsOfFile: path, encoding: .utf8))?
        .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      return !hex.isEmpty
    })
    let digits = hex.dropFirst()
    guard hex.hasPrefix("#"), digits.count == 6, let value = Int(digits, radix: 16) else {
      XCTFail("premise: Neovim must write `\(group)`'s background as #rrggbb; it wrote \(hex)")
      return nil
    }
    return "rgb(\(value >> 16), \((value >> 8) & 0xff), \(value & 0xff))"
  }

  /// Each slot row's `data-row` and its runs as `[column, text, background]`, read with no wake;
  /// `nil` when the page answers no such list.
  private func runs(_ fixture: Fixture) -> [(row: String, runs: [[String]])]? {
    guard let raw = fixture.evaluateInPage(Self.runsScript),
      let rows = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [[Any]]
    else { return nil }
    var read: [(row: String, runs: [[String]])] = []
    for entry in rows {
      guard entry.count == 2, let row = entry[0] as? String, let runs = entry[1] as? [[String]]
      else { return nil }
      read.append((row, runs))
    }
    return read
  }

  // MARK: - ES1

  /// ES1. After the search, the registry holds the matches of 5-6 and 7-8, each reading `alpha`,
  /// and the slot's first row draws the unit's second match, at column 14, in `Search`'s
  /// background.
  func testASearchPaintsTheMatchesOutsideTheRangeAndTheRowsDrawTheOneInside() {
    var search: String?
    guard let fixture = searched(before: { search = background(of: "Search", $0) }) else {
      return
    }
    defer { fixture.shutdown() }
    guard let search else { return }

    let painted = settledRegistry(fixture, want: paintedOn34)
    XCTAssertEqual(
      painted, paintedOn34.description,
      "with 3-4 active, the registry must hold a range in 5-6 and one in 7-8, each reading"
        + " alpha, and none in 3-4, whose matches the rows draw; left is the registry after a"
        + " settle as [unit, text], [] for none")

    let rows = runs(fixture)
    let atFourteen = rows?.first { $0.row == "0" }?.runs.filter { $0.first == "14" } ?? []
    XCTAssertTrue(
      atFourteen.contains { $0.count == 3 && $0[2] == search },
      "the slot's row 0, line 3, must draw a run from column 14, the unit's second alpha, in"
        + " `Search`'s background \(search); its runs from column 14 are \(atFourteen), of the"
        + " rows \(String(describing: rows)), each run as [column, text, background]")
  }

  // MARK: - ES2

  /// ES2. `n` twice moves the cursor into 5-6: the registry then holds 3-4's two matches and
  /// 7-8's, and none of 5-6's.
  func testNIntoAnotherUnitPaintsTheUnitLeftAndNotTheUnitEntered() {
    guard let fixture = searched() else { return }
    defer { fixture.shutdown() }
    guard settledRegistry(fixture, want: paintedOn34) == paintedOn34.description else {
      XCTFail("premise: with 3-4 active the registry must read \(paintedOn34)")
      return
    }

    fixture.type("nn")
    guard awaitHidden(fixture, ["5-6"], "after n twice") else { return }
    let painted = settledRegistry(fixture, want: paintedOn56)
    XCTAssertEqual(
      painted, paintedOn56.description,
      "with 5-6 active, the registry must hold 3-4's two alphas and 7-8's, and none of 5-6's;"
        + " left is the registry after a settle as [unit, text], [] for none")
  }

  // MARK: - ES3

  /// ES3. `:nohlsearch` after the search clears the registry.
  func testNohlsearchClearsTheRegistry() {
    guard let fixture = searched() else { return }
    defer { fixture.shutdown() }
    guard settledRegistry(fixture, want: paintedOn34) == paintedOn34.description else {
      XCTFail("premise: with 3-4 active the registry must read \(paintedOn34)")
      return
    }

    fixture.base.typeEx("nohlsearch")
    let painted = settledRegistry(fixture, want: [])
    XCTAssertEqual(
      painted, "[]",
      "after :nohlsearch the registry must hold no range; left is the registry after a settle"
        + " as [unit, text]")
  }

  // MARK: - ES4

  /// ES4. With 5-6 active after the search, a page that becomes a preview's paints no range, and
  /// once the pane shows its preview it holds neither the match string nor the view asks it
  /// recorded for the page; one that comes back in place paints 3-4's and 7-8's matches again.
  func testAPageThatBecomesAPreviewsPaintsNoneAndOneThatComesBackPaintsAgain() {
    guard let fixture = searched() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    fixture.type("nn")
    guard awaitHidden(fixture, ["5-6"], "after n twice") else { return }
    let before = settledRegistry(fixture, want: paintedOn56)
    XCTAssertEqual(
      before, paintedOn56.description,
      "with 5-6 active, the registry must hold 3-4's two alphas and 7-8's before the pane shows"
        + " its preview; left is the registry after a settle as [unit, text], [] for none")

    let scratch = handle.open_preview()
    guard scratch > 0, fixture.waitForPage() else {
      XCTFail("premise: open_preview() must show the pane's preview; it answered \(scratch)")
      return
    }
    let preview = settledRegistry(fixture, want: [])
    XCTAssertEqual(
      preview, "[]",
      "once the pane shows its preview, its page must paint no range; left is the registry"
        + " after a settle as [unit, text]")
    XCTAssertNil(
      fixture.container.pagePaints[fixture.win],
      "once the pane shows its preview, the container must hold no match string for window"
        + " \(fixture.win)'s page; it holds"
        + " \(String(describing: fixture.container.pagePaints[fixture.win]))")
    XCTAssertNil(
      fixture.container.pageViews[fixture.win],
      "once the pane shows its preview, the container must hold no view asks for window"
        + " \(fixture.win)'s page; it holds"
        + " \(String(describing: fixture.container.pageViews[fixture.win]))")

    let source = handle.edit_source()
    guard source > 0, fixture.waitForPage(),
      awaitHidden(fixture, ["5-6"], "back in place after edit_source()")
    else {
      XCTFail("premise: edit_source() must bring the pane back in place; it answered \(source)")
      return
    }
    let back = settledRegistry(fixture, want: paintedOn56)
    XCTAssertEqual(
      back, paintedOn56.description,
      "back in place with 5-6 active, the page must paint 3-4's two alphas and 7-8's again;"
        + " left is the registry after a settle as [unit, text], [] for none")
  }

  // MARK: - ES5

  /// ES5. After the search, a preview of the source beside the pane paints no range, while the
  /// pane's page paints its matches.
  func testAPreviewBesideThePanePaintsNone() {
    guard let fixture = searched() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let probePath = fixture.probePath
    guard settledRegistry(fixture, want: paintedOn34) == paintedOn34.description else {
      XCTFail("premise: with 3-4 active the registry must read \(paintedOn34)")
      return
    }

    let previewed = handle.preview_in_other(0)
    var other: Int64 = 0
    let shown = fixture.base.wake(until: {
      other = 0
      // `previews()` yields borrowed refs valid only in the loop body, so copy the scalar out.
      for row in handle.previews()
      where row.win() != fixture.win && row.source_path().toString() == probePath {
        other = row.win()
      }
      return other != 0
    })
    guard previewed > 0, shown,
      waitForLoadedPage(
        of: other, in: fixture.container, live: fixture.base.live, file: #filePath, line: #line)
    else {
      XCTFail(
        "premise: preview_in_other(0) must preview probe.md beside window \(fixture.win); it"
          + " answered \(previewed), the preview's window being \(other)")
      return
    }
    let beside = settledRegistry(fixture, other, want: [])
    let pane = settledRegistry(fixture, want: paintedOn34)
    XCTAssertEqual(
      [beside, pane], ["[]", paintedOn34.description],
      "the preview beside the pane, window \(other), must paint no range while the pane's page"
        + " paints 5-6's and 7-8's alphas; left is each registry after a settle as [unit, text]")
  }
}
