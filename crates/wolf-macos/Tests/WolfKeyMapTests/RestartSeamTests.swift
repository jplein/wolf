// What a route does with a session whose server runs another version of Wolf.

import XCTest

@testable import WolfKeyMap

/// `RestartSeam`: when a route restarts its session after its tab's attach met another version,
/// and what the restart's answer leads it to. The VR cases share their ids and rows with
/// wolf-gnome's `session_ui.rs`.
final class RestartSeamTests: XCTestCase {

  /// The folder every case names.
  private let folder = "~/proj"

  /// `RestartSeam.step` of an answer that came, unforced unless `forced`.
  private func step(
    ended: Bool, unsaved: Bool, waiting: Bool, programs: [String], forced: Bool = false
  ) -> RestartSeam.Step {
    RestartSeam.step(
      ended: ended, unsaved: unsaved, waiting: waiting, programs: programs, error: "",
      forced: forced, folder: folder)
  }

  /// VR1: a route restarts the session only when its attach met another version and it has not
  /// restarted the session yet.
  func testARouteRestartsASessionOfAnotherVersionOnce() {
    let rows: [(otherVersion: Bool, restarted: Bool, want: Bool, why: String)] = [
      (
        false, false, false,
        "an attach that failed for another reason must not restart the session; true means a"
          + " server that refused for any reason is ended"
      ),
      (
        true, false, true,
        "an attach that met another version, by a route that has not restarted the session,"
          + " must restart it; false leaves the tab unopened with no way back"
      ),
      (
        true, true, false,
        "an attach that met another version again, after the route restarted the session, must"
          + " not restart it again; true restarts a session for ever"
      ),
      (
        false, true, false,
        "an attach that failed for another reason after a restart must not restart again"
      ),
    ]
    for row in rows {
      XCTAssertEqual(
        RestartSeam.restarts(otherVersion: row.otherVersion, restarted: row.restarted), row.want,
        "restarts(otherVersion: \(row.otherVersion), restarted: \(row.restarted)): \(row.why)")
    }
  }

  /// VR2: a restart that ended attaches, forced or not; one that got no answer refuses, saying
  /// the restart failed and why.
  func testARestartThatEndedAttachesAndOneThatFailedRefusesSayingWhy() {
    for forced in [false, true] {
      XCTAssertEqual(
        step(ended: true, unsaved: false, waiting: false, programs: [], forced: forced),
        .attach,
        "a restart (forced \(forced)) that ended must attach the tab; a refusal or a prompt"
          + " leaves a restarted session with no tab")
    }
    XCTAssertEqual(
      RestartSeam.step(
        ended: false, unsaved: false, waiting: false, programs: [], error: "boom", forced: false,
        folder: folder),
      .refuse("Session not opened for ~/proj: restarting it failed: boom"),
      "a restart that got no answer must refuse, naming the folder and saying the restart failed"
        + " and why")
  }

  /// VR3: an unforced restart refused for an unsaved buffer or running programs asks to restart
  /// the session anyway, naming what a restart loses.
  func testARestartRefusedForUnsavedWorkPromptsNamingIt() {
    let rows: [(name: String, unsaved: Bool, programs: [String], detail: String)] = [
      (
        "an unsaved buffer", true, [],
        "It was started by another version of Wolf.\nIts unsaved changes will be lost."
      ),
      (
        "running programs", false, ["sleep", "top"],
        "It was started by another version of Wolf.\nStill running: sleep, top."
      ),
      (
        "an unsaved buffer and running programs", true, ["sleep", "top"],
        "It was started by another version of Wolf.\nIts unsaved changes will be lost.\n"
          + "Still running: sleep, top."
      ),
    ]
    for row in rows {
      XCTAssertEqual(
        step(ended: false, unsaved: row.unsaved, waiting: false, programs: row.programs),
        .prompt(
          EndSessionSeam.Prompt(message: "Restart the session ~/proj?", detail: row.detail)),
        "an unforced restart refused for \(row.name) must ask to restart the session by its"
          + " folder, saying another version started it and what a restart loses; a refusal"
          + " gives the person no way to restart it, and End Session's message asks the wrong"
          + " question")
    }
  }

  /// VR4: a restart refused while Neovim waits, a forced one that did not end, and an unforced
  /// one refused for no reason refuse with no prompt.
  func testARestartNoPromptCanForceRefuses() {
    let rows:
      [(name: String, unsaved: Bool, waiting: Bool, programs: [String], forced: Bool, text: String)] =
        [
          (
            "an unforced restart refused while Neovim waits, with unsaved work and a program", true,
            true, ["sleep"], false,
            "Session not opened for ~/proj: it runs another version of Wolf, and its Neovim waits"
              + " on an answer"
          ),
          (
            "a forced restart that did not end, with unsaved work", true, false, [], true,
            "Session not opened for ~/proj: it runs another version of Wolf, and it did not end"
          ),
          (
            "an unforced restart that did not end, with no reason", false, false, [], false,
            "Session not opened for ~/proj: it runs another version of Wolf, and it did not end"
          ),
        ]
    for row in rows {
      XCTAssertEqual(
        step(
          ended: false, unsaved: row.unsaved, waiting: row.waiting, programs: row.programs,
          forced: row.forced),
        .refuse(row.text),
        "\(row.name) must refuse with no prompt, naming the folder and why; a prompt after a"
          + " forced restart asks again for what was already forced, and one while Neovim waits"
          + " discards the answer it owes")
    }
  }

  /// VR5: a route whose restart the person cancelled refuses, saying the session runs another
  /// version.
  func testACancelledRestartRefusesNamingTheOtherVersion() {
    XCTAssertEqual(
      RestartSeam.cancelled(folder),
      "Session not opened for ~/proj: it runs another version of Wolf",
      "a route whose restart the person cancelled must refuse, naming the folder and saying the"
        + " session runs another version; no reason leaves the person guessing why no tab opened"
    )
  }
}
