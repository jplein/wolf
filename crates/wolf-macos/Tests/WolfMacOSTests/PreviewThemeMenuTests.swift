// A preview pane's theme label and its menu on the title strip, over a live core.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The theme label on a preview pane's title strip and the menu a press on it opens, over a
/// preview beside its source (specs/pane-model.md#preview-themes): the label names the pane's
/// theme as core lists it, a press opens a menu of core's themes with the pane's checked, its
/// item sets that pane's theme in core, and the press arms no pane drag.
///
/// No screen means no menu tracking: `popUp(positioning:at:in:)` with no screen raises and ends
/// the whole test process. So every test that presses a label stands a recorder in for
/// `presentThemeMenu` first, and chooses an item with `performActionForItem(at:)`, which fires
/// its action with no screen.
///
/// The target's tests share one state directory, and with it the stored default, so a test that
/// sets a theme puts its pane back in Traditional before it ends, which every other preview test
/// expects.
///
/// | ID | Test |
/// | --- | --- |
/// | U1 | `testAPreviewPanesStripShowsItsThemesName` |
/// | U2 | `testChoosingAThemeFromTheMenuSetsThatPanesThemeInCore` |
/// | U3 | `testAPressOnTheLabelArmsNoDragAndReachesNoPage` |
/// | U4 | `testALongFileNameGivesWayToTheThemeLabel` |
@MainActor
final class PreviewThemeMenuTests: XCTestCase {
  /// The least distance from the strip's fill at which a pixel is ink.
  private static let inkDistance: CGFloat = 0.05

  /// U4's source: a name too long for a split preview pane's strip beside its theme label.
  private static let longName =
    "the-file-name-of-a-preview-too-long-for-its-strip-beside-the-theme-label.md"

  /// A menu `presentThemeMenu` was given, with the point and view it was to show at.
  private struct Presented {
    let menu: NSMenu
    let point: CGPoint
    let view: NSView
  }

