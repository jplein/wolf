// The native app menu bar; every item's tag is an FFI command kind.

import AppKit
import WolfFFI
import WolfKeyMap

/// Builds and installs `NSApp.mainMenu` once. A namespace (`enum` with only static
/// members).
enum AppMenu {
  /// The FFI `command_kind` discriminants of the menu's commands, each read from
  /// `CommandKind.ffi`, which `BridgeDiscriminantTests` checks against `wolf-ffi`'s
  /// `mod command_kind`. Held in the item `tag` so `handleCommandMenuItem` can decode them
  /// with `CommandKind(ffi:)`.
  private enum Tag {
    static let newWindow = Int(CommandKind.newWindow.ffi)
    static let closeWindow = Int(CommandKind.closeWindow.ffi)
    static let quitApplication = Int(CommandKind.quitApplication.ffi)
    static let hideApplication = Int(CommandKind.hideApplication.ffi)
    static let minimizeWindow = Int(CommandKind.minimizeWindow.ffi)
    static let goToFile = Int(CommandKind.goToFile.ffi)
    static let openFile = Int(CommandKind.openFile.ffi)
    static let openFolder = Int(CommandKind.openFolder.ffi)
    static let closePane = Int(CommandKind.closePane.ffi)
    static let newBuffer = Int(CommandKind.newBuffer.ffi)
    static let resetFontSize = Int(CommandKind.resetFontSize.ffi)
    static let increaseFontSize = Int(CommandKind.increaseFontSize.ffi)
    static let decreaseFontSize = Int(CommandKind.decreaseFontSize.ffi)
    static let commandPalette = Int(CommandKind.commandPalette.ffi)
    static let copy = Int(CommandKind.copy.ffi)
    static let paste = Int(CommandKind.paste.ffi)
    static let bufferPicker = Int(CommandKind.bufferPicker.ffi)
    static let newTab = Int(CommandKind.newTab.ffi)
    static let preview = Int(CommandKind.preview.ffi)
    static let edit = Int(CommandKind.edit.ffi)
    static let terminal = Int(CommandKind.terminal.ffi)
    static let fullWidth = Int(CommandKind.fullWidth.ffi)
    static let previewInOtherPane = Int(CommandKind.previewInOtherPane.ffi)
    static let editInOtherPane = Int(CommandKind.editInOtherPane.ffi)
    static let closeTab = Int(CommandKind.closeTab.ffi)
    static let newTerminal = Int(CommandKind.newTerminal.ffi)
    static let showTerminal = Int(CommandKind.showTerminal.ffi)
    static let killTerminal = Int(CommandKind.killTerminal.ffi)
    static let renameTerminal = Int(CommandKind.renameTerminal.ffi)
    static let openRemoteFolder = Int(CommandKind.openRemoteFolder.ffi)
    static let sessions = Int(CommandKind.sessions.ffi)
    static let endSession = Int(CommandKind.endSession.ffi)
    static let toggleEditInPlace = Int(CommandKind.toggleEditInPlace.ffi)
  }

  /// The menus `install` hands back to the coordinator for what changes in them after
  /// launch: the Window submenu (rebuilt with the per-window list), the Open Recent and
  /// History submenus (rebuilt in `NSMenuDelegate.menuNeedsUpdate`), and the View menu
  /// (its Toggle Edit in Place checkmark).
  struct InstalledMenus {
    let window: NSMenu
    let openRecent: NSMenu
    /// The dynamic History menu, rebuilt from core on every `menuNeedsUpdate`.
    let history: NSMenu
    /// The View menu, whose Toggle Edit in Place checkmark `checkEditInPlace(in:handle:)` sets
    /// on every `menuNeedsUpdate`.
    let view: NSMenu
  }

