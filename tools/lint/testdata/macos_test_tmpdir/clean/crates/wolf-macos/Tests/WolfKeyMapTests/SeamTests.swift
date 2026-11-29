import Foundation

/// A directory under `TEST_TMPDIR`.
struct SeamProbe {
  // never FileManager.default.temporaryDirectory
  /// reads env["TEST_TMPDIR"]
  func probe(_ paths: Paths) -> String {
    let message = "premise: TEST_TMPDIR is set"
    let n = paths.temporaryDirectoryName
    return message + n + NSTemporaryDirectory()
  }
}
