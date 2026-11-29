import Foundation

enum LiveCore {
  static func scratchDirectory() -> String {
    let env = ProcessInfo.processInfo.environment
    let base = env["TEST_TMPDIR"] ?? NSTemporaryDirectory()
    let t = URL.temporaryDirectory
    return base + t.path
  }
}
