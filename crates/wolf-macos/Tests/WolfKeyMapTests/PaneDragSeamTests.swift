// PaneDragSeam's decisions: which press arms a pane drag, when it starts, and what its release
// and Escape do; and the decoding of core's drop target.

import XCTest

@testable import WolfKeyMap

final class PaneDragSeamTests: XCTestCase {

  // MARK: - Fixtures

  private let pane: PaneId = 1
  /// Where every press lands.
  private let x0 = 100.0
  private let y0 = 50.0
  /// `kVK_Escape`, and `kVK_ANSI_A` for a key that is not Escape.
  private let escape: UInt16 = 0x35
  private let keyA: UInt16 = 0x00
  /// A target on the right edge of `other`.
  private let target = PaneDragSeam.Target(
    pane: 2, edge: .right, rect: Rect(x: 720, y: 0, w: 240, h: 640))

  /// A seam holding a press on `pane`'s title strip at `(x0, y0)`.
  private func held() -> PaneDragSeam {
    var seam = PaneDragSeam()
    _ = seam.press(pane: pane, onTitleStrip: true, command: false, mayDrag: true, x: x0, y: y0)
    return seam
  }

  /// A seam dragging `pane`, moved past the threshold along x.
  private func dragging() -> PaneDragSeam {
    var seam = held()
    _ = seam.move(x: x0 + PaneDragSeam.threshold + 1, y: y0)
    return seam
  }

  // MARK: - PD1 to PD4: which press arms a drag

  /// PD1: a press on the title strip arms a drag, holding the press where it landed.
  func testAPressOnTheTitleStripArmsADrag() {
    var seam = PaneDragSeam()
    let armed = seam.press(
      pane: pane, onTitleStrip: true, command: false, mayDrag: true, x: x0, y: y0)
    XCTAssertTrue(
      armed && seam.phase == .held(pane: pane, x: x0, y: y0),
      "a press on pane \(pane)'s title strip must arm a drag held at (\(x0), \(y0)); read"
        + " \(armed), \(seam.phase). Not armed means the strip starts no drag")
  }

  /// PD2: a press with Command held arms a drag anywhere in the pane.
  func testACommandPressAnywhereArmsADrag() {
    var seam = PaneDragSeam()
    let armed = seam.press(
      pane: pane, onTitleStrip: false, command: true, mayDrag: true, x: x0, y: y0)
    XCTAssertTrue(
      armed && seam.phase == .held(pane: pane, x: x0, y: y0),
      "a Command press off the title strip must arm a drag; read \(armed), \(seam.phase)")
  }

  /// PD3: a plain press off the title strip arms nothing, and its release is no drag's.
  func testAPlainPressOffTheStripArmsNothing() {
    var seam = PaneDragSeam()
    let armed = seam.press(
      pane: pane, onTitleStrip: false, command: false, mayDrag: true, x: x0, y: y0)
    XCTAssertFalse(
      armed || seam.isActive,
      "a press off the title strip without Command must arm nothing, so it reaches Neovim at"
        + " once; read \(armed), \(seam.phase)")
    XCTAssertEqual(
      seam.release(), PaneDragSeam.Release.none,
      "the release of a press that armed nothing must be no drag's")
  }

  /// PD4: a press core refuses arms nothing, on the strip or with Command. Core's
  /// `may_drag_pane` refuses each pane of a zoomed tab, a lone tree pane and the drawer, and
  /// the view passes its answer as `mayDrag`.
  func testAPressCoreRefusesArmsNothing() {
    for (strip, command) in [(true, false), (false, true)] {
      var seam = PaneDragSeam()
      let armed = seam.press(
        pane: pane, onTitleStrip: strip, command: command, mayDrag: false, x: x0, y: y0)
      XCTAssertFalse(
        armed || seam.isActive,
        "a press core refuses, \(strip ? "on the strip" : "with Command"), must arm nothing:"
          + " a zoomed tab, a lone pane or the drawer would start a drag; read \(armed),"
          + " \(seam.phase)")
    }
  }

  // MARK: - PD5 and PD6: the threshold

  /// PD5: motion up to the threshold along both axes keeps the press held, and its release is a
  /// click.
  func testAPressShortOfTheThresholdIsAClick() {
    var seam = held()
    let t = PaneDragSeam.threshold
    let dragged = seam.move(x: x0 + t, y: y0 - t)
    XCTAssertTrue(
      dragged == nil && seam.phase == .held(pane: pane, x: x0, y: y0),
      "motion of exactly the threshold \(t) along each axis must keep the press held; read"
        + " \(String(describing: dragged)), \(seam.phase)")
    XCTAssertEqual(
      seam.release(), .click,
      "a held press released short of the threshold must be a click, delivered as it would"
        + " be with no drag")
    XCTAssertEqual(seam.phase, .idle, "a release must leave no drag")
  }

