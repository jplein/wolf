// Checks the toolbar pane mode control's reading of the pane, its click rule and its segments.

import XCTest

@testable import WolfKeyMap

/// `PaneModeToolbarSeam` over every combination of what the control reads
/// (`specs/window-toolbar.md`).
final class PaneModeToolbarSeamTests: XCTestCase {
  private typealias Seam = PaneModeToolbarSeam

  /// A generation the snapshot holds through a whole reading.
  private static let settled: UInt64 = 7

  /// Every combination of the reads, a bit each.
  private static let allReads: [Seam.Reads] = (0..<(1 << 7)).map { bits in
    let bit = { (index: Int) in bits & (1 << index) != 0 }
    return Seam.Reads(
      hasPane: bit(0), drawer: bit(1), terminal: bit(2), preview: bit(3), editsInPlace: bit(4),
      currentIsPanes: bit(5), markdown: bit(6))
  }

  /// The reads of an edit pane whose window is Neovim's current buffer.
  private static func editPane(inPlace: Bool, markdown: Bool) -> Seam.Reads {
    Seam.Reads(
      hasPane: true, drawer: false, terminal: false, preview: false, editsInPlace: inPlace,
      currentIsPanes: true, markdown: markdown)
  }

  /// `reads` with no pane, the drawer's or a terminal's turned on by `kind`.
  private static func turning(_ kind: String, on reads: Seam.Reads) -> Seam.Reads {
    var out = reads
    switch kind {
    case "no pane": out.hasPane = false
    case "the drawer": out.drawer = true
    default: out.terminal = true
    }
    return out
  }

  // MARK: - reading(_:since:now:): what the control shows of the pane

  /// PS1. The kinds of pane a person meets: a Markdown file selects its pane's kind, and a
  /// terminal, the drawer, another file and a tab with no pane disable the control.
  func testEachKindOfPaneSelectsItsSegmentOrDisablesTheControl() {
    var preview = Self.editPane(inPlace: false, markdown: false)
    preview.preview = true
    preview.currentIsPanes = false
    let rows: [(pane: String, reads: Seam.Reads, reading: Seam.Reading)] = [
      ("a plain pane on Markdown", Self.editPane(inPlace: false, markdown: true), .mode(.edit)),
      (
        "a pane in place on Markdown", Self.editPane(inPlace: true, markdown: true),
        .mode(.editInPlace)
      ),
      ("a preview", preview, .mode(.preview)),
      ("a plain pane on another file", Self.editPane(inPlace: false, markdown: false), .mode(nil)),
      (
        "a pane in place on another file", Self.editPane(inPlace: true, markdown: false),
        .mode(nil)
      ),
      (
        "a terminal pane",
        Self.turning("a terminal", on: Self.editPane(inPlace: false, markdown: false)),
        .mode(nil)
      ),
      (
        "the drawer",
        Self.turning("the drawer", on: Self.editPane(inPlace: false, markdown: false)),
        .mode(nil)
      ),
      (
        "a tab with no pane",
        Self.turning("no pane", on: Self.editPane(inPlace: false, markdown: false)),
        .mode(nil)
      ),
    ]
    for row in rows {
      XCTAssertEqual(
        Seam.reading(row.reads, since: Self.settled, now: Self.settled), row.reading,
        "over \(row.pane) the control must read \(row.reading)")
    }
  }

  /// PS2. With no pane, the drawer or a terminal the control is disabled whatever else it reads.
  func testNoPaneTheDrawerAndATerminalDisableTheControlOverEveryRead() {
    for kind in ["no pane", "the drawer", "a terminal"] {
      for reads in Self.allReads {
        XCTAssertEqual(
          Seam.reading(Self.turning(kind, on: reads), since: Self.settled, now: Self.settled),
          .mode(nil), "\(kind) must disable the control, whatever else it reads: \(reads)")
      }
    }
  }

  /// PS3. Over a pane, a window that shows a preview selects Preview, whatever Neovim's current
  /// buffer and the pane's mode read, since the preview read and the layout come from one sync.
  func testAPreviewWindowSelectsPreviewOverEveryRead() {
    for var reads in Self.allReads where reads.hasPane && !reads.drawer && !reads.terminal {
      reads.preview = true
      XCTAssertEqual(
        Seam.reading(reads, since: Self.settled, now: Self.settled), .mode(.preview),
        "a preview window must select Preview whatever else it reads: \(reads)")
    }
  }

