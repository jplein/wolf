import Foundation

func scratchDirectory(_ name: String) -> String {
  let env = ProcessInfo.processInfo.environment
  let base = env["TEST_TMPDIR"] ?? NSTemporaryDirectory()
  return (base as NSString).appendingPathComponent(name)
}
