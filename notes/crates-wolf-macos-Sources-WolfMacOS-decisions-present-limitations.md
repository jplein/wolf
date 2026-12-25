# wolf-macos/Sources/WolfMacOS decisions: present limitations

Last verified at commit `804ada5fe0004cde5f56e68a35687d0eec563cfc`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), holding the present limitations of the module [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) describes.

## Present limitations

- Only windows Wolf opens itself become panes, as [Split panes — present limitations](../specs/architecture.md#split-panes--present-limitations) says.
- Content is capped at `PaneContainerView.maxGridCols` columns and centered in a wider pane, with an editor's margins painted in the grid's own background and a preview's in the page's.
- Under "Jump to the next page", a press held on a scrollbar's track pages once, and pages no further while the button stays down.
- Appearance flows one way only: the colorscheme reaches the cursor, the titlebar, the message toast and a preview page's colours, but no OS colour reaches Neovim's highlight groups, and the OS reaches Neovim only as the resolved `background` ([Theming](../specs/architecture.md#theming)).
- Cursor-follow anchors to the containing block's top inside a code block, front matter included, an HTML block or a table, and inside a paragraph hard-wrapped across several short source lines; an image's alt text collapses to a single anchor just after the image. The marker rules are in [the preview position-marker contract](wolf-core/preview.md#the-preview-position-marker-contract).
- A symbols-face icon draws unscaled, about one em wide, over part of the cell after it, rather than fitted to its own cell as Ghostty fits it.
- The command line, the completion popup and the toasts draw a Private Use Area icon from `LastResort`, not the symbols face. `overlayFont(metrics:)` builds a plain `NSFont` of the grid's family, without the symbols cascade `CellMetrics` gives the grid's faces, and AppKit's fallback does not reach the process-registered face.
- An input method cannot compose in an editor pane, because its keys never reach the input context ([Text input](crates-wolf-macos-Sources-WolfMacOS-decisions.md#text-input)), so Chinese, Japanese and Korean input work only in a terminal pane. Dead keys are not part of the gap in the default option-as-option mode: they compose there through `KeyComposer`.
- In a terminal pane, the cursor and blinking text draw steady, and double, dotted and dashed underlines draw as the single straight line.
- The empty state's "no folder open" view (`EmptyStateView`) draws in the window background colour, where `wolf-gnome`'s takes its tab's `Normal` background ([its limitations](wolf-gnome/present-limitations.md)), so the colorscheme does not reach it.
- `gtk-titlebar-style` is a configured key this front-end ignores, as the GNOME front-end ignores `macos-option-as-alt`: one config file is shared across both, and the key's name says which platform it is for.
- A Neovim crash restart reopens the tab's open files into one pane, so its splits collapse and its zoom is dropped, and the next commit records that. Restoring the pane topology across a restart would change the restart model.
- Only what a pane shows persists: the window state carries buffer paths only as panes, so a file the user switched away from in its pane is not reopened at launch.
- The toolbar's search segment seeds the search toggles from Neovim each time it shows the search panel, replacing restored or user-set toggles, while the sidebar commands do not seed. Seeding once would save a never-seeded panel's all-off toggles as if chosen, which needs a design of its own.
- A fill discards an unsaved buffer typed into the empty tab.
- A file opened into an empty tab is not restored at launch: the tab has no folder, so it persists as an empty tab.
- A crash restart drops every capture with its panes, beyond the movement since the last capture that [§4](../specs/application-state.md#cursor-and-scroll-capture) gives up.
- Per-pane navigation history is not persisted across launches, and is not cursor-position history — Neovim's own jumplist (`<C-o>` / `<C-i>`) is untouched. Navigating back to a file deleted from disk opens an empty `[New]` buffer, exactly as `:e missing.md` would.
- A tab of another machine's preview loads each image by a request to its server from `PreviewAssetHandler`'s `webView(_:start:)`, on the main thread, so a large image over a slow link holds the window for its transfer ([Images as a binary](crates-wolf-core-src-session-decisions.md#images-as-a-binary)).
