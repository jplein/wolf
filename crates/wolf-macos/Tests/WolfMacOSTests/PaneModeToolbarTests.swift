// Checks the toolbar's pane mode control over a live core: its place, clicks, icons and reads.

import AppKit
import XCTest

@testable import WolfKeyMap
@testable import WolfMacOS

/// A `MainWindowFixture` whose pane mode control draws the icon files the target stages, beside
/// `doc.md` and `notes.txt` in a scratch directory.
@MainActor
private final class PaneModeToolbarFixture {
  /// How long the pane gets to reach a kind, and a file to open.
  static let timeout: TimeInterval = 15

  /// The fixture the core, the container and the window come from.
  let base: MainWindowFixture
  /// The scratch directory, its Markdown file and its text file.
  let dir: String
  let doc: String
  let notes: String
  /// `PaneModeIcons.directory` as it was before this fixture set it.
  private let savedIcons: URL?

  var live: LiveCore { base.live }
  var window: MainWindow { base.window }
  var container: PaneContainerView { base.container }
  var handle: WolfCoreHandle { base.handle }

  /// Points `PaneModeIcons.directory` at the staged icons, writes the files and hosts the window;
  /// `nil`, with the test failed, when the icons, the files or the core are not there.
  init?(file: StaticString = #filePath, line: UInt = #line) {
    let key = "WOLF_TEST_TOOLBAR_ICONS_DIR"
    guard let tree = LiveCore.runfile(key) else {
      XCTFail(
        "\(key) resolves to no staged tree: the WolfMacOSTests target must stage"
          + " //resources/icons:toolbar_icons_tree", file: file, line: line)
      return nil
    }
    guard let dir = LiveCore.scratchDirectory(file: file, line: line) else { return nil }
    self.dir = dir
    doc = (dir as NSString).appendingPathComponent("doc.md")
    notes = (dir as NSString).appendingPathComponent("notes.txt")
    do {
      try "# Doc\n\nA paragraph.\n".write(toFile: doc, atomically: true, encoding: .utf8)
      try "plain\n".write(toFile: notes, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: the scratch files must be written: \(error)", file: file, line: line)
      return nil
    }
    savedIcons = PaneModeIcons.directory
    PaneModeIcons.directory = URL(fileURLWithPath: tree).appendingPathComponent("toolbar")
    guard let base = MainWindowFixture(file: file, line: line) else {
      PaneModeIcons.directory = savedIcons
      return nil
    }
    self.base = base
  }

  /// Shuts the core down and puts `PaneModeIcons.directory` back.
  func shutdown() {
    base.shutdown()
    PaneModeIcons.directory = savedIcons
  }

  /// The toolbar item that holds the pane mode control, or `nil` when the toolbar has none.
  var item: NSToolbarItem? {
    window.toolbar?.items.first { $0.itemIdentifier == MainWindow.paneModeItemIdentifier }
  }

  /// A render wake and the toolbar refresh `WolfWindowController.onRenderWake()` runs after it,
  /// from the generation read before the wake's sync.
  func wake() {
    let generation = handle.snapshot_generation()
    container.onRenderWake()
    window.refreshPaneModeToolbar(since: generation)
  }

  /// Opens `path` in the active pane, waking the container but never the toolbar, until
  /// Neovim's current file and the active pane's window both name it and a wake leaves the
  /// snapshot as it was; returns whether they did.
  func open(_ path: String) -> Bool {
    handle.open(path)
    return live.waitFor(timeout: Self.timeout) {
      let generation = handle.snapshot_generation()
      container.onRenderWake()
      return handle.current_file().toString() == path
        && handle.win_buffer(container.activeWin).abs_path().toString() == path
        && handle.snapshot_generation() == generation
    }
  }

  /// Types `:command` and Return into Neovim.
  func typeEx(_ command: String) {
    for scalar in (":" + command).unicodeScalars {
      handle.send_key(
        FfiKeyEvent(
          kind: KeyKind.char.rawValue, ch: scalar.value, fnum: 0, ctrl: false, shift: false,
          alt: false, meta: false))
    }
    handle.send_key(
      FfiKeyEvent(
        kind: KeyKind.enter.rawValue, ch: 0, fnum: 0, ctrl: false, shift: false, alt: false,
        meta: false))
  }

  /// The windows that show a preview, by core's `previews()`.
  var previewWins: Set<Int64> {
    var wins = Set<Int64>()
    for preview in handle.previews() {
      wins.insert(preview.win())
    }
    return wins
  }
}

/// The toolbar's pane mode control in a production `MainWindow` over a live core
/// (`specs/window-toolbar.md`): its place and names, its icons, its clicks, and its following
/// the pane by every other route.
///
/// `WolfWindowController` cannot be built offscreen, so a wake is `PaneModeToolbarFixture.wake()`,
/// the container's render wake and the toolbar refresh the controller runs after it. A click is
/// `selectedSegment` set to the clicked index followed by `sendAction`, which is what a
/// `.selectOne` click does; AppKit routes no mouse event to a window that is never shown.
/// Selection is read per segment with `isSelected(forSegment:)`.
@MainActor
final class PaneModeToolbarTests: XCTestCase {
  private typealias Mode = PaneModeToolbarSeam.Mode