  /// Installs the standard six-menu bar (App / File / Edit / View / History /
  /// Window) onto `NSApp.mainMenu`, wiring every Wolf item to `target`'s
  /// `handleCommandMenuItem(_:)`. Returns the Window, Open Recent, History and View
  /// menus so the coordinator can update what changes in them.
  static func install(target: AppDelegate) -> InstalledMenus {
    let mainMenu = NSMenu()

    mainMenu.addItem(appMenuItem(target: target))
    let openRecent = NSMenu(title: "Open Recent")
    mainMenu.addItem(fileMenuItem(target: target, openRecent: openRecent))
    mainMenu.addItem(editMenuItem(target: target))
    let viewItem = viewMenuItem(target: target)
    mainMenu.addItem(viewItem)
    // History sits BETWEEN View and Window, the conventional place for a
    // navigation menu.
    let historyItem = historyMenuItem(target: target)
    mainMenu.addItem(historyItem)
    let windowItem = windowMenuItem(target: target)
    mainMenu.addItem(windowItem)

    NSApp.mainMenu = mainMenu
    // Force-unwrap: `windowMenuItem`, `historyMenuItem` and `viewMenuItem` always set a submenu.
    return InstalledMenus(
      window: windowItem.submenu!, openRecent: openRecent, history: historyItem.submenu!,
      view: viewItem.submenu!)
  }

  /// Sets Toggle Edit in Place's checkmark in `menu`, the View menu, from `handle`, the key
  /// tab's core: on when `is_edit_in_place_active()` holds, and off with no core.
  /// `AppDelegate.menuNeedsUpdate` calls it as the menu opens, since the read is a request to
  /// the session server, and `validateMenuItem` runs at every ⌃ or ⌘ chord.
  static func checkEditInPlace(in menu: NSMenu, handle: WolfCoreHandle?) {
    let checked = handle?.is_edit_in_place_active() ?? false
    menu.item(withTag: Tag.toggleEditInPlace)?.state = checked ? .on : .off
  }

  /// The History menu: Back `⌘[` / Forward `⌘]` / separator / the active pane's
  /// recently-visited rows (rebuilt at menu-open time by
  /// ``rebuildHistoryMenu(_:rows:target:)``), seeded with the disabled placeholder
  /// so it is never empty before the first rebuild.
  ///
  /// These are FRONT-END-ONLY items, like Toggle Sidebar: no `wolf_core::Command`
  /// variant exists for them, so they do NOT route through
  /// `handleCommandMenuItem` / `CommandDispatcher`.
  private static func historyMenuItem(target: AppDelegate) -> NSMenuItem {
    let item = NSMenuItem()
    let menu = NSMenu(title: "History")
    addHistoryFixedItems(to: menu, target: target)
    menu.addItem(historyPlaceholderItem())
    item.submenu = menu
    return item
  }

  /// Adds the History menu's FIXED head — Back, Forward, separator — to `menu`.
  /// Shared by the initial build and every rebuild so the two never drift.
  private static func addHistoryFixedItems(to menu: NSMenu, target: AppDelegate) {
    let back = NSMenuItem(
      title: "Back",
      action: #selector(AppDelegate.historyBackMenuItem(_:)),
      keyEquivalent: "[")
    back.keyEquivalentModifierMask = .command
    back.target = target
    menu.addItem(back)

    let forward = NSMenuItem(
      title: "Forward",
      action: #selector(AppDelegate.historyForwardMenuItem(_:)),
      keyEquivalent: "]")
    forward.keyEquivalentModifierMask = .command
    forward.target = target
    menu.addItem(forward)

    menu.addItem(.separator())
  }

  /// The disabled "No History" placeholder shown when the active pane has no
  /// history (standard macOS empty-state; `action: nil` auto-disables).
  private static func historyPlaceholderItem() -> NSMenuItem {
    let item = NSMenuItem(
      title: HistorySeam.emptyPlaceholderTitle, action: nil, keyEquivalent: "")
    item.isEnabled = false
    return item
  }

