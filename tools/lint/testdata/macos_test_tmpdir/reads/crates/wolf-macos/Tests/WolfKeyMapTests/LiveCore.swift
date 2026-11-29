import Foundation

func keyMapLiveCore() -> String? {
  let env = ProcessInfo.processInfo.environment
  let base = env["TEST_TMPDIR"]
  return base
}
