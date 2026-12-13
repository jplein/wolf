// An empty tab's empty state: its symbol, text and buttons, their layout and their actions.

import AppKit
import XCTest

@testable import WolfMacOS

/// `EmptyStateView` built alone, with no core: the folder symbol, "No folder open", its
/// description, and Open Folder… above Open Remote Folder…, centered at one width, each button
/// calling its own callback and neither taking focus or Return from the editor grid.
///
/// Views are found by walking the empty state's descendants, so no test reads a private
/// property. The view's strings are written out here as `wolf-gnome`'s status page reads them.
@MainActor
final class EmptyStateViewTests: XCTestCase {
  /// The title both front-ends' empty states read.
  private static let title = "No folder open"

  /// The description under the title.
  private static let detail = "Open a folder to start editing."

  /// The upper button's title, as the File menu's item reads.
  private static let openFolderTitle = "Open Folder…"

  /// The lower button's title, as the File menu's item reads.
  private static let openRemoteFolderTitle = "Open Remote Folder…"

  /// The size of the view the layout test hosts the empty state in.
  private static let hostSize = NSSize(width: 800, height: 600)

  /// How far a button's centre may lie from the view's, in points. A button of odd width sits
  /// half a point off, so half a point is too tight.
  private static let centringTolerance: CGFloat = 1

  /// How far the buttons' widths may differ, in points.
  private static let widthTolerance: CGFloat = 0.5

  override func setUp() {
    super.setUp()
    _ = NSApplication.shared
  }

  /// `view` and every view below it, depth first.
  private func descendants(of view: NSView) -> [NSView] {
    [view] + view.subviews.flatMap { descendants(of: $0) }
  }

  /// The label under `view` reading `text`, failing the test when there is none.
  private func label(
    _ text: String, in view: NSView, file: StaticString = #filePath, line: UInt = #line
  ) -> NSTextField? {
    let labels = descendants(of: view).compactMap { $0 as? NSTextField }
    let found = labels.first { $0.stringValue == text }
    if found == nil {
      XCTFail(
        "the empty state must hold a label reading \(text.debugDescription); its labels read"
          + " \(labels.map(\.stringValue))", file: file, line: line)
    }
    return found
  }

  /// The button under `view` titled `title`, failing the test when there is none.
  private func button(
    _ title: String, in view: NSView, file: StaticString = #filePath, line: UInt = #line
  ) -> NSButton? {
    let buttons = descendants(of: view).compactMap { $0 as? NSButton }
    let found = buttons.first { $0.title == title }
    if found == nil {
      XCTFail(
        "the empty state must hold a button titled \(title.debugDescription); its buttons are"
          + " titled \(buttons.map(\.title))", file: file, line: line)
    }
    return found
  }

  /// E1: the folder symbol in the secondary label colour, the bold title over the smaller,
  /// secondary description, neither selectable, and both buttons.
  func testTheViewHoldsTheFolderSymbolTitleDescriptionAndButtons() {
    let empty = EmptyStateView()

    let images = descendants(of: empty).compactMap { $0 as? NSImageView }.filter {
      $0.image != nil
    }
    XCTAssertEqual(
      images.count, 1,
      "E1: the empty state must show exactly one image, the folder symbol; it shows"
        + " \(images.count): none means the symbol is missing, more that another image is drawn")
    if let symbol = images.first, let shown = symbol.image {
      let want = NSImage(systemSymbolName: "folder", accessibilityDescription: nil)?
        .withSymbolConfiguration(shown.symbolConfiguration)
      XCTAssertNotNil(want, "premise: the system must have the `folder` SF Symbol")
      XCTAssertEqual(
        shown.tiffRepresentation, want?.tiffRepresentation,
        "E1: the shown image, \(shown.size) pt, must be the `folder` SF Symbol at its own"
          + " configuration, \(want?.size ?? .zero) pt; they differ, so another symbol or image"
          + " stands in for `wolf-gnome`'s folder icon")
      XCTAssertEqual(
        symbol.contentTintColor, .secondaryLabelColor,
        "E1: the symbol must be tinted the secondary label colour, as the status page's icon"
          + " is dimmed; it is tinted \(String(describing: symbol.contentTintColor))")
    }

    let title = label(Self.title, in: empty)
    let detail = label(Self.detail, in: empty)
    if let title, let detail {
      XCTAssertFalse(
        title.isSelectable || detail.isSelectable,
        "E1: neither label may be selectable (title \(title.isSelectable), description"
          + " \(detail.isSelectable)); a selectable one takes a click and first responder from"
          + " the editor grid")
      let titleFont = title.font ?? .systemFont(ofSize: 0)
      let detailFont = detail.font ?? .systemFont(ofSize: 0)
      XCTAssertTrue(
        titleFont.fontDescriptor.symbolicTraits.contains(.bold),
        "E1: the title's font must be bold; it is \(titleFont)")
      XCTAssertGreaterThan(
        titleFont.pointSize, detailFont.pointSize,
        "E1: the title's point size must be larger than the description's (title, description)")
      XCTAssertEqual(
        detail.textColor, .secondaryLabelColor,
        "E1: the description must draw in the secondary label colour, as the status page's"
          + " description is dimmed; it draws in \(String(describing: detail.textColor))")
    }

    _ = button(Self.openFolderTitle, in: empty)
    _ = button(Self.openRemoteFolderTitle, in: empty)
  }