  /// PS4. An edit pane whose window Neovim's current buffer is not holds the control, whatever
  /// its Markdown and its mode read, since that buffer's `filetype` is another window's.
  func testAnEditPaneHoldsWhileNeovimsCurrentBufferIsAnotherWindows() {
    for inPlace in [false, true] {
      for markdown in [false, true] {
        var reads = Self.editPane(inPlace: inPlace, markdown: markdown)
        reads.currentIsPanes = false
        XCTAssertEqual(
          Seam.reading(reads, since: Self.settled, now: Self.settled), .hold,
          "an edit pane in place \(inPlace) on Markdown \(markdown) whose window Neovim's"
            + " current buffer is not must hold the control: a mode here is read from another"
            + " window's buffer")
      }
    }
  }

  /// PS5. A snapshot that moved while the control read the pane holds it, over every read.
  func testAMovedGenerationHoldsTheControlOverEveryRead() {
    for reads in Self.allReads {
      XCTAssertEqual(
        Seam.reading(reads, since: Self.settled, now: Self.settled + 1), .hold,
        "a generation that moved from \(Self.settled) must hold the control, since the layout"
          + " then lags the snapshot: \(reads)")
    }
  }

  // MARK: - switchTarget(clicked:shown:): the click rule

  /// PS6. A click switches to the clicked segment's mode, but for the selected segment, an index
  /// out of range and a control that shows no mode, which switch nothing.
  func testAClickSwitchesToAnotherSegmentsModeOnly() {
    for shown in [nil] + Seam.modes.map(Optional.some) {
      for segment in -1...Seam.modes.count {
        let clicked = Seam.mode(atSegment: segment)
        let expected = shown != nil && clicked != shown ? clicked : nil
        XCTAssertEqual(
          Seam.switchTarget(clicked: segment, shown: shown), expected,
          "a click on segment \(segment) while the control shows"
            + " \(String(describing: shown)) must switch to \(String(describing: expected))")
      }
    }
  }

  // MARK: - Segments, titles, icons and identifier

  /// PS7. The segments run Edit, Edit in Place, Preview, and map back, with no mode out of range.
  func testSegmentsMapToModesInToolbarOrder() {
    XCTAssertEqual(
      Seam.modes, [.edit, .editInPlace, .preview], "the segments' order, left to right")
    for (index, mode) in Seam.modes.enumerated() {
      XCTAssertEqual(Seam.segment(of: mode), index, "\(mode)'s segment")
      XCTAssertEqual(Seam.mode(atSegment: index), mode, "segment \(index)'s mode")
    }
    XCTAssertNil(Seam.mode(atSegment: -1), "segment -1, nothing selected, is no mode")
    XCTAssertNil(Seam.mode(atSegment: Seam.modes.count), "a segment past the last is no mode")
  }

  /// PS8. The titles are the command registry's, the icons' names those of
  /// `resources/icons/toolbar/`, and the identifier no other toolbar item's.
  func testTitlesIconNamesAndIdentifier() {
    XCTAssertEqual(Seam.title(for: .edit), "Edit")
    XCTAssertEqual(Seam.title(for: .editInPlace), "Edit in Place")
    XCTAssertEqual(Seam.title(for: .preview), "Preview")
    let names = Seam.modes.flatMap { mode in
      [false, true].map { Seam.iconName(for: mode, dark: $0) }
    }
    XCTAssertEqual(
      names,
      [
        "pane-mode-edit-light", "pane-mode-edit-dark", "pane-mode-edit-in-place-light",
        "pane-mode-edit-in-place-dark", "pane-mode-preview-light", "pane-mode-preview-dark",
      ], "each mode's light and dark file")
    XCTAssertEqual(Seam.identifier, "com.wolf.editor.toolbar.paneMode")
    XCTAssertFalse(
      [HistorySeam.backIdentifier, HistorySeam.forwardIdentifier, SidebarToolbarSeam.identifier]
        .contains(Seam.identifier), "the control must be addressable apart from the other items")
  }
}
