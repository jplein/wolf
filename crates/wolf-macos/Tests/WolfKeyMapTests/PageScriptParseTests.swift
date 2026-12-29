// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import JavaScriptCore
import XCTest

@testable import WolfKeyMap

/// Every page script wolf-ffi hands a page parses: a page that cannot parse a script runs none of
/// it and says nothing, so the page logic it installs would be missing with no error to read.
///
/// Each script is parsed in a `JSContext` as the body of an async function, built through
/// `Object.getPrototypeOf(async function () {}).constructor`, which parses its body and runs
/// none of it, and takes `return` and `await` as `callAsyncJavaScript` does. Any exception the
/// context raises, a `SyntaxError` among them, fails the script.
///
/// | ID | Test |
/// | --- | --- |
/// | KS1 | `testEveryPageScriptParses` |
final class PageScriptParseTests: XCTestCase {

  /// KS1. The active range's page logic, the preview's patch, the DOM measure, the swap, the
  /// parts' and the calls' scripts, and the scenario of each active-range fixture the bridge
  /// names each parse with no exception.
  func testEveryPageScriptParses() {
    let names = wolf_ffi_active_range_fixture_names().map { $0.as_str().toString() }
    XCTAssertFalse(
      names.isEmpty,
      "premise: wolf_ffi_active_range_fixture_names() named no fixture, so no scenario is parsed")
    var scripts: [(String, String)] = [
      ("wolf_ffi_active_range_script()", wolf_ffi_active_range_script().toString()),
      ("wolf_ffi_preview_patch_js()", wolf_ffi_preview_patch_js().toString()),
      ("wolf_ffi_dom_measure_script()", wolf_ffi_dom_measure_script().toString()),
      ("wolf_ffi_swap_script()", wolf_ffi_swap_script().toString()),
    ]
    for check in ["tree", "layout", "cost"] {
      scripts.append(
        ("wolf_ffi_parts_script(\"\(check)\")", wolf_ffi_parts_script(check).toString()))
    }
    for check in ["cost", "swap"] {
      scripts.append(
        ("wolf_ffi_calls_script(\"\(check)\")", wolf_ffi_calls_script(check).toString()))
    }
    for name in names {
      scripts.append(
        (
          "wolf_ffi_active_range_scenario(\"\(name)\")",
          wolf_ffi_active_range_scenario(name).toString()
        ))
    }

    guard let context = JSContext() else {
      XCTFail("premise: JavaScriptCore made no context")
      return
    }
    var errors: [String] = []
    context.exceptionHandler = { _, exception in
      errors.append(exception?.toString() ?? "an exception with no value")
    }
    let parse = context.evaluateScript(
      """
      (function (body) {
        const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
        new AsyncFunction(body);
        return 'parsed';
      })
      """)
    guard errors.isEmpty, let parse, parse.isObject else {
      XCTFail("premise: the context must build the parser with no exception; it raised \(errors)")
      return
    }
    for (name, script) in scripts {
      guard !script.isEmpty else {
        XCTFail("premise: \(name) answered no script, so there is nothing to parse")
        continue
      }
      errors = []
      let answer = parse.call(withArguments: [script])?.toString()
      XCTAssertTrue(
        errors.isEmpty && answer == "parsed",
        "\(name), \(script.utf8.count) bytes, must parse as an async function's body; the"
          + " context raised \(errors) and the parser answered \(answer ?? "nil"). A"
          + " SyntaxError means a page given the script runs none of it")
    }
  }
}
