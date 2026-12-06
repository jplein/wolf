// The searchable list every overlay is built on: layout, search bar, keys and selection.

import AppKit
import WolfKeyMap

/// The layout constants of `PickerListView`, outside it because a generic type
/// cannot hold a stored static.
enum PickerList {
  /// Maximum ranked rows materialized into the list (mirrors wolf-gnome's
  /// `PICKER_MAX_ROWS`).
  static let maxRows = 200
  /// Panel width in points (parity with gnome's `overlay_list::PANEL_WIDTH`).
  static let panelWidth: CGFloat = 600
  /// Initial panel height used only for the view's starting frame; the live
  /// height is content-driven (just the search field when empty, growing with
  /// the results up to `maxListHeight`).
  static let panelHeight: CGFloat = 400
  /// Maximum height of the results list before it scrolls. The panel is only as
  /// tall as its content: the search field alone when empty, then the field plus
  /// the results (capped here) once rows appear.
  static let maxListHeight: CGFloat = 360
  /// Inner padding around the search field + list.
  static let padding: CGFloat = 8
  /// Extra vertical padding added to the measured font/icon height to form each
  /// list row's height, so the selection highlight has comfortable breathing
  /// room around the (vertically centered) content.
  static let rowVerticalPadding: CGFloat = 10
  /// Point size of the (larger) search field font.
  static let searchFontSize: CGFloat = 20
  /// The (larger) search field font.
  static let searchFont = NSFont.systemFont(ofSize: searchFontSize)
  /// Vertical breathing room added to the search font's line height to form the
  /// search bar's height, so ascenders/descenders (e.g. the stem of "p") are
  /// never clipped. We render the search bar as a plain container (magnifier +
  /// borderless text field) rather than an `NSSearchField`, because the search
  /// cell's text rect is capped to the standard control height and clips a large
  /// font regardless of the field's height.
  static let searchFieldVerticalPadding: CGFloat = 14
  /// The search bar's explicit height: the font's line height plus breathing room.
  static var searchFieldHeight: CGFloat {
    NSLayoutManager().defaultLineHeight(for: searchFont).rounded(.up)
      + searchFieldVerticalPadding
  }
  /// Horizontal inset of the magnifier (and the text field's trailing edge)
  /// within the search bar.
  static let searchBarHInset: CGFloat = 8
  /// Point size of the magnifier symbol.
  static let magnifierSize: CGFloat = 18
  /// Corner radius of the floating panel.
  static let cornerRadius: CGFloat = 8
  /// Corner radius of the rounded search bar.
  static let searchBarCornerRadius: CGFloat = 8
  /// Reuse identifier for the list's cells.
  static let cellIdentifier = NSUserInterfaceItemIdentifier("PickerListCell")
}