  /// E2: after layout, Open Remote Folder… lies wholly below Open Folder…, each centred
  /// horizontally in the view, at one width.
  func testTheButtonsStackCenteredAtOneWidth() {
    let host = NSView(frame: NSRect(origin: .zero, size: Self.hostSize))
    let empty = EmptyStateView()
    host.addSubview(empty)
    host.layoutSubtreeIfNeeded()
    XCTAssertEqual(
      empty.frame, host.bounds,
      "premise: the empty state must fill its superview; its frame is \(empty.frame) in a host"
        + " of \(host.bounds), so the view's centre is not the host's")
    guard let open = button(Self.openFolderTitle, in: empty),
      let remote = button(Self.openRemoteFolderTitle, in: empty)
    else { return }

    let openFrame = empty.convert(open.bounds, from: open)
    let remoteFrame = empty.convert(remote.bounds, from: remote)
    let below =
      empty.isFlipped ? remoteFrame.minY >= openFrame.maxY : remoteFrame.maxY <= openFrame.minY
    XCTAssertTrue(
      below,
      "E2: Open Remote Folder… (\(remoteFrame)) must lie wholly below Open Folder…"
        + " (\(openFrame)) in the view's coordinates, flipped \(empty.isFlipped); they overlap,"
        + " stand side by side, or the order is the other way up")
    let midX = empty.bounds.midX
    for (name, frame) in [("Open Folder…", openFrame), ("Open Remote Folder…", remoteFrame)] {
      XCTAssertLessThanOrEqual(
        abs(frame.midX - midX), Self.centringTolerance,
        "E2: \(name)'s centre, x \(frame.midX), must lie within \(Self.centringTolerance) pt of"
          + " the view's, x \(midX); it is off centre")
    }
    XCTAssertLessThanOrEqual(
      abs(openFrame.width - remoteFrame.width), Self.widthTolerance,
      "E2: the buttons must be one width, so the stack reads as one group; Open Folder… is"
        + " \(openFrame.width) pt and Open Remote Folder… \(remoteFrame.width) pt")
  }

  /// E3: each button's click calls its own callback and not the other's.
  func testEachButtonCallsItsOwnCallback() {
    let empty = EmptyStateView()
    var opened = 0
    var remoteOpened = 0
    empty.onOpenFolder = { opened += 1 }
    empty.onOpenRemoteFolder = { remoteOpened += 1 }
    guard let open = button(Self.openFolderTitle, in: empty),
      let remote = button(Self.openRemoteFolderTitle, in: empty)
    else { return }

    open.performClick(nil)
    XCTAssertTrue(
      opened == 1 && remoteOpened == 0,
      "E3: a click on Open Folder… must call onOpenFolder alone; the calls are (onOpenFolder"
        + " \(opened), onOpenRemoteFolder \(remoteOpened)), where (0, 1) means it opens the"
        + " other dialog and (0, 0) that it calls neither")
    remote.performClick(nil)
    XCTAssertTrue(
      opened == 1 && remoteOpened == 1,
      "E3: a click on Open Remote Folder… must call onOpenRemoteFolder alone; the calls after"
        + " both clicks are (onOpenFolder \(opened), onOpenRemoteFolder \(remoteOpened)), where"
        + " (2, 0) means it opens the other dialog and (1, 0) that it calls neither")
  }

  /// E4: neither button accepts first responder, and a plain Return offered to the window's
  /// key equivalents is claimed by neither, so it reaches the editor grid.
  func testNeitherButtonTakesFocusOrReturn() {
    let probe = EmptyStateView()
    for title in [Self.openFolderTitle, Self.openRemoteFolderTitle] {
      guard let button = button(title, in: probe) else { continue }
      XCTAssertFalse(
        button.acceptsFirstResponder,
        "E4: \(title) must refuse first responder; it accepts it, so Tab can focus it and"
          + " keys typed after go to the button instead of the editor grid")
    }

    let window = NSWindow(
      contentRect: NSRect(origin: .zero, size: Self.hostSize),
      styleMask: [.titled], backing: .buffered, defer: true)
    window.isReleasedWhenClosed = false
    defer { window.close() }
    let empty = EmptyStateView()
    var calls = 0
    empty.onOpenFolder = { calls += 1 }
    empty.onOpenRemoteFolder = { calls += 1 }
    window.contentView?.addSubview(empty)
    window.contentView?.layoutSubtreeIfNeeded()

    guard
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false,
        keyCode: 36)
    else {
      XCTFail("premise: could not synthesize a Return key-down")
      return
    }
    let claimed = window.performKeyEquivalent(with: event)
    XCTAssertTrue(
      !claimed && calls == 0,
      "E4: a plain Return must be claimed by no key equivalent of the empty state; the window"
        + " claimed it \(claimed) and the buttons' callbacks ran \(calls) times, so a button"
        + " takes Return from the editor grid")
  }
}
