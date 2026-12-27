//! The theme menu of a pane that shows a page: what a press on its strip's theme label opens,
//! and the theme an item of it sets.
//!
//! A press hits the label as the pane's last draw laid it out ([`crate::preview_theme_label`]).
//! The menu is a `gtk::PopoverMenu` over a `gio::Menu` of the themes core lists, each item a
//! target of the same stateful action, whose state is the pane's theme, so GTK marks that theme
//! the selected item of a radio group. Opening it focuses no pane, and keyboard focus goes back
//! to the command-line strip when it closes.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use wolf_core::{PaneOp, PreviewTheme};

use crate::frame_metrics;
use crate::frame_stats::Bucket;
use crate::layout::PaneId;
use crate::preview_theme_label::ThemeLabelHit;

use super::{px, PaneInner};

/// The prefix a theme menu's action group is inserted under, on the menu itself.
const THEME_MENU_GROUP: &str = "theme-label";

/// The stateful action of [`THEME_MENU_GROUP`] whose state is the pane's theme, by name.
const THEME_MENU_ACTION: &str = "theme";

impl PaneInner {
    /// Opens the theme menu of pane `pane_id`, pointing at its label, on a press of
    /// `button` at pane-local `at` on the label or the chevron its strip last painted; `false`
    /// anywhere else, for any button but the primary, and for a pane with no theme, so the
    /// press is the strip's.
    pub(super) fn open_theme_menu(
        self: &Rc<Self>,
        pane_id: PaneId,
        button: u32,
        at: (f64, f64),
    ) -> bool {
        if button != gdk::BUTTON_PRIMARY {
            return false;
        }
        let Some(current) = self.published.borrow().pane(pane_id).and_then(|b| b.theme) else {
            return false;
        };
        let target = self.panes.borrow().get(&pane_id).and_then(|p| {
            let label = p.theme_label.get()?;
            let rect = label.label?;
            (label.hit(at.0, at.1) != ThemeLabelHit::Strip).then_some(rect)
        });
        let Some(rect) = target else {
            return false;
        };
        let Some((x, y)) = self.container_point(pane_id, (rect.x, rect.y)) else {
            return false;
        };
        let (menu, action) = theme_menu(self.published.borrow().themes(), current);
        let weak = Rc::downgrade(self);
        action.connect_change_state(move |_, value| {
            let chosen = value.and_then(glib::Variant::str).and_then(|name| {
                PreviewTheme::ALL
                    .into_iter()
                    .find(|theme| theme.name() == name)
            });
            if let (Some(inner), Some(theme)) = (weak.upgrade(), chosen) {
                inner.choose_theme(pane_id, theme);
            }
        });
        let group = gio::SimpleActionGroup::new();
        group.add_action(&action);
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.insert_action_group(THEME_MENU_GROUP, Some(&group));
        // Not on the pane's area: its host's `can_focus(false)` would keep the menu from its keys.
        popover.set_parent(&self.container);
        popover.set_position(gtk::PositionType::Bottom);
        let pointing = gdk::Rectangle::new(px(x), px(y), px(rect.w), px(rect.h));
        popover.set_pointing_to(Some(&pointing));
        let weak = Rc::downgrade(self);
        popover.connect_closed(move |popover| {
            if let Some(inner) = weak.upgrade() {
                inner.cmdline_area.grab_focus();
            }
            // From an idle: GTK emits `closed` before the chosen item's action runs.
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
        true
    }

    /// Sets pane `pane`'s preview theme to `theme`, and the default, through core's
    /// `PaneOp::SetTheme`, then refreshes the panes' state and previews at once, so the page
    /// loads in the new theme: `WolfCore::pane_op` fires no wake.
    fn choose_theme(self: &Rc<Self>, pane: PaneId, theme: PreviewTheme) {
        self.pane_op(PaneOp::SetTheme { pane, theme });
        self.refresh_pane_state();
        let _guard = frame_metrics::scope(Bucket::PanePrev);
        self.refresh_previews();
    }
}

/// A theme menu over `themes`, by display name and in order, each item targeting its theme's
/// name on the returned action, whose state is `current`'s name.
fn theme_menu(themes: &[PreviewTheme], current: PreviewTheme) -> (gio::Menu, gio::SimpleAction) {
    let menu = gio::Menu::new();
    let detailed = format!("{THEME_MENU_GROUP}.{THEME_MENU_ACTION}");
    for theme in themes {
        let item = gio::MenuItem::new(Some(theme.title()), None);
        item.set_action_and_target_value(Some(&detailed), Some(&theme.name().to_variant()));
        menu.append_item(&item);
    }
    let action = gio::SimpleAction::new_stateful(
        THEME_MENU_ACTION,
        Some(glib::VariantTy::STRING),
        &current.name().to_variant(),
    );
    (menu, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TM1. The menu lists every theme core lists, by display name and in its order, each item a
    /// target of the menu's action by its theme's name, and the action's state names the pane's
    /// theme, which is what makes GTK mark it the selected item.
    #[test]
    fn the_theme_menu_is_a_radio_group_on_the_panes_theme() {
        let themes = wolf_core::PaneLayout::default().themes();
        let detailed = format!("{THEME_MENU_GROUP}.{THEME_MENU_ACTION}");
        for current in themes.iter().copied() {
            let (menu, action) = theme_menu(themes, current);
            assert_eq!(
                usize::try_from(menu.n_items()).ok(),
                Some(themes.len()),
                "the menu for a pane in {current:?} must hold one item per theme core lists"
            );
            for (index, theme) in themes.iter().enumerate() {
                let i = i32::try_from(index).expect("a theme index fits in an i32");
                let attribute = |name: &str| {
                    menu.item_attribute_value(i, name, None)
                        .and_then(|v| v.str().map(str::to_owned))
                };
                let item = (attribute("label"), attribute("action"), attribute("target"));
                assert_eq!(
                    (item.0.as_deref(), item.1.as_deref(), item.2.as_deref()),
                    (
                        Some(theme.title()),
                        Some(detailed.as_str()),
                        Some(theme.name())
                    ),
                    "item {index} of the menu for a pane in {current:?} must show its theme's \
                     title and target its name on the menu's action; left is its label, action \
                     and target"
                );
            }
            let state = action.state().and_then(|v| v.str().map(str::to_owned));
            assert_eq!(
                state.as_deref(),
                Some(current.name()),
                "the menu's action must hold the pane's theme, {current:?}, as its state, so \
                 GTK marks that item the selected one of the radio group; left is its state"
            );
        }
    }
}