/// A floating overlay's searchable list: a search bar over a table of rows.
///
/// The overlay gives it a row source, which maps the typed query to the rows to
/// list, a display closure, which draws one row and which the table calls only for
/// the rows it lays out, and an activation closure, run with the chosen row before
/// the list closes. Keyboard focus stays in the search field so typing keeps
/// filtering; Up/Down move the list selection, Enter activates the selection, Esc
/// closes. All state is plain main-thread properties (every method runs on the
/// AppKit main thread).
final class PickerListView<Row>: NSView, NSTableViewDataSource, NSTableViewDelegate,
  NSTextFieldDelegate
{
  /// The panel host that presents/dismisses/refits this list's floating child
  /// window. Weak — the host is strong-held by the controller and owns the
  /// overlay holding this list (its panel's `contentView`).
  weak var host: PickerPanelHosting?
  /// Run by `close()` before the panel is dismissed, so the overlay drops its
  /// session.
  var onClose: (() -> Void)?

  /// Whether the list is currently open (visible + focused).
  private(set) var isOpen = false
  /// The rows of the last `refresh()`.
  private(set) var rows: [Row] = []

  /// The borderless text field the user types into (the "search field").
  /// Internal so tests type through its delegate.
  let searchField = NSTextField()
  /// The results table. Internal so tests read its selection and visible rows.
  let tableView = NSTableView()

  /// The row `open()` selects, clamped to the list.
  private let openSelection: Int
  /// Maps the typed query to the rows to list.
  private let rowSource: (String) -> [Row]
  /// Draws one row; called only from `tableView(_:viewFor:row:)`.
  private let display: (Row) -> PickerRow
  /// Runs with the chosen row, before the list closes.
  private let onActivate: (Row) -> Void

  /// The rounded search bar: a container holding the magnifier + text field. We
  /// build it ourselves (rather than an `NSSearchField`) so a large font is never
  /// clipped and the magnifier/text alignment is under our control.
  private let searchContainer = PickerChrome.searchBarBackdrop(
    cornerRadius: PickerList.searchBarCornerRadius)
  private let magnifierView = NSImageView()
  private let scrollView = NSScrollView()
  /// The panel's full-bleed background, behind every other subview.
  private let backdrop = PickerChrome.panelBackdrop(cornerRadius: PickerList.cornerRadius)

  /// The query used by the previous `refresh()`, deciding reset-vs-preserve.
  private var lastQuery: String?
  /// Whether the next `refresh()` is the one `open()` runs, which selects
  /// `openSelection`. Cleared after that refresh.
  private var isInitialOpen = false

  /// Leading inset that aligns a row's icon with the search magnifier. The search
  /// bar and the row cells share the same leading edge (both inset by `padding`
  /// from the panel), so a row icon at the magnifier's container-inset lines up
  /// with the magnifier.
  private var iconLeadingInset: CGFloat { PickerList.searchBarHInset }
  /// The shared text column: the leading inset (from the search bar / a row cell's
  /// leading edge) where BOTH a row's title and the search field's text begin, so
  /// they align. It sits past the row icon with a gap, so the title has padding to
  /// the right of the icon; the search field's text is anchored to the same column.
  private var labelLeadingInset: CGFloat {
    iconLeadingInset + PickerRowCellView.iconSize + PickerRowCellView.iconToTextGap
  }

  /// The scroll view's height (the results area); driven to the content height
  /// (capped at `maxListHeight`) when rows are shown.
  private var listHeightConstraint: NSLayoutConstraint!
  /// Pins the scroll view below the search field; active only when rows are shown.
  private var scrollTopConstraint: NSLayoutConstraint!
  /// Pins the panel's bottom below the scroll view; active only when rows are shown.
  private var listBottomConstraint: NSLayoutConstraint!
  /// Pins the panel's bottom directly below the search field; active when EMPTY,
  /// so the panel is just a text field with no reserved results space.
  private var emptyBottomConstraint: NSLayoutConstraint!

  /// Builds a closed list showing `placeholder` in its empty search field. `open()`
  /// selects row `openSelection`, clamped to the list; `rowSource` maps a query to
  /// the rows, `display` draws one, and `onActivate` receives the chosen row.
  init(
    placeholder: String, openSelection: Int = 0, rowSource: @escaping (String) -> [Row],
    display: @escaping (Row) -> PickerRow, onActivate: @escaping (Row) -> Void
  ) {
    self.openSelection = openSelection
    self.rowSource = rowSource
    self.display = display
    self.onActivate = onActivate
    super.init(
      frame: NSRect(x: 0, y: 0, width: PickerList.panelWidth, height: PickerList.panelHeight))
    wantsLayer = true
    layer?.cornerRadius = PickerList.cornerRadius
    layer?.borderWidth = 1
    translatesAutoresizingMaskIntoConstraints = false
    buildSubviews(placeholder: placeholder)
    applyChromeColors()
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("PickerListView is not constructed from a nib")
  }

  /// Adds the list to `overlay`, pinned to its four edges, so the overlay is
  /// exactly as large as the list.
  func embed(in overlay: NSView) {
    overlay.addSubview(self)
    NSLayoutConstraint.activate([
      topAnchor.constraint(equalTo: overlay.topAnchor),
      leadingAnchor.constraint(equalTo: overlay.leadingAnchor),
      trailingAnchor.constraint(equalTo: overlay.trailingAnchor),
      bottomAnchor.constraint(equalTo: overlay.bottomAnchor),
    ])
  }

  /// Re-applies the layer chrome colors when the effective appearance changes at
  /// runtime (the OS switches dark↔light in `auto` mode, or a forced appearance
  /// propagates from `NSApp.appearance`). Layer CGColors do NOT auto-adapt, so
  /// they are re-resolved here; the search field + its container are marked for
  /// redraw so the typed text / placeholder re-resolve their dynamic colors too.
  override func viewDidChangeEffectiveAppearance() {
    super.viewDidChangeEffectiveAppearance()
    applyChromeColors()
    searchField.needsDisplay = true
    searchContainer.needsDisplay = true
  }

  /// Assigns the panel's border colour from the dynamic system NSColor, resolved
  /// against this view's CURRENT effective appearance. A bare
  /// `NSColor.separatorColor.cgColor` resolves against whatever appearance is
  /// globally current (often stale during an appearance change), so the
  /// conversion runs inside `performAsCurrentDrawingAppearance`. Neither
  /// background needs the same handling: a `PickerChrome` material re-resolves
  /// itself.
  private func applyChromeColors() {
    effectiveAppearance.performAsCurrentDrawingAppearance {
      layer?.borderColor = NSColor.separatorColor.cgColor
    }
  }

  /// Opens the list: clears the query, presents and focuses the field, and does
  /// the initial `refresh()`, which selects `openSelection`. The overlay starts
  /// its session first, since that refresh reads it. Idempotent.
  func open() {
    if isOpen { return }
    isOpen = true
    searchField.stringValue = ""
    // Present the panel FIRST so `self.window` is the now-key panel, then focus
    // the search field within it.
    host?.presentPanel()
    window?.makeFirstResponder(searchField)
    lastQuery = nil
    isInitialOpen = true
    refresh()
  }

  /// Closes the list: runs `onClose`, orders its panel out, and returns focus to
  /// the editor. Idempotent.
  func close() {
    if !isOpen { return }
    // Tear down before dismissing: `orderOut` can re-enter `close()` via `windowDidResignKey`,
    // and the `isOpen` guard above makes that re-entry a no-op.
    isOpen = false
    onClose?()
    host?.dismissPanel()
  }

  /// Rebuilds the list from the row source for the current query. No-op when
  /// closed.
  ///
  /// The first refresh after `open()` selects `openSelection`, clamped to the
  /// list. After it, a refresh under an unchanged query (a streaming wake, not a
  /// keystroke) PRESERVES the selection index (clamped), and a changed query
  /// resets it to the top.
  func refresh() {
    guard isOpen else { return }
    let query = searchField.stringValue
    let resetToTop = (lastQuery != query)
    lastQuery = query
    let prevSelected = tableView.selectedRow >= 0 ? tableView.selectedRow : nil
    rows = rowSource(query)
    tableView.reloadData()
    updateResultsLayout()
    let initialOpen = isInitialOpen
    isInitialOpen = false
    if initialOpen {
      if !rows.isEmpty {
        select(min(openSelection, rows.count - 1))
      }
    } else if let idx = PickerSeam.restoredIndex(
      resetToTop: resetToTop, prev: prevSelected, newLen: rows.count)
    {
      select(idx)
    }
  }

  /// Moves the list selection by `delta` rows (clamped, no wrap), leaving focus
  /// on the search field so typing continues. No-op when there are no rows.
  func moveSelection(delta: Int) {
    if let next = PickerSeam.nextSelection(
      current: tableView.selectedRow, delta: delta, nRows: rows.count)
    {
      select(next)
    }
  }

  /// Hands the selected row (or the first row if none is selected) to the
  /// activation closure, then closes. With ZERO rows it is a true no-op.
  func activateSelection() {
    if rows.isEmpty { return }
    let idx = tableView.selectedRow
    let row = (idx >= 0 && idx < rows.count) ? rows[idx] : rows[0]
    onActivate(row)
    close()
  }

  // MARK: - NSTableViewDataSource / NSTableViewDelegate

  func numberOfRows(in tableView: NSTableView) -> Int {
    rows.count
  }

  func tableView(
    _ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int
  ) -> NSView? {
    let cell =
      tableView.makeView(withIdentifier: PickerList.cellIdentifier, owner: self)
      as? PickerRowCellView ?? makeCell()
    if row < rows.count {
      cell.configure(with: display(rows[row]))
    }
    return cell
  }

  // MARK: - NSControlTextEditingDelegate

  func control(
    _ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector
  ) -> Bool {
    switch commandSelector {
    case #selector(NSResponder.moveUp(_:)):
      moveSelection(delta: -1)
      return true
    case #selector(NSResponder.moveDown(_:)):
      moveSelection(delta: 1)
      return true
    case #selector(NSResponder.insertNewline(_:)):
      activateSelection()
      return true
    case #selector(NSResponder.cancelOperation(_:)):
      close()
      return true
    default:
      return false
    }
  }

  func controlTextDidChange(_ obj: Notification) {
    refresh()
  }

  // MARK: - Private

  /// Selects row `index` and scrolls it into view.
  private func select(_ index: Int) {
    tableView.selectRowIndexes(IndexSet(integer: index), byExtendingSelection: false)
    tableView.scrollRowToVisible(index)
  }

  /// Builds + lays out the search bar (magnifier + borderless text field) and the
  /// results list inside the panel. The row alignment insets are derived from the
  /// search-bar layout constants (see `iconLeadingInset` / `labelLeadingInset`).
  private func buildSubviews(placeholder: String) {
    buildSearchBar(placeholder: placeholder)

    let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("row"))
    column.resizingMask = .autoresizingMask
    tableView.addTableColumn(column)
    tableView.headerView = nil
    tableView.allowsMultipleSelection = false
    // Plain style: the inset style would indent rows and inset the selection; zero horizontal
    // spacing lines a row's icon up with the search magnifier.
    tableView.style = .plain
    tableView.intercellSpacing = NSSize(width: 0, height: tableView.intercellSpacing.height)
    tableView.dataSource = self
    tableView.delegate = self
    tableView.target = self
    tableView.doubleAction = #selector(handleDoubleClick)
    // Fixed row height sized for the icon + single title line.
    tableView.usesAutomaticRowHeights = false
    tableView.rowHeight = PickerRowCellView.rowHeight(
      iconSize: PickerRowCellView.iconSize,
      titleFont: PickerRowCellView.titleFont,
      verticalPadding: PickerList.rowVerticalPadding)

    scrollView.translatesAutoresizingMaskIntoConstraints = false
    scrollView.documentView = tableView
    scrollView.hasVerticalScroller = true
    scrollView.drawsBackground = false

    addSubview(backdrop)
    addSubview(searchContainer)
    addSubview(scrollView)

    let pad = PickerList.padding
    // `scrollView` is present only when there are rows: `updateResultsLayout` toggles these
    // constraints against `emptyBottomConstraint`, so an empty picker is just the search bar.
    scrollTopConstraint = scrollView.topAnchor.constraint(
      equalTo: searchContainer.bottomAnchor, constant: pad)
    listHeightConstraint = scrollView.heightAnchor.constraint(equalToConstant: 0)
    listBottomConstraint = bottomAnchor.constraint(
      equalTo: scrollView.bottomAnchor, constant: pad)
    emptyBottomConstraint = bottomAnchor.constraint(
      equalTo: searchContainer.bottomAnchor, constant: pad)

    NSLayoutConstraint.activate([
      backdrop.topAnchor.constraint(equalTo: topAnchor),
      backdrop.leadingAnchor.constraint(equalTo: leadingAnchor),
      backdrop.trailingAnchor.constraint(equalTo: trailingAnchor),
      backdrop.bottomAnchor.constraint(equalTo: bottomAnchor),
      searchContainer.topAnchor.constraint(equalTo: topAnchor, constant: pad),
      searchContainer.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
      searchContainer.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -pad),
      searchContainer.heightAnchor.constraint(equalToConstant: PickerList.searchFieldHeight),
      scrollView.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
      scrollView.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -pad),
    ])
    updateResultsLayout()
  }

  /// Builds the rounded search bar: a container whose leading holds the magnifier
  /// and whose remaining width is a borderless, focus-ring-less `NSTextField`. We
  /// avoid `NSSearchField` because its text cell clips a large font; here the text
  /// field sizes to its font and is vertically centered, so nothing is clipped.
  private func buildSearchBar(placeholder: String) {
    magnifierView.translatesAutoresizingMaskIntoConstraints = false
    magnifierView.image = NSImage(
      systemSymbolName: "magnifyingglass", accessibilityDescription: "Search")
    magnifierView.symbolConfiguration = NSImage.SymbolConfiguration(
      pointSize: PickerList.magnifierSize, weight: .regular)
    magnifierView.contentTintColor = .secondaryLabelColor
    magnifierView.imageScaling = .scaleProportionallyUpOrDown

    searchField.translatesAutoresizingMaskIntoConstraints = false
    searchField.delegate = self
    searchField.font = PickerList.searchFont
    searchField.placeholderString = placeholder
    searchField.isBordered = false
    searchField.isBezeled = false
    searchField.drawsBackground = false
    searchField.focusRingType = .none
    searchField.lineBreakMode = .byTruncatingTail
    searchField.usesSingleLineMode = true
    searchField.cell?.isScrollable = true

    searchContainer.addSubview(magnifierView)
    searchContainer.addSubview(searchField)

    NSLayoutConstraint.activate([
      magnifierView.leadingAnchor.constraint(
        equalTo: searchContainer.leadingAnchor, constant: PickerList.searchBarHInset),
      magnifierView.centerYAnchor.constraint(equalTo: searchContainer.centerYAnchor),
      magnifierView.widthAnchor.constraint(equalToConstant: PickerList.magnifierSize),
      magnifierView.heightAnchor.constraint(equalToConstant: PickerList.magnifierSize),
      // Align the search text with a row's title, which sits past the wider row icon.
      searchField.leadingAnchor.constraint(
        equalTo: searchContainer.leadingAnchor, constant: labelLeadingInset),
      searchField.trailingAnchor.constraint(
        equalTo: searchContainer.trailingAnchor, constant: -PickerList.searchBarHInset),
      searchField.centerYAnchor.constraint(equalTo: searchContainer.centerYAnchor),
    ])
  }

  /// Sizes the panel to its content: when there are no rows the panel is just the
  /// search field (the scroll view is hidden and its constraints are inactive, so
  /// no results space is reserved); when rows are present the scroll view is shown
  /// and sized to the content height, capped at `maxListHeight` (beyond which it
  /// scrolls).
  private func updateResultsLayout() {
    if rows.isEmpty {
      scrollView.isHidden = true
      scrollTopConstraint.isActive = false
      listHeightConstraint.isActive = false
      listBottomConstraint.isActive = false
      emptyBottomConstraint.isActive = true
    } else {
      emptyBottomConstraint.isActive = false
      let contentHeight = CGFloat(rows.count) * tableView.rowHeight
      listHeightConstraint.constant = min(contentHeight, PickerList.maxListHeight)
      scrollView.isHidden = false
      scrollTopConstraint.isActive = true
      listHeightConstraint.isActive = true
      listBottomConstraint.isActive = true
    }
    // Grow/shrink the hosting panel with the results list (capped by
    // `maxListHeight`).
    host?.refitPanel()
  }

  /// Creates a reusable row cell configured with the computed alignment insets.
  private func makeCell() -> PickerRowCellView {
    let cell = PickerRowCellView(
      iconLeadingInset: iconLeadingInset, labelLeadingInset: labelLeadingInset)
    cell.identifier = PickerList.cellIdentifier
    return cell
  }

  /// Double-clicking a row activates it.
  @objc private func handleDoubleClick() {
    activateSelection()
  }
}
