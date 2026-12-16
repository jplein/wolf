// A preview's web view takes Normal's background before, around and behind its page.

import AppKit
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A preview's background over a real core: the curtain that covers its web view in `Normal`'s
/// background until the page first finishes loading, the web view's own background past the
/// page's edges, and the page's background following a change of `Normal` with no reload.
///
/// The page's computed background is the stylesheet's DOM tests' to read
/// (`PreviewStylesheetDomTests`); here it is read again only after a live change.
///
/// | ID | Test | Kind |
/// | --- | --- | --- |
/// | P1 | `testTheCurtainCoversTheViewUntilItsFirstLoad` | curtain |
/// | P2 | `testThePageFollowsANormalChangeWithoutReloading` | live change |
@MainActor
final class PreviewBackgroundTests: XCTestCase {
  /// The `Normal` background P2 changes to, Lighthouse's light one.
  private static let changedNormal: UInt32 = 0xf6_f6f6

  /// P1. `PreviewViewFixture` returns from the render wake that made the web view, before any
  /// run-loop turn runs the debounced reload that issues the page's first load.
  func testTheCurtainCoversTheViewUntilItsFirstLoad() {
    guard let fixture = PreviewViewFixture(split: false) else { return }
    defer { fixture.shutdown() }
    let container = fixture.container
    let win = fixture.previewWin
    guard !container.previewLoadedWins.contains(win) else {
      XCTFail(
        "premise: the page had already loaded when the fixture returned, so nothing here can"
          + " read the curtain before the first load")
      return
    }
    let normal = fixture.handle.default_bg()
    guard normal.set else {
      XCTFail("premise: Neovim reported no Normal background, so the curtain has none to show")
      return
    }
    guard let curtain = container.previewCurtain(forWin: win) else {
      XCTFail("the preview's web view must have a curtain")
      return
    }
    XCTAssertFalse(
      curtain.isHidden,
      "before the page's first load the curtain must cover the web view, or WebKit's own white or"
        + " dark grey shows where the page will be")
    XCTAssertEqual(curtain.frame, fixture.web.frame, "the curtain must cover the web view exactly")
    XCTAssertEqual(
      curtain.layer?.backgroundColor, WolfColor.cgColor(packed: normal.rgb),
      "the curtain must be Normal's background, the one the grid fills with")
    let subviews = container.subviews
    let webIndex = subviews.firstIndex { $0 === fixture.web }
    let curtainIndex = subviews.firstIndex { $0 === curtain }
    XCTAssertEqual(
      curtainIndex, webIndex.map { $0 + 1 },
      "the curtain must sit directly above its web view, below every overlay")

    guard fixture.waitForPage() else { return }
    XCTAssertTrue(
      curtain.isHidden, "once the page has loaded the curtain must be hidden, or it hides the page")
  }

  /// P2.
  func testThePageFollowsANormalChangeWithoutReloading() {
    guard let fixture = PreviewViewFixture(split: false) else { return }
    defer { fixture.shutdown() }
    guard fixture.waitForPage() else { return }
    let normal = fixture.handle.default_bg()
    guard normal.set, normal.rgb != Self.changedNormal else {
      XCTFail(
        "premise: Neovim must report a Normal background other than the one this test changes to:"
          + " set \(normal.set), \(String(normal.rgb, radix: 16))")
      return
    }
    XCTAssertEqual(
      Self.packed(fixture.web.underPageBackgroundColor), normal.rgb,
      "the web view's own background past the page's edges must be Normal's")
    guard fixture.evaluateInPage("window.__wolfBackgroundProbe = 1; return 'set';") == "set"
    else { return }

    fixture.base.typeEx("hi Normal guibg=#f6f6f6")
    let win = fixture.previewWin
    let changed = fixture.base.wake(until: {
      let now = fixture.handle.default_bg()
      let style = fixture.container.previewRootStyle(forWin: win) ?? ""
      return now.set && now.rgb == Self.changedNormal && style.contains("#f6f6f6")
    })
    guard changed else {
      XCTFail(
        "after :hi Normal guibg=#f6f6f6 the container's root style must carry #f6f6f6: it reads"
          + " \(fixture.container.previewRootStyle(forWin: win) ?? "nil"), with default_bg()"
          + " \(String(fixture.handle.default_bg().rgb, radix: 16))")
      return
    }
    guard
      let answer = fixture.evaluateInPage(
        "return JSON.stringify({background: getComputedStyle(document.body).backgroundColor,"
          + " probe: window.__wolfBackgroundProbe ?? null});"),
      let reading = (try? JSONSerialization.jsonObject(with: Data(answer.utf8)))
        as? [String: Any]
    else {
      XCTFail("premise: the page's reading is no JSON object")
      return
    }
    XCTAssertEqual(
      reading["background"] as? String, "rgb(246, 246, 246)",
      "the open page must take the new Normal background: the old one means the root style was"
        + " not sent again when Normal changed")
    XCTAssertEqual(
      reading["probe"] as? Int, 1,
      "the page must restyle without a reload, which would have dropped the probe")
    XCTAssertEqual(
      Self.packed(fixture.web.underPageBackgroundColor), Self.changedNormal,
      "the web view's own background must follow Normal's too")
  }

  /// `color` as a packed `0x00RRGGBB` in sRGB, or `nil` when it has no sRGB form.
  private static func packed(_ color: NSColor?) -> UInt32? {
    guard let srgb = color?.usingColorSpace(.sRGB) else { return nil }
    let channel = { (value: CGFloat) in UInt32((value * 255).rounded()) }
    return channel(srgb.redComponent) << 16 | channel(srgb.greenComponent) << 8
      | channel(srgb.blueComponent)
  }
}
