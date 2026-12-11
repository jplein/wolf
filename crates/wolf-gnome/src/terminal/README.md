# wolf-gnome/src/terminal

The submodules of `terminal.rs`: the pure seams a terminal pane decides by, and the display-free painter it paints through. [Terminal panes](../../../../specs/terminal-panes.md) is authoritative for what a pane does, and [the terminal-pane notes](../../../../notes/wolf-gnome/terminal-panes.md) hold the choices the widget glue makes behind it. Each file's doc comments state its rules.

## Ports of the macOS seams

Each file here has a macOS counterpart, so a change to a shared rule changes both, and a seam diverges from its counterpart only as listed:

- `style.rs` ports [`TerminalCellStyle`](../../../wolf-macos/Sources/WolfKeyMap/Terminal/TerminalCellStyle.swift), but blends a faint foreground toward the background through `statusbar_layout`'s `blend`, keeping the paint opaque, where macOS uses an alpha.
- `damage.rs` ports [`TerminalDamage`](../../../wolf-macos/Sources/WolfKeyMap/Terminal/TerminalDamage.swift) with no `cursorRows`, because the canvas draws the cursor over the blit, never into the surface.
- `geometry.rs` ports [`TerminalGeometry`](../../../wolf-macos/Sources/WolfKeyMap/Terminal/TerminalGeometry.swift), but `size` takes no backing scale, so the cell goes in logical pixels: this crate measures its cells at 96 dpi.
- `input.rs` ports [`TerminalInputSeam`](../../../wolf-macos/Sources/WolfKeyMap/Terminal/TerminalInputSeam.swift) less its key routing, with no counterpart to `routesThroughInputContext`: every press is offered to the window's input context, whose declining does the bypass, and a declined press reaches `terminal_key` through `gdk_key`. Its `sends_motion` has no counterpart there either, since a tracking area that reports motion in the key window alone decides it on macOS.
- `canvas.rs` is the counterpart of [`TerminalPaneView`](../../../wolf-macos/Sources/WolfMacOS/Terminal/TerminalPaneView.swift).

## Decisions

- `canvas.rs` paints glyphs in `CellMetrics::font` through `render.rs`'s painter, so a terminal pane falls back to the symbols face exactly as the grid does.
- `input::mouse_button` forwards the primary, middle and secondary buttons, where an editor pane forwards the primary alone, because a program tracking the mouse reads middle and right clicks.
