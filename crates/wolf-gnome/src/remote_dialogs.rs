//! The dialogs of a tab on another machine: Open Remote Folder's, which asks for a machine and a
//! path, and the typed path Open File and Save As ask for in a tab of another machine, whose
//! files no native chooser of this machine can show. What each takes from its fields is
//! [`crate::remote_ui`]'s.
//!
//! Each is a transient, modal `gtk::Window`, a toplevel of its own, for the reason
//! [`crate::about`]'s module doc gives: the main window's focus widget is left untouched.

use adw::prelude::*;
use gtk::glib;

use crate::remote_ui::{self, RemoteFolder};

/// Open Remote Folder's window title.
pub const REMOTE_FOLDER_TITLE: &str = "Open Remote Folder";

/// The machine field's placeholder.
const MACHINE_PLACEHOLDER: &str = "Machine, as ssh names it";

/// The path field's placeholder in Open Remote Folder.
const FOLDER_PATH_PLACEHOLDER: &str = "Absolute, ~, or relative to the home";

/// The path field's placeholder in Open File and Save As.
const TYPED_PATH_PLACEHOLDER: &str = "Absolute, or relative to the session's folder";

/// The width of a dialog's fields, in characters.
const ENTRY_WIDTH_CHARS: i32 = 40;

/// Margin around a dialog's content and spacing between its cells, in pixels.
const DIALOG_SPACING: i32 = 12;

/// Asks for a folder on another machine, in a dialog transient for `parent`, and hands `open` the
/// folder [`remote_ui::remote_folder`] makes of the fields once Open is pressed. A blank field,
/// Cancel and Escape open nothing.
pub fn ask_folder(parent: &impl IsA<gtk::Window>, open: impl Fn(RemoteFolder) + 'static) {
    let machine = entry(MACHINE_PLACEHOLDER);
    let path = entry(FOLDER_PATH_PLACEHOLDER);
    let fields = [("Machine:", &machine), ("Path:", &path)];
    let (machine_text, path_text) = (machine.clone(), path.clone());
    present(parent, REMOTE_FOLDER_TITLE, &fields, move || {
        if let Some(folder) = remote_ui::remote_folder(&machine_text.text(), &path_text.text()) {
            open(folder);
        }
    });
}

/// Asks for a path in a tab of another machine, in a dialog titled `title` transient for
/// `parent`, and hands `open` [`remote_ui::typed_path`] of it once Open is pressed: `None` for a
/// path it refuses. Cancel and Escape call nothing.
pub fn ask_path(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    open: impl Fn(Option<String>) + 'static,
) {
    let path = entry(TYPED_PATH_PLACEHOLDER);
    let fields = [("Path:", &path)];
    let path_text = path.clone();
    present(parent, title, &fields, move || {
        open(remote_ui::typed_path(&path_text.text()));
    });
}

/// A field with `placeholder`, which activates the dialog's default widget, Open.
fn entry(placeholder: &str) -> gtk::Entry {
    gtk::Entry::builder()
        .placeholder_text(placeholder)
        .activates_default(true)
        .width_chars(ENTRY_WIDTH_CHARS)
        .hexpand(true)
        .build()
}

/// Presents a modal window titled `title`, transient for `parent`, of `fields`, each a label
/// over its entry's row, with Cancel and Open. Open closes the window, then runs `open`.
fn present(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    fields: &[(&str, &gtk::Entry)],
    open: impl Fn() + 'static,
) {
    let grid = gtk::Grid::builder()
        .row_spacing(DIALOG_SPACING)
        .column_spacing(DIALOG_SPACING)
        .build();
    for (row, (label, entry)) in (0..).zip(fields) {
        let label = gtk::Label::builder().label(*label).xalign(1.0).build();
        grid.attach(&label, 0, row, 1, 1);
        grid.attach(*entry, 1, row, 1, 1);
    }

    let cancel = gtk::Button::with_label("Cancel");
    let confirm = gtk::Button::with_label("Open");
    confirm.add_css_class("suggested-action");
    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(DIALOG_SPACING)
        .halign(gtk::Align::End)
        .build();
    buttons.append(&cancel);
    buttons.append(&confirm);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(DIALOG_SPACING)
        .margin_top(DIALOG_SPACING)
        .margin_bottom(DIALOG_SPACING)
        .margin_start(DIALOG_SPACING)
        .margin_end(DIALOG_SPACING)
        .build();
    content.append(&grid);
    content.append(&buttons);

    let window = gtk::Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .child(&content)
        .default_widget(&confirm)
        .build();

    cancel.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    confirm.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| {
            window.close();
            open();
        }
    ));

    // Escape closes it, as it closes every other transient surface in this front-end.
    let closer = gtk::EventControllerKey::new();
    closer.connect_key_pressed(glib::clone!(
        #[weak]
        window,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                window.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    ));
    window.add_controller(closer);

    window.present();
}