  /// Rebuilds the dynamic History `menu` from the active pane's `rows`
  /// (NEWEST-FIRST, already capped at 10 distinct rows and disambiguated by core).
  /// Empty -> a single disabled placeholder; otherwise one clickable item per row,
  /// checkmarked on the row core marks `isCurrent`. Called from `menuNeedsUpdate`
  /// at menu-open time.
  ///
  /// NOTE: a row item's `tag` is a STACK INDEX, **not** a `command_kind`
  /// discriminant like every `commandItem` tag in this file. The distinct
  /// `historyJumpMenuItem(_:)` selector is what keeps the two unambiguous.
  static func rebuildHistoryMenu(
    _ menu: NSMenu, rows: [HistorySeam.Row], target: AppDelegate
  ) {
    menu.removeAllItems()
    addHistoryFixedItems(to: menu, target: target)
    if rows.isEmpty {
      menu.addItem(historyPlaceholderItem())
      return
    }
    for row in rows {
      let item = NSMenuItem(
        title: row.title,
        action: #selector(AppDelegate.historyJumpMenuItem(_:)),
        keyEquivalent: "")
      item.target = target
      item.tag = row.index
      item.state = row.isCurrent ? .on : .off
      menu.addItem(item)
    }
  }

  /// The application menu (About / Install and Uninstall wolf Command / Hide `h` / Quit `q`).
  private static func appMenuItem(target: AppDelegate) -> NSMenuItem {
    let item = NSMenuItem()
    let menu = NSMenu(title: "Wolf")

    let about = NSMenuItem(
      title: "About Wolf",
      action: #selector(AppDelegate.showAboutPanel(_:)),
      keyEquivalent: "")
    about.target = target
    menu.addItem(about)
    menu.addItem(.separator())
    let install = NSMenuItem(
      title: "Install wolf Command",
      action: #selector(AppDelegate.installCommandMenuItem(_:)),
      keyEquivalent: "")
    install.target = target
    menu.addItem(install)
    let uninstall = NSMenuItem(
      title: "Uninstall wolf Command",
      action: #selector(AppDelegate.uninstallCommandMenuItem(_:)),
      keyEquivalent: "")
    uninstall.target = target
    menu.addItem(uninstall)
    menu.addItem(.separator())
    menu.addItem(
      commandItem(
        title: "Hide Wolf", tag: Tag.hideApplication, keyEquivalent: "h", target: target))
    menu.addItem(.separator())
    menu.addItem(
      commandItem(
        title: "Quit Wolf", tag: Tag.quitApplication, keyEquivalent: "q", target: target))

    item.submenu = menu
    return item
  }

  /// The File menu (New `⌘n` / New Window `⇧⌘n` / New Tab `⌘t` / Go to File `⌘o`
  /// / Open File / Open Folder `⇧⌘o` / Open Remote Folder… / Open Recent / Sessions… / Close
  /// `⌘w` / Close Tab / Close Window `⇧⌘w` / End Session).
  ///
  /// The tagged item titles mirror `wolf_core::COMMAND_SPECS` (the canonical registry);
  /// the ellipsis characters are single U+2026, matching those specs.
  private static func fileMenuItem(target: AppDelegate, openRecent: NSMenu) -> NSMenuItem {
    let item = NSMenuItem()
    let menu = NSMenu(title: "File")

    menu.addItem(
      commandItem(
        title: "New", tag: Tag.newBuffer, keyEquivalent: "n", target: target))
    menu.addItem(
      commandItem(
        title: "New Window", tag: Tag.newWindow, keyEquivalent: "n",
        target: target, modifiers: [.command, .shift]))
    menu.addItem(
      commandItem(
        title: "New Tab", tag: Tag.newTab, keyEquivalent: "t", target: target))
    menu.addItem(.separator())
    menu.addItem(
      commandItem(
        title: "Go to File…", tag: Tag.goToFile, keyEquivalent: "o", target: target))
    menu.addItem(
      commandItem(
        title: "Open File…", tag: Tag.openFile, keyEquivalent: "", target: target))
    menu.addItem(
      commandItem(
        title: "Open Folder…", tag: Tag.openFolder, keyEquivalent: "o",
        target: target, modifiers: [.command, .shift]))
    menu.addItem(
      commandItem(
        title: "Open Remote Folder…", tag: Tag.openRemoteFolder, keyEquivalent: "",
        target: target))
    menu.addItem(openRecentItem(submenu: openRecent))
    menu.addItem(
      commandItem(
        title: "Sessions…", tag: Tag.sessions, keyEquivalent: "", target: target))
    menu.addItem(.separator())
    menu.addItem(
      commandItem(
        title: "Close Pane", tag: Tag.closePane, keyEquivalent: "w", target: target))
    menu.addItem(
      commandItem(
        title: "Close Tab", tag: Tag.closeTab, keyEquivalent: "", target: target))
    menu.addItem(
      commandItem(
        title: "Close Window", tag: Tag.closeWindow, keyEquivalent: "w",
        target: target, modifiers: [.command, .shift]))
    menu.addItem(.separator())
    menu.addItem(
      commandItem(
        title: "End Session", tag: Tag.endSession, keyEquivalent: "", target: target))

    item.submenu = menu
    return item
  }

