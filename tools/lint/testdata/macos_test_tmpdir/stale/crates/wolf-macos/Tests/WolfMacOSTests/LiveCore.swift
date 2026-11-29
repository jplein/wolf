import Foundation

enum LiveCore {
  // A comment that names env["TEST_TMPDIR"] is not a read.
  static func scratchDirectory() -> String {
    NSTemporaryDirectory()
  }
}
