// Show Terminal, New Terminal and Kill Terminal over a real core: where the terminal lands.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// The terminal pickers and New Terminal, driven over a real core and Neovim. Neither the menu
/// nor a key window renders here, so each test calls the member `WolfWindowController` forwards
/// to, `PaneContainerView.showTerminal(_:)` or `newTerminal()`, or drives a `TerminalPickerView`
/// through its list. Which pane is active is a premise each test sets up, since the terminal
/// goes into the active pane, the drawer included
/// ([the drawer](specs/terminal-panes.md#the-drawer)).
@MainActor
final class TerminalPickerFlowTests: XCTestCase {

  /// `terminal_target::WINDOW`: show the session in the given window.
  private let targetWindow: UInt8 = 0

  /// The home directory the picker abbreviates its rows' directories against.
  private let home = FileManager.default.homeDirectoryForCurrentUser.path

  /// Opens the drawer and waits until a session other than `except` shows in its strip as the
  /// active pane and core reports the drawer's window; the session, or 0 with the test failed.
  private func openDrawer(_ fixture: TerminalViewFixture, except: Set<UInt64> = []) -> UInt64 {
    let handle = fixture.handle
    let container = fixture.container
    handle.toggle_terminal()
    var session: UInt64 = 0
    let opened = fixture.wake {
      session = Array(handle.live_terminals()).first { !except.contains($0) } ?? 0
      guard session != 0, let view = fixture.view(showing: session) else { return false }
      return fixture.isInDrawerStrip(view) && container.activeTerminal == session
        && fixture.window(showing: session) != 0
    }
    XCTAssertTrue(
      opened,
      "premise: toggle_terminal() must show a new session in the drawer strip, focused, in a"
        + " window core reports: live \(Array(handle.live_terminals())), terminal views"
        + " \(fixture.terminalViews.map { ($0.session, $0.frame) }), active terminal"
        + " \(String(describing: container.activeTerminal)), window"
        + " \(fixture.window(showing: session))")
    return opened ? session : 0
  }

  /// Opens the user's shell in `win` and waits until the container shows it there, active;
  /// the session, or 0 with the test failed.
  private func openInWindow(_ fixture: TerminalViewFixture, _ win: Int64) -> UInt64 {
    let container = fixture.container
    let session = fixture.handle.open_terminal(win, targetWindow, "")
    let opened =
      session != 0
      && fixture.wake {
        fixture.view(showing: session) != nil && container.activeTerminal == session
      }
    XCTAssertTrue(
      opened,
      "premise: open_terminal(\(win), WINDOW, \"\") must show its session \(session) in the"
        + " active pane: active terminal \(String(describing: container.activeTerminal)), terminal"
        + " views \(fixture.terminalViews.map { $0.session })")
    return opened ? session : 0
  }

  /// Whether the drawer strip shows `session`.
  private func drawerShows(_ fixture: TerminalViewFixture, _ session: UInt64) -> Bool {
    fixture.view(showing: session).map { fixture.isInDrawerStrip($0) } ?? false
  }

  /// Show Terminal's choice, made while the drawer is the active pane, goes into the drawer and
  /// hides the terminal the drawer showed, leaving the editor pane it came from.
  func testShowTerminalsChoiceFillsTheActiveDrawer() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let editorWin = handle.active_win()

    let shown = openInWindow(fixture, editorWin)
    guard shown != 0 else { return }
    let drawer = openDrawer(fixture, except: [shown])
    guard drawer != 0 else { return }

    let picker = PickerFixture(fixture, mode: .show)
    picker.view.open()
    let ids = picker.view.list.rows.map(\.id)
    XCTAssertEqual(
      ids, [shown, drawer],
      "premise: the Show Terminal picker must list the editor's \(shown) and the drawer's"
        + " \(drawer), ascending")
    XCTAssertEqual(
      picker.view.list.tableView.selectedRow, 0,
      "premise: the picker must open on row 0, the editor's terminal \(shown)")
    guard ids == [shown, drawer] else { return }

