// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

/// Every Swift mirror of a discriminant module of `crates/wolf-ffi/src/discriminants.rs`, checked
/// against the module the linked Rust reports, name for name and value for value; the safe answer
/// each decoder gives a value no case of its mirror holds; and how such a value is reported.
///
/// A red in the mirror check names the module and the names or values on each side, so it says
/// which side moved: a name on the Rust side only is a constant with no case, one on the Swift
/// side only a case with no constant or a mirror naming no module.
final class BridgeDiscriminantTests: XCTestCase {

  /// One mirror: the module it names, then each case's name and raw value.
  private typealias Mirror = (table: String, cases: [(name: String, value: UInt32)])

  /// `T`'s module, and each of its cases by name and raw value.
  private static func mirror<T: BridgeDiscriminant>(_: T.Type) -> Mirror {
    (
      table: T.bridgeTable,
      cases: T.allCases.map { (name: String(describing: $0), value: UInt32($0.rawValue)) }
    )
  }

  /// Every mirror, one per module. `CommandKind` holds its values in `ffi`, which `AppMenu`'s
  /// tags read, rather than as raw values.
  private static let mirrors: [Mirror] = [
    mirror(KeyKind.self),
    mirror(GlyphStyleResolver.Flag.self),
    mirror(GridRowPaint.PackedColor.self),
    mirror(CursorShape.self),
    mirror(AppearanceMode.self),
    mirror(IntentKind.self),
    (
      table: "command_kind",
      cases: CommandKind.allCases.map { (name: String(describing: $0), value: UInt32($0.ffi)) }
    ),
    mirror(PaletteSeam.PaletteRowKind.self),
    mirror(Orientation.self),
    mirror(FocusDir.self),
    mirror(MouseButton.self),
    mirror(MouseAction.self),
    mirror(WindowStateCodec.PaneKind.self),
    mirror(WindowStateCodec.PaneRef.self),
    mirror(WindowStateCodec.SidebarMode.self),
    mirror(WindowStateCodec.Tristate.self),
    mirror(ScrollDir.self),
    mirror(NvimLiveness.self),
    mirror(CloseTabAnswer.self),
    mirror(UnsavedAnswer.self),
    mirror(TerminalTarget.self),
    mirror(TerminalMouseKind.self),
    mirror(TerminalMods.self),
    mirror(TerminalCursorShape.self),
    mirror(TerminalCellStyle.Underline.self),
    mirror(TerminalCellStyle.Width.self),
    mirror(TerminalCellStyle.Flag.self),
    mirror(FileOpenSeam.OpenKind.self),
    mirror(FileOpenSeam.WindowCommandKind.self),
    mirror(RestorePhase.self),
    mirror(PreviewLinkSeam.LinkKind.self),
    mirror(PaneEdge.self),
  ]

  // MARK: - every module has one mirror, name for name and value for value

  func testEveryModuleHasOneMirror() {
    let rust = rustDiscriminantTables()
    XCTAssertFalse(
      rust.isEmpty,
      "the linked Rust reports no discriminant module: wolf_ffi_discriminant_tables reads an"
        + " empty registry, or its guard caught a panic")
    let swift = Self.mirrors.map(\.table)
    let twice = Dictionary(grouping: swift, by: { $0 }).filter { $0.value.count > 1 }.keys
    XCTAssertEqual(
      twice.sorted(), [],
      "these modules have more than one Swift mirror, so a mirror names another's module")
    let onlyRust = Set(rust).subtracting(swift).sorted()
    let onlySwift = Set(swift).subtracting(rust).sorted()
    XCTAssertTrue(
      onlyRust.isEmpty && onlySwift.isEmpty,
      "modules with no Swift mirror: \(onlyRust); Swift mirrors naming no module: \(onlySwift)."
        + " A name on the Rust side only is a module added without its mirror; one on the Swift"
        + " side only is a mirror whose bridgeTable names no module")
  }

  func testEachMirrorNamesItsModulesConstants() {
    for mirror in Self.mirrors {
      let rust = rustDiscriminantNames(mirror.table)
      let swift = mirror.cases.map { bridgeConstantName($0.name) }
      let onlyRust = Set(rust).subtracting(swift).sorted()
      let onlySwift = Set(swift).subtracting(rust).sorted()
      XCTAssertTrue(
        onlyRust.isEmpty && onlySwift.isEmpty,
        "mod \(mirror.table): constants with no Swift case: \(onlyRust); Swift cases, as"
          + " constant names, with no constant: \(onlySwift). The Rust side only is a constant"
          + " added without its case; the Swift side only is a case added without its constant,"
          + " and every case there with no constant on the Rust side means no module is named"
          + " \(mirror.table)")
    }
  }