  /// How long a click on the selected segment gets to show the refusal its command would bring.
  private static let refusalWait: TimeInterval = 2
  /// More rows than the palette's static commands, so every one is listed.
  private static let paletteRows = 1000

  /// What the control shows: whether it is enabled, and the segments selected.
  private struct Shown: Equatable, CustomStringConvertible {
    let enabled: Bool
    let selected: [Int]

    /// What the control shows for `mode`: its segment, or for `nil` disabled with none.
    init(_ mode: Mode?) {
      enabled = mode != nil
      selected = mode.map { [PaneModeToolbarSeam.segment(of: $0)] } ?? []
    }

    /// What `control` shows.
    @MainActor
    init(_ control: NSSegmentedControl) {
      enabled = control.isEnabled
      selected = (0..<control.segmentCount).filter { control.isSelected(forSegment: $0) }
    }

    var description: String { "\(enabled ? "enabled" : "disabled"), selected \(selected)" }
  }

  /// The control, or `nil` after failing the test as a premise failure when the toolbar lacks it.
  private func requireControl(
    _ fixture: PaneModeToolbarFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> NSSegmentedControl? {
    guard let control = fixture.item?.view as? NSSegmentedControl else {
      let ids = fixture.window.toolbar?.items.map(\.itemIdentifier.rawValue) ?? []
      XCTFail(
        "premise: the toolbar must hold an NSSegmentedControl under"
          + " \(MainWindow.paneModeItemIdentifier.rawValue), but its items are \(ids)",
        file: file, line: line)
      return nil
    }
    return control
  }

  /// Wakes until the control shows `mode`, and fails if it does not within the fixture's timeout
  /// or shows anything but one of `allowed` on its way; returns whether the step held.
  @discardableResult
  private func reach(
    _ mode: Mode?, allowing allowed: [Mode?], _ fixture: PaneModeToolbarFixture,
    _ control: NSSegmentedControl, step: String, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    var seen: [Shown] = []
    let want = Shown(mode)
    let reached = fixture.live.waitFor(timeout: PaneModeToolbarFixture.timeout) {
      fixture.wake()
      let now = Shown(control)
      if seen.last != now { seen.append(now) }
      return now == want
    }
    let strays = seen.filter { shown in !allowed.contains { Shown($0) == shown } }
    XCTAssertEqual(
      strays, [],
      "\(step): on its way to \(want) the control must show only \(allowed.map { Shown($0) }), but"
        + " it showed \(strays), a kind the pane was not in", file: file, line: line)
    XCTAssertTrue(
      reached,
      "\(step): the control must come to show \(want), but it shows \(Shown(control)) after"
        + " \(PaneModeToolbarFixture.timeout) s, with preview \(fixture.container.activePaneIsPreview),"
        + " in place \(fixture.container.activePaneEditsInPlace), Markdown"
        + " \(fixture.handle.is_markdown_active()) and current file"
        + " \(fixture.handle.current_file().toString())", file: file, line: line)
    return reached && strays.isEmpty
  }

  /// Clicks segment `segment` as a `.selectOne` click does; returns whether the action was sent.
  private func click(
    _ control: NSSegmentedControl, _ segment: Int, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    control.selectedSegment = segment
    let sent = control.sendAction(control.action, to: control.target)
    XCTAssertTrue(
      sent,
      "premise: clicking segment \(segment) must send the control's action, but it has action"
        + " \(String(describing: control.action)) and target \(String(describing: control.target))",
      file: file, line: line)
    return sent
  }

  /// Core's toast lines, each its chunks' text, joined with newlines, as `RefusalToastTests`
  /// reads them.
  private func toastText(_ fixture: PaneModeToolbarFixture) -> String {
    let lines = fixture.handle.toast().lines()
    return (0..<lines.len()).map { index in
      let chunks = lines[index].chunks()
      return (0..<chunks.len()).map { chunks[$0].text().toString() }.joined()
    }.joined(separator: "\n")
  }

  /// `image` drawn in `appearance` into a bitmap of twice its points, as TIFF data.
  private func render(_ image: NSImage, in appearance: NSAppearance.Name) -> Data? {
    let side = PaneModeIcons.side
    guard
      let look = NSAppearance(named: appearance),
      let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: Int(side) * 2, pixelsHigh: Int(side) * 2,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
    else { return nil }
    rep.size = NSSize(width: side, height: side)
    look.performAsCurrentDrawingAppearance {
      NSGraphicsContext.saveGraphicsState()
      NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
      image.draw(in: NSRect(x: 0, y: 0, width: side, height: side))
      NSGraphicsContext.restoreGraphicsState()
    }
    return rep.tiffRepresentation
  }

  /// PT1. The control is the toolbar's last item, the preview theme control ahead of it, in a
  /// toolbar that takes no customisation. Each segment's tooltip and its image's description are
  /// its command's registry title, the item's label names it, and the control, once enabled,
  /// refuses first responder, so a click leaves the keys where they were.
  func testTheControlEndsTheToolbarNamedByItsCommandsTitles() {
    guard let fixture = PaneModeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    let ids = fixture.window.toolbar?.items.map(\.itemIdentifier) ?? []
    XCTAssertEqual(
      Array(ids.suffix(2)),
      [MainWindow.previewThemeItemIdentifier, MainWindow.paneModeItemIdentifier],
      "the control must be the toolbar's last item, after the preview theme control, which"
        + " puts it at the trailing edge, but the toolbar runs \(ids.map(\.rawValue))")
    XCTAssertEqual(
      fixture.window.toolbar?.allowsUserCustomization, false,
      "the toolbar must take no customisation")
    guard let control = requireControl(fixture) else { return }
    XCTAssertEqual(
      fixture.item?.isNavigational, false,
      "the control's item must not be navigational, or AppKit places it beside Back and Forward")
    XCTAssertEqual(fixture.item?.label, MainWindow.paneModeLabel, "the item's label")
    XCTAssertEqual(fixture.item?.paletteLabel, MainWindow.paneModeLabel, "the item's palette label")
    XCTAssertEqual(
      control.segmentCount, PaneModeToolbarSeam.modes.count, "one segment per kind of pane")
    guard
      reach(.edit, allowing: [nil, .edit], fixture, control, step: "an empty tab's Untitled.md")
    else { return }
    XCTAssertFalse(
      control.acceptsFirstResponder,
      "the enabled control must refuse first responder, or a click on it takes the keys from the"
        + " pane; a disabled one refuses it whatever it is set to")

    var titles: [CommandKind: String] = [:]
    for row in fixture.handle.command_palette().ranked("", UInt(Self.paletteRows))
    where PaletteSeam.PaletteRowKind(ffi: row.row_kind()) == .staticCommand {
      if let kind = CommandKind(ffi: row.command_kind()) {
        titles[kind] = row.display().toString()
      }
    }
    let commands: [Mode: CommandKind] = [
      .edit: .edit, .editInPlace: .editInPlace, .preview: .preview,
    ]
    for (segment, mode) in PaneModeToolbarSeam.modes.enumerated()
    where segment < control.segmentCount {
      guard let title = commands[mode].flatMap({ titles[$0] }) else {
        XCTFail("premise: the palette must list \(mode)'s command, but it lists \(titles)")
        continue
      }
      XCTAssertEqual(
        control.toolTip(forSegment: segment), title,
        "segment \(segment)'s tooltip must be its command's registry title")
      XCTAssertEqual(
        control.image(forSegment: segment)?.accessibilityDescription, title,
        "segment \(segment)'s image must be described by its command's registry title; nil"
          + " also means the segment has no image, so the icon files did not load")
    }
  }

  /// PT3. Each segment's image draws its mode's light file in a light appearance and its dark
  /// file in a dark one, each as the staged file itself draws, with no new image between.
  func testEachSegmentDrawsItsLightFileInALightAppearanceAndItsDarkFileInADarkOne() {
    guard let fixture = PaneModeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let control = requireControl(fixture), let dir = PaneModeIcons.directory else { return }
    for (segment, mode) in PaneModeToolbarSeam.modes.enumerated()
    where segment < control.segmentCount {
      let file = { (dark: Bool) in
        NSImage(
          contentsOf: dir.appendingPathComponent(
            PaneModeToolbarSeam.iconName(for: mode, dark: dark) + ".svg"))
      }
      guard let image = control.image(forSegment: segment), let light = file(false),
        let dark = file(true)
      else {
        XCTFail("premise: segment \(segment) must have an image, and \(mode)'s files must load")
        continue
      }
      let lightFile = render(light, in: .aqua)
      let darkFile = render(dark, in: .darkAqua)
      XCTAssertNotEqual(
        lightFile, darkFile, "premise: \(mode)'s light and dark files must draw apart")
      XCTAssertEqual(
        render(image, in: .aqua), lightFile,
        "segment \(segment) in a light appearance must draw \(mode)'s light file")
      XCTAssertEqual(
        render(image, in: .darkAqua), darkFile,
        "segment \(segment) in a dark appearance must draw \(mode)'s dark file")
    }
  }

  /// PT4. Each of the six switches between the kinds of pane, by a click: straight after it the
  /// control shows the pane's kind before or the one clicked, then only those until it shows the
  /// one clicked, and the keys stay in the pane.
  func testEachSwitchByAClickTakesThePaneToTheClickedKind() {
    guard let fixture = PaneModeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let control = requireControl(fixture) else { return }
    guard fixture.open(fixture.doc) else {
      return XCTFail("premise: doc.md must become the current file and the active pane's")
    }
    _ = fixture.window.makeFirstResponder(fixture.container)
    guard
      reach(
        .edit, allowing: [nil, .edit], fixture, control, step: "a Markdown file in an edit pane")
    else { return }
    let steps: [(from: Mode, to: Mode)] = [
      (.edit, .editInPlace), (.editInPlace, .preview), (.preview, .editInPlace),
      (.editInPlace, .edit), (.edit, .preview), (.preview, .edit),
    ]
    for step in steps {
      let name = "a click on \(step.to) from \(step.from)"
      guard click(control, PaneModeToolbarSeam.segment(of: step.to)) else { return }
      let straight = Shown(control)
      XCTAssertTrue(
        [Shown(step.from), Shown(step.to)].contains(straight),
        "\(name): straight after the click the control must show \(Shown(step.from)) or"
          + " \(Shown(step.to)), but it shows \(straight)")
      XCTAssertTrue(
        fixture.window.firstResponder === fixture.container,
        "\(name): the click must leave the keys in the pane, but the first responder is"
          + " \(String(describing: fixture.window.firstResponder))")
      guard reach(step.to, allowing: [step.from, step.to], fixture, control, step: name) else {
        return
      }
    }
  }

  /// PT5. A click on the selected segment runs nothing: Edit over an Edit pane and Preview over
  /// a Preview pane, whose commands core would refuse there with a toast, show none.
  func testAClickOnTheSelectedSegmentRunsNothing() {
    guard let fixture = PaneModeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let control = requireControl(fixture) else { return }
    guard fixture.open(fixture.doc) else {
      return XCTFail("premise: doc.md must become the current file and the active pane's")
    }
    guard reach(.edit, allowing: [nil, .edit], fixture, control, step: "doc.md in an Edit pane")
    else { return }
    let cases: [(mode: Mode, refusal: String)] = [
      (.edit, RefusalSeam.sourceNotEdited), (.preview, RefusalSeam.previewNotOpened),
    ]
    for (index, row) in cases.enumerated() {
      if index > 0 {
        fixture.container.openPreview()
        guard
          reach(.preview, allowing: [.edit, .preview], fixture, control, step: "Preview on doc.md")
        else { return }
      }
      guard click(control, PaneModeToolbarSeam.segment(of: row.mode)) else { return }
      let refused = fixture.live.waitFor(timeout: Self.refusalWait) {
        fixture.container.onRenderWake()
        return self.toastText(fixture).contains(row.refusal)
      }
      XCTAssertFalse(
        refused,
        "a click on \(row.mode), the selected segment, must run nothing, but the toast shows"
          + " \(row.refusal), the refusal of running it")
      XCTAssertEqual(Shown(control), Shown(row.mode), "the click must leave \(row.mode) selected")
    }
  }

  /// PT6. A click whose command core refuses leaves the pane's own kind on the control at once:
  /// Edit in Place over a plain pane whose file, opened since the control's last refresh, is not
  /// Markdown. The control is read straight after the click, with no wake of the test's.
  func testARefusedClickLeavesThePanesKindAtOnce() {
    guard let fixture = PaneModeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let control = requireControl(fixture) else { return }
    guard fixture.open(fixture.doc) else {
      return XCTFail("premise: doc.md must become the current file and the active pane's")
    }
    guard reach(.edit, allowing: [nil, .edit], fixture, control, step: "doc.md in an Edit pane")
    else { return }
    guard fixture.open(fixture.notes) else {
      return XCTFail("premise: notes.txt must become the current file and the active pane's")
    }
    XCTAssertEqual(
      Shown(control), Shown(.edit),
      "premise: with no refresh of the toolbar since notes.txt opened, the control shows Edit")
    guard click(control, PaneModeToolbarSeam.segment(of: .editInPlace)) else { return }
    XCTAssertFalse(
      fixture.container.activePaneEditsInPlace,
      "premise: core must refuse Edit in Place over a plain pane on notes.txt")
    XCTAssertEqual(
      Shown(control), Shown(nil),
      "straight after the refused click the control must show the pane's kind, disabled for a"
        + " file that is not Markdown: Edit means the click read nothing back from the pane, Edit"
        + " in Place that the clicked segment stayed selected")
  }

  /// PT7. While Neovim's current-file report names a buffer the active pane's window does not
  /// show, the control holds the kind it shows, and a refused click there leaves that kind.
  /// Renaming a hidden buffer makes the report name it: Neovim runs its `BufFilePost` with that
  /// buffer current, and `init.lua`'s current-file emit reports it.
  func testAReportOfAnotherBufferHoldsTheControl() {
    guard let fixture = PaneModeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let control = requireControl(fixture) else { return }
    guard fixture.open(fixture.notes), fixture.open(fixture.doc) else {
      return XCTFail("premise: notes.txt, then doc.md, must become the current file")
    }
    guard reach(.edit, allowing: [nil, .edit], fixture, control, step: "doc.md in an Edit pane")
    else { return }
    let renamed = (fixture.dir as NSString).appendingPathComponent("renamed.txt")
    fixture.typeEx("call nvim_buf_set_name(bufnr('notes.txt'), '\(renamed)')")
    let reported = fixture.live.waitFor(timeout: PaneModeToolbarFixture.timeout) {
      let generation = fixture.handle.snapshot_generation()
      fixture.container.onRenderWake()
      return fixture.handle.current_file().toString().hasSuffix("/renamed.txt")
        && fixture.handle.snapshot_generation() == generation
    }
    let shows = fixture.handle.win_buffer(fixture.container.activeWin).abs_path().toString()
    guard reported, shows == fixture.doc else {
      return XCTFail(
        "premise: the current-file report must name renamed.txt while the pane's window shows"
          + " doc.md, but it names \(fixture.handle.current_file().toString()) and the window"
          + " shows \(shows)")
    }
    fixture.wake()
    XCTAssertEqual(
      Shown(control), Shown(.edit),
      "a current-file report of another buffer must hold Edit: disabled means that buffer's"
        + " filetype was read as the pane's")
    guard click(control, PaneModeToolbarSeam.segment(of: .editInPlace)) else { return }
    XCTAssertFalse(
      fixture.container.activePaneEditsInPlace,
      "premise: core must refuse Edit in Place while its report names a text file")
    XCTAssertEqual(
      Shown(control), Shown(.edit),
      "straight after the refused click the control must still show Edit: Edit in Place means"
        + " the clicked segment stayed selected on a reading that held")
  }

  /// PT8. The control follows the pane by each route but its own clicks: a document opened, a
  /// command, and a click on another pane.
  func testTheControlFollowsThePaneByEveryRoute() {
    guard let fixture = PaneModeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let control = requireControl(fixture) else { return }
    let container = fixture.container
    let opens: [(path: String, mode: Mode?, from: Mode?)] = [
      (fixture.doc, .edit, nil), (fixture.notes, nil, .edit), (fixture.doc, .edit, nil),
    ]
    for open in opens {
      let name = (open.path as NSString).lastPathComponent
      fixture.handle.open(open.path)
      guard
        reach(
          open.mode, allowing: [open.from, open.mode], fixture, control, step: "\(name) opened")
      else { return }
    }
    let commands: [(name: String, run: () -> Void, from: Mode, to: Mode)] = [
      ("Edit in Place", container.editInPlace, .edit, .editInPlace),
      ("Edit", container.editSource, .editInPlace, .edit),
      ("Preview", container.openPreview, .edit, .preview),
      ("Edit", container.editSource, .preview, .edit),
    ]
    for command in commands {
      command.run()
      guard
        reach(
          command.to, allowing: [command.from, command.to], fixture, control,
          step: "the \(command.name) command from \(command.from)")
      else { return }
    }

    let source = container.activePaneId
    container.previewInOtherPane()
    let split = fixture.live.waitFor(timeout: PaneModeToolbarFixture.timeout) {
      container.onRenderWake()
      return container.panes.count == 2 && fixture.previewWins.count == 1
    }
    let preview = container.panes.first { fixture.previewWins.contains($0.value.win) }?.key
    guard split, let source, let preview, container.activePaneId == source else {
      return XCTFail(
        "premise: Preview in Another Pane must leave the source pane active beside a preview"
          + " pane, but the panes are \(container.panes) and the active one"
          + " \(String(describing: container.activePaneId))")
    }
    container.focusClickedPane(preview)
    guard
      reach(
        .preview, allowing: [.edit, .preview], fixture, control, step: "a click on the preview")
    else { return }
    container.focusClickedPane(source)
    reach(.edit, allowing: [.preview, .edit], fixture, control, step: "a click on the source")
  }

  /// PT9. An empty tab's `Untitled.md` enables the control on Edit, and the drawer and a
  /// terminal pane disable it.
  func testAnEmptyTabEnablesTheControlAndTheDrawerAndATerminalDisableIt() {
    guard let fixture = PaneModeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let control = requireControl(fixture) else { return }
    let container = fixture.container
    guard
      reach(.edit, allowing: [nil, .edit], fixture, control, step: "an empty tab's Untitled.md")
    else { return }
    container.toggleTerminal()
    guard reach(nil, allowing: [.edit, nil], fixture, control, step: "the drawer shown") else {
      return
    }
    container.toggleTerminal()
    guard reach(.edit, allowing: [nil, .edit], fixture, control, step: "the drawer hidden") else {
      return
    }
    container.newTerminal()
    reach(nil, allowing: [.edit, nil], fixture, control, step: "a terminal in the active pane")
  }

  /// PT10. A reading from a generation the snapshot has moved past holds the control, so a
  /// refresh from it leaves the control as it was.
  func testAReadingFromAMovedGenerationHoldsTheControl() {
    guard let fixture = PaneModeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let control = requireControl(fixture) else { return }
    guard fixture.open(fixture.doc) else {
      return XCTFail("premise: doc.md must become the current file and the active pane's")
    }
    guard reach(.edit, allowing: [nil, .edit], fixture, control, step: "doc.md in an Edit pane")
    else { return }
    let moved = fixture.handle.snapshot_generation() &- 1
    XCTAssertEqual(
      fixture.container.paneModeReading(since: moved), .hold,
      "a reading since a generation the snapshot moved past must hold")
    guard fixture.open(fixture.notes) else {
      return XCTFail("premise: notes.txt must become the current file and the active pane's")
    }
    fixture.window.refreshPaneModeToolbar(since: moved)
    XCTAssertEqual(
      Shown(control), Shown(.edit),
      "a refresh from a moved generation must leave the control on Edit: disabled means a hold"
        + " was shown as no kind, or the generation was not compared")
    reach(nil, allowing: [.edit, nil], fixture, control, step: "notes.txt, once refreshed")
  }

  /// PT11. A directory without the icon files gives no icon, and a segment with no icon shows its
  /// command's title, with no other picture in its place.
  func testASegmentWithNoIconShowsItsCommandsTitle() {
    _ = NSApplication.shared
    guard let dir = LiveCore.scratchDirectory() else { return }
    for mode in PaneModeToolbarSeam.modes {
      XCTAssertNil(
        PaneModeIcons.image(for: mode, in: URL(fileURLWithPath: dir)),
        "a directory with no icon files must give \(mode) no icon, rather than a stand-in")
    }
    let control = MainWindow.paneModeControl { _ in nil }
    for (segment, mode) in PaneModeToolbarSeam.modes.enumerated() {
      XCTAssertNil(control.image(forSegment: segment), "segment \(segment) must draw no picture")
      XCTAssertEqual(
        control.label(forSegment: segment), PaneModeToolbarSeam.title(for: mode),
        "segment \(segment), with no icon, must show its command's title")
    }
  }
}
