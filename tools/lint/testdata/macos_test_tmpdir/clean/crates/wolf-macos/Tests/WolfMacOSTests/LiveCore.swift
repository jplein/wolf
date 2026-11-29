import Foundation

enum LiveCore {
  static func scratchDirectory() -> String {
    let env = ProcessInfo.processInfo.environment
    let base = env["TEST_TMPDIR"] ?? NSTemporaryDirectory()
    return base
  }
}
