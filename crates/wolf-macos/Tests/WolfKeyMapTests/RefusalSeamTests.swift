// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class RefusalSeamTests: XCTestCase {

  /// MK1. Only a live Neovim shows a refusal in its toast: a stalled or dead one is under its
  /// overlay, which says why, and an echo queued to it would show after a restart.
  func testOnlyAnAliveNeovimShowsARefusal() {
    let rows: [(liveness: NvimLiveness, shows: Bool, why: String)] = [
      (.alive, true, "a live Neovim, whose toast the user sees in context"),
      (.notResponding, false, "a stalled Neovim, under the stall overlay"),
      (.dead, false, "a dead Neovim, under the crash overlay"),
    ]
    for row in rows {
      XCTAssertEqual(
        RefusalSeam.showsInToast(row.liveness), row.shows,
        "showsInToast(\(row.liveness)), \(row.why), must be \(row.shows). True for a stalled or "
          + "dead Neovim queues an echo that shows out of context after a restart; false for a "
          + "live one leaves the refusal in the log alone, where no user sees it")
    }
  }
}
