# wolf-macos/Sources/WolfKeyMap/Render

The pure decisions behind an editor pane's repaint: what a render wake runs and invalidates, how a grid row decodes into paint, and how a burst of wakes collapses into one pass. The directory compiles into the [`WolfKeyMap`](../README.md) module, not a module of its own.

The views that act on these decisions are [`PaneContainerView+Damage.swift`](../../WolfMacOS/README.md#panecontainerviewdamageswift), [`PaneContainerView+Painting.swift`](../../WolfMacOS/README.md#panecontainerviewpaintingswift) and [`WakeBridge.swift`](../../WolfMacOS/README.md#wakebridgeswift), and the reasons that span them are [what a render wake repaints](../../../../../notes/crates-wolf-macos-Sources-WolfMacOS-decisions.md#what-a-render-wake-repaints). Coverage lives in [`Tests/WolfKeyMapTests/`](../../../Tests/WolfKeyMapTests/README.md).

## Files

#### `GridDamage.swift`

Purpose: Chooses what a render wake repaints of the editor panes, from what the previous wake sampled of them and what this one samples.

**Public API**

- `Pane<Key>`, `View<ViewKey, Key>` — the samples. Each key is the caller's and holds everything its paint reads besides the rows and the cursor; a changed key repaints the pane, or the view.
- `damage(painted:current:)` — `nil` for the whole view, else each pane's `Region`, `.pane` or `.rows`, leaving out a pane with nothing to repaint.
- `region(painted:current:)`, `rows(painted:current:)`, `cursorMarks(previous:current:)`.

**Decisions**

- Rows compare by inequality, not by a newer version: a respawn publishes its fresh outer grid at version 0 while `seq` carries over, so "newer" would miss it.
- A pane whose stamp did not move repaints no row, so its row versions need not be read.
- A cursor move stamps no grid, so the cursor's marks compare apart from the rows, and a moved mark repaints both its old and new cell.

#### `GridRowPaint.swift`

Purpose: Decodes one [`FfiGridRow`](../../../../wolf-ffi/src/README.md#render-and-frame)'s columns into the cells that fill their own background and the cells that draw, over a row already filled with the editor's background.

**Public API**

- `Columns` — the row's arrays, copied out of the bridge by the caller.
- `init(_:background:unsetBackground:)` — `fills`, `glyphs` and `texts`, left to right. A `Glyph` whose `text` is `nil` is a decorated space, which strokes only its decorations.
- `color(packed:)`, `colorSet`, `inkedText(at:)` — the last is the glyph a block cursor redraws.

**Decisions**

- A cell on the row's background fills nothing, and a space with no decoration draws nothing, so it builds no `CTLine`: Neovim's blank cells each hold a literal space.
- `colorSet` mirrors `mod packed_color` in `crates/wolf-ffi/src/lib.rs`, as [`GlyphStyle`](../README.md#glyphstyleswift)'s flag bits mirror `mod flag`, and each moves in lock-step with its module.
- Columns whose lengths or offsets disagree decode to nothing, because indexing them would trap and abort the app.

#### `WakeCoalescer.swift`

Purpose: Collapses each core's burst of render wakes into one pass, with a pending bit per core's token.

**Public API**

- `init(schedule:pass:)` — `schedule` runs a block where the caller wants it, in production `DispatchQueue.main.async`, and `pass` takes the token. Both are injected, so tests run the scheduled block by hand.
- `wake(_:)` — callable from any thread; joins a scheduled pass that has not started.

**Decisions**

- The pass clears its token's bit before it runs, because the pass may read the snapshot before a wake's change lands; a wake during the pass schedules another.
- No time passes before a pass, unlike [`PickerRefreshCoalescer`](../README.md#pickerrefreshcoalescerswift)'s throttle, because this wake is the frame.

#### `WakePass.swift`

Purpose: What one core wake of a tab runs, by [the render contract](../../../../../specs/terminal-panes.md#the-render-contract), and which of its sessions are shown. [`WolfWindowController`](../../WolfMacOS/README.md#wolfwindowcontrollerswift) and [`PaneContainerView+Terminal.swift`](../../WolfMacOS/README.md#panecontainerviewterminalswift) apply it.

**Public API**

- `decide(generation:painted:intentsPending:backgroundTab:)` — `.full` when `generation` differs from `painted`, the one the tab's last full pass read, or a layout intent waits; else `.terminals`, or `.skip` in a background tab.
- `shownSessions(sessions:onScreen:backgroundTab:)` — the sessions of the `onScreen` panes, and none in a background tab.

**Decisions**

- A pending intent forces the full pass, because `wolf_layout` and the terminal router's `FocusDir` queue intents without moving `generation`, and only the full pass drains them.
