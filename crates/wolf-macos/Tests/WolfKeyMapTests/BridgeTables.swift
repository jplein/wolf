// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import Foundation

@testable import WolfKeyMap

/// The name of every discriminant module of `crates/wolf-ffi/src/discriminants.rs`, as the linked
/// Rust reports them.
func rustDiscriminantTables() -> [String] {
  wolf_ffi_discriminant_tables().map { $0.as_str().toString() }
}

/// The names of the constants of discriminant module `table`, as the linked Rust reports them;
/// empty when no module has that name.
func rustDiscriminantNames(_ table: String) -> [String] {
  wolf_ffi_discriminant_names(table).map { $0.as_str().toString() }
}

/// The first value past discriminant module `table`'s constants, which no case of its mirror
/// holds. A module a decoder reads is numbered from `0` with no gap, so this is its constant
/// count, and a constant appended in Rust moves it.
func firstUnknownDiscriminant(_ table: String) -> UInt8 {
  UInt8(rustDiscriminantNames(table).count)
}

/// The constant a mirror's case names, its name in upper snake case: `noAnswer` is
/// `NO_ANSWER`.
func bridgeConstantName(_ caseName: String) -> String {
  var name = ""
  for ch in caseName {
    if ch.isUppercase {
      name += "_"
    }
    name.append(ch)
  }
  return name.uppercased()
}
