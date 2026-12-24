# The preview theme label

Last verified at commit `bef904660a21c8fd790cb88a8ff679480c9ca0dd`.

A part of [the decisions of wolf-gnome's `src/`](../crates-wolf-gnome-src-decisions.md).

## Painted into the strip

The label and its chevron are painted by the pane's draw into its title strip, never a `gtk::MenuButton` or another child widget: the strip is painted, not built from widgets ([Window structure](window-structure.md)), and a pane drag's ghost copies a strip by painting it again, which would leave a child widget out.

The label is in the strip's regular primary font at the file name's size. Its top is set from its own baseline and the file name's, so it sits on the file name's baseline whether the file name is bold or regular, since a desktop's bold and regular faces need not share an ascent. The file name gives way first, clipped where the label's layout ends it, with no ellipsis, as the strip draws none. The label shows whole or not at all, since a theme name cut short names no theme, and the Preview Theme commands still reach every one.

## The press

The pane's gesture tries the label after the scrollbar's press and before a pane drag's, so a press on it, with Ctrl+Alt or without, arms no drag, whose held press would come up short as a click and focus the pane. Opening the menu focuses no pane either, so closing it leaves the panes as they were. An item sets the theme of the pane whose strip was pressed, where the Preview Theme commands set the active pane's.

A press hits the label as the pane's last draw laid it out, which the draw records on the pane, so it lands on what the strip shows.

## The menu

The menu is a `gtk::PopoverMenu` over a `gio::Menu` whose items each target the same stateful action, inserted on the menu itself, whose state is the pane's theme, so GTK marks that theme the selected item of a radio group.

The menu hangs from the tab's container, the box of the pane area and the command-line strip, and not from the pane's area. Each pane's host is `can_focus(false)`, which keeps focus out of every descendant: under `cage` a menu parented to a pane's area took no key, and one parented to the container takes the keys `preview_theme_label_chooses_a_theme_under_cage` sends.

GTK emits `closed` before the chosen item's action runs, as a probe under `cage` against the pinned GTK measured. So the menu returns keyboard focus to the command-line strip on `closed`, where every key of the pane view goes, and is unparented from an idle callback, once the action has run.

A choice refreshes the panes' state and previews at once, as a wake's full pass would, so the page loads in its new theme: `WolfCore::pane_op` fires no wake, and the Preview Theme commands have the shell wake the tab instead.
