// Which windows host a page, of which document and kind, and what each kind lets through.

import XCTest

@testable import WolfKeyMap

/// `PageHostSeam`: core's preview rows and edit-in-place documents joined into one map of the
/// pages a container hosts, keyed by window, and what a page of each kind lets through.
///
/// | ID | Test |
/// | --- | --- |
/// | PH1 | `testAPreviewWindowHostsAPreviewPageOfItsRow` |
/// | PH2 | `testAnEditInPlaceWindowHostsAnEditInPlacePageOfItsDocument` |
/// | PH3 | `testAWindowInBothHostsThePreview` |
/// | PH4 | `testOnlyAPreviewPageKeepsTheKeyboard` |
/// | PH5 | `testOnlyAPreviewPageForwardsAScrollToNeovim` |
/// | PH6 | `testOnlyAPreviewPagePreviewsALinkedFile` |
/// | PH7 | `testOnlyAPreviewPageForwardsAPressToNeovim` |
/// | PH8 | `testAnEditInPlacePageFollowsNoLinkClickedWithOption` |
final class PageHostSeamTests: XCTestCase {

  /// A preview's source document.
  private let doc = PageHostSeam.Document(
    sourceBufnr: 3, bodyVersion: 41, sourcePath: "/p/alpha.md",
    baseURI: "wolf-preview:///p/alpha.md", fullWidth: false,
    cursor: PreviewScrollSeam.CursorPos(line: 7, col: 2))

  /// A document that differs from `doc` in every field, so a page built from the wrong one
  /// differs from the page expected.
  private let otherDoc = PageHostSeam.Document(
    sourceBufnr: 9, bodyVersion: 58, sourcePath: "/p/bravo.md",
    baseURI: "wolf-preview:///p/bravo.md", fullWidth: true,
    cursor: PreviewScrollSeam.CursorPos(line: 12, col: 5))

  /// A preview row of `doc`, with a saved scroll to restore.
  private var row: PageHostSeam.PreviewRow {
    PageHostSeam.PreviewRow(
      document: doc, name: "alpha.md", displayPath: "p/alpha.md", historyScroll: 0.25)
  }

  /// The page PH1 expects of window 10 previewing `row`.
  private var previewPages: [Int64: PageHostSeam.Page] {
    [
      10: PageHostSeam.Page(
        kind: .preview, document: row.document, statusbarName: row.name,
        statusbarPath: row.displayPath, historyScroll: row.historyScroll)
    ]
  }

  /// PH1: a window of `previews` hosts a preview page of its row's document, with the row's name,
  /// display path and saved scroll.
  func testAPreviewWindowHostsAPreviewPageOfItsRow() {
    let pages = PageHostSeam.pages(previews: [10: row], inPlace: [:])
    XCTAssertEqual(
      pages, previewPages,
      "a preview row must host one preview page of its document in its window, carrying the"
        + " row's name, display path and saved scroll; empty means the row hosts no page")
  }

  /// PH2: a window of `inPlace` hosts an edit-in-place page of its document, with no statusbar
  /// name or path and no saved scroll, since those are an edit pane's.
  func testAnEditInPlaceWindowHostsAnEditInPlacePageOfItsDocument() {
    let pages = PageHostSeam.pages(previews: [:], inPlace: [11: doc])
    let want: [Int64: PageHostSeam.Page] = [
      11: PageHostSeam.Page(
        kind: .editInPlace, document: doc, statusbarName: nil, statusbarPath: nil,
        historyScroll: nil)
    ]
    XCTAssertEqual(
      pages, want,
      "an edit-in-place document must host one edit-in-place page of it in its window, with no"
        + " statusbar name, path or saved scroll; a .preview kind would give its pane a preview's"
        + " keyboard, wheel and links")
  }

  /// PH3: a window in both maps hosts its preview, as `PaneModeSeam` calls its pane a preview
  /// pane.
  func testAWindowInBothHostsThePreview() {
    let pages = PageHostSeam.pages(previews: [10: row], inPlace: [10: otherDoc])
    XCTAssertEqual(
      pages, previewPages,
      "a window in both previews and inPlace must host its preview page; an edit-in-place page"
        + " of the other document means the in-place entry overwrote the preview")
  }

  /// PH4: a preview's web view keeps the keyboard while it is first responder, which no click
  /// makes it, and an edit-in-place page gives it back to the container, so every key reaches
  /// Neovim.
  func testOnlyAPreviewPageKeepsTheKeyboard() {
    XCTAssertTrue(
      PageHostSeam.Kind.preview.keepsKeyboard,
      "a preview page must keep the keyboard while its web view is first responder, so arrow"
        + " keys scroll it")
    XCTAssertFalse(
      PageHostSeam.Kind.editInPlace.keepsKeyboard,
      "an edit-in-place page must give the keyboard back, so typed keys reach Neovim")
  }

  /// PH5: a wheel over a preview pane goes on to Neovim, and none over an edit-in-place pane
  /// does, its page owning scrolling.
  func testOnlyAPreviewPageForwardsAScrollToNeovim() {
    XCTAssertTrue(
      PageHostSeam.Kind.preview.forwardsScroll,
      "a wheel over a preview pane that reaches the container must go on to Neovim, as it does"
        + " for any pane but an edit-in-place one")
    XCTAssertFalse(
      PageHostSeam.Kind.editInPlace.forwardsScroll,
      "a wheel over an edit-in-place pane must not reach Neovim, which would move its cursor")
  }

  /// PH6: a clicked local file previews in a preview pane, and takes a declined file's fate in an
  /// edit-in-place page, which previewing would turn into a preview pane.
  func testOnlyAPreviewPagePreviewsALinkedFile() {
    XCTAssertTrue(
      PageHostSeam.Kind.preview.previewsLinkedFiles,
      "a clicked local file must preview in a preview pane")
    XCTAssertFalse(
      PageHostSeam.Kind.editInPlace.previewsLinkedFiles,
      "a clicked local file must not preview in an edit-in-place page, which would turn its"
        + " pane into a preview pane and drop its mode")
  }

  /// PH7: a press over a preview pane goes on to Neovim, and none over an edit-in-place pane
  /// does, its page taking its clicks.
  func testOnlyAPreviewPageForwardsAPressToNeovim() {
    XCTAssertTrue(
      PageHostSeam.Kind.preview.forwardsPress,
      "a press over a preview pane that reaches the container must go on to Neovim, which places"
        + " its scratch grid's cursor")
    XCTAssertFalse(
      PageHostSeam.Kind.editInPlace.forwardsPress,
      "a press over an edit-in-place pane outside its page, as on its statusbar strip, must not"
        + " reach Neovim, which would place the cursor at a cell of the grid the page hides")
  }

  /// PH8: a preview's page follows every clicked link, and an edit-in-place page follows none
  /// clicked with Option, whose press puts the cursor inside the link.
  func testAnEditInPlacePageFollowsNoLinkClickedWithOption() {
    let cases: [(kind: PageHostSeam.Kind, option: Bool, want: Bool)] = [
      (.preview, false, true), (.preview, true, true),
      (.editInPlace, false, true), (.editInPlace, true, false),
    ]
    for c in cases {
      XCTAssertEqual(
        c.kind.followsLink(option: c.option), c.want,
        "a \(c.kind) page clicked on a link with Option \(c.option ? "held" : "up") must"
          + " \(c.want ? "" : "not ")follow it: an edit-in-place page that follows an"
          + " Option-click leaves the file its cursor was just put in, and one that follows no"
          + " plain click loses its links")
    }
  }
}
