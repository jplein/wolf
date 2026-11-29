import Foundation

func seamScratch() -> String {
  let env = ProcessInfo.processInfo.environment
  let tmp = env["TEST_TMPDIR"] ?? ""
  let raw = getenv("TEST_TMPDIR")
  return tmp + String(cString: raw!)
}