  /// The Edit menu (Copy `⌘c` / Paste `⌘v`). Both titles mirror
  /// `wolf_core::COMMAND_SPECS`. Copy is enabled whenever either of its sources has
  /// something to copy — a preview-pane selection or a Neovim visual-mode selection —
  /// gated by `AppDelegate.validateMenuItem` through
  /// `WolfWindowController.canCopy`; Paste is always enabled.
  private static func editMenuItem(target: AppDelegate) -> NSMenuItem {
    let item = NSMenuItem()
    let menu = NSMenu(title: "Edit")

    menu.addItem(
      commandItem(
        title: "Copy", tag: Tag.copy, keyEquivalent: "c", target: target))
    menu.addItem(
      commandItem(
        title: "Paste", tag: Tag.paste, keyEquivalent: "v", target: target))

    item.submenu = menu
    return item
  }

  /// The View menu (Toggle Sidebar `⌃⌘s` / Project `⇧⌘e` / Search
  /// `⇧⌘f` / a separator / Reset Font Size `⌘0` / Increase Font Size `⌘=` /
  /// Decrease Font Size `⌘-` / a separator / Command Palette… `⌘p` / Buffer
  /// Picker… `⌘e` / Preview / Edit / Toggle Edit in Place / Preview in Another Pane /
  /// Edit in Another Pane / Terminal `` ⌃` `` / New Terminal / Show Terminal… / Kill
  /// Terminal… / Rename Terminal… / Use full width for content / a separator / Enter Full
  /// Screen `⌃⌘f`). The font-size, palette, preview, edit-in-place, terminal and full-width
  /// titles mirror `wolf_core::COMMAND_SPECS`.
  ///
  /// Project / Search are AppDelegate-targeted view-state items
  /// (`showProjectTreeMenuItem`/`showSearchMenuItem`): each reveals the sidebar
  /// and switches it to that panel, and `validateMenuItem` checkmarks the one
  /// matching the visible panel (none when the sidebar is hidden).
  ///
  /// Toggle Sidebar and Enter Full Screen are STANDARD AppKit items (NOT Wolf
  /// commands / registry entries): their actions are
  /// `NSSplitViewController.toggleSidebar(_:)` and `NSWindow.toggleFullScreen(_:)`,
  /// routed via a `nil` target up the responder chain (to the split VC / key
  /// window), and AppKit owns their validation. This is net-new (no such items
  /// existed before); see the READMEs.
  private static func viewMenuItem(target: AppDelegate) -> NSMenuItem {
    let item = NSMenuItem()
    let menu = NSMenu(title: "View")

    let toggleSidebar = NSMenuItem(
      title: "Toggle Sidebar",
      action: #selector(NSSplitViewController.toggleSidebar(_:)),
      keyEquivalent: "s")
    toggleSidebar.keyEquivalentModifierMask = [.control, .command]
    toggleSidebar.target = nil
    menu.addItem(toggleSidebar)

    let showTree = NSMenuItem(
      title: "Project",
      action: #selector(AppDelegate.showProjectTreeMenuItem(_:)),
      keyEquivalent: "e")
    showTree.keyEquivalentModifierMask = [.command, .shift]
    showTree.target = target
    menu.addItem(showTree)

    let showSearch = NSMenuItem(
      title: "Search",
      action: #selector(AppDelegate.showSearchMenuItem(_:)),
      keyEquivalent: "f")
    showSearch.keyEquivalentModifierMask = [.command, .shift]
    showSearch.target = target
    menu.addItem(showSearch)

    menu.addItem(.separator())

    menu.addItem(
      commandItem(
        title: "Reset Font Size", tag: Tag.resetFontSize, keyEquivalent: "0",
        target: target))
    menu.addItem(
      commandItem(
        title: "Increase Font Size", tag: Tag.increaseFontSize, keyEquivalent: "=",
        target: target))
    menu.addItem(
      commandItem(
        title: "Decrease Font Size", tag: Tag.decreaseFontSize, keyEquivalent: "-",
        target: target))
    menu.addItem(.separator())
    menu.addItem(
      commandItem(
        title: "Command Palette…", tag: Tag.commandPalette, keyEquivalent: "p",
        target: target))
    menu.addItem(
      commandItem(
        title: "Buffer Picker…", tag: Tag.bufferPicker, keyEquivalent: "e",
        target: target))
    // View > Preview: enabled only on a Markdown buffer (see AppDelegate.validateMenuItem).
    // No key equivalent: ⌘P is the Command Palette.
    menu.addItem(
      commandItem(
        title: "Preview", tag: Tag.preview, keyEquivalent: "", target: target))
    // View > Edit: the inverse of Preview, enabled only from a preview
    // pane (gated in AppDelegate.validateMenuItem). NO key equivalent.
    menu.addItem(
      commandItem(
        title: "Edit", tag: Tag.edit, keyEquivalent: "", target: target))
    // View > Toggle Edit in Place: always enabled, NO key equivalent; AppDelegate.menuNeedsUpdate
    // sets its checkmark through checkEditInPlace(in:handle:).
    menu.addItem(
      commandItem(
        title: "Toggle Edit in Place", tag: Tag.toggleEditInPlace, keyEquivalent: "",
        target: target))
    // View > Preview in Another Pane: reuse or split right. Enabled only on a Markdown buffer.
    menu.addItem(
      commandItem(
        title: "Preview in Another Pane", tag: Tag.previewInOtherPane,
        keyEquivalent: "", target: target))
    // View > Edit in Another Pane: reuse or split, source lands left. Enabled only from a preview.
    menu.addItem(
      commandItem(
        title: "Edit in Another Pane", tag: Tag.editInOtherPane,
        keyEquivalent: "", target: target))
    // View > Terminal: toggles the tab's terminal drawer. Always enabled.
    menu.addItem(
      commandItem(
        title: "Terminal", tag: Tag.terminal, keyEquivalent: "`",
        target: target, modifiers: .control))
    // View > New Terminal, Show Terminal…, Kill Terminal… and Rename Terminal…: always enabled,
    // no key equivalents.
    menu.addItem(
      commandItem(
        title: "New Terminal", tag: Tag.newTerminal, keyEquivalent: "", target: target))
    menu.addItem(
      commandItem(
        title: "Show Terminal…", tag: Tag.showTerminal, keyEquivalent: "", target: target))
    menu.addItem(
      commandItem(
        title: "Kill Terminal…", tag: Tag.killTerminal, keyEquivalent: "", target: target))
    menu.addItem(
      commandItem(
        title: "Rename Terminal…", tag: Tag.renameTerminal, keyEquivalent: "", target: target))
    // View > Use full width for content: always enabled; its checkmark tracks isFullWidthActive.
    menu.addItem(
      commandItem(
        title: "Use full width for content", tag: Tag.fullWidth, keyEquivalent: "",
        target: target))
    menu.addItem(.separator())
    let fullScreen = NSMenuItem(
      title: "Enter Full Screen",
      action: #selector(NSWindow.toggleFullScreen(_:)),
      keyEquivalent: "f")
    fullScreen.keyEquivalentModifierMask = [.control, .command]
    fullScreen.target = nil
    menu.addItem(fullScreen)

    item.submenu = menu
    return item
  }