  func testEachCaseHasItsConstantsValue() {
    for mirror in Self.mirrors {
      for mirrorCase in mirror.cases {
        let constant = bridgeConstantName(mirrorCase.name)
        let rust = wolf_ffi_discriminant(mirror.table, constant)
        XCTAssertEqual(
          rust, mirrorCase.value,
          "\(mirror.table)::\(constant) is \(rust) in Rust, and its Swift case"
            + " .\(mirrorCase.name) is \(mirrorCase.value): one side's value moved, so the"
            + " bridge decodes the value to another case. \(UInt32.max) in Rust means it has no"
            + " constant by that name")
      }
    }
  }

  // MARK: - a value no case holds decodes to the decoder's safe answer

  /// The values each decoder is given: the first past `table`'s constants, as a constant
  /// appended in Rust ahead of its Swift case would send, and `UInt8.max`. Fails when either is
  /// a case of `T`, which would make the decoder's answer that case's rather than its safe one.
  private func unknowns<T: BridgeDiscriminant>(_ table: String, _: T.Type) -> [UInt8]
  where T.RawValue == UInt8 {
    let values = [firstUnknownDiscriminant(table), UInt8.max]
    for value in values {
      XCTAssertNil(
        T(rawValue: value),
        "\(value) is a case of the \(table) mirror, so it cannot probe the decoder's safe"
          + " answer: \(rustDiscriminantNames(table).count) constants means the linked Rust"
          + " reports fewer than the mirror has cases")
    }
    return values
  }

  /// D1.
  func testAnUnknownCloseTabAnswerIsARefusal() {
    for raw in unknowns("close_tab_answer", CloseTabAnswer.self) {
      XCTAssertEqual(
        CloseTabAnswer(ffi: raw), .refused,
        "close_tab_answer \(raw), which no case holds, must decode to .refused, which keeps the"
          + " tab: .noAnswer closes it unchecked over unsaved edits, .closing or .waiting answer"
          + " for a check Neovim never made")
    }
  }

  /// D2.
  func testAnUnknownUnsavedAnswerIsUnsaved() {
    for raw in unknowns("unsaved_answer", UnsavedAnswer.self) {
      XCTAssertEqual(
        UnsavedAnswer(ffi: raw), .unsaved,
        "unsaved_answer \(raw), which no case holds, must decode to .unsaved, which refuses"
          + " Close Window and Quit: .noAnswer or .clean closes over unsaved edits")
    }
  }

  /// D3.
  func testAnUnknownLivenessIsAlive() {
    for raw in unknowns("liveness", NvimLiveness.self) {
      XCTAssertEqual(
        NvimLiveness(ffi: raw), .alive,
        "liveness \(raw), which no case holds, must decode to .alive, so the tab's Neovim is"
          + " still asked before a close: .dead or .notResponding closes unchecked, and .dead"
          + " may restart a live Neovim")
    }
  }

  /// D4.
  func testAnUnknownAppearanceIsAuto() {
    for raw in unknowns("appearance", AppearanceMode.self) {
      XCTAssertEqual(
        AppearanceMode(ffi: raw), .auto,
        "appearance \(raw), which no case holds, must decode to .auto, which follows the"
          + " system: .dark or .light forces an appearance the user never set")
    }
  }

  /// D6.
  func testAnUnknownPaletteRowKindIsNil() {
    for raw in unknowns("palette_row_kind", PaletteSeam.PaletteRowKind.self) {
      XCTAssertNil(
        PaletteSeam.PaletteRowKind(ffi: raw),
        "palette_row_kind \(raw), which no case holds, must decode to nil, so the row is"
          + " skipped: a case runs that row kind's action for a row of another kind")
    }
  }

  /// D7.
  func testAnUnknownIntentKindIsNil() {
    for raw in unknowns("intent_kind", IntentKind.self) {
      XCTAssertNil(
        IntentKind(ffi: raw),
        "intent_kind \(raw), which no case holds, must decode to nil, so the intent is skipped:"
          + " a case applies a split, a focus move or a drawer core never asked for")
    }
  }

  /// D8.
  func testAnUnknownOrientationIsNil() {
    for raw in unknowns("orientation", Orientation.self) {
      XCTAssertNil(
        Orientation(ffi: raw),
        "orientation \(raw), which no case holds, must decode to nil, so the split is skipped:"
          + " a case splits the pane along an axis core never gave")
    }
  }

  /// D9.
  func testAnUnknownFocusDirIsNil() {
    for raw in unknowns("focus_dir", FocusDir.self) {
      XCTAssertNil(
        FocusDir(ffi: raw),
        "focus_dir \(raw), which no case holds, must decode to nil, so the focus move is"
          + " skipped: a case moves focus in a direction core never gave")
    }
  }