  /// PD6: motion past the threshold along either axis alone starts the drag of the pressed pane.
  func testMotionPastTheThresholdStartsTheDrag() {
    let past = PaneDragSeam.threshold + 0.5
    for (dx, dy) in [(past, 0.0), (0.0, -past)] {
      var seam = held()
      let dragged = seam.move(x: x0 + dx, y: y0 + dy)
      XCTAssertTrue(
        dragged == pane && seam.phase == .dragging(pane: pane, target: nil),
        "motion of (\(dx), \(dy)) must start the drag of pane \(pane); read"
          + " \(String(describing: dragged)), \(seam.phase)")
    }
  }

  // MARK: - PD7 and PD8: the release

  /// PD7: a release over a target moves the dragged pane there.
  func testAReleaseOverATargetMoves() {
    var seam = dragging()
    seam.retarget(target)
    XCTAssertEqual(seam.target, target, "the drag must hold the target core gave")
    XCTAssertEqual(
      seam.release(), .move(pane: pane, target: target),
      "a release over \(target) must move pane \(pane) there")
    XCTAssertEqual(seam.phase, .idle, "a release must leave no drag")
  }

  /// PD8: a release after the target went, as when the pointer left the window, cancels.
  func testAReleaseOverNoTargetCancels() {
    var seam = dragging()
    seam.retarget(target)
    seam.retarget(nil)
    XCTAssertNil(seam.target, "a drag over no target must show none, not \(target)")
    XCTAssertEqual(
      seam.release(), .cancel,
      "a release over no target must cancel and change nothing; a move means the drag kept a"
        + " target the pointer left")
  }

  // MARK: - PD9: Escape

  /// PD9: Escape cancels a held press and a drag, so the release after it is no drag's. It is
  /// not taken with no drag, and no other key cancels one.
  func testEscapeCancelsAHeldPressAndADrag() {
    var pressed = held()
    XCTAssertTrue(pressed.key(keyCode: escape), "Escape must cancel a held press")
    XCTAssertEqual(
      pressed.release(), PaneDragSeam.Release.none,
      "the release after Escape must be no drag's: a click delivers a cancelled press")

    var moving = dragging()
    moving.retarget(target)
    XCTAssertTrue(moving.key(keyCode: escape), "Escape must cancel a drag")
    XCTAssertEqual(
      moving.release(), PaneDragSeam.Release.none,
      "the release after Escape must be no drag's: a move means Escape cancelled nothing")

    var idle = PaneDragSeam()
    XCTAssertFalse(
      idle.key(keyCode: escape), "Escape with no drag must not be taken, so Neovim gets it")

    var typed = dragging()
    XCTAssertFalse(typed.key(keyCode: keyA), "a key that is not Escape must not cancel a drag")
    XCTAssertTrue(typed.isActive, "a key that is not Escape must leave the drag")
  }

  // MARK: - PD10: the target core gives

  /// PD10: core's drop target decodes to its pane, edge and rectangle; one not found, or with an
  /// edge no case holds, is no target.
  func testATargetDecodesFromTheBridge() {
    let found = FfiDropTarget(found: true, pane: 7, edge: 1, x: 10, y: 20, w: 30, h: 40)
    XCTAssertEqual(
      PaneDragSeam.Target(ffi: found),
      PaneDragSeam.Target(pane: 7, edge: .right, rect: Rect(x: 10, y: 20, w: 30, h: 40)),
      "a found target must decode to pane 7's right edge over (10, 20, 30, 40)")
    let none = FfiDropTarget(found: false, pane: 0, edge: 0, x: 0, y: 0, w: 0, h: 0)
    XCTAssertNil(
      PaneDragSeam.Target(ffi: none),
      "a target not found must decode to none: pane 0's left edge means found was ignored")
    let unknown = FfiDropTarget(
      found: true, pane: 7, edge: firstUnknownDiscriminant("pane_edge"), x: 10, y: 20, w: 30,
      h: 40)
    XCTAssertNil(
      PaneDragSeam.Target(ffi: unknown),
      "a target whose edge no case holds must decode to none, so the drop moves nothing")
  }

  // MARK: - PD11: when the view holds the pointer

  /// PD11: a held press and a drag are active, so the view sends no mouse event; no drag, and
  /// one released, are not.
  func testOnlyAHeldPressOrADragIsActive() {
    var seam = PaneDragSeam()
    XCTAssertFalse(seam.isActive, "no drag must be inactive")
    seam = held()
    XCTAssertTrue(seam.isActive, "a held press must be active, so the wheel and buttons wait")
    seam = dragging()
    XCTAssertTrue(seam.isActive, "a drag must be active")
    _ = seam.release()
    XCTAssertFalse(seam.isActive, "a released drag must be inactive")
  }
}
