// A page's web view is built on a non-persistent website data store.

import WebKit
import XCTest

@testable import WolfMacOS

/// A page's `WKWebView` keeps its website data in memory. On the default, persistent store,
/// WebKit can leave a load the navigation delegate admitted unstarted while other processes load
/// pages, and the page then never finishes loading
/// (notes/crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Preview.swift.md#a-pages-data-store).
///
/// | ID | Test |
/// | --- | --- |
/// | DS1 | `testAPreviewsWebViewKeepsNoWebsiteDataOnDisk` |
@MainActor
final class PageDataStoreTests: XCTestCase {
  /// DS1. A preview's web view is built on a non-persistent website data store.
  func testAPreviewsWebViewKeepsNoWebsiteDataOnDisk() {
    guard let fixture = PreviewViewFixture() else { return }
    defer { fixture.shutdown() }
    XCTAssertFalse(
      fixture.web.configuration.websiteDataStore.isPersistent,
      "a page's web view must be built on a non-persistent website data store: on the default,"
        + " persistent one, WebKit can leave an admitted load unstarted while other processes load"
        + " pages, and the page never finishes loading")
  }
}