    picker.view.list.activateSelection()
    let moved = fixture.wake { drawerShows(fixture, shown) }
    XCTAssertTrue(
      moved,
      "choosing \(shown) with the drawer active must show it in the drawer strip: terminal views"
        + " \(fixture.terminalViews.map { ($0.session, $0.frame) }), editor window \(editorWin)"
        + " shows \(handle.win_buffer(editorWin).terminal()). \(shown) still in the editor means"
        + " the choice went to another pane than the active drawer")
    guard moved else { return }
    XCTAssertTrue(
      Array(handle.live_terminals()).contains(drawer) && fixture.window(showing: drawer) == 0,
      "the drawer's own \(drawer) must be hidden and still running: live"
        + " \(Array(handle.live_terminals())), its window \(fixture.window(showing: drawer))")
    XCTAssertEqual(
      handle.win_buffer(editorWin).terminal(), 0,
      "the editor window \(editorWin) must no longer show a terminal once \(shown) moved to the"
        + " drawer; a terminal in both means it showed in two windows")
  }

  /// Show Terminal goes into the pane the view shows active, even while Neovim's current window
  /// lags it on the drawer: choosing the drawer's terminal from the editor pane moves it there
  /// and closes the drawer.
  func testShowTerminalMovesTheDrawersTerminalIntoTheViewsActivePane() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let container = fixture.container
    let editorWin = handle.active_win()

    let drawer = openDrawer(fixture)
    guard drawer != 0 else { return }
    let drawerWin = fixture.window(showing: drawer)
    fixture.terminalChord("k", to: drawer)
    let up = fixture.wake { container.activeTerminal == nil && handle.active_win() == editorWin }
    XCTAssertTrue(
      up,
      "premise: <C-w>k in the drawer must focus the editor window \(editorWin): active window"
        + " \(handle.active_win()), active terminal"
        + " \(String(describing: container.activeTerminal))")
    guard up else { return }

    // No wake between the two: the view's active pane stays the editor, Neovim's is the drawer.
    handle.focus_win(drawerWin)
    XCTAssertNil(
      container.activeTerminal,
      "premise: with no wake since focus_win, the view's active pane must still be the editor")
    container.showTerminal(drawer)

    let moved = fixture.wake {
      container.drawerPane == nil && handle.win_buffer(editorWin).terminal() == drawer
    }
    XCTAssertTrue(
      moved,
      "showTerminal(\(drawer)) from the editor pane must move it into the editor window"
        + " \(editorWin) and close the drawer: drawer pane"
        + " \(String(describing: container.drawerPane)), editor shows"
        + " \(handle.win_buffer(editorWin).terminal()). The drawer kept with \(drawer) in it means"
        + " the terminal went to Neovim's current window, the drawer \(drawerWin), not the pane"
        + " the view shows active")
    guard moved else { return }
    XCTAssertEqual(
      container.activeTerminal, drawer,
      "the editor pane now showing \(drawer) must be active, its terminal taking the keys")
  }

  /// New Terminal opens a new terminal in the active pane: the editor pane when it is active,
  /// and the drawer when the drawer is, where it hides the drawer's terminal.
  func testNewTerminalOpensInTheActivePaneAndInTheActiveDrawer() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let container = fixture.container
    let editorWin = handle.active_win()
    XCTAssertTrue(
      Array(handle.live_terminals()).isEmpty,
      "premise: a fresh tab must run no terminal: \(Array(handle.live_terminals()))")

    container.newTerminal()
    var first: UInt64 = 0
    let inEditor = fixture.wake {
      first = handle.win_buffer(editorWin).terminal()
      return first != 0 && container.activeTerminal == first
    }
    XCTAssertTrue(
      inEditor,
      "newTerminal() with the editor active must open a terminal in the editor window"
        + " \(editorWin), active: it shows \(first), active terminal"
        + " \(String(describing: container.activeTerminal)), live"
        + " \(Array(handle.live_terminals())). No live terminal means New Terminal opened none;"
        + " one in the drawer that it toggled the drawer")
    guard inEditor else { return }

    let drawer = openDrawer(fixture, except: [first])
    guard drawer != 0 else { return }
    container.newTerminal()
    var second: UInt64 = 0
    let inDrawer = fixture.wake {
      second =
        fixture.terminalViews.first { fixture.isInDrawerStrip($0) }?.session ?? 0
      return second != 0 && second != first && second != drawer
    }
    XCTAssertTrue(
      inDrawer,
      "newTerminal() with the drawer active must open a new terminal in the drawer strip: it"
        + " shows \(second), the editor's is \(first), the drawer's was \(drawer), and the editor"
        + " window shows \(handle.win_buffer(editorWin).terminal()). The editor showing a new"
        + " one means New Terminal went to an editor pane rather than the active drawer")
    guard inDrawer else { return }
    XCTAssertTrue(
      Array(handle.live_terminals()).contains(drawer) && fixture.window(showing: drawer) == 0,
      "the drawer's own \(drawer) must be hidden and still running: live"
        + " \(Array(handle.live_terminals())), its window \(fixture.window(showing: drawer))")
    XCTAssertEqual(
      handle.win_buffer(editorWin).terminal(), first,
      "the editor window \(editorWin) must still show its terminal \(first)")
  }

  /// The Kill Terminal picker lists the tab's terminals, the hidden one included, each by its
  /// name, directory and running program, and its choice hangs that terminal up alone.
  func testKillTerminalsPickerListsTheTabsTerminalsAndHangsUpTheChosenOne() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    let handle = fixture.handle
    let editorWin = handle.active_win()

    let hidden = openInWindow(fixture, editorWin)
    guard hidden != 0 else { return }
    let shown = openInWindow(fixture, editorWin)
    guard shown != 0 else { return }
    // terminal_list()'s items die with its vec, so the poll copies their fields out at once.
    // See crates/wolf-ffi/src/README.md#crossing-the-boundary
    var listed: [(cwd: String, running: Bool)] = []
    let settled = fixture.wake {
      listed = handle.terminal_list().map { (cwd: $0.cwd().toString(), running: $0.running()) }
      return listed.count == 2 && listed.allSatisfy { !$0.cwd.isEmpty && !$0.running }
    }
    XCTAssertTrue(
      settled,
      "premise: both shells must report a directory and sit at a prompt: terminal_list reads"
        + " \(listed), live \(Array(handle.live_terminals()))")
    guard settled else { return }

    let picker = PickerFixture(fixture, mode: .kill)
    picker.view.open()
    let rows = picker.view.list.rows
    // The core's first and second terminals, both of the user's shell.
    let want = [(hidden, "sh"), (shown, "sh (2)")].map { id, name in
      TerminalPickerSeam.title(
        TerminalPickerSeam.Terminal(
          id: id, name: name, cwd: handle.terminal_cwd(id).toString(), running: false),
        home: home)
    }
    XCTAssertEqual(
      rows.map(\.id), [hidden, shown],
      "the Kill Terminal picker must list the hidden \(hidden) and the shown \(shown),"
        + " ascending; a missing id means it lists only the terminals a window shows")
    XCTAssertEqual(
      rows.map(\.title), want,
      "each row must read its terminal's name, sh then sh (2), its directory and no running"
        + " program: got \(rows.map(\.title)), want \(want). A bare name means the directory was"
        + " lost on the way from terminal_list, and sh for \(shown) that the row reads the"
        + " program")
    guard rows.map(\.id) == [hidden, shown] else { return }
    XCTAssertEqual(
      picker.view.list.tableView.selectedRow, 0,
      "premise: the picker must open on row 0, the hidden terminal \(hidden)")

    picker.view.list.activateSelection()
    let killed = fixture.wake { !Array(handle.live_terminals()).contains(hidden) }
    XCTAssertTrue(
      killed,
      "choosing \(hidden) in the Kill Terminal picker must hang it up: live"
        + " \(Array(handle.live_terminals())), editor window shows"
        + " \(handle.win_buffer(editorWin).terminal()). \(hidden) in the editor means the"
        + " choice showed it instead")
    XCTAssertTrue(
      Array(handle.live_terminals()).contains(shown),
      "killing \(hidden) must leave \(shown) running: live \(Array(handle.live_terminals()))")
  }

  /// On a tab with no terminal, neither picker opens, so no empty list takes the keys.
  func testATerminalPickerOpensNothingOnATabWithNoTerminal() {
    guard let fixture = TerminalViewFixture() else { return }
    defer { fixture.shutdown() }
    XCTAssertTrue(
      Array(fixture.handle.live_terminals()).isEmpty,
      "premise: a fresh tab must run no terminal: \(Array(fixture.handle.live_terminals()))")

    for mode in [TerminalPickerSeam.Mode.show, .kill] {
      let picker = PickerFixture(fixture, mode: mode)
      picker.view.open()
      XCTAssertFalse(
        picker.view.list.isOpen,
        "the \(mode) picker opened over a tab with no terminal, listing"
          + " \(picker.view.list.rows.count) rows: it must refuse and open nothing")
    }
  }
}

/// A `TerminalPickerView` over a fixture's core and container, hosted offscreen as a panel
/// holds a picker, and kept alive with its window for the test.
@MainActor
private final class PickerFixture {
  let view: TerminalPickerView
  let renderer: OffscreenRenderer

  init(_ fixture: TerminalViewFixture, mode: TerminalPickerSeam.Mode) {
    view = TerminalPickerView(
      handle: fixture.handle, paneContainer: fixture.container, mode: mode)
    renderer = OffscreenRenderer(
      hosting: view, size: NSSize(width: PickerList.panelWidth, height: PickerList.panelHeight))
  }
}
