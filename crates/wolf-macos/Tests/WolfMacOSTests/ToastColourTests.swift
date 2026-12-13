// Shows a toast under a NormalFloat unlike Normal and checks that it paints NormalFloat.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The message toast over the plain `init.lua`, sampled through `OffscreenRenderer`: its band is
/// `NormalFloat`'s background, not `Normal`'s, as `specs/architecture.md`'s "Theming" gives it.
///
/// The sampled region is the toast's left padding, `EditorInset.padding` wide, where no text is
/// drawn, inset `inset` from the view's one-point stroke on every side.
@MainActor
final class ToastColourTests: XCTestCase {
  /// `NormalFloat`'s background and foreground the test sets, unlike any built-in colour.
  private static let floatBg: UInt32 = 0x33_66_99
  private static let floatFg: UInt32 = 0xFF_CC_00
  /// The message the toast shows. Typed as two quoted halves, so only the `:echo` running puts
  /// it on the toast, never the echo of the typed command line.
  private static let marker = "zztoastfloat"
  private static let echoCommand = "echo 'zztoast' . 'float'"
  /// The share of the region that must be `NormalFloat`'s background.
  private static let minShare = 0.9
  /// The largest sRGB distance a pixel may be from the expected colour, as
  /// `OffscreenRendererTests` pins the sampler to.
  private static let tolerance: CGFloat = 0.01
  /// The sampled region's inset from the toast view's edges, clear of its stroke.
  private static let inset: CGFloat = 2

  /// The container's message-toast view.
  private func toastView(_ fixture: TerminalViewFixture) -> ToastView? {
    fixture.container.subviews.compactMap { $0 as? ToastView }.first
  }

  /// Core's toast lines, each its chunks' text, joined with newlines.
  private func toastText(_ fixture: TerminalViewFixture) -> String {
    let lines = fixture.handle.toast().lines()
    return (0..<lines.len()).map { index in
      let chunks = lines[index].chunks()
      return (0..<chunks.len()).map { chunks[$0].text().toString() }.joined()
    }.joined(separator: "\n")
  }

  /// M1. With `NormalFloat` set to `floatBg` over the built-in colorscheme, the toast an `:echo`
  /// shows paints `floatBg` in its left padding, not the editor's `Normal` background.
  func testTheToastPaintsNormalFloatsBackground() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    guard let toast = toastView(fixture) else {
      XCTFail("premise: the container must host a ToastView among its subviews")
      return
    }

    fixture.typeEx(
      "hi NormalFloat guifg=" + String(format: "#%06x", Self.floatFg) + " guibg="
        + String(format: "#%06x", Self.floatBg))
    fixture.typeEx("doautocmd ColorScheme")
    fixture.typeEx(Self.echoCommand)
    let floatBg = Self.floatBg
    let shown = fixture.wake {
      let bg = handle.toast().bg()
      return !toast.isHidden && self.toastText(fixture).contains(Self.marker) && bg.set
        && bg.rgb == floatBg
    }
    XCTAssertTrue(
      shown,
      "premise: after `:\(Self.echoCommand)` the toast view must show \(Self.marker) with core's"
        + " toast background NormalFloat's \(String(format: "#%06x", floatBg)); hidden"
        + " \(toast.isHidden), core's toast reads \(toastText(fixture).debugDescription) with"
        + " bg() \(hex(handle.toast().bg()))")
    guard shown else { return }

    let normalBg = handle.default_bg()
    XCTAssertTrue(
      normalBg.set && normalBg.rgb != floatBg,
      "premise: the editor's Normal background must be set and unlike NormalFloat's"
        + " \(String(format: "#%06x", floatBg)), or the sample cannot tell them apart; it is"
        + " \(hex(normalBg))")
    guard normalBg.set, normalBg.rgb != floatBg else { return }

    let capture = fixture.render()
    let height = toast.bounds.height
    let region = NSRect(
      x: Self.inset, y: Self.inset, width: CGFloat(EditorInset.padding) - 2 * Self.inset,
      height: height - 2 * Self.inset)
    let expected = srgbColour(floatBg)
    let pixels = capture.colors(in: region, of: toast)
    let near = pixels.filter { colorDistance($0, expected) <= Self.tolerance }.count
    let share = pixels.isEmpty ? 0 : Double(near) / Double(pixels.count)
    let mean = pixels.isEmpty ? "none" : describeColour(meanColour(pixels))
    let shareText = String(format: "%.3f", share)
    let table =
      "toast bg()  Normal bg  frame     region                  pixels  mean     share\n"
      + "\(hex(handle.toast().bg()))     \(hex(normalBg))    \(toast.frame)  \(region)  "
      + "\(pixels.count)  \(mean)  \(shareText)"
    print(table)

    XCTAssertGreaterThanOrEqual(
      share, Self.minShare,
      "at least \(Self.minShare) of the toast's left padding \(region) must be within"
        + " \(Self.tolerance) sRGB of NormalFloat's background"
        + " \(String(format: "#%06x", floatBg)), which core's bg() reports, but the share is"
        + " \(shareText) of \(pixels.count) pixels with mean \(mean); the editor's Normal"
        + " background is \(hex(normalBg)).\n\(table)")
  }
}
