// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class PreviewLinkSeamTests: XCTestCase {

  // MARK: - scrollIntoViewJS JSON-escapes the fragment id

  func testScrollIntoViewJSEscapes() {
    let js = PreviewLinkSeam.scrollIntoViewJS(fragmentId: "a\"b")
    XCTAssertTrue(
      js.contains("\\\""),
      "a double-quote in the fragment id must be JSON-escaped to \\\" in the emitted JS: \(js)")
    XCTAssertTrue(
      js.contains("scrollIntoView"),
      "the emitted JS must call scrollIntoView: \(js)")
  }

  // MARK: - K4: core's classification, read across the bridge, decodes to the seam's action

  /// K4. Core classifies; the seam decodes core's answer into an `Action`.
  func testABridgedClassificationDecodes() {
    let source = "/a/README.md"
    let crossFile = URL(string: "wolf-preview:///a/docs/b%20c.md#x")!
    let action = PreviewLinkSeam.classify(url: crossFile, sourcePath: source)
    XCTAssertEqual(
      action, .previewFile(path: "/a/docs/b c.md", fragment: "x"),
      "\(crossFile) is a relative link resolved against the page's base and must preview"
        + " /a/docs/b c.md at `x`, but classify answered \(action). `.refuse` with core's reason"
        + " means a preview-file answer was decoded as a refusal")
    let decoded = PreviewLinkSeam.action(
      kind: PreviewLinkSeam.LinkKind.previewFile.rawValue, uri: "", fragment: nil,
      path: "/a/y.md", reason: "")
    XCTAssertEqual(
      decoded, .previewFile(path: "/a/y.md", fragment: nil),
      "the preview-file kind with no fragment must decode to a preview of its path, but action"
        + " answered \(decoded)")

    let https = URL(string: "https://example.com/docs#install")!
    XCTAssertEqual(
      PreviewLinkSeam.classify(url: https, sourcePath: source), .openInBrowser(https),
      "an https link must decode to the browser, with its URL whole")

    let ssh = URL(string: "ssh://example.invalid/x")!
    let reason = wolf_ffi_classify_preview_link(ssh.absoluteString, source).reason().toString()
    XCTAssertFalse(reason.isEmpty, "premise: core gives a refused ssh: link a reason")
    let refused = PreviewLinkSeam.classify(url: ssh, sourcePath: source)
    XCTAssertEqual(
      refused, .refuse(reason),
      "an ssh: link must decode to a refusal carrying core's reason \(reason.debugDescription),"
        + " but classify answered \(refused)")
  }

  // MARK: - K5: a kind the seam does not know fails closed

  /// K5.
  func testAnUnknownLinkKindIsRefused() {
    for kind in [firstUnknownDiscriminant("preview_link_kind"), UInt8.max] {
      let action = PreviewLinkSeam.action(
        kind: kind, uri: "https://example.com/", fragment: nil, path: "/a/y.md", reason: "")
      XCTAssertEqual(
        action, .refuse(PreviewLinkSeam.unknownLinkRefusal),
        "kind \(kind), which no case of LinkKind holds, must be refused, but action answered"
          + " \(action). `.openInBrowser` launches a link core never classified as one")
    }
    let unparsable = PreviewLinkSeam.action(
      kind: PreviewLinkSeam.LinkKind.openExternally.rawValue, uri: "", fragment: nil, path: "",
      reason: "")
    XCTAssertEqual(
      unparsable, .refuse(PreviewLinkSeam.unknownLinkRefusal),
      "a launch whose URI does not parse must be refused, but action answered \(unparsable)")
  }

  // MARK: - K7-K10: what a file core declines to preview becomes

  /// K7: the shape of a `.command` file, a shell script.
  func testADeclinedScriptOpensAsText() {
    let decision = PreviewLinkSeam.declinedFile(
      exists: true, isRegularFile: true, prefix: Data("#!/bin/sh\necho hi\n".utf8))
    XCTAssertEqual(
      decision, .openInEditor,
      "a regular file whose prefix holds no zero byte is text and must open in the clicked"
        + " pane, but declinedFile answered \(decision). `.revealInFinder` sends a script the user"
        + " could read to Finder; `.ignore` drops the click")
  }

  /// K8: an app bundle is a directory, so not a regular file.
  func testADeclinedAppBundleIsRevealed() {
    let decision = PreviewLinkSeam.declinedFile(exists: true, isRegularFile: false, prefix: Data())
    XCTAssertEqual(
      decision, .revealInFinder,
      "an existing file that is not a regular file, such as an app bundle, must be revealed in"
        + " Finder, but declinedFile answered \(decision). `.openInEditor` opens a directory in"
        + " the pane, since an empty prefix reads as text; `.ignore` drops the click")
  }

  /// K9: a Mach-O executable's first bytes.
  func testADeclinedBinaryIsRevealed() {
    let decision = PreviewLinkSeam.declinedFile(
      exists: true, isRegularFile: true,
      prefix: Data([0xCF, 0xFA, 0xED, 0xFE, 0x0C, 0x00, 0x00, 0x01]))
    XCTAssertEqual(
      decision, .revealInFinder,
      "a regular file whose prefix holds a zero byte, as a Mach-O header does, is binary and"
        + " must be revealed in Finder, but declinedFile answered \(decision). `.openInEditor`"
        + " loads a binary into an editor pane; `.ignore` drops the click")
  }

  /// K10.
  func testADeclinedMissingFileIsIgnored() {
    let decision = PreviewLinkSeam.declinedFile(exists: false, isRegularFile: false, prefix: Data())
    XCTAssertEqual(
      decision, .ignore,
      "a link to a file that does not exist must do nothing, but declinedFile answered"
        + " \(decision). `.revealInFinder` asks Finder for a missing path; `.openInEditor` opens"
        + " a new empty buffer under that name")
  }
}
