# Window toolbar

The window's toolbar on macOS and its header bar on GNOME hold a group of three buttons at their trailing side: Edit, Edit in Place and Preview, in that order. On GNOME the group stands left of the primary menu's button. The group is the window's, and shows the active pane of the tab in front, whose kind is one of those [Edit in place](pane-model.md#edit-in-place) names.

## What the group shows

While the active pane shows a Markdown file, the group is enabled and the button of the pane's kind is selected: Edit for an Edit pane, Edit in Place for an Edit in place pane and Preview for a Preview pane. A tab's empty `Untitled.md` buffer is a Markdown file.

The group is disabled, with no button selected, while the active pane shows a terminal, the drawer is active, the active pane's file is not Markdown, the tab has no pane, or the window has no tab.

The group follows the active pane by whatever route the pane changed: a command, a menu item, a key, a click on another pane, a restore, a document opened or another tab brought to the front. It never shows a kind the pane is not in.

## A click

A click on a button that is not selected runs the command the registry gives the button's title, Edit, Edit in Place or Preview, on the active pane, as that command's menu item does on macOS and its Ex command does on GNOME. A click on the selected button runs nothing, and no click moves the keyboard from where it was.

A click whose command changes nothing, because the command refused or the pane changed under it, leaves the pane's kind selected at once. While a command's change is on its way, the group shows the kind the pane had before it, and the button clicked once the pane is of that kind.

## Icons

The icons are files of [`resources/icons/toolbar/`](../resources/icons/README.md), where `<kind>` is `edit`, `edit-in-place` or `preview`.

On macOS each button shows an icon drawn light on a dark toolbar and dark on a light one, by the appearance it is drawn in, so a change of appearance redraws it with no other change: `pane-mode-<kind>-dark.svg` for a dark toolbar and `pane-mode-<kind>-light.svg` for a light one.

On GNOME each button shows `pane-mode-<kind>-symbolic.svg` in the header bar's text colour, dimmed in a disabled button, as the header bar's other icons are drawn.

## Tooltips

Each button's tooltip and its accessibility description is its command's title, and the group is named Pane Mode where the toolbar names its items.

## The preview theme control

On macOS the toolbar of every tab's window holds a preview theme control between the flexible space and the group, and on GNOME the window's header bar holds one, so that it stands left of the group. Like the group, it is the window's and shows the active pane of the tab in front. Its width is the same whichever theme it shows.

It shows the active pane's theme by its title. For an active pane that has none, such as a terminal pane, and in a tab with no pane, it shows the default the layout holds, and before core has published either, the first theme `PaneLayout::themes` gives. A name that list does not hold counts as none.

Its menu lists every theme `PaneLayout::themes` gives, by its title and in that order, and the theme it shows has the checkmark.

It is enabled while the active pane shows a page: a Preview pane, or an Edit in place pane on a Markdown file. It is disabled wherever else [Set Theme](pane-model.md#preview-themes) would do nothing: in an Edit pane whatever its file, an Edit in place pane whose file is not Markdown and a terminal pane, with the drawer active and in a tab with no pane. A disabled control still shows a theme as above.

A choice runs Set Theme on the active pane with that theme, so that the pane's page loads in it and it becomes the default. The control is then set from the pane, so a choice core did not take leaves the pane's theme showing. On macOS the keyboard stays where it was. On GNOME the open list takes the keys, and when it closes, with a choice or with none, they go to the active pane.

Its tooltip reads "Preview theme", and it is named Preview Theme where the toolbar names its items.

## Tests

On macOS, [`PaneModeToolbarSeamTests.swift`](../crates/wolf-macos/Tests/WolfKeyMapTests/PaneModeToolbarSeamTests.swift) holds what the group shows over every combination of what it reads of the active pane, and which click switches the pane.

[`PaneModeToolbarTests.swift`](../crates/wolf-macos/Tests/WolfMacOSTests/PaneModeToolbarTests.swift) holds, over a live core, the group's place, each switch by a click, a click on the selected button and a refused one, each pane that disables it, its following the pane, its icons in each appearance and its tooltips. [`bundle_layout_test.sh`](../crates/wolf-macos/bundle_layout_test.sh) fails a bundle without any of the icons.

On GNOME, [`pane_mode_ui.rs`](../crates/wolf-gnome/tests/pane_mode_ui.rs) holds the same cases. [`pane_mode_toggles.rs`](../crates/wolf-gnome/tests/smoke_headless/pane_mode_toggles.rs) holds the group's place in the real window, each switch by a click, a click on the selected button, its following a command and the tab brought to the front and the panes that disable it, and the icons and tooltips of a group it builds.

[`pane_mode_icons.rs`](../crates/wolf-gnome/tests/pane_mode_icons.rs) fails a symbolic icon whose shapes drift from its dark file's, and [`packaged_layout.rs`](../crates/wolf-gnome/tests/packaged_layout.rs) a package without the symbolic icons.
