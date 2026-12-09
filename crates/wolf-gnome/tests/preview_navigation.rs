//! Tests for `wolf_gnome::preview_ui`'s preview trust seams: `AppLoads`, which admits a
//! navigation only when it answers a load the pane issued, and `preview_settings`, the settings
//! every preview view is built with (specs/preview-trust.md).
//!
//! Pure: no display, no Neovim and no compositor. The premises about what WebKitGTK reports are
//! measured, not assumed: the pane's own `load_html` asks policy as `Other` with the URI it was
//! given as its base, or `about:blank` with none, while a meta refresh to the document itself
//! asks as `Reload`. Whether the view applies the verdict is the trust smoke's question, in
//! `smoke_headless/preview_trust.rs`.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | GN1 | [`an_issued_load_is_admitted_once`] | admission |
//! | GN2 | [`a_foreign_uri_is_refused_and_leaves_the_load_pending`] | admission |
//! | GN3 | [`a_reload_of_the_base_is_refused`] | admission |
//! | GN4 | [`a_load_without_a_base_is_admitted_as_about_blank`] | admission |
//! | GN5 | [`nothing_is_admitted_before_a_load`] | admission |
//! | GN6 | [`preview_settings_turn_page_script_off_and_keep_the_apps`] | settings |

use gtk::glib::prelude::ObjectExt;
use wolf_core::preview::link::base_uri_for;
use wolf_gnome::preview_ui::{preview_settings, AppLoads};

/// The base URI of a load the pane issues, core's for the source `/w/doc.md`.
fn base() -> String {
    base_uri_for("/w/doc.md").expect("premise: an absolute source has a base URI")
}

/// A URI no load was issued for, such as a meta refresh's target.
const FOREIGN: &str = "wolf-preview:///w/elsewhere.html";

/// What WebKitGTK reports for a document loaded with no base URI, re-typed from the measurement.
const BLANK: &str = "about:blank";

#[test]
fn an_issued_load_is_admitted_once() {
    let mut loads = AppLoads::default();
    loads.issue(Some(base().as_str()));
    assert!(
        loads.admit(true, &base()),
        "an `Other` navigation to the base of a load the pane issued must be admitted; refused, \
         the preview never shows the document it was handed"
    );
    assert!(
        !loads.admit(true, &base()),
        "a second navigation to the same base must be refused: the one load was answered, so a \
         page that navigates to its own URI again would replace itself unchecked"
    );
}

#[test]
fn a_foreign_uri_is_refused_and_leaves_the_load_pending() {
    let mut loads = AppLoads::default();
    loads.issue(Some(base().as_str()));
    assert!(
        !loads.admit(true, FOREIGN),
        "an `Other` navigation to a URI no load was issued for, a meta refresh's target, must \
         be refused even while a load is pending"
    );
    assert!(
        loads.admit(true, &base()),
        "refusing a foreign URI must leave the issued load pending; refused here, a page's \
         navigation would cancel the pane's next document"
    );
}

#[test]
fn a_reload_of_the_base_is_refused() {
    let mut loads = AppLoads::default();
    loads.issue(Some(base().as_str()));
    assert!(
        !loads.admit(false, &base()),
        "a navigation to the base that is not `Other` must be refused: a meta refresh to the \
         document itself arrives as `Reload` with the base URI"
    );
}

#[test]
fn a_load_without_a_base_is_admitted_as_about_blank() {
    let mut loads = AppLoads::default();
    loads.issue(None);
    assert!(
        loads.admit(true, BLANK),
        "a load issued with no base, an unsaved buffer's, must be admitted as `about:blank`, \
         the URI WebKitGTK reports for it; refused, an unsaved buffer previews nothing"
    );
}

#[test]
fn nothing_is_admitted_before_a_load() {
    let mut loads = AppLoads::default();
    assert!(
        !loads.admit(true, &base()),
        "with no load issued nothing may be admitted, or any `Other` navigation a page makes \
         replaces it"
    );
}

#[test]
fn preview_settings_turn_page_script_off_and_keep_the_apps() {
    let settings = preview_settings();
    assert!(
        !settings.property::<bool>("enable-javascript-markup"),
        "a preview's settings must turn `enable-javascript-markup` off: on, every inline script \
         and handler attribute a previewed document carries runs in the page"
    );
    assert!(
        settings.property::<bool>("enable-javascript"),
        "a preview's settings must keep `enable-javascript` on: off, the app's own injected \
         scripts, its scroll report and body swap, stop running with the document's"
    );
}
