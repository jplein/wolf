# wolf-macos/Sources/WolfMacOS/Pickers

The floating pickers, the file picker, the buffer picker and the command palette, and what they share: the child panel and its host, the backdrop chrome, and the row and its cell, with the file picker's wake bridge. The directory compiles into the [`WolfMacOS`](../README.md) module, not a module of its own.

The pure decisions these views act on, such as [`PickerSeam`](../../WolfKeyMap/README.md#pickerseamswift), [`PaletteSeam`](../../WolfKeyMap/README.md#paletteseamswift) and [`PickerPanelSeam`](../../WolfKeyMap/README.md#pickerpanelseamswift), are in [`WolfKeyMap/`](../../WolfKeyMap/README.md).

## Files

#### `BufferPickerView.swift`

Purpose: The floating buffer picker — a search field plus a results list backed by an `FfiBufferPicker` session, hosted in a picker panel. `BufferPickerRow` carries the chosen buffer's label, handle and modified flag out through `onActivate`, which the controller uses to switch the active pane.

**Public API**

- `open()` / `close()` — idempotent. `open()` snapshots a fresh session from the core's listed buffers.
- `refresh()`, `moveSelection(delta:)`, `activateSelection()` — activation calls `onActivate` and then closes; with zero rows it does nothing.
- `host` — set by `WolfWindowController` after construction. Weak, because the host owns this view as its panel's `contentView`.

**Decisions**

- The initial empty-query open preselects row 2, so a bare Return switches to the most-recently-used other buffer (telescope-style, like `Ctrl-^`). Later refreshes follow the shared `PickerSeam.restoredIndex` rule.
- Activation records no MRU; ordering comes from Neovim's buffer list.
- Candidates are fixed at open, so there is no wake bridge — `ranked()` re-filters synchronously per keystroke.
- `close()` clears `isOpen` before dismissing the panel, because `orderOut` re-enters through `windowDidResignKey`; the guard makes that re-entry a no-op.
- The panel background and the search bar are `PickerChrome` backdrops; the border alone stays a `CGColor`, which ignores appearance changes, so `viewDidChangeEffectiveAppearance()` re-resolves it inside `performAsCurrentDrawingAppearance`.

#### `CommandPaletteView.swift`

Purpose: The floating command palette — a search field plus a results list backed by an `FfiCommandPalette` session, hosted in a picker panel. `CommandPaletteRow` carries the label plus the payload for one of three actions: dispatch a static command, raise a window, or Open Folder on a recent folder.

**Public API**

- `open(otherWindows:)` — idempotent. `otherWindows` must exclude this window, which cannot switch to itself.
- `close()`, `refresh()`, `moveSelection(delta:)`, `activateSelection()` — activation records the row's MRU key, hands the row to `onActivate`, then closes.
- `host` — set by `WolfWindowController` after construction. Weak, because the host owns this view.

**Decisions**

- Candidates are fixed at open (recent dirs plus the added windows), so there is no wake bridge — `ranked()` re-filters synchronously per keystroke.
- A row whose `row_kind` discriminant does not decode is skipped rather than trapped.

**Gotchas**

- Panel hosting, close re-entrancy and appearance-driven chrome re-resolution behave as in `BufferPickerView.swift`.

#### `PickerChrome.swift`

Purpose: Builds the two `NSVisualEffectView` backdrops a picker panel is made of — the full-bleed panel background and the rounded search-bar background.

**Public API**

- `PickerChrome.panelBackdrop(cornerRadius:)` / `searchBarBackdrop(cornerRadius:)` — configured, masked subviews the caller pins with constraints.

**Decisions**

- The backdrops are materials rather than `windowBackgroundColor` and `controlBackgroundColor` fills, because when the desktop tints windows the tint lives in the material, not in the colour. The results list is an `NSTableView`, which paints its own tinted material, so a flat fill leaves the list one shade and the padding and search bar around it another. Drawing the colour live instead of freezing it into a `CGColor` does not help: measured, both are the untinted shade.
- `state` is `.active` rather than the default, which would drop the material — and the tint with it — whenever the panel is not key, which it is not while the editor behind it holds focus.
- Corners come from `maskImage`, not a layer `cornerRadius`: a behind-window material is composited outside the view's own layer, leaving a layer mask with nothing to clip.

#### `PickerPanel.swift`

Purpose: The reusable borderless, non-activating child window that hosts one transient picker overlay in front of its owning main window. Constructed and driven by `PickerPanelHost`.

**Decisions**

- Key eligibility is the only reason this subclass exists: a borderless panel cannot become key by default, and the hosted search field's field editor needs a key window to accept typing. `canBecomeMain` stays `false` — the panel is transient chrome.
- Hosting a picker in a child window rather than as a `PaneContainerView` subview is what puts it above the Markdown-preview `WKWebView`, which otherwise draws over sibling views regardless of subview order. The window server always composites a child window in front of its parent's content.

#### `PickerPanelHost.swift`

Purpose: Drives one picker's `PickerPanel` — presents it as a child window of the owning main window, sizes and positions it top-center, and funnels every dismissal into the picker's `close()`.

**Public API**

- `protocol PickerPanelHosting` — `presentPanel()` / `dismissPanel()` / `refitPanel()`, the seam a picker view calls through its weak `host`. Ownership runs the other way: controller to host to panel to picker view, all strong.
- `init(parentWindow:paneContainer:contentView:onResignKey:)` — `onResignKey` must capture the picker weakly, since the host already reaches it strongly through the panel.

**Decisions**

- `windowDidResignKey` is the single dismissal funnel for click-outside, Cmd-Tab, Mission Control, and another window activating. Adding separate paths for these duplicates it.
- `dismissPanel()` deliberately omits `makeKeyAndOrderFront` and `NSApp.activate`: a user who Cmd-Tabbed away should not be yanked back. It only hands first responder to the pane container for when the parent is next key.
- `refitPanel()` measures height by pinning a temporary width constraint and reading `fittingSize`, because AppKit has no equivalent of UIKit's `systemLayoutSizeFitting(_:withHorizontalFittingPriority:verticalFittingPriority:)`.

#### `PickerRow.swift`

Purpose: A file-agnostic value type describing one row of a picker list: an optional icon, a single-line title, and an opaque activation `payload`.

**Decisions**

- Deliberately general, so the same panel and cell back other selectors. Only the picker's `activateSelection()` interprets `payload` — for files it is the absolute path; a buffer selector would put a buffer token there.
- For files the title is the whole working-directory-relative path rather than the basename, because Neovim users expect to see paths.

#### `PickerRowCellView.swift`

Purpose: A reusable `NSTableCellView` rendering a `PickerRow` as a leading icon plus one title label, general enough to back any picker or selector.

**Public API**

- `init(iconLeadingInset:labelLeadingInset:)` — the caller derives both insets from the search-bar layout so the icon lines up with the magnifier and the text with the typed text.
- `rowHeight(iconSize:titleFont:verticalPadding:)` — the fixed list row height: the taller of icon and title line, plus padding that leaves room for descenders.

**Decisions**

- The title's first baseline is pinned slightly above the icon view's bottom edge rather than to it, because Finder icon images carry a transparent bottom margin below the drawn glyph; anchoring to the raw bottom leaves the text visibly low.

#### `PickerView.swift`

Purpose: The floating file picker: a hand-built search bar over an `NSTableView`, fed by a live `FfiFileSearch` session and presented in its own child panel.

**Public API**

- `open()` / `close()` — idempotent; `close()` drops the search session, cancelling the background traversal.
- `weak var host: PickerPanelHosting?` — set by `WolfWindowController`. Presentation, dismissal, and refit all go through it, so this view is never added to a superview.
- `refresh()` (immediate), `scheduleRefresh()` (coalesced), `moveSelection(delta:)`, and `activateSelection()` — which opens the selected row (or the first when none is selected) and closes, and is a no-op with no rows.

**Gotchas**

- Close re-entrancy and the chrome's appearance handling behave as in [`BufferPickerView.swift`](#bufferpickerviewswift).
- While open, the panel is key and the search field holds first responder, so `PaneContainerView.keyDown` never fires and keys do not reach Neovim.

#### `PickerWakeBridge.swift`

Purpose: Installs the process-global file-search wake callback so wolf-core's traversal batches reach the picker of the tab whose core fired. Same thunk shape as [`TreeWakeBridge`](../Sidebar/README.md#treewakebridgeswift).

**Public API**

- `install()` — called once at launch.

**Decisions**

- The wake requests a coalesced `scheduleRefresh()` rather than `refresh()`, so a large traversal's burst of batch wakes collapses to one re-rank per frame. A wake after the picker has closed is a no-op.
