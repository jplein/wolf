import Foundation

func viewScratch() -> URL {
  let dir = FileManager.default.temporaryDirectory
  return dir
}