  /// The preview pane, its source's pane and their rects, once core has given the preview a
  /// theme and the container has synced to it; `nil`, with the test failed, when it never does.
  private func panes(
    _ fixture: PreviewViewFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> (preview: PaneId, source: PaneId, p: CGRect, s: CGRect)? {
    let container = fixture.container
    guard let preview = container.paneForWin(fixture.previewWin),
      let source = container.paneLayout?.leaves().first(where: { $0 != preview })
    else {
      XCTFail(
        "premise: the split must bind the preview window \(fixture.previewWin) to a pane beside"
          + " its source's: leaves \(String(describing: container.paneLayout?.leaves()))",
        file: file, line: line)
      return nil
    }
    guard fixture.base.wake(until: { container.published.paneThemes[preview] != nil }) else {
      XCTFail(
        "premise: core must give preview pane \(preview) a theme: themes"
          + " \(container.published.paneThemes)", file: file, line: line)
      return nil
    }
    container.onRenderWake()
    let rects = Dictionary(container.paneRects(), uniquingKeysWith: { first, _ in first })
    guard let p = rects[preview], let s = rects[source] else {
      XCTFail("premise: both panes are shown: \(container.paneRects())", file: file, line: line)
      return nil
    }
    return (preview, source, p, s)
  }

  /// Pane `pane`'s theme as core's layout lists it: its name and display name, read from
  /// `pane_layout()`'s columns; `nil` when the pane has none.
  private func coreTheme(_ fixture: PreviewViewFixture, of pane: PaneId) -> (
    name: String, title: String
  )? {
    let layout = fixture.handle.pane_layout()
    let ids = Array(layout.pane_ids())
    let themes = layout.pane_themes().map { $0.as_str().toString() }
    let names = layout.theme_names().map { $0.as_str().toString() }
    let titles = layout.theme_titles().map { $0.as_str().toString() }
    guard let index = ids.firstIndex(of: pane), index < themes.count,
      let choice = names.firstIndex(of: themes[index]), choice < titles.count
    else { return nil }
    return (names[choice], titles[choice])
  }

  /// Core's display names of every theme, in its order.
  private func coreTitles(_ fixture: PreviewViewFixture) -> [String] {
    fixture.handle.pane_layout().theme_titles().map { $0.as_str().toString() }
  }

  /// The centre of `rect`.
  private func centre(_ rect: Rect) -> CGPoint {
    CGPoint(x: rect.x + rect.w / 2, y: rect.y + rect.h / 2)
  }

  // MARK: - U1: the label

  /// U1: the preview's strip shows its theme's display name and a chevron, and its source's
  /// strip shows none.
  func testAPreviewPanesStripShowsItsThemesName() {
    guard let fixture = PreviewViewFixture(split: true) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard let (preview, source, _, _) = panes(fixture) else { return }
    guard let core = coreTheme(fixture, of: preview), core.title == "Traditional" else {
      XCTFail(
        "premise: core lists preview pane \(preview) in Traditional, the stored default every"
          + " preview test leaves: \(String(describing: coreTheme(fixture, of: preview)))")
      return
    }

    let theme = container.previewThemeLabel(ofPane: preview)
    XCTAssertEqual(
      theme?.title, core.title,
      "preview pane \(preview)'s strip must name its theme as core lists it, \(core.title);"
        + " nil means the strip shows no label")
    XCTAssertNil(
      container.previewThemeLabel(ofPane: source),
      "source pane \(source), an editor, must show no theme label")

    guard let layout = theme?.layout, let label = layout.label, let chevron = layout.chevron
    else {
      XCTFail(
        "preview pane \(preview)'s strip must have room for its label and chevron:"
          + " \(String(describing: theme?.layout))")
      return
    }
    let capture = fixture.base.render()
    let fill = srgbColour(
      WolfColor.packed(fixture.handle.default_bg(), fallback: WolfColor.fallbackBgRgb))
    for (name, box) in [("label", label), ("chevron", chevron)] {
      let rect = NSRect(x: box.x, y: box.y, width: box.w, height: box.h)
      let farthest =
        capture.colors(in: rect, of: container).map { colorDistance($0, fill) }.max() ?? 0
      XCTAssertGreaterThan(
        farthest, Self.inkDistance,
        "the \(name)'s rect \(rect) on preview pane \(preview)'s strip must hold ink: its pixel"
          + " farthest from the strip's fill is \(farthest) from it, and a distance of"
          + " \(Self.inkDistance) or less means nothing was painted there")
    }
  }

  // MARK: - U4: a long file name

  /// U4: a file name too long for its preview's strip gives way to the theme label: it is
  /// truncated to the width the label leaves it, and none of its ink falls in the
  /// `PreviewThemeLabel.nameGap` before the label's rect. GNOME's counterpart is TP1, in
  /// `crates/wolf-gnome/src/pane_view/paint.rs`.
  func testALongFileNameGivesWayToTheThemeLabel() {
    guard let fixture = PreviewViewFixture(split: true, name: Self.longName) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard let (preview, _, _, _) = panes(fixture) else { return }
    guard let layout = container.previewThemeLabel(ofPane: preview)?.layout,
      let label = layout.label
    else {
      XCTFail(
        "premise: preview pane \(preview)'s strip must have room for its label:"
          + " \(String(describing: container.previewThemeLabel(ofPane: preview)))")
      return
    }
    let gap = PreviewThemeLabel.nameGap
    let width = (Self.longName as NSString).size(withAttributes: [
      .font: container.themeLabelFont
    ]).width
    guard Double(width) > layout.nameWidth + gap else {
      XCTFail(
        "premise: the file name, \(width) pt in the strip's regular font, must be wider than the"
          + " \(layout.nameWidth) pt the label leaves it and the \(gap) pt gap after them, or it"
          + " ends short of the gap untruncated")
      return
    }

    let capture = fixture.base.render()
    let fill = srgbColour(
      WolfColor.packed(fixture.handle.default_bg(), fallback: WolfColor.fallbackBgRgb))
    let farthest = { (rect: NSRect) -> CGFloat in
      capture.colors(in: rect, of: container).map { colorDistance($0, fill) }.max() ?? 0
    }
    let name = NSRect(
      x: label.x - gap - layout.nameWidth, y: label.y, width: layout.nameWidth, height: label.h)
    XCTAssertGreaterThan(
      farthest(name), Self.inkDistance,
      "premise: the file name must ink the \(name) the label leaves it on preview pane"
        + " \(preview)'s strip, so that a blank gap is its truncation and not a name drawn nowhere")
    // A point in from each side, past the antialiasing of the name's last glyph and the label's
    // first.
    let between = NSRect(x: label.x - gap + 1, y: label.y, width: gap - 2, height: label.h)
    XCTAssertLessThanOrEqual(
      farthest(between), Self.inkDistance,
      "the file name must stop \(gap) pt short of the label at x \(label.x) on preview pane"
        + " \(preview)'s strip: a pixel of \(between) is \(farthest(between)) from the strip's"
        + " fill, past \(Self.inkDistance), so the file name runs on into the label")
  }

  // MARK: - U2: the menu

  /// U2: a press on the label opens a menu of core's themes under it, the pane's checked,
  /// focusing no pane, and its item sets the pressed pane's theme in core, not the active one's.
  func testChoosingAThemeFromTheMenuSetsThatPanesThemeInCore() {
    guard let fixture = PreviewViewFixture(split: true) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let handle = fixture.handle
    guard let (preview, source, _, _) = panes(fixture) else { return }
    defer { handle.pane_set_theme(preview, "traditional") }

    container.focusClickedPane(source)
    guard fixture.base.wake(until: { container.activePaneId == source }) else {
      XCTFail(
        "premise: focusClickedPane(\(source)) makes the source pane active:"
          + " \(String(describing: container.activePaneId))")
      return
    }
    var presented: [Presented] = []
    container.presentThemeMenu = { presented.append(Presented(menu: $0, point: $1, view: $2)) }
    guard let label = container.previewThemeLabel(ofPane: preview)?.layout.label,
      let core = coreTheme(fixture, of: preview)
    else {
      XCTFail(
        "premise: preview pane \(preview) shows its label and core lists its theme:"
          + " \(String(describing: container.previewThemeLabel(ofPane: preview)))")
      return
    }
    let at = centre(label)
    guard let down = fixture.base.mouseEvent(.leftMouseDown, at: at),
      let up = fixture.base.mouseEvent(.leftMouseUp, at: at)
    else { return }
    container.mouseDown(with: down)
    container.mouseUp(with: up)

    XCTAssertEqual(
      presented.count, 1, "a press on the label at \(at) must present one theme menu")
    guard let shown = presented.first else { return }
    let under = CGPoint(x: label.x, y: label.y + label.h)
    XCTAssertTrue(
      shown.point == under && shown.view === container,
      "the menu must open at the label's bottom-left \(under) in the container; it opens at"
        + " \(shown.point) in \(shown.view)")
    let titles = shown.menu.items.map(\.title)
    XCTAssertEqual(
      titles, coreTitles(fixture),
      "the menu must list core's themes by display name, in core's order; left is the menu")
    let checked = shown.menu.items.filter { $0.state == .on }.map(\.title)
    XCTAssertEqual(
      checked, [core.title],
      "only the pane's theme, \(core.title), must be checked; left is every item checked")
    XCTAssertEqual(
      container.activePaneId, source,
      "opening the menu must focus no pane: source pane \(source) stays active; preview pane"
        + " \(preview) here means the press reached the pane as a click")
    XCTAssertEqual(
      coreTheme(fixture, of: preview)?.name, "traditional",
      "opening the menu must change no theme: preview pane \(preview) stays in Traditional")

    guard let modern = titles.firstIndex(of: "Modern") else {
      XCTFail("premise: the menu lists Modern: \(titles)")
      return
    }
    shown.menu.performActionForItem(at: modern)
    XCTAssertEqual(
      coreTheme(fixture, of: preview)?.name, "modern",
      "choosing Modern from preview pane \(preview)'s menu, with source pane \(source) active,"
        + " must set the preview's theme in core; traditional means the item set another pane"
        + " or none")
  }

  // MARK: - U3: no drag

  /// U3: a press on the label or the chevron, with Command or without, dragged to the other
  /// pane, arms no drag and moves no pane, though a press beside the label on the same strip
  /// does arm one; and AppKit's hit test gives the label's press to the container, not the page.
  func testAPressOnTheLabelArmsNoDragAndReachesNoPage() {
    guard let fixture = PreviewViewFixture(split: true) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    guard let (preview, _, p, s) = panes(fixture) else { return }
    guard fixture.handle.pane_may_drag(preview) else {
      XCTFail("premise: core lets preview pane \(preview) be dragged")
      return
    }
    guard let layout = container.previewThemeLabel(ofPane: preview)?.layout,
      let label = layout.label, let chevron = layout.chevron
    else {
      XCTFail("premise: preview pane \(preview) shows its label and chevron")
      return
    }
    let labelCentre = centre(label)
    let chevronCentre = centre(chevron)
    let inside = p.insetBy(dx: CGFloat(EditorInset.padding), dy: 0)
    XCTAssertTrue(
      inside.contains(labelCentre) && inside.contains(chevronCentre),
      "premise: the label \(labelCentre) and the chevron \(chevronCentre) lie at least the"
        + " padding inside preview pane \(p), so no press lands in a divider's band")
    let target = CGPoint(x: s.midX, y: s.midY)

    // A plain press beside the label on the same strip arms a drag, so a press that arms none
    // tells a label press from a strip that arms nothing.
    let beside = CGPoint(x: p.minX + CGFloat(EditorInset.padding), y: labelCentre.y)
    guard let down = fixture.base.mouseEvent(.leftMouseDown, at: beside),
      let moved = fixture.base.mouseEvent(
        .leftMouseDragged, at: CGPoint(x: beside.x, y: beside.y + 4 * PaneDragSeam.threshold))
    else { return }
    container.mouseDown(with: down)
    container.mouseDragged(with: moved)
    guard container.paneDrag.isActive else {
      XCTFail(
        "premise: a plain press on preview pane \(preview)'s strip at \(beside), left of the"
          + " label, moved past PaneDragSeam.threshold, arms a drag")
      container.resetPaneDrag()
      return
    }
    container.resetPaneDrag()

    var presented = 0
    container.presentThemeMenu = { _, _, _ in presented += 1 }
    let leaves = container.paneLayout?.leaves()
    let presses: [(name: String, at: CGPoint, flags: NSEvent.ModifierFlags)] = [
      ("the label's centre", labelCentre, []),
      ("the label's centre with Command", labelCentre, .command),
      ("the chevron's centre with Command", chevronCentre, .command),
    ]
    for (index, press) in presses.enumerated() {
      guard
        let down = fixture.base.mouseEvent(
          .leftMouseDown, at: press.at, modifierFlags: press.flags),
        let over = fixture.base.mouseEvent(
          .leftMouseDragged, at: target, modifierFlags: press.flags),
        let up = fixture.base.mouseEvent(.leftMouseUp, at: target, modifierFlags: press.flags)
      else { return }
      container.mouseDown(with: down)
      container.mouseDragged(with: over)
      XCTAssertTrue(
        container.dragGhost.isHidden && container.dropOverlay.isHidden
          && !container.paneDrag.isActive,
        "a press on \(press.name), \(press.at), dragged to the source pane's centre \(target),"
          + " must arm no drag: ghost hidden \(container.dragGhost.isHidden), fill hidden"
          + " \(container.dropOverlay.isHidden), drag active \(container.paneDrag.isActive)")
      container.mouseUp(with: up)
      XCTAssertEqual(
        container.paneLayout?.leaves(), leaves,
        "the release of a press on \(press.name) must move no pane; left is the leaves after it")
      XCTAssertEqual(
        presented, index + 1,
        "a press on \(press.name) must open the theme menu; \(presented) menus after"
          + " \(index + 1) presses")
    }

    let hit = container.superview.flatMap {
      container.hitTest(container.convert(labelCentre, to: $0))
    }
    XCTAssertTrue(
      hit === container,
      "AppKit's hit test at the label's centre \(labelCentre) must give the press to the"
        + " container, never the preview's page; it gives \(String(describing: hit))")
  }
}
