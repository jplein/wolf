// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class PickerIconCacheTests: XCTestCase {

  /// A second path of a type already shown reuses its icon rather than resolving again, and a
  /// path of another type resolves its own. Counts resolves only, so which key a path maps to is
  /// `testTheTypeKeyIsTheLowercasedExtension`'s alone.
  func testASecondRowOfTheSameTypeDoesNotResolveAgain() {
    var resolved: [String] = []
    let cache = PickerIconCache<String>(resolve: { key in
      resolved.append(key)
      return "icon \(resolved.count)"
    })

    let first = cache.icon(forPath: "/p/a.md")
    let second = cache.icon(forPath: "/q/b.md")
    XCTAssertEqual(
      resolved.count, 1,
      "two .md paths resolved \(resolved.count) times (keys \(resolved)), want 1: 2 means the"
        + " second row of a type resolved its icon again, 0 that the first never resolved")
    XCTAssertEqual(
      second, first,
      "the second .md path got \(second), the first \(first): the same type must share one icon")

    let third = cache.icon(forPath: "/r/c.swift")
    XCTAssertEqual(
      resolved.count, 2,
      "after a .swift path the resolver ran \(resolved.count) times (keys \(resolved)), want 2:"
        + " 1 means the .swift path took the .md icon, as if every path had one key")
    XCTAssertNotEqual(
      third, first,
      "the .swift path got \(third), the same as the .md paths' \(first): another type must"
        + " resolve its own icon")
  }

  /// The key is the path's extension, lowercased, so one type's spellings share an icon, and a
  /// path with no extension, a dotfile and a dot in a directory name alone give the empty key.
  func testTheTypeKeyIsTheLowercasedExtension() {
    let table: [(path: String, key: String)] = [
      ("/p/a.md", "md"),
      ("/q/B.MD", "md"),
      ("/r/Makefile", ""),
      ("/u/.gitignore", ""),
      ("/a.b/c", ""),
      ("/t/x.tar.gz", "gz"),
    ]
    for (path, key) in table {
      let got = PickerIconCache<String>.typeKey(forPath: path)
      XCTAssertEqual(
        got, key,
        "typeKey(forPath: \(path)) is \"\(got)\", want \"\(key)\": a case-kept extension splits"
          + " one type's icon, and a non-empty key for a dotfile or a dotted directory gives it"
          + " a type it does not have")
    }
  }
}
