//! The header bar's preview theme control: a dropdown of every theme a pane may take, which
//! shows the theme of the selected tab's active pane and sets it (`specs/window-toolbar.md`).
//!
//! [`state`] is pure; [`PreviewThemeDropDown`] is the GTK glue, as [`crate::pane_mode_ui`]
//! separates them. Only the shell sets the control, from a [`state`] of the active pane, so a
//! choice, a command and a click on another pane all leave it right.
//!
//! ## A set is told from a choice
//!
//! `gtk::DropDown` notifies `selected` for a set as for a person's choice. The handle holds a
//! flag while [`PreviewThemeDropDown::show`] sets the dropdown, and its notify handler runs the
//! choice only while the flag is down, so a set never runs Set Theme.
//!
//! ## Its width and the keys
//!
//! The button shows its theme in a homogeneous `gtk::Stack` of every theme's title, so it is as
//! wide whichever theme it shows, while the list keeps the dropdown's own factory, which marks
//! the shown theme.
//!
//! The open list takes the keys that move through it. When it closes, with a choice or with
//! none, GTK moves the keys on to another widget of the window, so the shell gives them back to
//! the pane through [`PreviewThemeDropDown::connect_closed`]. The button is not focusable, since
//! GTK gives a focusable one the keys after a choice and after Escape, once the list has closed.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use wolf_core::PreviewTheme;

/// The control's tooltip.
pub const TOOLTIP: &str = "Preview theme";

/// What the control shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// Every theme, in the list's order.
    pub themes: &'static [PreviewTheme],
    /// The theme shown and marked, `None` with no theme to show.
    pub shown: Option<PreviewTheme>,
    /// Whether the control is enabled.
    pub enabled: bool,
}

/// The control's state over core's `themes`: it shows the active pane's theme `pane_theme`, or
/// for a pane with none the default `default_theme`, or else the first theme, a theme `themes`
/// does not hold counting as none. It is enabled while the active pane shows a page, as
/// `shows_page` says, and there is a theme to choose.
#[must_use]
pub fn state(
    themes: &'static [PreviewTheme],
    pane_theme: Option<PreviewTheme>,
    default_theme: Option<PreviewTheme>,
    shows_page: bool,
) -> State {
    let listed = |theme: Option<PreviewTheme>| theme.filter(|theme| themes.contains(theme));
    let shown = listed(pane_theme)
        .or_else(|| listed(default_theme))
        .or_else(|| themes.first().copied());
    State {
        themes,
        shown,
        enabled: shows_page && !themes.is_empty(),
    }
}

/// A handle to the built dropdown, packed into the header bar by [`crate::window`] and set by
/// [`crate::shell`].
#[derive(Clone)]
pub struct PreviewThemeDropDown {
    dropdown: gtk::DropDown,
    /// The themes the dropdown lists, in its order.
    themes: Rc<Cell<&'static [PreviewTheme]>>,
    /// Up while [`Self::show`] sets the dropdown; see the module docs.
    setting: Rc<Cell<bool>>,
}

impl PreviewThemeDropDown {
    /// Builds the dropdown over `themes`, disabled and showing the first; the shell sets it.
    #[must_use]
    pub fn build(themes: &'static [PreviewTheme]) -> PreviewThemeDropDown {
        let dropdown = gtk::DropDown::builder()
            .model(&title_list(themes))
            .tooltip_text(TOOLTIP)
            .sensitive(false)
            .build();
        dropdown.set_list_factory(dropdown.factory().as_ref());
        dropdown.set_factory(Some(&button_factory()));
        let mut child = dropdown.first_child();
        while let Some(widget) = child {
            if widget.is::<gtk::ToggleButton>() {
                widget.set_focusable(false);
            }
            child = widget.next_sibling();
        }
        PreviewThemeDropDown {
            dropdown,
            themes: Rc::new(Cell::new(themes)),
            setting: Rc::new(Cell::new(false)),
        }
    }

    /// The dropdown, for the header bar's `pack_end`.
    #[must_use]
    pub fn widget(&self) -> gtk::Widget {
        self.dropdown.clone().upcast()
    }

    /// Sets the dropdown to `state`: the themes it lists, the one it shows, or none, and
    /// whether it is enabled. It runs no choice; see the module docs.
    pub fn show(&self, state: &State) {
        self.setting.set(true);
        if state.themes != self.themes.get() {
            self.dropdown.set_model(Some(&title_list(state.themes)));
            self.themes.set(state.themes);
        }
        let position = state
            .shown
            .and_then(|shown| state.themes.iter().position(|theme| *theme == shown))
            .and_then(|index| u32::try_from(index).ok())
            .unwrap_or(gtk::INVALID_LIST_POSITION);
        self.dropdown.set_selected(position);
        self.dropdown.set_sensitive(state.enabled);
        self.setting.set(false);
    }

    /// Calls `f` each time the list closes, with a choice or with none, before the choice's
    /// [`Self::connect_choose`] callback runs; see the module docs.
    pub fn connect_closed(&self, f: impl Fn() + 'static) {
        let mut child = self.dropdown.first_child();
        while let Some(widget) = child {
            if let Some(popover) = widget.downcast_ref::<gtk::Popover>() {
                popover.connect_closed(move |_| f());
                return;
            }
            child = widget.next_sibling();
        }
    }

    /// Calls `f` with the theme a person chooses from the list, and never for [`Self::show`].
    pub fn connect_choose(&self, f: impl Fn(PreviewTheme) + 'static) {
        let (themes, setting) = (Rc::clone(&self.themes), Rc::clone(&self.setting));
        self.dropdown.connect_selected_notify(move |dropdown| {
            if setting.get() {
                return;
            }
            let chosen = usize::try_from(dropdown.selected())
                .ok()
                .and_then(|index| themes.get().get(index).copied());
            if let Some(theme) = chosen {
                f(theme);
            }
        });
    }
}

/// The titles of `themes`, in order, as the dropdown's list.
fn title_list(themes: &[PreviewTheme]) -> gtk::StringList {
    let titles: Vec<&str> = themes.iter().map(|theme| theme.title()).collect();
    gtk::StringList::new(&titles)
}

/// The button's factory: a homogeneous stack of every theme's title, showing the bound item's.
fn button_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let stack = gtk::Stack::builder().hhomogeneous(true).build();
        for theme in PreviewTheme::ALL {
            let label = gtk::Label::builder()
                .label(theme.title())
                .xalign(0.0)
                .build();
            stack.add_named(&label, Some(theme.title()));
        }
        item.set_child(Some(&stack));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let stack = item.child().and_downcast::<gtk::Stack>();
        let title = item.item().and_downcast::<gtk::StringObject>();
        if let (Some(stack), Some(title)) = (stack, title) {
            stack.set_visible_child_name(&title.string());
        }
    });
    factory
}