  /// D10.
  func testAnUnknownCursorShapeIsABlock() {
    for raw in unknowns("cursor_shape", CursorShape.self) {
      XCTAssertEqual(
        CursorShape(ffi: raw), .block,
        "cursor_shape \(raw), which no case holds, must paint a block: another shape means the"
          + " decoder took a case's shape for a value it does not know")
    }
  }

  /// D11.
  func testAnUnknownTerminalCursorStyleIsABlock() {
    for raw in unknowns("terminal_cursor_style", TerminalCursorShape.self) {
      XCTAssertEqual(
        TerminalCursorShape(ffi: raw), .block,
        "terminal_cursor_style \(raw), which no case holds, must decode to .block: another"
          + " shape means the decoder took a case's shape for a value it does not know")
      XCTAssertEqual(
        TerminalCellStyle.cursorShape(style: raw, focused: true), .block,
        "a focused pane must paint terminal_cursor_style \(raw), which no case holds, as a"
          + " block: another shape means cursorShape decodes the style apart from its decoder")
    }
  }

  /// A red-on-green cell's paint with `underline` and `width`, and nothing else set.
  private func paint(underline: UInt8, width: UInt8) -> TerminalCellPaint {
    TerminalCellStyle.resolve(
      fg: FfiColor(rgb: 0x00FF_0000, set: true), bg: FfiColor(rgb: 0x0000_FF00, set: true),
      flags: 0, underline: underline, width: width, selected: false,
      defaultFg: FfiColor(rgb: 0x00DD_DDDD, set: true),
      defaultBg: FfiColor(rgb: 0x0011_1111, set: true))
  }

  /// D12.
  func testAnUnknownUnderlineDrawsNone() {
    let narrow = TerminalCellStyle.Width.narrow.rawValue
    for raw in unknowns("terminal_underline", TerminalCellStyle.Underline.self) {
      XCTAssertEqual(
        TerminalCellStyle.Underline(ffi: raw), TerminalCellStyle.Underline.none,
        "terminal_underline \(raw), which no case holds, must decode to .none: another case"
          + " strokes an underline the program never set")
      XCTAssertNil(
        paint(underline: raw, width: narrow).style.underline,
        "a cell with terminal_underline \(raw), which no case holds, must stroke no underline:"
          + " a stroke means resolve decodes the underline apart from its decoder")
    }
  }

  /// D13.
  func testAnUnknownWidthIsNarrow() {
    let none = TerminalCellStyle.Underline.none.rawValue
    for raw in unknowns("terminal_cell_width", TerminalCellStyle.Width.self) {
      XCTAssertEqual(
        TerminalCellStyle.Width(ffi: raw), .narrow,
        "terminal_cell_width \(raw), which no case holds, must decode to .narrow: .wide"
          + " covers the next cell, and a spacer hides the cell's glyph")
      XCTAssertEqual(
        TerminalCellStyle.cursorSpan(width: raw), 1,
        "a cursor over terminal_cell_width \(raw), which no case holds, must cover one cell: 2"
          + " means it decoded as .wide")
      XCTAssertTrue(
        paint(underline: none, width: raw).drawsGlyph,
        "a cell with terminal_cell_width \(raw), which no case holds, must draw its glyph: no"
          + " glyph means it decoded as a spacer")
    }
  }

  /// D14.
  func testAnUnknownOpenKindIsAnActivate() {
    for raw in unknowns("open_kind", FileOpenSeam.OpenKind.self) {
      XCTAssertEqual(
        FileOpenSeam.OpenKind(ffi: raw), .activate,
        "open_kind \(raw), which no case holds, must decode to .activate, which opens nothing:"
          + " .file or .directory opens the request's path as a kind it never named")
    }
  }

  /// M2.
  func testAnUnknownWindowCommandIsNil() {
    for raw in unknowns("window_command", FileOpenSeam.WindowCommandKind.self) {
      XCTAssertNil(
        FileOpenSeam.WindowCommandKind(ffi: raw),
        "window_command \(raw), which no case holds, must decode to nil, so the item is dropped"
          + " and its command answered: a case opens, closes or focuses what wolf never asked for")
    }
  }

  /// D16.
  func testAnUnknownPaneKindIsAnEditor() {
    for raw in unknowns("pane_kind", WindowStateCodec.PaneKind.self) {
      XCTAssertEqual(
        WindowStateCodec.PaneKind(ffi: raw), .edit,
        "pane_kind \(raw), which no case holds, must decode to .edit: .preview or .terminal"
          + " restores the saved pane as a kind it never was")
    }
  }

  /// D17.
  func testAnUnknownPaneRefIsNone() {
    for raw in unknowns("pane_ref", WindowStateCodec.PaneRef.self) {
      XCTAssertEqual(
        WindowStateCodec.PaneRef(ffi: raw), WindowStateCodec.PaneRef.none,
        "pane_ref \(raw), which no case holds, must decode to .none, so nothing is focused or"
          + " zoomed on restore: .pane or .drawer focuses or zooms what the tab never saved")
    }
  }