  /// The Window menu (Minimize `m`, a separator, then the dynamic per-window
  /// list built by `rebuildWindowMenu`).
  private static func windowMenuItem(target: AppDelegate) -> NSMenuItem {
    let item = NSMenuItem()
    let menu = NSMenu(title: "Window")

    menu.addItem(
      commandItem(
        title: "Minimize", tag: Tag.minimizeWindow, keyEquivalent: "m", target: target))

    item.submenu = menu
    return item
  }

  /// Rebuilds the dynamic Window `menu`: Minimize (`⌘m`), a separator, then one
  /// item per open window titled with that window's full cwd path, named with its machine for a
  /// tab of another machine (fallback "Wolf"). Each dynamic item's action raises its window
  /// (`AppDelegate.raiseWindowMenuItem(_:)`), carrying the window's
  /// `windowIndex` in its `tag`. Called by the coordinator on window
  /// open/close/cwd-change.
  static func rebuildWindowMenu(
    _ menu: NSMenu, controllers: [WolfWindowController], target: AppDelegate
  ) {
    menu.removeAllItems()
    menu.addItem(
      commandItem(
        title: "Minimize", tag: Tag.minimizeWindow, keyEquivalent: "m", target: target))
    menu.addItem(.separator())
    for controller in controllers {
      let cwd = controller.persistedCwd
      let windowItem = NSMenuItem(
        title: cwd.isEmpty
          ? "Wolf" : CwdTitleSeam.locatedDirectory(cwd, machine: controller.tabCore.machine),
        action: #selector(AppDelegate.raiseWindowMenuItem(_:)),
        keyEquivalent: "")
      windowItem.target = target
      windowItem.tag = controller.tabId
      menu.addItem(windowItem)
    }
  }

