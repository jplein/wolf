// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import Foundation

@testable import WolfKeyMap

/// A fresh directory `<name>-<UUID>` under `TEST_TMPDIR`, or under `NSTemporaryDirectory()`
/// when that is unset or empty, canonical as core reports paths.
func scratchDirectory(_ name: String) throws -> String {
  let env = ProcessInfo.processInfo.environment
  let base = env["TEST_TMPDIR"].flatMap { $0.isEmpty ? nil : $0 } ?? NSTemporaryDirectory()
  let made = (base as NSString).appendingPathComponent("\(name)-\(UUID().uuidString)")
  try FileManager.default.createDirectory(atPath: made, withIntermediateDirectories: true)
  return OpenFolderSeam.canonicalDirectory(made)
}
