// End Session's alert: when a refused end offers to end the session anyway, and what it says.

import XCTest

@testable import WolfKeyMap

/// `EndSessionSeam.prompt`, the alert a refused End Session shows, from the server's answer.
final class EndSessionSeamTests: XCTestCase {

  /// The session's title every case passes.
  private let title = "~/proj"

  /// M5a: an end that ended, or one refused because Neovim waits on the user, prompts nothing,
  /// and neither does an answer with no reason; an unsaved buffer prompts to end anyway.
  func testPromptOnlyForAReasonTheUserCanOverride() {
    XCTAssertNil(
      EndSessionSeam.prompt(
        ended: true, unsaved: false, waiting: false, programs: [], title: title),
      "an end that ended must prompt nothing: its tab closes")
    XCTAssertNil(
      EndSessionSeam.prompt(
        ended: false, unsaved: true, waiting: true, programs: ["sleep"], title: title),
      "an end refused because Neovim waits on the user must prompt nothing, even with unsaved"
        + " changes and a running program: a prompt means a forced end would discard the"
        + " answer the user owes Neovim")
    XCTAssertNil(
      EndSessionSeam.prompt(
        ended: false, unsaved: false, waiting: false, programs: [], title: title),
      "an answer with no reason must prompt nothing")

    let prompt = EndSessionSeam.prompt(
      ended: false, unsaved: true, waiting: false, programs: [], title: title)
    XCTAssertEqual(
      prompt?.message, "End the session \(title)?",
      "an end refused for unsaved changes must ask to end the session by its title; nil means"
        + " no prompt, so the user cannot force the end")
    XCTAssertEqual(
      prompt?.detail, "Its unsaved changes will be lost.",
      "the prompt must say the unsaved changes will be lost, and name no program")
  }

  /// M5b: an end refused for running programs prompts with each program named.
  func testPromptNamesTheRunningPrograms() {
    let programs = ["sleep", "make"]
    let prompt = EndSessionSeam.prompt(
      ended: false, unsaved: false, waiting: false, programs: programs, title: title)
    let detail = prompt?.detail ?? ""
    for program in programs {
      XCTAssertTrue(
        detail.contains(program),
        "the prompt must name the running program \(program); its detail reads \"\(detail)\""
          + " (empty when there is no prompt)")
    }
    XCTAssertFalse(
      detail.contains("unsaved"),
      "with nothing unsaved the prompt must not warn of unsaved changes; it reads \"\(detail)\"")
  }
}