  /// The File > Open Recent parent item: a plain (no-action) item carrying the
  /// dynamic `submenu`, seeded with the disabled placeholder so it is never
  /// empty before the first `menuNeedsUpdate` rebuild.
  private static func openRecentItem(submenu: NSMenu) -> NSMenuItem {
    let item = NSMenuItem(title: "Open Recent", action: nil, keyEquivalent: "")
    submenu.addItem(placeholderItem())
    item.submenu = submenu
    return item
  }

  /// The disabled "No Recent Folders" placeholder shown when the recent-dirs
  /// MRU is empty (standard macOS empty-state; `action: nil` auto-disables).
  private static func placeholderItem() -> NSMenuItem {
    let item = NSMenuItem(title: "No Recent Folders", action: nil, keyEquivalent: "")
    item.isEnabled = false
    return item
  }

  /// Rebuilds the dynamic Open Recent `menu` from every machine's recent folders
  /// (newest-first), each a machine, `""` for this one, and a path. Empty -> a single disabled
  /// "No Recent Folders" placeholder; otherwise one item per folder, titled with the full path
  /// and its machine, whose action (`AppDelegate.openRecentMenuItem(_:)`) opens that folder as
  /// Open Folder or Open Remote Folder does, carrying the list index in its `tag`. Called from
  /// `menuNeedsUpdate` at menu-open time.
  static func rebuildOpenRecentMenu(
    _ menu: NSMenu, folders: [(machine: String, path: String)], target: AppDelegate
  ) {
    menu.removeAllItems()
    if folders.isEmpty {
      menu.addItem(placeholderItem())
      return
    }
    for (index, folder) in folders.enumerated() {
      let item = NSMenuItem(
        title: CwdTitleSeam.locatedDirectory(folder.path, machine: folder.machine),
        action: #selector(AppDelegate.openRecentMenuItem(_:)),
        keyEquivalent: "")
      item.target = target
      item.tag = index
      menu.addItem(item)
    }
  }

  /// Builds a Wolf command menu item: its `tag` carries the FFI discriminant, its
  /// action funnels through `handleCommandMenuItem(_:)`.
  private static func commandItem(
    title: String, tag: Int, keyEquivalent: String, target: AppDelegate,
    modifiers: NSEvent.ModifierFlags = .command
  ) -> NSMenuItem {
    let item = NSMenuItem(
      title: title,
      action: #selector(AppDelegate.handleCommandMenuItem(_:)),
      keyEquivalent: keyEquivalent)
    item.keyEquivalentModifierMask = modifiers
    item.tag = tag
    item.target = target
    return item
  }
}
