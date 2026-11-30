// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md#previewlinkseamtestsswift

import XCTest

@testable import WolfKeyMap

final class PreviewLinkSeamTests: XCTestCase {

  // MARK: - external http(s) links open in the browser

  func testExternalHttpOpensBrowser() {
    let url = URL(string: "https://example.com/page")!
    XCTAssertEqual(
      PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md"),
      .openInBrowser(url),
      "an http(s) link must open in the default browser, not the preview webview")
  }

  // MARK: - mailto links open in the browser (default handler)

  func testMailtoOpensBrowser() {
    let url = URL(string: "mailto:someone@example.com")!
    XCTAssertEqual(
      PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md"),
      .openInBrowser(url),
      "mailto is a launch scheme, so a mailto link must be handed to the OS default handler")
  }

  // MARK: - a same-file fragment scrolls (never previews)

  func testSameFileFragmentScrolls() {
    let url = URL(string: "file:///a/x.md#sec")!
    XCTAssertEqual(
      PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md"),
      .scrollToFragment("sec"),
      "a #anchor into the SAME file scrolls to that fragment")
  }

  // MARK: - a cross-file link WITH a fragment previews the file + carries the fragment

  func testCrossFileWithFragmentPreviews() {
    let url = URL(string: "file:///a/y.md#sec")!
    XCTAssertEqual(
      PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md"),
      .previewFile(path: "/a/y.md", fragment: "sec"),
      "a link to a DIFFERENT file with a #anchor previews that file and keeps the fragment")
  }

  // MARK: - a cross-file link WITHOUT a fragment previews the file (nil fragment)

  func testCrossFileNoFragmentPreviews() {
    let url = URL(string: "file:///a/y.md")!
    XCTAssertEqual(
      PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md"),
      .previewFile(path: "/a/y.md", fragment: nil),
      "a link to a DIFFERENT file with no anchor previews that file with a nil fragment")
  }

  // MARK: - a same-file link with NO fragment re-previews the same file (nil fragment)

  func testSameFileNoFragment() {
    let url = URL(string: "file:///a/x.md")!
    XCTAssertEqual(
      PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md"),
      .previewFile(path: "/a/x.md", fragment: nil),
      "a same-file link with no fragment previews the file itself (nil fragment)")
  }

  // MARK: - path normalization: /a/./x.md and /a/x.md are the SAME file

  func testPathNormalization() {
    let url = URL(string: "file:///a/x.md#sec")!
    XCTAssertEqual(
      PreviewLinkSeam.classify(url: url, sourcePath: "/a/./x.md"),
      .scrollToFragment("sec"),
      "the source path is standardized (/a/./x.md == /a/x.md), so this is a same-file scroll")
  }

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

  // MARK: - K1: a relative link to an executable is previewed, never launched

  /// K1. Each link is resolved as WebKit resolves a relative href, against the source's URL.
  func testExecutableLinksPreviewAndNeverLaunch() {
    let source = "/a/README.md"
    let base = URL(fileURLWithPath: source)
    let cases: [(href: String, path: String)] = [
      ("run.command", "/a/run.command"),
      ("Tool.app/", "/a/Tool.app"),
      ("bin/tool", "/a/bin/tool"),
    ]
    for (href, path) in cases {
      let url = URL(string: href, relativeTo: base)!.absoluteURL
      let action = PreviewLinkSeam.classify(url: url, sourcePath: source)
      XCTAssertEqual(
        action, .previewFile(path: path, fragment: nil),
        "a relative link `\(href)` in \(source) must go to core's preview as \(path), whose"
          + " decline leaves the file unlaunched, but classify answered \(action)."
          + " `.openInBrowser` hands it to `NSWorkspace.open`, which runs it in one click;"
          + " `.refuse` keeps a text file from opening; another path means the link resolved"
          + " elsewhere")
    }
  }

  // MARK: - K2: a file URL naming another host is refused

  /// K2.
  func testARemoteFileHostIsRefused() {
    let url = URL(string: "file://other-host/a/y.md")!
    let action = PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md")
    XCTAssertEqual(
      action, .refuse(PreviewLinkSeam.hostRefusal),
      "a `file:` URL naming the host `other-host` must be refused for its host, but classify"
        + " answered \(action). `.previewFile(/a/y.md)` reads that path on this machine while the"
        + " document names another's; another refusal means a check ahead of the host's caught it")
  }

  // MARK: - K3: localhost names the local file, whatever its case

  /// K3.
  func testLocalhostNamesTheLocalFile() {
    let url = URL(string: "file://LOCALHOST/a/y.md")!
    let action = PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md")
    XCTAssertEqual(
      action, .previewFile(path: "/a/y.md", fragment: nil),
      "`file://LOCALHOST/a/y.md` names the local /a/y.md, since a host is case-insensitive and"
        + " `localhost` is this machine, but classify answered \(action). `.refuse` means"
        + " `localhost` is refused, or its case is not folded before the comparison")
  }

  // MARK: - K4: http, https and mailto open in the browser, whatever the scheme's case

  /// K4.
  func testLaunchSchemesOpenInBrowser() {
    let links = [
      "http://example.com/",
      "https://example.com/page",
      "mailto:someone@example.com",
      "HTTPS://example.com/x",
    ]
    for link in links {
      let url = URL(string: link)!
      let action = PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md")
      XCTAssertEqual(
        action, .openInBrowser(url),
        "\(link) is a launch scheme and must be handed to the system, but classify answered"
          + " \(action). `.refuse(schemeRefusal)` on the uppercase row alone means the scheme's"
          + " case is not folded; on every row, `launchSchemes` lost the scheme")
    }
  }

  // MARK: - K5: every other scheme is refused

  /// K5.
  func testOtherSchemesAreRefused() {
    let links = [
      "ssh://example.invalid/x",
      "vscode://file/a/x.md",
      "smb://example.invalid/share",
      "wolfmadeup:open?x=1",
      "tel:+15551234567",
    ]
    for link in links {
      let url = URL(string: link)!
      let action = PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md")
      XCTAssertEqual(
        action, .refuse(PreviewLinkSeam.schemeRefusal),
        "\(link) is outside `launchSchemes` and must be refused for its scheme, but classify"
          + " answered \(action). `.openInBrowser` hands it to whatever application claims the"
          + " scheme; `.previewFile` reads it as a local path")
    }
  }

  // MARK: - K6: a schemeless link with no path is refused

  /// K6.
  func testASchemelessEmptyLinkIsRefused() {
    let url = URL(string: "#frag")!
    let action = PreviewLinkSeam.classify(url: url, sourcePath: "/a/x.md")
    XCTAssertEqual(
      action, .refuse(PreviewLinkSeam.emptyRefusal),
      "a link with no scheme and no path names nothing and must be refused, but classify"
        + " answered \(action). `.openInBrowser` hands a URL with no scheme to the system;"
        + " `.previewFile` asks core to preview an empty path")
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
