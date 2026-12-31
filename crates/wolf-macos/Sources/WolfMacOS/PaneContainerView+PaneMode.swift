// PaneContainerView's half of the toolbar's pane mode control: what it reads, and a click's switch.

import AppKit
import WolfKeyMap

extension PaneContainerView {
  /// What the toolbar's pane mode control reads of the active pane: the layout this view last
  /// read, its terminal panes, core's `previews()` and Neovim's current-file report, with no
  /// request to core.
  var paneModeReads: PaneModeToolbarSeam.Reads {
    let pane = activePane
    let currentFile = handle.current_file().toString()
    return PaneModeToolbarSeam.Reads(
      hasPane: pane != nil,
      drawer: pane.map { $0 == drawerPaneId } ?? false,
      terminal: activeTerminal != nil,
      preview: activePaneIsPreview,
      editsInPlace: activePaneEditsInPlace,
      currentIsPanes: !handle.is_preview_active()
        && currentFile == handle.win_buffer(activeWin).abs_path().toString(),
      markdown: handle.is_markdown_active())
  }

  /// The pane mode control's reading of the active pane, by
  /// `PaneModeToolbarSeam.reading(_:since:now:)` over `paneModeReads`, where `generation` is the
  /// snapshot's, read before the sync whose layout this view last read.
  func paneModeReading(since generation: UInt64) -> PaneModeToolbarSeam.Reading {
    let reads = paneModeReads
    return PaneModeToolbarSeam.reading(reads, since: generation, now: handle.snapshot_generation())
  }

  /// A click's switch of the active pane to `mode`, through `editSource()`, `editInPlace()` or
  /// `openPreview()`, which the View menu's Edit, Edit in Place and Preview reach. It then runs a
  /// render wake and answers its reading of the pane, as a wake's refresh takes it.
  func switchPaneMode(to mode: PaneModeToolbarSeam.Mode) -> PaneModeToolbarSeam.Reading {
    switch mode {
    case .edit: editSource()
    case .editInPlace: editInPlace()
    case .preview: openPreview()
    }
    let generation = handle.snapshot_generation()
    onRenderWake()
    return paneModeReading(since: generation)
  }
}