  /// D18.
  func testAnUnknownSidebarModeIsUnset() {
    for raw in unknowns("sidebar_mode", WindowStateCodec.SidebarMode.self) {
      XCTAssertEqual(
        WindowStateCodec.SidebarMode(ffi: raw), .unset,
        "sidebar_mode \(raw), which no case holds, must decode to .unset: .tree or .search"
          + " restores a sidebar mode the tab never saved")
    }
  }

  /// D19.
  func testAnUnknownTristateIsUnset() {
    for raw in unknowns("tristate", WindowStateCodec.Tristate.self) {
      XCTAssertEqual(
        WindowStateCodec.Tristate(ffi: raw), .unset,
        "tristate \(raw), which no case holds, must decode to .unset: .on or .off restores a"
          + " search toggle the tab never saved")
    }
  }

  /// D20.
  func testAnUnknownRestorePhaseIsAFailure() {
    for raw in unknowns("restore_phase", RestorePhase.self) {
      XCTAssertEqual(
        RestorePhase(ffi: raw), .failed,
        "restore_phase \(raw), which no case holds, must decode to .failed, which keeps the saved"
          + " tab persisting: .restored or .none lets the view's layout overwrite it")
    }
  }

  /// D21.
  func testAnUnknownPaneEdgeIsNil() {
    for raw in unknowns("pane_edge", PaneEdge.self) {
      XCTAssertNil(
        PaneEdge(ffi: raw),
        "pane_edge \(raw), which no case holds, must decode to nil, so the drag has no target"
          + " there: a case moves the dragged pane to an edge core never gave")
    }
  }

  // MARK: - a value no case holds is reported

  /// Runs `body` with every report `UnknownDiscriminant` makes collected, and returns them.
  private func reports(_ body: () -> Void) -> [String] {
    var collected: [String] = []
    let saved = UnknownDiscriminant.sink
    UnknownDiscriminant.sink = { collected.append($0) }
    defer { UnknownDiscriminant.sink = saved }
    body()
    return collected
  }

  /// The line a report of `value` for `table` logs.
  private func reportLine(_ table: String, _ value: UInt64) -> String {
    "no case of the \(table) mirror holds \(value); decoded as its safe answer"
  }

  /// L1.
  func testOnceLogsEachDistinctLineOnce() {
    var logged: [String] = []
    let log = UnknownDiscriminant.once { logged.append($0) }
    for line in ["a", "a", "b"] {
      log(line)
    }
    XCTAssertEqual(
      logged, ["a", "b"],
      "a, a, b must log a, b: a twice means a repeated line is logged again, so a value decoded"
        + " per cell floods the log on every paint; fewer means a distinct line is dropped")
  }

  /// L2.
  func testAnUnknownMirrorValueIsReported() {
    let raw = firstUnknownDiscriminant("close_tab_answer")
    let got = reports { _ = CloseTabAnswer(ffi: raw) }
    XCTAssertEqual(
      got, [reportLine("close_tab_answer", UInt64(raw))],
      "decoding close_tab_answer \(raw), which no case holds, must report it once: none means"
        + " an unknown value decodes to its safe answer unlogged, so a mirror out of step with"
        + " Rust goes unseen")
  }

  /// L3.
  func testAnUnknownCommandKindIsReported() {
    let end = wolf_ffi_command_kind_end()
    let got = reports { _ = CommandKind(ffi: end) }
    XCTAssertEqual(
      got, [reportLine("command_kind", UInt64(end))],
      "decoding command_kind \(end), the end of its values, must report it once: none means"
        + " CommandKind's decoder drops an unknown command unlogged, or decodes the value to a"
        + " case")
  }

  /// L5.
  func testARetiredCommandKindIsReported() {
    let retired = (0..<wolf_ffi_command_kind_end()).filter { wolf_ffi_command_kind_retired($0) }
    XCTAssertFalse(
      retired.isEmpty,
      "the FFI records no retired command_kind below the end of the values, so this test checks"
        + " nothing")
    for kind in retired {
      let got = reports { _ = CommandKind(ffi: kind) }
      XCTAssertEqual(
        got, [reportLine("command_kind", UInt64(kind))],
        "decoding retired command_kind \(kind) must report it once, as any value no case holds:"
          + " none means the decoder drops it unlogged or decodes it to a case")
    }
  }

  /// L4.
  func testAKnownValueIsNotReported() {
    let got = reports {
      _ = CloseTabAnswer(ffi: CloseTabAnswer.refused.rawValue)
      _ = CommandKind(ffi: 0)
    }
    XCTAssertEqual(
      got, [],
      "decoding a close_tab_answer and a command_kind that cases hold must report nothing: a"
        + " report means a known value is logged as unknown")
  }
}
