// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import XCTest

@testable import WolfKeyMap

final class CommandSeamTests: XCTestCase {

  // MARK: - every registry discriminant decodes to its own case

  func testEveryRegistryDiscriminantDecodes() {
    let end = wolf_ffi_command_kind_end()
    XCTAssertGreaterThan(end, 0, "the command_kind values read over the FFI are empty")
    for kind in 0..<end where !wolf_ffi_command_kind_retired(kind) {
      guard let decoded = CommandKind(ffi: kind) else {
        XCTFail(
          "core has a command at discriminant \(kind) that Swift cannot decode: "
            + "CommandKind lacks its case or init?(ffi:) lacks its arm")
        continue
      }
      let id = snakeCase(String(describing: decoded))
      let back = wolf_ffi_command_kind(id)
      XCTAssertEqual(
        back, kind,
        "discriminant \(kind) decodes to .\(decoded), id \(id), which Rust's command_kind "
          + "gives discriminant \(back): an arm decodes this discriminant to another "
          + "command's case, so core's command at \(kind) has no Swift case of its own. "
          + "\(UInt8.max) means no core id matches the case's name")
    }
  }

  // MARK: - a retired discriminant decodes to nil

  func testRetiredDiscriminantsDecodeToNil() {
    let retired = (0..<wolf_ffi_command_kind_end()).filter { wolf_ffi_command_kind_retired($0) }
    XCTAssertFalse(
      retired.isEmpty,
      "the FFI records no retired command_kind below the end of the values, so this test checks"
        + " nothing: the bridge lost its record, or the end over the FFI is short")
    for kind in retired {
      XCTAssertNil(
        CommandKind(ffi: kind),
        "retired discriminant \(kind), which no command holds, decodes to a case: an"
          + " init?(ffi:) arm maps it, so a sender out of step with core would run that command")
    }
  }

  // MARK: - the first discriminant past the values decodes to nil

  func testFirstOutOfRangeDiscriminantIsNil() {
    let end = wolf_ffi_command_kind_end()
    XCTAssertNil(
      CommandKind(ffi: end),
      "discriminant \(end), the end of command_kind's values, decodes to a case: Swift maps a"
        + " value core never sends, or the end over the FFI is short")
    XCTAssertNil(CommandKind(ffi: .max), "a far out-of-range discriminant -> nil")
  }

  // MARK: - each case decodes from the discriminant Rust gives its id

  func testEachCaseDecodesFromItsRustDiscriminant() {
    for kindCase in CommandKind.allCases {
      let name = String(describing: kindCase)
      let id = snakeCase(name)
      let kind = wolf_ffi_command_kind(id)
      XCTAssertEqual(
        CommandKind(ffi: kind), kindCase,
        ".\(name) is id \(id), which Rust's command_kind gives discriminant \(kind), but "
          + "init?(ffi:) decodes that to \(String(describing: CommandKind(ffi: kind))). "
          + "\(UInt8.max) means no core id matches the case's name; otherwise an arm or a "
          + "command_kind constant moved")
    }
  }

  /// The registry id a case names by the lowerCamelCase rule: `goToFile` is `go_to_file`.
  private func snakeCase(_ camel: String) -> String {
    var id = ""
    for ch in camel {
      if ch.isUppercase {
        id += "_" + ch.lowercased()
      } else {
        id.append(ch)
      }
    }
    return id
  }
}
