//! A page's web view, a preview's or that of an edit pane that edits in place: created on the
//! pane's host when the pane comes to host a page and dropped when it stops, framed below the
//! strip, filled with the body core pushes, and, for an edit-in-place page, presented its
//! window's frames.
//!
//! Its pure seams are `preview_swap_payload` and `preview_patch_script`.
//!
//! ## One hosting for both kinds of page
//!
//! A pane's page is [`crate::page_host::hosted_page`]'s, and every step here serves both kinds
//! (`specs/pane-model.md#edit-in-place`). What differs by kind is a
//! [`crate::page_host::PageKind`] answer, read where it applies, as a clicked local file is in
//! [`PaneInner::on_preview_link`]. Only an edit-in-place page is presented its window's frames,
//! and once its window has one it takes only the body a frame names
//! ([`PaneInner::present_page_frames`]).
//!
//! ## A press on the page
//!
//! A page, which spans its pane below the strip, gutters and side margins
//! included, is not its area's but its web view's, which WebKit's own click gesture
//! claims in the bubble phase, so the area's gesture never sees a press there.
//! The view therefore carries one more controller, a primary-button
//! `gtk::GestureClick` in the CAPTURE phase whose press runs
//! [`PaneInner::on_pane_clicked`], exactly as a strip press does. It sends Neovim no
//! mouse event, since with WebKit owning the sequence no drag or release would follow
//! it. It NEVER claims the sequence, because a claim stops the press before WebKit
//! sees it, and the link click and the drag selection go with it.
//!
//! The page's own [`page_presentation::PAGE_MOUSE_JS`] posts each press, drag and release
//! instead. An edit-in-place page asks its `hit()` about each ([`PaneInner::on_page_mouse`]),
//! and core takes the answer as an `InputEvent::PageMouse` (`specs/edit-in-place.md#clicks`);
//! a preview's page asks nothing.
//!
//! ## The image URL scheme
//!
//! A page's base is a `wolf-preview:` URI, so its images reach [`serve_preview_asset`], which
//! the default `webkit6::WebContext` runs for [`PREVIEW_SCHEME`] once the first preview view
//! is made. The handler finds the requesting view's pane in a per-thread registry that
//! [`PaneInner::sync_preview_view`] keeps, and asks core for the image through
//! `WolfCore::preview_asset`, which serves it under its guard
//! (`specs/preview-trust.md#5-the-image-url-scheme`).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::OnceLock;

use adw::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: that glob re-exports `gtk::prelude::*`, which collides
// with `adw::prelude::*` and makes every `WidgetExt` method ambiguous.
use webkit6::prelude::{PolicyDecisionExt, WebViewExt};

use wolf_core::markdown::active_range::ACTIVE_RANGE_SCRIPT;
use wolf_core::markdown::{
    editor_cell_properties, page_zoom, pager, patch, presentation, preview_page, projection,
    raw_text, PREVIEW_PATCH_JS,
};
use wolf_core::preview::link::{self, PreviewLink};
use wolf_core::preview::PREVIEW_SCHEME;
use wolf_core::{InputEvent, MarkdownCursor, Rgb, MARKER_COLUMN_STRIDE};

use crate::editor_inset::EDITOR_PADDING_PX;
use crate::frame_metrics;
use crate::frame_stats::Bucket;
use crate::layout::PaneId;
use crate::page_host::PageKind;
use crate::page_presentation::{self, Delivery, GridSize, HitAsks, PageMouse, Step};
use crate::preview_link;
use crate::preview_ui::{
    self, AppLoads, DocumentUpdate, FullLoad, LoadInFlight, PreviewFilePress, PreviewLoad,
};
use crate::preview_width;
use crate::refusal;

use super::{launch_uri, px, PaneInner};

/// One live preview view, the pane view it belongs to and its pane, as
/// [`serve_preview_asset`] looks a request's view up.
type PreviewViewEntry = (glib::WeakRef<webkit6::WebView>, Weak<PaneInner>, PaneId);

thread_local! {
    /// Every live preview view on this thread, which is GTK's main thread.
    static PREVIEW_VIEWS: RefCell<Vec<PreviewViewEntry>> = const { RefCell::new(Vec::new()) };
    /// Whether [`PREVIEW_SCHEME`]'s handler is registered on the default web context.
    static SCHEME_REGISTERED: Cell<bool> = const { Cell::new(false) };
}

/// Registers [`serve_preview_asset`] for [`PREVIEW_SCHEME`] on the default web context, once.
fn register_preview_scheme() {
    if SCHEME_REGISTERED.get() {
        return;
    }
    let Some(context) = webkit6::WebContext::default() else {
        stderr_line!("wolf-gnome: no default web context; preview images will not load");
        return;
    };
    context.register_uri_scheme(PREVIEW_SCHEME, serve_preview_asset);
    SCHEME_REGISTERED.set(true);
}

/// Builds a preview web view: [`PREVIEW_SCHEME`] registered, a `webkit6::UserContentManager`
/// running [`preview_ui::SCROLL_REPORT_JS`] with its handler registered, core's
/// [`ACTIVE_RANGE_SCRIPT`], the page logic of an edit-in-place page, and
/// [`page_presentation::PAGE_GRID_JS`] and [`page_presentation::PAGE_MOUSE_JS`], each with its
/// handler registered, the settings of
/// [`preview_ui::preview_settings`], and no focus. Every preview view comes from here, the
/// stylesheet's DOM tests' view included, so they load a page as a pane does.
///
/// It connects no signal: a caller connects `script-message-received` on the view's content
/// manager, and whatever else it needs, itself.
pub fn new_preview_view() -> webkit6::WebView {
    register_preview_scheme();
    let content = webkit6::UserContentManager::new();
    content.add_script(&webkit6::UserScript::new(
        preview_ui::SCROLL_REPORT_JS,
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserScriptInjectionTime::Start,
        &[],
        &[],
    ));
    content.add_script(&webkit6::UserScript::new(
        ACTIVE_RANGE_SCRIPT,
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserScriptInjectionTime::Start,
        &[],
        &[],
    ));
    content.add_script(&webkit6::UserScript::new(
        page_presentation::PAGE_GRID_JS,
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserScriptInjectionTime::Start,
        &[],
        &[],
    ));
    content.add_script(&webkit6::UserScript::new(
        page_presentation::PAGE_MOUSE_JS,
        webkit6::UserContentInjectedFrames::TopFrame,
        webkit6::UserScriptInjectionTime::Start,
        &[],
        &[],
    ));
    if !content.register_script_message_handler(preview_ui::SCROLL_REPORT_HANDLER, None) {
        stderr_line!("wolf-gnome: the preview scroll report handler could not be registered");
    }
    if !content.register_script_message_handler(page_presentation::PAGE_GRID_HANDLER, None) {
        stderr_line!("wolf-gnome: the page grid report handler could not be registered");
    }
    if !content.register_script_message_handler(page_presentation::PAGE_MOUSE_HANDLER, None) {
        stderr_line!("wolf-gnome: the page mouse handler could not be registered");
    }
    let view = webkit6::WebView::builder()
        .user_content_manager(&content)
        .settings(&preview_ui::preview_settings())
        .build();
    // No focus may enter the view, matching its host: a focusable widget under `pane_area` that a
    // rebuild destroys is the wedge `focus_inside_pane_area` guards against.
    view.set_focusable(false);
    view.set_can_focus(false);
    view
}

/// Answers a [`PREVIEW_SCHEME`] request with the image core serves for it, or a not-found
/// error when core refuses it or the request's view is no pane's.
fn serve_preview_asset(request: &webkit6::URISchemeRequest) {
    let uri = request.uri().map(|u| u.to_string()).unwrap_or_default();
    let target = request.web_view().and_then(|view| {
        PREVIEW_VIEWS.with(|views| {
            views.borrow().iter().find_map(|(weak, inner, id)| {
                (weak.upgrade().as_ref() == Some(&view)).then(|| inner.upgrade().map(|i| (i, *id)))
            })
        })
    });
    let asset = target
        .flatten()
        .and_then(|(inner, id)| inner.preview_asset(id, &uri));
    match asset {
        Some(asset) => {
            let len = i64::try_from(asset.bytes.len()).unwrap_or(-1);
            let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(asset.bytes));
            request.finish(&stream, len, Some(asset.mime));
        }
        None => {
            let mut error = glib::Error::new(
                gio::IOErrorEnum::NotFound,
                "core serves no such image to this preview",
            );
            request.finish_error(&mut error);
        }
    }
}

/// One pane whose web view has to take a pushed body on this wake, with everything the
/// load needs — all of it read in ONE `panes` borrow.
///
/// A named value rather than a `(PaneId, PreviewLoad)` tuple in
/// [`PaneInner::apply_pushed_bodies`], following the [`super::PaneJoin`] /
/// [`super::PaneState`] precedent. The fields are read at the SAME INSTANT, and that is the
/// whole reason the load strategy is decided here rather than at the load: `update`, `arrives`
/// and `carried` depend on `loaded` and on whether a fragment is pending.
struct DueRender {
    /// The pane to load into.
    id: PaneId,
    /// The pane's window, whose history names the preview's entry.
    win: i64,
    /// The load the join saw: its source, body version and theme.
    load: PreviewLoad,
    /// The source file's absolute path, for [`link::base_uri_for`] and the pane's history. Empty
    /// for a nameless buffer, which is exactly the case that yields no base URI.
    source: PathBuf,
    /// Whether this body may be brought into the loaded page in place or must go through a full
    /// `load_html` ([`preview_ui::pushed_body_update`]).
    update: DocumentUpdate,
    /// Whether this load brings the view a document it did not hold ([`preview_ui::arrives`]),
    /// which restores the scroll the pane's history recorded for the preview.
    arrives: bool,
    /// The scroll a theme change's full load carries across, the one the page last reported
    /// ([`preview_ui::changes_theme`]); `None` for any other load.
    carried: Option<f64>,
}

impl PaneInner {
    /// Brings every pane's web view into line with its page: creates or removes the view, and
    /// zooms and frames it on this wake, loads the bodies core pushed since each view's last load
    /// through [`Self::apply_pushed_bodies`], then presents each edit-in-place page its window's
    /// frame through [`Self::present_page_frames`].
    ///
    /// Called from [`Self::on_render_wake`] AFTER [`Self::refresh_pane_state`], which
    /// is what fills `page` and `current_load`, and BEFORE [`Self::sync_pane_grids`].
    ///
    /// **Nothing on this path may be gated on `Snapshot::seq`.** Core's publish of a body
    /// and the `wolf_windows` notification that carries a preview's source fire the wake
    /// WITHOUT bumping `seq`, so a `seq` gate would suppress every reload this function
    /// exists to issue.
    pub(super) fn refresh_previews(self: &Rc<Self>) {
        let ids: Vec<PaneId> = self.panes.borrow().keys().copied().collect();
        for id in &ids {
            self.sync_preview_view(*id);
            self.apply_page_zoom(*id);
            self.apply_preview_frame(*id);
        }
        self.apply_pushed_bodies();
        self.present_page_frames();
    }

    /// Loads each due pane's pushed body into that pane's web view.
    ///
    /// A pane is due when the body core pushed for its source, or its pane's theme, is not what its
    /// view's document holds, and no full load is in flight to the view. Reading a body is a
    /// snapshot read and loading it hands WebKit a string, so this runs on every wake with no gate,
    /// and from [`Self::catch_up_pushed_bodies`]: core rendered the body on its own runtime.
    ///
    /// An edit-in-place page whose window has a frame is never due for a swap: it takes only the
    /// body a frame names, in the task that presents the frame ([`Self::present_page_frame`]).
    fn apply_pushed_bodies(&self) {
        let framed: HashSet<i64> = self
            .core
            .borrow()
            .as_ref()
            .map_or_else(HashSet::new, |core| {
                core.read_snapshot()
                    .in_place_frames
                    .keys()
                    .copied()
                    .collect()
            });
        // Every field is read in this one borrow, at one instant: `update` depends on `loaded`, the
        // load in flight and a pending fragment.
        let due: Vec<DueRender> = {
            let panes = self.panes.borrow();
            panes
                .iter()
                .filter_map(|(id, p)| {
                    let current = p.current_load.get()?;
                    let loaded = p.loaded.get();
                    // Each `RefCell` read is its own statement, so no borrow outlives
                    // the value it produces.
                    let fragment_pending = p.pending_fragment.borrow().is_some();
                    let update = preview_ui::pushed_body_update(
                        current,
                        loaded,
                        p.load_in_flight.get(),
                        fragment_pending,
                    )?;
                    let (source, kind) = p
                        .page
                        .borrow()
                        .as_ref()
                        .map(|page| (page.source_path.clone(), page.kind))
                        .unwrap_or((PathBuf::new(), PageKind::Preview));
                    if kind == PageKind::EditInPlace
                        && framed.contains(&p.win)
                        && update == DocumentUpdate::InPlaceEligible
                    {
                        return None;
                    }
                    let carried = preview_ui::changes_theme(current, loaded, fragment_pending);
                    Some(DueRender {
                        id: *id,
                        win: p.win,
                        load: current,
                        source,
                        update,
                        arrives: preview_ui::arrives(current, loaded, fragment_pending),
                        carried: if carried { p.last_scroll.get() } else { None },
                    })
                })
                .collect()
        };
        for DueRender {
            id,
            win,
            load,
            source,
            update,
            arrives,
            carried,
        } in due
        {
            let (body, recorded, cursor) = {
                let core_ref = self.core.borrow();
                let Some(core) = core_ref.as_ref() else {
                    return;
                };
                let read_start = frame_metrics::begin();
                let body = core.preview_body(load.source_bufnr);
                frame_metrics::end(Bucket::PrevRender, read_start);
                let recorded = if arrives {
                    core.history_preview_scroll(win, &source)
                } else {
                    None
                };
                let cursor = core.read_snapshot().followed_cursor(load.source_bufnr);
                (body, recorded, cursor)
            };
            // Gone since the join: core dropped it with the last page of its buffer.
            let Some(body) = body else {
                continue;
            };
            // Set before the load, so the page reports nothing until the recorded scroll applies.
            if let Some(p) = self.panes.borrow().get(&id) {
                if let Some(scroll) = recorded.or(carried) {
                    p.pending_scroll.set(Some(scroll));
                }
                // An arrival's scroll is the new document's, so the one before it is never carried.
                if arrives {
                    p.last_scroll.set(recorded);
                }
            }
            let handed = PreviewLoad {
                source_bufnr: load.source_bufnr,
                body_version: body.version,
                theme: load.theme,
            };
            let load_start = frame_metrics::begin();
            let source = source.to_string_lossy();
            let loading =
                self.load_preview_document(id, &body.body, &source, update, handed, cursor);
            frame_metrics::end(Bucket::PrevLoad, load_start);
            if loading {
                continue;
            }
            // Recorded even on the load's no-view return; sound only because every due pane has a view.
            // See notes/crates/wolf-gnome/src/pane_view/preview.rs.md#every-due-pane-has-a-view
            if let Some(p) = self.panes.borrow().get(&id) {
                p.loaded.set(Some(handed));
            }
        }
    }

    /// Runs [`Self::apply_pushed_bodies`] outside a wake, for a preview load's finish and for the
    /// reissue after a refused navigation, under a `pane.prev` region of its own.
    fn catch_up_pushed_bodies(&self) {
        let _guard = frame_metrics::scope(Bucket::PanePrev);
        self.apply_pushed_bodies();
    }

    /// The image `uri` core serves to pane `pane_id`'s page, or `None` when it serves
    /// none or the pane or core is gone.
    fn preview_asset(
        &self,
        pane_id: PaneId,
        uri: &str,
    ) -> Option<wolf_core::preview::asset::PreviewAsset> {
        let win = self.panes.borrow().get(&pane_id).map(|p| p.win)?;
        let core_ref = self.core.borrow();
        core_ref.as_ref()?.preview_asset(win, uri)
    }

    /// Creates pane `pane_id`'s web view when it comes to host a page, and removes and
    /// drops it when it stops. No-op when the two already agree.
    ///
    /// **Lazy, never eager.** A `WebView` spawns its own WebProcess; creating one per
    /// pane at launch would move every existing cage smoke's timing budget for panes
    /// that will never show a page.
    ///
    /// The view is an OVERLAY child of the pane's `host`, so it composites above the
    /// `DrawingArea` and below the window-level overlay the pickers live in — GTK 4
    /// paints overlay children after the main child and all its descendants, so a
    /// picker is over a page by construction.
    ///
    /// The signal handlers are connected HERE, on the one path that creates a view, so
    /// a view can never exist without them: `decide-policy` routes a clicked link
    /// through [`Self::on_preview_link`] and cancels every other navigation the pane
    /// did not issue, as [`Self::admit_preview_navigation`] decides
    /// (`specs/preview-trust.md`), and reports each refusal to
    /// [`Self::on_preview_navigation_refused`], `load-changed` records a load's start through
    /// [`Self::on_preview_load_started`] and its finish through
    /// [`Self::on_preview_load_finished`], which catches the pane up and applies a waiting
    /// cross-file fragment or saved scroll, `web-process-terminated` ends the loads in flight
    /// through [`Self::on_preview_web_process_terminated`], and the view's own
    /// `webkit6::UserContentManager` runs [`preview_ui::SCROLL_REPORT_JS`] and hands
    /// each report to [`Self::on_scroll_report`] and each post of
    /// [`page_presentation::PAGE_MOUSE_JS`] to [`Self::on_page_mouse`], and a capture-phase primary
    /// `gtk::GestureClick` runs [`Self::on_pane_clicked`] on a press in the page (see
    /// the module's "A press on the page"). Each handler captures a [`Weak`] rather
    /// than the `Rc`, since the view outlives nothing but is owned by a `PaneWidgets`
    /// this `PaneInner` owns.
    ///
    /// The view comes from [`new_preview_view`], so it is built with
    /// [`preview_ui::preview_settings`] and a document's own script never runs.
    ///
    /// [`Weak`]: std::rc::Weak
    fn sync_preview_view(self: &Rc<Self>, pane_id: PaneId) {
        let panes = self.panes.borrow();
        let Some(p) = panes.get(&pane_id) else {
            return;
        };
        let wants = p.page.borrow().is_some();
        let has = p.web.borrow().is_some();
        if wants == has {
            return;
        }
        if wants {
            let view = new_preview_view();
            if let Some(content) = view.user_content_manager() {
                let weak = Rc::downgrade(self);
                content.connect_script_message_received(
                    Some(preview_ui::SCROLL_REPORT_HANDLER),
                    move |_content, value| {
                        if let Some(inner) = weak.upgrade() {
                            inner.on_scroll_report(pane_id, value.to_double());
                        }
                    },
                );
                let weak = Rc::downgrade(self);
                content.connect_script_message_received(
                    Some(page_presentation::PAGE_GRID_HANDLER),
                    move |_content, value| {
                        if let Some(inner) = weak.upgrade() {
                            inner.on_page_grid(pane_id, &value.to_str());
                        }
                    },
                );
                let weak = Rc::downgrade(self);
                content.connect_script_message_received(
                    Some(page_presentation::PAGE_MOUSE_HANDLER),
                    move |_content, value| {
                        if let Some(inner) = weak.upgrade() {
                            inner.on_page_mouse(pane_id, &value.to_str());
                        }
                    },
                );
            }
            {
                let weak = Rc::downgrade(self);
                view.connect_decide_policy(move |_view, decision, decision_type| {
                    // `PolicyDecisionType` first, not redundant with the downcast: `NewWindowAction` is the same
                    // class. See notes/wolf-gnome/following-a-link-in-the-preview.md
                    if decision_type != webkit6::PolicyDecisionType::NavigationAction {
                        return false;
                    }
                    let refused = || {
                        if let Some(inner) = weak.upgrade() {
                            inner.on_preview_navigation_refused(pane_id);
                        }
                    };
                    let Some(nav) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>()
                    else {
                        decision.ignore();
                        refused();
                        return true;
                    };
                    let Some(action) = nav.navigation_action() else {
                        decision.ignore();
                        refused();
                        return true;
                    };
                    let kind = action.navigation_type();
                    let user_gesture = action.is_user_gesture();
                    let alt = gdk::ModifierType::from_bits_truncate(action.modifiers())
                        .contains(gdk::ModifierType::ALT_MASK);
                    let uri = action
                        .request()
                        .and_then(|r| r.uri())
                        .map(|u| u.to_string())
                        .unwrap_or_default();
                    if kind == webkit6::NavigationType::LinkClicked && !uri.is_empty() {
                        // Answer first, act second: `on_preview_link` can issue the blocking
                        // `preview_file`, which would hold WebKit's signal emission open.
                        decision.ignore();
                        if let Some(inner) = weak.upgrade() {
                            inner.on_preview_navigation_refused(pane_id);
                            inner.on_preview_link(pane_id, &uri, user_gesture, alt);
                        }
                        return true;
                    }
                    // Only the pane's own `load_html` goes through: `Other`, to the base it was
                    // handed, once. See specs/preview-trust.md
                    let admitted = weak.upgrade().is_some_and(|inner| {
                        let is_other = kind == webkit6::NavigationType::Other;
                        inner.admit_preview_navigation(pane_id, is_other, &uri)
                    });
                    if admitted {
                        // `false` lets the default handler `use_()` the decision; `true` here
                        // would leave the pane's own load unanswered and the page blank.
                        return false;
                    }
                    // `true` means this handler answered the decision.
                    decision.ignore();
                    refused();
                    true
                });
            }
            {
                let weak = Rc::downgrade(self);
                view.connect_load_changed(move |_view, event| {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    match event {
                        webkit6::LoadEvent::Started => inner.on_preview_load_started(pane_id),
                        webkit6::LoadEvent::Finished => inner.on_preview_load_finished(pane_id),
                        _ => {}
                    }
                });
            }
            {
                let weak = Rc::downgrade(self);
                view.connect_web_process_terminated(move |_view, _reason| {
                    if let Some(inner) = weak.upgrade() {
                        inner.on_preview_web_process_terminated(pane_id);
                    }
                });
            }
            {
                // Capture phase, since WebKit's own click gesture claims the press in the bubble phase. Never
                // claim here, or WebKit loses the press and with it the link click and the drag selection.
                let click = gtk::GestureClick::new();
                click.set_button(gdk::BUTTON_PRIMARY);
                click.set_propagation_phase(gtk::PropagationPhase::Capture);
                let weak = Rc::downgrade(self);
                click.connect_pressed(move |_click, _n_press, _x, _y| {
                    if let Some(inner) = weak.upgrade() {
                        inner.on_pane_clicked(pane_id);
                    }
                });
                view.add_controller(click);
            }
            p.host.add_overlay(&view);
            // Explicit, though `false` is GTK's default: a measured WebView would add its size request to the
            // overlay's and inflate the pane minimum (`editor_inset::min_pane_size`, every smoke's geometry).
            p.host.set_measure_overlay(&view, false);
            PREVIEW_VIEWS.with(|views| {
                let mut views = views.borrow_mut();
                views.retain(|(weak, _, _)| weak.upgrade().is_some());
                views.push((view.downgrade(), Rc::downgrade(self), pane_id));
            });
            *p.web.borrow_mut() = Some(view);
        } else {
            // Taken out in its own statement, so no borrow of `web` is live across the
            // GTK teardown below.
            let existing = p.web.borrow_mut().take();
            if let Some(view) = existing {
                p.host.remove_overlay(&view);
                PREVIEW_VIEWS.with(|views| {
                    views
                        .borrow_mut()
                        .retain(|(weak, _, _)| weak.upgrade().is_some_and(|v| v != view));
                });
                // These belong to the view: a fresh view has an empty document, so a stale `loaded` would
                // patch an empty page and a stale fragment or scroll apply to another page.
                p.loaded.set(None);
                p.load_in_flight.set(LoadInFlight::default());
                p.root_style.borrow_mut().clear();
                *p.app_loads.borrow_mut() = AppLoads::default();
                *p.pending_fragment.borrow_mut() = None;
                p.pending_scroll.set(None);
                p.last_scroll.set(None);
                p.drop_page_records();
                p.drop_pager_records();
                *p.hit_asks.borrow_mut() = HitAsks::default();
                p.full_load.set(FullLoad::Idle);
                p.grid_asked.set(false);
            }
        }
    }

    /// Whether a navigation of pane `pane_id`'s view to `uri` answers a load
    /// [`Self::load_preview_document`] handed it, consuming that load; `is_other` is whether its
    /// type is `Other`. `decide-policy` is emitted after `load_html` returns, so no `panes`
    /// borrow is live here.
    fn admit_preview_navigation(&self, pane_id: PaneId, is_other: bool, uri: &str) -> bool {
        self.panes
            .borrow()
            .get(&pane_id)
            .is_some_and(|p| p.app_loads.borrow_mut().admit(is_other, uri))
    }

    /// Carries out what a click on a link inside pane `pane_id`'s page means,
    /// having already answered WebKit's navigation decision.
    ///
    /// `uri` is what WebKit resolved against the document's base URI, so the
    /// relative-to-absolute arithmetic is already done and core's
    /// [`link::classify`] only has to name the shape. The match carries no
    /// `_` arm, so a new [`PreviewLink`] variant is an `E0004` here.
    ///
    /// The pane's window handle and its bound source path are looked up PER EVENT
    /// rather than captured in the signal closure ([`Self::on_pane_press`]'s pattern):
    /// both move when the pane is rebound, and following the previous binding would
    /// repoint a pane the user is no longer looking at.
    ///
    /// `user_gesture` is the navigation's `is_user_gesture()`, and a launch needs it
    /// ([`link::require_gesture`]). A link core refuses, and a local link core's
    /// `preview_file` declines, both say why through [`crate::refusal::refuse`]. A declined
    /// link is still never handed to the desktop's default handler
    /// (`specs/preview-trust.md#4-following-a-clicked-link`). A page whose kind previews no
    /// linked file ([`crate::page_host::PageKind::previews_linked_files`]) refuses a local
    /// link without asking core, as one core declines.
    ///
    /// `alt` is whether Alt was held, and a page whose kind follows no such link
    /// ([`crate::page_host::PageKind::follows_link`]) does nothing, since its press went to
    /// core (`specs/edit-in-place.md#clicks`).
    fn on_preview_link(self: &Rc<Self>, pane_id: PaneId, uri: &str, user_gesture: bool, alt: bool) {
        let win = self.panes.borrow().get(&pane_id).map(|p| p.win);
        let Some(win) = win else {
            return;
        };
        let (source_path, previews_files, follows) = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| {
                p.page.borrow().as_ref().map(|page| {
                    let source = page.source_path.to_string_lossy().into_owned();
                    let kind = page.kind;
                    (source, kind.previews_linked_files(), kind.follows_link(alt))
                })
            })
            .unwrap_or((String::new(), false, true));
        if !follows {
            return;
        }

        let classified = link::classify(uri, &source_path);
        match link::require_gesture(classified, user_gesture) {
            PreviewLink::OpenExternally { uri } => {
                let parent = self.toplevel_window();
                launch_uri(parent.as_ref(), &uri, "preview link", &self.core);
            }
            PreviewLink::ScrollToFragment { fragment } => {
                self.scroll_preview_to_fragment(pane_id, &fragment);
            }
            PreviewLink::PreviewFile { .. } if !previews_files => {
                refusal::refuse(Some(&self.core), preview_link::IN_PLACE_LINKED_FILE_REFUSAL);
            }
            PreviewLink::PreviewFile { path, fragment } => {
                // `preview_file` blocks the main thread, so it takes the same liveness gate as every other call.
                // See notes/wolf-gnome/crash-and-stall-recovery.md
                let liveness = {
                    let core_ref = self.core.borrow();
                    core_ref.as_ref().map(|core| core.liveness())
                };
                match preview_ui::preview_file_press(liveness) {
                    PreviewFilePress::Refuse(reason) => {
                        refusal::refuse(Some(&self.core), &preview_link::refusal_message(reason));
                    }
                    PreviewFilePress::Follow => {
                        let source_bufnr = {
                            let core_ref = self.core.borrow();
                            core_ref
                                .as_ref()
                                .map_or(0, |core| core.preview_file(win, &path))
                        };
                        if source_bufnr > 0 {
                            // Unconditionally, `Some` or `None`: writing only `Some` lets a later fragment-less link scroll
                            // to the previous link's anchor.
                            if let Some(p) = self.panes.borrow().get(&pane_id) {
                                *p.pending_fragment.borrow_mut() = fragment;
                            }
                        } else {
                            refusal::refuse(
                                Some(&self.core),
                                &preview_link::refusal_message(&format!(
                                    "the captive Neovim declined to preview {path:?} — it is \
                                     unreadable, it is not Markdown, or the RPC failed"
                                )),
                            );
                        }
                    }
                }
            }
            PreviewLink::Refuse(reason) => {
                refusal::refuse(Some(&self.core), &preview_link::refusal_message(reason));
            }
        }
    }

    /// Records the finished load as the body pane `pane_id`'s view holds, sends the pane's root
    /// style again, catches the pane up with the body core pushed while the load was in flight,
    /// then applies a waiting cross-file fragment, else, for an edit-in-place page, its window's
    /// frame ([`Self::present_page_frame`]) and an ask of its grid, else a waiting saved scroll, a
    /// restored pane's or the one its history recorded for the preview it arrived at.
    ///
    /// Only the last load's finish does this, which ends the full load in flight, of either kind
    /// of page ([`FullLoad::finished`]): the finish of a load another superseded does nothing, as
    /// the page it brought is going. An edit-in-place page takes no saved scroll: it scrolls only
    /// by the page logic's rules (`specs/edit-in-place-page.md#page-rules`).
    ///
    /// The style goes first, because one changed while the load was in flight is not in
    /// the loaded document's `<html>` tag, and a scroll must land on the capped layout.
    /// When the catch-up hands the view another full load, this returns before the fragment
    /// and the scroll, which belong to that load's own `LoadEvent::Finished`.
    ///
    /// Connected to `load-changed` and reached on [`webkit6::LoadEvent::Finished`] alone, as
    /// [`Self::on_preview_load_started`] is on `Started`. That edge is produced by a real
    /// `load_html` and NEVER by an in-place update of the body, which is why
    /// [`preview_ui::document_update`] forces a full load whenever the fragment slot is occupied.
    /// A restored preview's first load is a full one, since nothing was loaded before it, and so
    /// is every arrival ([`preview_ui::arrives`]).
    ///
    /// Each slot is TAKEN in a statement of its own, so the scroll runs once and a
    /// later unrelated load — the next edit's re-render — does not repeat it.
    fn on_preview_load_finished(&self, pane_id: PaneId) {
        let last = self.panes.borrow().get(&pane_id).is_some_and(|p| {
            let mut load = p.full_load.get();
            let last = load.finished();
            p.full_load.set(load);
            last
        });
        if !last {
            return;
        }
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            let mut in_flight = p.load_in_flight.get();
            if let Some(finished) = in_flight.finish() {
                p.loaded.set(Some(finished));
            }
            p.load_in_flight.set(in_flight);
        }
        let restyle = self.panes.borrow().get(&pane_id).and_then(|p| {
            let style = p.root_style.borrow();
            if style.is_empty() {
                return None;
            }
            Some((
                p.web.borrow().clone()?,
                preview_width::apply_root_style_js(&style),
            ))
        });
        if let Some((view, script)) = restyle {
            view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
                if let Err(err) = result {
                    stderr_line!("wolf-gnome: preview root style failed: {err}");
                }
            });
        }
        self.catch_up_pushed_bodies();
        let reloading = self
            .panes
            .borrow()
            .get(&pane_id)
            .is_some_and(|p| p.load_in_flight.get().is_pending());
        if reloading {
            return;
        }
        let in_place = self.panes.borrow().get(&pane_id).is_some_and(|p| {
            let kind = p.page.borrow().as_ref().map(|page| page.kind);
            kind == Some(PageKind::EditInPlace)
        });
        let fragment = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| p.pending_fragment.borrow_mut().take());
        if let Some(fragment) = fragment {
            self.scroll_preview_to_fragment(pane_id, &fragment);
            if !in_place {
                self.present_pager(pane_id);
            }
            return;
        }
        if in_place {
            if let Some(p) = self.panes.borrow().get(&pane_id) {
                p.pending_scroll.set(None);
                *p.presented.borrow_mut() = None;
            }
            self.present_page_frame(pane_id, false);
            self.ask_page_grid(pane_id);
            return;
        }
        let pending = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| Some((p.pending_scroll.take()?, p.web.borrow().clone()?)));
        if let Some((fraction, view)) = pending {
            let script = preview_ui::scroll_to_fraction_js(fraction);
            view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
                if let Err(err) = result {
                    stderr_line!("wolf-gnome: preview scroll restore failed: {err}");
                }
            });
        }
        self.present_pager(pane_id);
    }

    /// Records pane `pane_id`'s `LoadEvent::Started`, after which a refused navigation keeps the
    /// load in flight ([`LoadInFlight::start`]), and takes it into the view's [`FullLoad`], so
    /// that only the finish of the last load handed to it ends the full load in flight.
    fn on_preview_load_started(&self, pane_id: PaneId) {
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            let mut in_flight = p.load_in_flight.get();
            in_flight.start();
            p.load_in_flight.set(in_flight);
            let mut load = p.full_load.get();
            load.started();
            p.full_load.set(load);
        }
    }

    /// Answers a navigation pane `pane_id`'s view refused. One refused before the pane's own load
    /// has started cancels that load, and WebKitGTK reports no event for it, so the load is
    /// dropped ([`LoadInFlight::refuse`]) and a pass from an idle callback issues it again.
    fn on_preview_navigation_refused(self: &Rc<Self>, pane_id: PaneId) {
        let dropped = self.panes.borrow().get(&pane_id).is_some_and(|p| {
            let mut in_flight = p.load_in_flight.get();
            let dropped = in_flight.refuse();
            p.load_in_flight.set(in_flight);
            dropped
        });
        if !dropped {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(inner) = weak.upgrade() {
                inner.catch_up_pushed_bodies();
            }
        });
    }

    /// Drops pane `pane_id`'s load in flight and ends its full load in flight
    /// ([`FullLoad::web_process_ended`]) when its view's web process ends, which sends that load
    /// no `LoadEvent::Finished`. It issues nothing: the next pass's full load starts a new web
    /// process.
    fn on_preview_web_process_terminated(&self, pane_id: PaneId) {
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.load_in_flight.set(LoadInFlight::default());
            let mut load = p.full_load.get();
            load.web_process_ended();
            p.full_load.set(load);
        }
    }

    /// Presents each edit-in-place page that holds a load, and no full load in flight, its
    /// window's frame ([`Self::present_page_frame`]) and asks it its grid once, and releases the
    /// active range and the painted ranges of a preview's page that was presented one, as an
    /// edit-in-place page that became a preview's was. A preview's page drops what the pane
    /// recorded as handed to it as an edit-in-place page
    /// ([`super::PaneWidgets::drop_page_records`]) and is then handed its pager's presentation
    /// and match string ([`Self::present_pager`]), and an edit-in-place page drops the pager's
    /// records ([`super::PaneWidgets::drop_pager_records`]), first clearing the painted ranges
    /// with `paint('')` when it was handed a preview's match string.
    ///
    /// Nothing is presented to a page whose full load is in flight, so `presented` is what the
    /// page holds: the last load's finish presents it ([`Self::on_preview_load_finished`]).
    pub(super) fn present_page_frames(&self) {
        let due: Vec<(PaneId, PageKind)> = self
            .panes
            .borrow()
            .iter()
            .filter(|(_, p)| preview_ui::page_settled(p.loaded.get(), p.full_load.get()))
            .filter_map(|(id, p)| Some((*id, p.page.borrow().as_ref()?.kind)))
            .collect();
        for (id, kind) in due {
            match kind {
                PageKind::Preview => {
                    let release = self.panes.borrow().get(&id).and_then(|p| {
                        p.grid_asked.set(false);
                        let presented = p.presented.borrow().is_some();
                        p.drop_page_records();
                        presented.then_some(())?;
                        Some((p.web.borrow().clone()?, p.win))
                    });
                    if let Some((view, win)) = release {
                        evaluate_active_range(
                            &view,
                            win,
                            "deactivate",
                            page_presentation::DEACTIVATE_JS,
                        );
                    }
                    self.present_pager(id);
                }
                PageKind::EditInPlace => {
                    // A preview's string can name the body a frame names, so it goes first.
                    // See specs/preview-navigation.md#a-previews-page
                    let clear = self.panes.borrow().get(&id).and_then(|p| {
                        let painted = p.pager_paint.borrow().is_some();
                        p.drop_pager_records();
                        painted.then_some(())?;
                        p.web.borrow().clone()
                    });
                    if let Some(view) = clear {
                        let script = page_presentation::paint_js("");
                        view.evaluate_javascript(
                            &script,
                            None,
                            None,
                            gio::Cancellable::NONE,
                            |r| {
                                if let Err(err) = r {
                                    stderr_line!(
                                        "wolf-gnome: page pager paint clear failed: {err}"
                                    );
                                }
                            },
                        );
                    }
                    self.present_page_frame(id, false);
                    let asked = self
                        .panes
                        .borrow()
                        .get(&id)
                        .is_none_or(|p| p.grid_asked.get());
                    if !asked {
                        self.ask_page_grid(id);
                    }
                }
            }
        }
    }

    /// Hands pane `pane_id`'s preview page, when it holds a load and no full load is in flight,
    /// the presentation of its window's pager ([`page_presentation::pager_js`]) when core's
    /// [`pager::build`] answers one that differs from the one last handed, records it, and asks
    /// the page its view ([`Self::ask_page_view`]), as
    /// specs/preview-navigation.md#the-cursor-and-the-page says. With the active-range log on, it
    /// writes a [`page_presentation::pager_log_line`] of each presentation it hands.
    ///
    /// Before it, from the same snapshot read, it hands the page its window's match string with
    /// the version of the body the view holds ([`page_presentation::pager_paint_js`]) when the
    /// pair differs from the one last handed, the string being the one last handed while
    /// [`projection::search_paint`] answers none, as specs/preview-navigation.md#a-previews-page
    /// says, and logs it ([`page_presentation::pager_paint_log_line`]), then core's question about
    /// its raw-markup blocks ([`Self::hand_raw_question`]).
    fn present_pager(&self, pane_id: PaneId) {
        let target = self.panes.borrow().get(&pane_id).and_then(|p| {
            let preview = p.page.borrow().as_ref().map(|page| page.kind) == Some(PageKind::Preview);
            let loaded = p.loaded.get();
            let ready = preview && preview_ui::page_settled(loaded, p.full_load.get());
            let handed = p.pager_handed.borrow().clone();
            let painted = p.pager_paint.borrow().clone();
            let version = loaded.map(|load| load.body_version)?;
            ready.then_some((p.web.borrow().clone()?, p.win, handed, painted, version))
        });
        let Some((view, win, handed, painted, version)) = target else {
            return;
        };
        let read = self.core.borrow().as_ref().map(|core| {
            let snap = core.read_snapshot();
            let paint = projection::search_paint(&snap, win);
            let presentation =
                pager::build(&snap, win).zip(snap.pagers.get(&win).map(|p| (p.line, p.col)));
            (paint, presentation, raw_text::question(&snap, win))
        });
        let Some((paint, presentation, question)) = read else {
            return;
        };
        let paint = paint.or_else(|| painted.as_ref().map(|(s, _)| s.clone()));
        if let Some(paint) = paint {
            if painted.as_ref() != Some(&(paint.clone(), version)) {
                if let Some(p) = self.panes.borrow().get(&pane_id) {
                    *p.pager_paint.borrow_mut() = Some((paint.clone(), version));
                }
                if active_range_log() {
                    let logged = page_presentation::pager_paint_log_line(win, version, &paint);
                    stderr_line!("{logged}");
                }
                let script = page_presentation::pager_paint_js(&paint, version);
                view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
                    if let Err(err) = result {
                        stderr_line!("wolf-gnome: page pager paint failed: {err}");
                    }
                });
            }
        }
        if let Some(question) = question {
            self.hand_raw_question(pane_id, &view, PageKind::Preview, question, version);
        }
        let Some((presentation, (line, col))) = presentation else {
            return;
        };
        if handed.as_deref() == Some(presentation.as_str()) {
            return;
        }
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            *p.pager_handed.borrow_mut() = Some(presentation.clone());
        }
        if active_range_log() {
            let logged = page_presentation::pager_log_line(win, line, col, &presentation);
            stderr_line!("{logged}");
        }
        let script = page_presentation::pager_js(&presentation);
        view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
            if let Err(err) = result {
                stderr_line!("wolf-gnome: page pager failed: {err}");
            }
        });
        self.ask_page_view(pane_id);
    }

    /// Presents pane `pane_id`'s frame again by a swap ([`Self::present_page_frame`]) after its
    /// page refused a patch ([`evaluate_patch`]), when the page holds a load and no full load
    /// is in flight, as [`Self::present_page_frames`] asks. A full load handed after the patch
    /// drops the kept body ([`super::PaneWidgets::drop_page_records`]), and the last load's
    /// finish presents the frame ([`Self::on_preview_load_finished`]).
    fn present_refused_page(&self, pane_id: PaneId) {
        let ready = self.panes.borrow().get(&pane_id).is_some_and(|p| {
            // The question was handed for a body the page refused, so it goes again after the swap.
            *p.raw_handed.borrow_mut() = None;
            preview_ui::page_settled(p.loaded.get(), p.full_load.get())
        });
        if ready {
            self.present_page_frame(pane_id, true);
        }
    }

    /// Presents pane `pane_id`'s page its window's frame, as [`page_presentation::step`] decides
    /// from the body the page shows and the presentation it was last given: the presentation
    /// alone, or the body the frame names brought in and then the presentation, in one task.
    ///
    /// The body comes by core's patch from the body the pane keeps for the page, where
    /// [`page_presentation::delivery`] says so, and by a swap with its version otherwise. A
    /// patch the page refuses changes nothing, and its answer presents the frame again with
    /// `swap`, which swaps whatever the step and patches from no kept body, unless a full load is
    /// in flight ([`Self::present_refused_page`]).
    ///
    /// The frame, its body and the presentation, built by [`presentation::build`] for the
    /// pane's focus ([`page_presentation::is_focused`]), come from one snapshot read with the
    /// match string [`projection::search_paint`] answers. Nothing is sent while the window has no
    /// frame. After either, the page is asked its view ([`Self::ask_page_view`]).
    ///
    /// The string goes after the present or the swap in the same script when
    /// [`page_presentation::paint_due`] says so against the one last handed, and alone otherwise.
    /// Once the page holds the frame's body, it is handed core's question about its raw-markup
    /// blocks, from the same snapshot read ([`Self::hand_raw_question`]).
    fn present_page_frame(&self, pane_id: PaneId, swap: bool) {
        let focused =
            page_presentation::is_focused(self.tab_focused.get(), pane_id, self.active_pane());
        let target = self.panes.borrow().get(&pane_id).and_then(|p| {
            let view = p.web.borrow().clone()?;
            let presented = p.presented.borrow().clone();
            let held = p.page_paint.borrow().clone();
            let kept = p.held_body.borrow().clone().filter(|_| !swap);
            Some((view, p.win, p.loaded.get(), presented, held, kept))
        });
        let Some((view, win, loaded, presented, held, kept)) = target else {
            return;
        };
        let read = self.core.borrow().as_ref().and_then(|core| {
            let snap = core.read_snapshot();
            let (frame, body) = snap.in_place_frame(win)?;
            // A swap keeps the page's theme, so a theme change still finds the load it replaces.
            let named = PreviewLoad {
                source_bufnr: frame.source_bufnr,
                body_version: frame.body_version,
                theme: loaded?.theme,
            };
            let paint = projection::search_paint(&snap, win);
            Some((
                named,
                body.clone(),
                presentation::build(&snap, win, focused)?,
                paint,
                raw_text::question(&snap, win),
            ))
        });
        let Some((named, body, p, paint, question)) = read else {
            return;
        };
        let due = page_presentation::paint_due(held.as_deref(), paint.as_deref());
        let paint_js = due.map(page_presentation::paint_js);
        let with_paint = |script: String| match &paint_js {
            Some(paint) => format!("{script} {paint}"),
            None => script,
        };
        let shown = loaded.map(|load| load.body_version);
        let step = if swap {
            Step::SwapAndPresent
        } else {
            page_presentation::step(shown, presented.as_deref(), named.body_version, &p)
        };
        let handed = match step {
            Step::None => {
                if let Some(script) = &paint_js {
                    view.evaluate_javascript(
                        script,
                        None,
                        None,
                        gio::Cancellable::NONE,
                        |result| {
                            if let Err(err) = result {
                                stderr_line!("wolf-gnome: page paint failed: {err}");
                            }
                        },
                    );
                }
                true
            }
            Step::Present => {
                let script = with_paint(page_presentation::present_js(&p));
                if let Some(widgets) = self.panes.borrow().get(&pane_id) {
                    *widgets.presented.borrow_mut() = Some(p);
                }
                evaluate_active_range(&view, win, "present", &script);
                self.ask_menu_cell_again(win, &view);
                true
            }
            Step::SwapAndPresent => {
                let patch = kept.as_ref().and_then(|older| patch::patch(older, &body));
                match page_presentation::delivery(kept.is_some(), patch.as_deref()) {
                    Delivery::Patch(patch) => {
                        let script =
                            page_presentation::patch_and_present_js(patch, &p, paint_js.as_deref());
                        if let Some(widgets) = self.panes.borrow().get(&pane_id) {
                            *widgets.presented.borrow_mut() = Some(p);
                            widgets.loaded.set(Some(named));
                            *widgets.held_body.borrow_mut() = Some(body);
                        }
                        evaluate_patch(&view, pane_id, win, &script);
                        self.ask_menu_cell_again(win, &view);
                        true
                    }
                    Delivery::Swap => match preview_swap_payload(&body.body) {
                        Ok(literal) => {
                            let script = with_paint(page_presentation::swap_and_present_js(
                                &preview_swap_script(&literal, Some(named.body_version)),
                                &p,
                            ));
                            if let Some(widgets) = self.panes.borrow().get(&pane_id) {
                                *widgets.presented.borrow_mut() = Some(p);
                                widgets.loaded.set(Some(named));
                                *widgets.held_body.borrow_mut() = Some(body);
                            }
                            evaluate_active_range(&view, win, "swap-present", &script);
                            self.ask_menu_cell_again(win, &view);
                            true
                        }
                        Err(err) => {
                            stderr_line!(
                                "wolf-gnome: the body of window {win}'s frame could not be \
                                 encoded ({err}); nothing presented"
                            );
                            false
                        }
                    },
                }
            }
        };
        if let Some(due) = due.filter(|_| handed) {
            if let Some(widgets) = self.panes.borrow().get(&pane_id) {
                *widgets.page_paint.borrow_mut() = Some(due.to_owned());
            }
        }
        if let Some(question) = question.filter(|_| handed) {
            let version = named.body_version;
            self.hand_raw_question(pane_id, &view, PageKind::EditInPlace, question, version);
        }
        if step != Step::None {
            self.ask_page_view(pane_id);
        }
    }

    /// Hands pane `pane_id`'s page `view`, of `kind`, `question`, core's question about its
    /// raw-markup blocks, with `version` the body version the page shows
    /// ([`page_presentation::raw_read_js`]), when the pair differs from the one last handed, and
    /// records it. A string answer goes to core unread as an `InputEvent::RawText`, as
    /// specs/raw-markup-text.md#front-ends says.
    fn hand_raw_question(
        &self,
        pane_id: PaneId,
        view: &webkit6::WebView,
        kind: PageKind,
        question: String,
        version: u64,
    ) {
        let fresh = self.panes.borrow().get(&pane_id).is_some_and(|p| {
            let record = match kind {
                PageKind::EditInPlace => &p.raw_handed,
                PageKind::Preview => &p.pager_raw_handed,
            };
            let pair = (question.clone(), version);
            let fresh = record.borrow().as_ref() != Some(&pair);
            if fresh {
                *record.borrow_mut() = Some(pair);
            }
            fresh
        });
        let Some(inner) = registered_pane(view).filter(|_| fresh) else {
            return;
        };
        let win = self.panes.borrow().get(&pane_id).map(|p| p.win);
        let Some(win) = win else {
            return;
        };
        let script = page_presentation::raw_read_js(&question, version);
        view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, move |result| {
            let answer = match result {
                Ok(answer) if answer.is_string() => answer.to_str().to_string(),
                Ok(_) => return,
                Err(err) => {
                    stderr_line!("wolf-gnome: page raw read failed: {err}");
                    return;
                }
            };
            let Some(inner) = inner.upgrade() else {
                return;
            };
            if let Some(core) = inner.core.borrow().as_ref() {
                core.send_input(InputEvent::RawText { win, answer });
            };
        });
    }

    /// Asks pane `pane_id`'s page its grid ([`page_presentation::ASK_GRID_JS`]), which it posts
    /// to [`Self::on_page_grid`], and records it as asked.
    fn ask_page_grid(&self, pane_id: PaneId) {
        let view = self.panes.borrow().get(&pane_id).and_then(|p| {
            p.grid_asked.set(true);
            p.web.borrow().clone()
        });
        if let Some(view) = view {
            view.evaluate_javascript(
                page_presentation::ASK_GRID_JS,
                None,
                None,
                gio::Cancellable::NONE,
                |result| {
                    if let Err(err) = result {
                        stderr_line!("wolf-gnome: page grid ask failed: {err}");
                    }
                },
            );
        }
    }

    /// Sends the grid pane `pane_id`'s page answered, `answer`, as the pane's grid size, when the
    /// pane shows an edit-in-place page and the answer differs from the size it last sent
    /// ([`page_presentation::resize`]), and records it as sent. Until the page answers, the grid
    /// keeps the size it had.
    ///
    /// An answer that sends no resize has the page asked its view ([`Self::ask_page_view`]). A
    /// resize asks nothing, since core can read a view sent with a resize against the grid from
    /// before it; each present after it asks.
    fn on_page_grid(&self, pane_id: PaneId, answer: &str) {
        let send = self.panes.borrow().get(&pane_id).and_then(|p| {
            let kind = p.page.borrow().as_ref().map(|page| page.kind);
            if kind != Some(PageKind::EditInPlace) {
                return None;
            }
            let grid = p.grid.get()?;
            let last = p
                .requested_grid
                .get()
                .map(|(cols, rows)| GridSize { cols, rows });
            let size = page_presentation::resize(page_presentation::grid_size(answer), last)?;
            p.requested_grid.set(Some((size.cols, size.rows)));
            Some((grid, size))
        });
        let Some((grid, size)) = send else {
            self.ask_page_view(pane_id);
            return;
        };
        if let Some(core) = self.core.borrow().as_ref() {
            core.resize_grid(grid, size.cols, size.rows);
        }
    }

    /// Asks the page its view, an edit-in-place page's or a preview's ([`Self::ask_page_view`]),
    /// and hands core the scroll fraction pane `pane_id`'s page reported, when
    /// [`preview_ui::reported_scroll`] accepts it and no restored scroll waits to apply, which
    /// core's next capture of the pane takes (`WolfCore::set_preview_scroll`).
    fn on_scroll_report(&self, pane_id: PaneId, value: f64) {
        let target = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| Some((p.win, p.web.borrow().clone()?)));
        if let Some((win, view)) = target {
            self.ask_menu_cell_again(win, &view);
        }
        self.ask_page_view(pane_id);
        let Some(scroll) = preview_ui::reported_scroll(value) else {
            return;
        };
        let win = {
            let panes = self.panes.borrow();
            let p = panes
                .get(&pane_id)
                .filter(|p| p.pending_scroll.get().is_none());
            p.map(|p| {
                p.last_scroll.set(Some(scroll));
                p.win
            })
        };
        let Some(win) = win else {
            return;
        };
        let core_ref = self.core.borrow();
        if let Some(core) = core_ref.as_ref() {
            core.set_preview_scroll(win, scroll);
        }
    }

    /// Asks pane `pane_id`'s page its view when it holds a load, no full load is in flight and no
    /// ask of it is out ([`page_presentation::ViewAsks`]): an edit-in-place page
    /// [`page_presentation::VIEW_JS`] through `view_asks`, and a preview's
    /// [`page_presentation::PAGER_VIEW_JS`] through `pager_asks`. The answer reaches
    /// [`Self::on_page_view`], a failed ask's as none.
    fn ask_page_view(&self, pane_id: PaneId) {
        let target = self.panes.borrow().get(&pane_id).and_then(|p| {
            let kind = p.page.borrow().as_ref().map(|page| page.kind)?;
            let ready = preview_ui::page_settled(p.loaded.get(), p.full_load.get());
            let view = p.web.borrow().clone()?;
            let inner = registered_pane(&view)?;
            let asks = match kind {
                PageKind::EditInPlace => &p.view_asks,
                PageKind::Preview => &p.pager_asks,
            };
            (ready && asks.borrow_mut().want()).then_some((view, inner, kind))
        });
        let Some((view, inner, kind)) = target else {
            return;
        };
        let asked = view.downgrade();
        let script = match kind {
            PageKind::EditInPlace => page_presentation::VIEW_JS,
            PageKind::Preview => page_presentation::PAGER_VIEW_JS,
        };
        view.evaluate_javascript(script, None, None, gio::Cancellable::NONE, move |result| {
            let answer = match result {
                Ok(answer) if answer.is_string() => Some(answer.to_str().to_string()),
                Ok(_) => None,
                Err(err) => {
                    stderr_line!("wolf-gnome: page view ask failed: {err}");
                    None
                }
            };
            if let Some(inner) = inner.upgrade() {
                inner.on_page_view(pane_id, &asked, kind, answer.as_deref());
            }
        });
    }

    /// Takes `answer`, pane `pane_id`'s page's answer to the ask of its view made in `asked` of a
    /// page of `kind`, or `None` for none, unless `asked` is no longer the pane's view. Hands core
    /// the view [`page_presentation::ViewAsks`] forwards, unread, as an `InputEvent::PageView`
    /// (`specs/edit-in-place.md#the-slice`, `specs/preview-navigation.md#the-view`), and asks
    /// again when another ask was wanted meanwhile. A page that is no longer of `kind` forwards
    /// nothing. With the active-range log on, it logs each view it forwards, an edit-in-place
    /// page's as a [`page_presentation::view_log_line`] and a preview's as a
    /// [`page_presentation::pager_view_log_line`].
    fn on_page_view(
        &self,
        pane_id: PaneId,
        asked: &glib::WeakRef<webkit6::WebView>,
        kind: PageKind,
        answer: Option<&str>,
    ) {
        let outcome = self.panes.borrow().get(&pane_id).and_then(|p| {
            let view = p.web.borrow().clone()?;
            if asked.upgrade().as_ref() != Some(&view) {
                return None;
            }
            let same = p.page.borrow().as_ref().map(|page| page.kind) == Some(kind);
            let asks = match kind {
                PageKind::EditInPlace => &p.view_asks,
                PageKind::Preview => &p.pager_asks,
            };
            let (forward, again) = asks.borrow_mut().answered(answer.filter(|_| same));
            Some((p.win, forward, again))
        });
        let Some((win, forward, again)) = outcome else {
            return;
        };
        if let Some(view) = forward {
            if let Some(core) = self.core.borrow().as_ref() {
                if active_range_log() {
                    let logged = match kind {
                        PageKind::EditInPlace => page_presentation::view_log_line(win, &view),
                        PageKind::Preview => page_presentation::pager_view_log_line(win, &view),
                    };
                    stderr_line!("{logged}");
                }
                core.send_input(InputEvent::PageView { win, view });
            }
        }
        if again {
            self.ask_page_view(pane_id);
        }
    }

    /// Takes `body`, a press, drag or release pane `pane_id`'s page posted
    /// ([`page_presentation::PAGE_MOUSE_JS`]), and asks an edit-in-place page its `hit()` at the
    /// event's point, at once unless an ask is out, which it then waits for
    /// ([`page_presentation::HitAsks`]). A preview's page asks nothing, and a body the script did
    /// not post is dropped.
    fn on_page_mouse(&self, pane_id: PaneId, body: &str) {
        let Some(mouse) = page_presentation::page_mouse(body) else {
            return;
        };
        let ask = self.panes.borrow().get(&pane_id).and_then(|p| {
            let kind = p.page.borrow().as_ref().map(|page| page.kind);
            if !matches!(kind, Some(PageKind::EditInPlace)) {
                return None;
            }
            p.hit_asks.borrow_mut().add(mouse)
        });
        if let Some(mouse) = ask {
            self.ask_page_hit(pane_id, mouse);
        }
    }

    /// Asks pane `pane_id`'s page its `hit()` at `mouse`'s point ([`page_presentation::hit_js`]),
    /// whose answer reaches [`Self::on_page_hit`], a failed ask's as none. A pane with no view
    /// drops its asks.
    fn ask_page_hit(&self, pane_id: PaneId, mouse: PageMouse) {
        let target = self.panes.borrow().get(&pane_id).and_then(|p| {
            let found = p
                .web
                .borrow()
                .clone()
                .and_then(|view| Some((registered_pane(&view)?, view)));
            if found.is_none() {
                *p.hit_asks.borrow_mut() = HitAsks::default();
            }
            found
        });
        let Some((inner, view)) = target else {
            return;
        };
        let asked = view.downgrade();
        let script = page_presentation::hit_js(mouse.x, mouse.y);
        view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, move |result| {
            let answer = match result {
                Ok(answer) if answer.is_string() => Some(answer.to_str().to_string()),
                Ok(_) => None,
                Err(err) => {
                    stderr_line!("wolf-gnome: page hit ask failed: {err}");
                    None
                }
            };
            if let Some(inner) = inner.upgrade() {
                inner.on_page_hit(pane_id, &asked, mouse, answer.as_deref());
            }
        });
    }

    /// Takes `answer`, pane `pane_id`'s page's answer to the ask of its `hit()` at `mouse`'s point
    /// made in `asked`, or `None` for none, unless `asked` is no longer the pane's view, whose
    /// teardown dropped its asks. Hands core the answer unread with `mouse`, `null` for none, as
    /// an `InputEvent::PageMouse` (`specs/edit-in-place.md#clicks`), then asks about the event
    /// that waits next.
    fn on_page_hit(
        &self,
        pane_id: PaneId,
        asked: &glib::WeakRef<webkit6::WebView>,
        mouse: PageMouse,
        answer: Option<&str>,
    ) {
        let outcome = self.panes.borrow().get(&pane_id).and_then(|p| {
            let view = p.web.borrow().clone()?;
            if asked.upgrade().as_ref() != Some(&view) {
                return None;
            }
            let next = p.hit_asks.borrow_mut().answered();
            Some((p.win, next))
        });
        let Some((win, next)) = outcome else {
            return;
        };
        let hit = answer.unwrap_or("null");
        if let Some(core) = self.core.borrow().as_ref() {
            if active_range_log() {
                stderr_line!("{}", page_presentation::mouse_log_line(win, &mouse, hit));
            }
            core.send_input(mouse.input(win, hit.to_owned()));
        }
        if let Some(next) = next {
            self.ask_page_hit(pane_id, next);
        }
    }

    /// Runs `script` in the page of this tab's active pane for the test-only
    /// [`crate::coordinator::SMOKE_PAGE_SCRIPT_ACTION`], and writes one
    /// [`crate::coordinator::SMOKE_PAGE_SCRIPT_PREFIX`] line to stderr: `win=<win>
    /// answer=<answer>`, the script's value as a string, once it has run, `win=<win>
    /// failed=<error>` when it throws, or `none` when the pane hosts no page.
    pub(super) fn run_smoke_page_script(&self, script: &str) {
        let prefix = crate::coordinator::SMOKE_PAGE_SCRIPT_PREFIX;
        let target = self.active_pane().and_then(|id| {
            let panes = self.panes.borrow();
            let p = panes.get(&id)?;
            let view = p.web.borrow().clone()?;
            Some((p.win, view))
        });
        let Some((win, view)) = target else {
            stderr_line!("{prefix}none");
            return;
        };
        view.evaluate_javascript(script, None, None, gio::Cancellable::NONE, move |result| {
            match result {
                Ok(answer) => stderr_line!("{prefix}win={win} answer={}", answer.to_str()),
                Err(err) => stderr_line!("{prefix}win={win} failed={err}"),
            }
        });
    }

    /// Asks the page in `view` the box of the completion popup's cell, row `row` and column `col`
    /// of its grid, as the ask `token` (`page_presentation::CellAnchor`), whose answer reaches
    /// [`Self::on_menu_cell`] with the zoom level `view` stands at as it asks. A failed ask
    /// reaches it as an answer of none, which hides the popup until a later ask answers a box.
    /// With the active-range log on, the page answers its reading too.
    pub(super) fn ask_menu_cell(&self, view: &webkit6::WebView, token: u64, row: i64, col: i64) {
        let script = if active_range_log() {
            page_presentation::cell_reading_js(row, col)
        } else {
            page_presentation::cell_js(row, col)
        };
        let Some(weak) = registered_pane(view) else {
            return;
        };
        let zoom = view.zoom_level();
        view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, move |result| {
            let answer = match result {
                Ok(answer) => Some(answer.to_str().to_string()),
                Err(err) => {
                    stderr_line!("{} {err}", page_presentation::MENU_ASK_FAILED_PREFIX);
                    None
                }
            };
            if let Some(inner) = weak.upgrade() {
                inner.on_menu_cell(token, answer.as_deref(), zoom);
            }
        });
    }

    /// Asks window `win`'s page in `view` again for the completion popup's cell, when the popup is
    /// anchored to a cell of that window's grid: its page was presented a frame or scrolled.
    fn ask_menu_cell_again(&self, win: i64, view: &webkit6::WebView) {
        let mut anchor = self.cell_anchor.get();
        let Some(token) = anchor.again(win) else {
            return;
        };
        self.cell_anchor.set(anchor);
        if let Some((_, row, col)) = anchor.cell() {
            self.ask_menu_cell(view, token, row, col);
        }
    }

    /// Takes `answer`, the page's answer at zoom level `zoom` to the ask `token` for the
    /// completion popup's cell or `None` for an ask that failed, unless a later ask superseded
    /// it, and re-places the popup when it took it.
    fn on_menu_cell(&self, token: u64, answer: Option<&str>, zoom: f64) {
        let logged = active_range_log();
        let cell = if logged {
            let value: Option<serde_json::Value> =
                answer.and_then(|answer| serde_json::from_str(answer).ok());
            let inner = value
                .as_ref()
                .and_then(|v| v.get("answer"))
                .map(ToString::to_string);
            inner.and_then(|inner| page_presentation::cell_box(&inner, zoom))
        } else {
            answer.and_then(|answer| page_presentation::cell_box(answer, zoom))
        };
        let mut anchor = self.cell_anchor.get();
        if !anchor.answered(token, cell) {
            return;
        }
        self.cell_anchor.set(anchor);
        if logged {
            *self.menu_page.borrow_mut() = answer.map(ToOwned::to_owned);
        }
        let snap = {
            let core_ref = self.core.borrow();
            let Some(core) = core_ref.as_ref() else {
                return;
            };
            core.read_snapshot()
        };
        self.place_pum(&snap);
    }

    /// Scrolls pane `pane_id`'s page to the element with id `fragment`.
    ///
    /// Shared by the same-document arm of [`Self::on_preview_link`] and by
    /// [`Self::on_preview_load_finished`], because the two differ only in WHEN they
    /// run. An encoding failure prints and issues nothing rather than falling back to
    /// a raw interpolation, which would be a script-injection seam
    /// ([`preview_link::scroll_into_view_js`]).
    fn scroll_preview_to_fragment(&self, pane_id: PaneId, fragment: &str) {
        let view = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| p.web.borrow().clone());
        let Some(view) = view else {
            return;
        };
        match preview_link::scroll_into_view_js(fragment) {
            Ok(script) => {
                view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
                    if let Err(err) = result {
                        stderr_line!("wolf-gnome: preview fragment scroll failed: {err}");
                    }
                })
            }
            Err(err) => stderr_line!(
                "wolf-gnome: preview fragment {fragment:?} could not be encoded ({err}); \
                 no scroll issued"
            ),
        }
    }

    /// The toplevel [`gtk::Window`] this pane view is inside, or `None` before it is
    /// rooted.
    ///
    /// Only [`launch_uri`] needs it, as the parent the desktop portal centres its
    /// chooser on, and `None` is legal there — it costs the dialog its parent and
    /// nothing else.
    fn toplevel_window(&self) -> Option<gtk::Window> {
        self.pane_area.root().and_downcast::<gtk::Window>()
    }

    /// Sets pane `pane_id`'s web view's zoom level, when it differs, to the zoom [`page_zoom`]
    /// answers for the pane's theme, the published layout's, at the tab's font scale: a page in
    /// Traditional or Modern is drawn at the scale and one in Manuscript at 1
    /// (`specs/preview.md#font-size`). A pane with no theme yet takes 1.
    ///
    /// It runs before [`Self::apply_preview_frame`], whose root style is given over the zoom the
    /// view stands at, and on the wake that creates a view before that view's first load, so a
    /// page loaded while the scale is not 1 is drawn at it from its first paint.
    pub(super) fn apply_page_zoom(&self, pane_id: PaneId) {
        let theme = self.published.borrow().pane(pane_id).and_then(|b| b.theme);
        let zoom = theme.map_or(1.0, |theme| page_zoom(theme, self.font_scale()));
        let view = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| p.web.borrow().clone());
        if let Some(view) = view {
            if view.zoom_level() != zoom {
                view.set_zoom_level(zoom);
            }
        }
    }

    /// Frames pane `pane_id`'s web view to the whole pane below its statusbar strip, by
    /// margins on the overlay child, and sends its page the root style that caps the
    /// content and carries the editor's cells and the page's colours when that style changed,
    /// then, to an edit-in-place page that holds a load and no full load in flight, an ask of its
    /// grid, which the style can change.
    ///
    /// The view spans the gutters and side margins so the page's scrollbar sits at the
    /// pane's edge and the margins scroll and click as the page. The cap is the page's,
    /// [`preview_width::root_style`] under the same [`Self::pane_cap`] an editor grid
    /// uses, so the content lands on [`Self::pane_grid_rect_for`]'s rect. That cap comes
    /// from the pane's own cached `full_width`, which is its page's
    /// [`crate::page_host::HostedPage::full_width`]: for a preview the SOURCE buffer's flag,
    /// never the preview window's, whose entry describes a scratch buffer nobody reads.
    ///
    /// The colours come from [`wolf_core::Snapshot::preview_colours`]. The view takes the
    /// background the grid fills with, `resolve(0)`'s, as its own: WebKitGTK paints that before
    /// the page first renders and wherever the page does not. Before Neovim reports them, the
    /// page keeps its theme's colours and the view WebKitGTK's background.
    ///
    /// The editor's cells are the font size and cell height the tab's grids paint with,
    /// [`crate::CellMetrics::size_px`] and [`crate::CellMetrics::cell_h`], as
    /// [`editor_cell_properties`] writes them for the pane's theme, the published layout's.
    ///
    /// The style's padding and cap are the view's pixels over the zoom level the view stands at,
    /// which [`Self::apply_page_zoom`] sets.
    pub(super) fn apply_preview_frame(&self, pane_id: PaneId) {
        let (normal, colours) = self.core.borrow().as_ref().map_or((None, None), |core| {
            let snapshot = core.read_snapshot();
            (
                snapshot.highlights.resolve(0).bg,
                snapshot.preview_colours(),
            )
        });
        let theme = self.published.borrow().pane(pane_id).and_then(|b| b.theme);
        let cell = self.metrics();
        let cells = theme
            .map(|theme| editor_cell_properties(theme, cell.size_px, cell.cell_h))
            .unwrap_or_default();
        let panes = self.panes.borrow();
        let Some(p) = panes.get(&pane_id) else {
            return;
        };
        let view = p.web.borrow().clone();
        let Some(view) = view else {
            return;
        };
        view.set_margin_start(0);
        view.set_margin_top(px(self.font().statusbar.height));
        view.set_margin_end(0);
        view.set_margin_bottom(0);
        let style = preview_width::root_style(
            self.pane_cap(p.full_width.get()),
            EDITOR_PADDING_PX,
            &cells,
            colours.as_ref(),
            view.zoom_level(),
        );
        let Some(script) = preview_width::style_update(&p.root_style.borrow(), &style) else {
            return;
        };
        *p.root_style.borrow_mut() = style;
        if let Some(Rgb { r, g, b }) = normal {
            let channel = |c: u8| f32::from(c) / 255.0;
            view.set_background_color(&gdk::RGBA::new(channel(r), channel(g), channel(b), 1.0));
        }
        view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
            if let Err(err) = result {
                stderr_line!("wolf-gnome: preview root style failed: {err}");
            }
        });
        let in_place =
            p.page.borrow().as_ref().map(|page| page.kind) == Some(PageKind::EditInPlace);
        let ask = in_place && preview_ui::page_settled(p.loaded.get(), p.full_load.get());
        drop(panes);
        if ask {
            self.ask_page_grid(pane_id);
        }
    }

    /// Puts `body`, a body core pushed, on screen in pane `pane_id`'s web view: IN PLACE by
    /// patching it into a preview's loaded page with [`preview_patch_script`], or swapping it into
    /// an edit-in-place one, where `update` allows, which keeps `cursor`'s line where it was in the
    /// viewport, and otherwise by a full
    /// `load_html` of
    /// core's page around it in `load`'s theme ([`preview_page`]), which carries the pane's root
    /// style in its `<html>` tag, so it never paints uncapped. `load` is the key of the body
    /// handed, and `cursor` the one [`wolf_core::Snapshot::followed_cursor`] answered for its
    /// source with it.
    ///
    /// Returns `true` when it handed the view a full load, which is then in flight, and `false`
    /// when it brought the body in or the pane has no view.
    ///
    /// An edit-in-place page's swap, with `in_place`, reapplies its active range in the swap's
    /// own JavaScript task ([`page_presentation::swap_js`]). A full load drops what its page was
    /// presented, and nothing is presented to it until the last load's finish.
    ///
    /// ## The scroll measurement — do NOT simplify this back to `load_html`
    ///
    /// A full `load_html` DESTROYS the scroll offset. Measured under `cage` on a
    /// 1,114,719-byte document from the real renderer: `window.scrollY` read **0 in 24
    /// of 24** samples having been 2000 immediately before, while the JSON body swap
    /// preserved it in 24 of 24 — at 5.3 ms against 55.7 ms, shipping ~102 KB per
    /// keystroke instead of 1.11 MB, and re-decoding no inlined base64 font at all.
    /// The symptom of "simplifying" this is the reader thrown back to the top of the
    /// document on every keystroke, which is exactly what a live preview is not.
    ///
    /// ## The in-place update and the full load
    ///
    /// Every page of a theme shares the head core builds once for it, so a body brought into a
    /// page loaded in its pane's theme lands under the head it was rendered for. The caller's
    /// [`preview_ui::document_update`] forces a full load for a first load, a source switch,
    /// which needs the new file's base URI, a waiting cross-file fragment, which needs a
    /// `LoadEvent::Finished` edge, and a theme change, which needs the theme's head. A theme
    /// change of one source carries the scroll the page last reported across that load, as a
    /// pending scroll. A JSON encoding that fails falls back to a full load too.
    ///
    /// A full load is in flight from `load_html` until its `LoadEvent::Finished`, recorded in the
    /// pane's `LoadInFlight`. The caller hands the view no body meanwhile
    /// ([`preview_ui::pushed_body_update`]), because one brought in before the commit lands in the
    /// outgoing document, and the finish catches the pane up ([`Self::on_preview_load_finished`]).
    ///
    /// ## The base URI
    ///
    /// A full load hands `load_html` [`link::base_uri_for`]`(source_path)`, a `wolf-preview:`
    /// URI naming the SOURCE FILE rather than its directory — so a relative `beta.md` in the
    /// document resolves by replacing the last segment, and a relative image reaches
    /// [`serve_preview_asset`]. The page has no `file:` origin. `None` for a nameless buffer,
    /// which is passed straight through; core's link classification carries what a click in
    /// such a document delivers.
    ///
    /// ## The documented "an absolute path kills the web process" hazard, measured
    ///
    /// `webkit_web_view_load_html`'s API documentation, in WebKitGTK's `WebKit-6.0.gir`,
    /// says that when `base_uri` is non-null, "absolute local paths that are not
    /// children of @base_uri will cause the web process to terminate". Core passes
    /// `Tag::Image` and raw HTML blocks through verbatim, so an ordinary user document
    /// arrives here carrying whatever absolute path its author wrote. Were that
    /// sentence true on this front-end, a base URI would be WORSE than none: merely
    /// previewing a file would kill the pane.
    ///
    /// The method: on the Linux worker, under `cage`, a `web-process-terminated`
    /// handler connected temporarily beside this view's others in
    /// [`Self::sync_preview_view`], one run per document, each a Markdown source
    /// holding one raw HTML block: an `<img>` naming a real file by absolute path
    /// OUTSIDE the base's directory, an absolute path that does not exist,
    /// `<img src="/etc/hosts">`, `/etc/passwd`, `file:///etc/shadow`, a `../`
    /// traversal, an out-of-base `<link rel=stylesheet>` and `<script src>`, an
    /// out-of-base `<iframe>`, and the relative and in-base controls. The handler's
    /// falsifier is part of the method: `SIGKILL` to the WebProcess must read
    /// `reason=Crashed` on the same build, or the silence is an unwired signal and not
    /// evidence.
    ///
    /// The method ran under a `file:` base; under the `wolf-preview:` base it is unmeasured.
    ///
    /// **By that method the signal fired in none of the eleven.** Every run reached
    /// `LoadEvent::Finished` with the preview still bound and the app alive, and the
    /// out-of-base image rendered. Those runs had no content security policy: the one every
    /// render carries refuses the stylesheet and the script. That worker's container cannot
    /// run bubblewrap, so WebKit runs the web process unsandboxed there and says so on
    /// stderr (`Bubblewrap does not work inside of this container, sandboxing will be
    /// disabled.`), and the reading says nothing about a sandboxed one.
    ///
    /// Pixels are NOT a reading of this and a re-measurement must not use them: after
    /// that deliberate kill the capture was byte-identical to the healthy one, because
    /// the last committed frame stays on screen. Connect the signal.
    ///
    /// No smoke takes this reading, so it speaks for the WebKitGTK the method last ran
    /// against, and only running the method again re-checks it.
    ///
    /// ## Neither path runs the document's script
    ///
    /// Page script is off in the view and refused by the document's policy
    /// (`specs/preview-trust.md`), and a `<script>` adopted by an in-place update would not run
    /// regardless, being flagged "already started" by `DOMParser`.
    fn load_preview_document(
        &self,
        pane_id: PaneId,
        body: &str,
        source_path: &str,
        update: DocumentUpdate,
        load: PreviewLoad,
        cursor: MarkdownCursor,
    ) -> bool {
        let Some((view, win, root_style, in_place)) = ({
            let panes = self.panes.borrow();
            panes.get(&pane_id).and_then(|p| {
                let view = p.web.borrow().clone()?;
                let kind = p.page.borrow().as_ref().map(|page| page.kind);
                let in_place = kind == Some(PageKind::EditInPlace);
                Some((view, p.win, p.root_style.borrow().clone(), in_place))
            })
        }) else {
            return false;
        };

        if update == DocumentUpdate::InPlaceEligible {
            let script = if in_place {
                preview_swap_payload(body)
                    .map(|literal| page_presentation::swap_js(&preview_swap_script(&literal, None)))
            } else {
                preview_patch_script(body, cursor)
            };
            match script {
                Ok(script) => {
                    if let Some(p) = self.panes.borrow().get(&pane_id) {
                        *p.held_body.borrow_mut() = None;
                    }
                    if in_place {
                        evaluate_active_range(&view, win, "swap", &script);
                        return false;
                    }
                    view.evaluate_javascript(
                        &script,
                        None,
                        None,
                        gio::Cancellable::NONE,
                        // A failed swap leaves the previous document and prints; no re-arm, as the next edit reloads.
                        |result| {
                            if let Err(err) = result {
                                stderr_line!("wolf-gnome: preview body swap failed: {err}");
                            }
                        },
                    );
                    return false;
                }
                Err(err) => {
                    stderr_line!(
                        "wolf-gnome: preview body could not be encoded ({err}); \
                         falling back to a full load"
                    );
                }
            }
        }

        let base = link::base_uri_for(source_path);
        // Recorded before the load, so the `decide-policy` it raises finds it pending.
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.app_loads.borrow_mut().issue(base.as_deref());
            let mut in_flight = p.load_in_flight.get();
            in_flight.issue(load);
            p.load_in_flight.set(in_flight);
            let mut full_load = p.full_load.get();
            full_load.hand();
            p.full_load.set(full_load);
            p.drop_page_records();
            p.drop_pager_records();
        }
        view.load_html(
            &preview_page(load.theme, body, &root_style),
            base.as_deref(),
        );
        true
    }
}

/// The pane view `view` belongs to, from the registry [`PaneInner::sync_preview_view`] keeps, so
/// that an answer `view` gives reaches it without the view holding it.
fn registered_pane(view: &webkit6::WebView) -> Option<Weak<PaneInner>> {
    PREVIEW_VIEWS.with(|views| {
        views
            .borrow()
            .iter()
            .find(|(weak, _, _)| weak.upgrade().as_ref() == Some(view))
            .map(|(_, inner, _)| inner.clone())
    })
}

/// Whether the active-range log of [`page_presentation::ACTIVE_RANGE_LOG_ENV`] is on, read once.
pub(super) fn active_range_log() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let raw = std::env::var(page_presentation::ACTIVE_RANGE_LOG_ENV).ok();
        crate::frame_stats::is_enabled(raw.as_deref())
    })
}

/// Evaluates `script`, one that changes window `win`'s page's active range, in `view`. With the
/// active-range log on, the page also answers its reading ([`page_presentation::with_reading`]),
/// which goes to stderr as a [`page_presentation::log_line`] of `call`.
fn evaluate_active_range(view: &webkit6::WebView, win: i64, call: &'static str, script: &str) {
    if !active_range_log() {
        view.evaluate_javascript(script, None, None, gio::Cancellable::NONE, |result| {
            if let Err(err) = result {
                stderr_line!("wolf-gnome: page active range failed: {err}");
            }
        });
        return;
    }
    let script = page_presentation::with_reading(script);
    view.evaluate_javascript(
        &script,
        None,
        None,
        gio::Cancellable::NONE,
        move |result| match result {
            Ok(reading) => {
                let reading = reading.to_str();
                stderr_line!("{}", page_presentation::log_line(win, call, &reading));
            }
            Err(err) => stderr_line!("wolf-gnome: page active range failed: {err}"),
        },
    );
}

/// Evaluates `script`, a [`page_presentation::patch_and_present_js`], in `view`, the view of pane
/// `pane_id` and window `win`. With the active-range log on, the page also answers its reading
/// ([`page_presentation::with_answer_reading`]), logged as `patch-present` or `patch-refused`.
///
/// A patch the page refused presents the pane's frame again by a swap
/// ([`PaneInner::present_refused_page`]), since the page holds a body the pane did not count.
fn evaluate_patch(view: &webkit6::WebView, pane_id: PaneId, win: i64, script: &str) {
    let log = active_range_log();
    let script = if log {
        page_presentation::with_answer_reading(script)
    } else {
        script.to_owned()
    };
    let weak = registered_pane(view);
    view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, move |result| {
        let answer = match result {
            Ok(answer) => answer.to_str().to_string(),
            Err(err) => {
                stderr_line!("wolf-gnome: page patch failed: {err}");
                return;
            }
        };
        let taken = page_presentation::patch_answer(&answer);
        if log {
            if let Some(taken) = taken {
                let call = if taken {
                    "patch-present"
                } else {
                    "patch-refused"
                };
                let reading = answer.split_once(' ').map_or("", |(_, reading)| reading);
                stderr_line!("{}", page_presentation::log_line(win, call, reading));
            }
        }
        match taken {
            Some(true) => {}
            Some(false) => {
                if let Some(inner) = weak.as_ref().and_then(Weak::upgrade) {
                    inner.present_refused_page(pane_id);
                }
            }
            None => stderr_line!("wolf-gnome: page patch failed: the page answered {answer:?}"),
        }
    });
}

/// `body` as a JavaScript string literal whose VALUE is `body`'s JSON text, ready to
/// embed in [`preview_patch_script`]'s `JSON.parse(…)`.
///
/// **Encoded TWICE, and both halves are load-bearing.** The inner
/// `serde_json::to_string` turns the html into a JSON text; the outer one turns that
/// text into a JS string literal. The script's `JSON.parse` undoes exactly the inner
/// encoding, so what reaches the DOM is `body` byte for byte.
///
/// Dropping either half is a runtime failure, not a style change, and it was
/// MEASURED: with one encoding, the literal's value is the html itself, and
/// `JSON.parse` on html throws `SyntaxError: JSON Parse error: Unrecognized token '<'`
/// on the very first swap — the preview then silently keeps showing the previous
/// document while the user types.
///
/// What the encoding buys is that an arbitrary document is safe to embed: `"` and
/// `\` and every control character (a newline becomes `\n`) are escaped, so an
/// apostrophe, a quote, a backslash or a literal `</script>` anywhere in the user's
/// prose is inert — this is JS SOURCE handed to `evaluate_javascript`, never HTML, so
/// `</script>` has nothing to close. **Never build such a script by concatenation.**
///
/// The two replacements close JSON's one gap as a JS literal: U+2028 and U+2029 are
/// legal raw inside a JSON string but are LINE TERMINATORS to a JavaScript grammar
/// before ES2019, where they would end the literal mid-string. Escaping them keeps
/// the value identical and removes the dependency on the engine's conformance —
/// applied to the OUTER text, since that is the one the JS parser reads.
fn preview_swap_payload(body: &str) -> Result<String, serde_json::Error> {
    let json = serde_json::to_string(body)?;
    Ok(serde_json::to_string(&json)?
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029"))
}

/// How many preceding lines [`preview_patch_script`]'s anchor lookup tries by id before it sweeps
/// the column-0 markers, the bound WolfKeyMap's `PreviewScrollSeam.maxAnchorScanLines` sets.
const ANCHOR_SCAN_LINES: u32 = 200;

/// The script that patches `body`, a body core pushed, into a loaded preview page in place, its
/// html encoded by [`preview_swap_payload`], whose failure is the `Err`, and keeps `cursor`'s
/// line at the offset it had in the viewport, whatever grew or shrank above it.
///
/// The patch is core's rule, [`PREVIEW_PATCH_JS`]. Before it the script resolves `cursor`'s
/// anchor and measures its viewport top, and after it resolves the anchor again and scrolls it
/// back to that top. When the anchor does not resolve both before and after the patch, as for
/// the cursor-unknown `line` of `0`, it scrolls back to the offset the page had before the patch.
/// WebKitGTK's own scroll anchoring stays on and can move the page during the patch's layout,
/// and the re-anchor reads the anchor's rect after it. The patch, the measures and the scroll
/// run in one JavaScript task, so no frame between them is painted. The script follows no
/// cursor, and the page's scroll listener reports the offset it leaves
/// ([`preview_ui::SCROLL_REPORT_JS`]).
///
/// An anchor is the marker at `cursor`'s column rounded down to [`MARKER_COLUMN_STRIDE`], else
/// its line's column-0 marker, else the nearest preceding line's within [`ANCHOR_SCAN_LINES`],
/// else the last column-0 marker of a line at or before it. The seam this is shared with is named
/// in `crates/wolf-gnome/src/README.md#ports-of-wolfkeymap-seams`, and the measurements behind it
/// are in `notes/preview-typing-path.md`.
pub fn preview_patch_script(
    body: &str,
    cursor: MarkdownCursor,
) -> Result<String, serde_json::Error> {
    let literal = preview_swap_payload(body)?;
    let MarkdownCursor { line, col } = cursor;
    Ok(format!(
        "(function () {{
{PREVIEW_PATCH_JS}
  var resolve = function (line, col) {{
    if (line < 1) {{ return null; }}
    var c = Math.floor(col / {MARKER_COLUMN_STRIDE}) * {MARKER_COLUMN_STRIDE};
    var e = c > 0 ? document.getElementById('wl-' + line + '-' + c) : null;
    if (e) {{ return e; }}
    e = document.getElementById('wl-' + line + '-0');
    if (e) {{ return e; }}
    for (var l = line - 1, s = 0; l >= 1 && s < {ANCHOR_SCAN_LINES}; l--, s++) {{
      e = document.getElementById('wl-' + l + '-0');
      if (e) {{ return e; }}
    }}
    var all = document.querySelectorAll('.wolf-src[data-col=\"0\"]');
    for (var k = all.length - 1; k >= 0; k--) {{
      if (+all[k].getAttribute('data-line') <= line) {{ return all[k]; }}
    }}
    return null;
  }};
  var doc = new DOMParser().parseFromString(JSON.parse({literal}), \"text/html\");
  if (!doc.body || !document.body) {{ return; }}
  var before = resolve({line}, {col});
  var beforeTop = before ? before.getBoundingClientRect().top : null;
  var beforeY = window.scrollY;
  patch(document.body, doc.body);
  var after = resolve({line}, {col});
  if (after && beforeTop !== null) {{
    window.scrollTo(0, after.getBoundingClientRect().top + window.scrollY - beforeTop);
  }} else {{
    window.scrollTo(0, beforeY);
  }}
}})();"
    ))
}

/// The body-swap script, over an already-encoded `literal` carrying the new body's
/// inner html (see [`preview_swap_payload`]): it hands the decoded body to the page logic's
/// `swap()`, [`ACTIVE_RANGE_SCRIPT`]'s, which every page web view carries, so the parse is
/// core's (specs/edit-in-place-page.md#active-range). With `version`, the page records it as
/// the version of the body it holds, from which it takes a patch, and with `None` it holds none.
fn preview_swap_script(literal: &str, version: Option<u64>) -> String {
    let version = version.map(|v| format!(", {v}")).unwrap_or_default();
    format!(
        "(function () {{ \
           var logic = window.__wolfInPlace; \
           if (!logic) {{ return; }} \
           logic.swap(JSON.parse({literal}){version}); \
         }})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One [`preview_swap_payload`] row: a body, and the reason it is here.
    struct PayloadCase {
        desc: &'static str,
        body: &'static str,
    }

    /// How many named rows the payload table carries.
    ///
    /// It is the ARRAY'S LENGTH in the type below, not something a runtime assertion
    /// compares against: dropping a row is then a compile error rather than a check
    /// that could itself be edited away. The rows are not a sample — each names one
    /// character class that can end a JS string literal early — so losing one silently
    /// is exactly the failure to prevent.
    const NAMED_PAYLOAD_ROWS: usize = 9;

    /// Every character class that can end a JavaScript string literal early, plus the
    /// two that end it early only in JS and not in JSON.
    ///
    /// The bodies are what a Markdown document really produces: an apostrophe in
    /// prose, a quoted phrase, a Windows path in a fenced block, a paragraph break,
    /// and — because pulldown-cmark passes raw HTML straight through — a literal
    /// `</script>`.
    const PAYLOAD_CASES: [PayloadCase; NAMED_PAYLOAD_ROWS] = [
        PayloadCase {
            desc: "empty: a source whose document renders nothing",
            body: "",
        },
        PayloadCase {
            desc: "ordinary html, no escaping needed at all",
            body: "<h1>plain</h1>",
        },
        PayloadCase {
            desc: "an APOSTROPHE in prose",
            body: "<p>don't</p>",
        },
        PayloadCase {
            desc: "a DOUBLE QUOTE, which is the literal's own delimiter",
            body: "<p>she said \"go\"</p>",
        },
        PayloadCase {
            desc: "a BACKSLASH, which is the literal's own escape character",
            body: "<pre><code>C:\\Users\\wolf</code></pre>",
        },
        PayloadCase {
            desc: "a NEWLINE: a raw one ends a JS string literal",
            body: "<p>one</p>\n<p>two</p>",
        },
        PayloadCase {
            desc: "a literal </script>, which pulldown-cmark passes straight through",
            body: "<p>text</p><script>alert(1)</script>",
        },
        PayloadCase {
            desc: "U+2028 LINE SEPARATOR: legal raw in JSON, a line terminator in JS",
            body: "<p>before\u{2028}after</p>",
        },
        PayloadCase {
            desc: "U+2029 PARAGRAPH SEPARATOR: U+2028's twin, and just as fatal",
            body: "<p>before\u{2029}after</p>",
        },
    ];

    /// [`preview_swap_payload`] produces a well-formed JS string literal whose
    /// DOUBLE decode is the body, byte for byte.
    ///
    /// ## What "well-formed JS string literal" means here, executably
    ///
    /// JSON's string grammar is a subset of JavaScript's with exactly one gap: U+2028
    /// and U+2029 are legal raw inside a JSON string but are LINE TERMINATORS to a
    /// JavaScript grammar before ES2019, where they end the literal mid-string. So
    /// `serde_json::from_str::<String>` parsing the payload, plus the absence of those
    /// two code points and of any raw line break, is the whole property — checked
    /// against a real JSON parser rather than by eyeballing the escaping.
    ///
    /// ## The two decodes, and why the first must NOT return the body
    ///
    /// The inner `serde_json::to_string` turns the html into JSON TEXT; the outer one
    /// turns that text into a JS string literal, whose VALUE is therefore JSON text
    /// rather than html — and [`preview_patch_script`]'s `JSON.parse` is what undoes
    /// the inner encoding at the far end. `assert_ne!(once, body)` is the row that
    /// states that: with a single encoding the literal's value IS the html, `JSON.parse`
    /// is handed `<`, and every swap throws `SyntaxError: JSON Parse error:
    /// Unrecognized token '<'` while the preview silently keeps showing the previous
    /// document. That was a measured bug, not a hypothetical.
    ///
    /// **`</script>` is deliberately NOT escaped**, and its row asserts only the round
    /// trip. The payload is JS SOURCE handed to `evaluate_javascript`, never HTML
    /// injected into a `<script>` element, so there is no element for it to close.
    ///
    /// The `assert_ne!` is what tells a double encoding from a single one.
    #[test]
    fn preview_swap_payload_double_encodes_and_round_trips() {
        // The row count is enforced by [`PAYLOAD_CASES`]' own type, so there is no
        // arity assertion here: one would be a tautology against the same constant.
        for case in &PAYLOAD_CASES {
            let (desc, body) = (case.desc, case.body);
            let payload = preview_swap_payload(body).unwrap_or_else(|e| {
                panic!(
                    "preview_swap_payload({body:?}) failed to encode ({e}) — {desc}. Both encodings \
                     are infallible for a `&str`, so an error here means the function does \
                     something other than encode a string."
                )
            });

            // --- well-formedness of the LITERAL --------------------------------
            assert!(
                payload.starts_with('"') && payload.ends_with('"') && payload.len() >= 2,
                "preview_swap_payload({body:?}) produced {payload:?}, which is not delimited by \
                 double quotes — {desc}. It is interpolated into `JSON.parse({{literal}})` as JS \
                 SOURCE, so anything that is not a complete string literal is a syntax error in the \
                 whole swap script."
            );
            for (name, ch) in [
                ("a raw newline", '\n'),
                ("a raw carriage return", '\r'),
                ("U+2028 LINE SEPARATOR", '\u{2028}'),
                ("U+2029 PARAGRAPH SEPARATOR", '\u{2029}'),
            ] {
                assert!(
                    !payload.contains(ch),
                    "preview_swap_payload({body:?}) left {name} raw in {payload:?} — {desc}. All \
                     four are LINE TERMINATORS to a JavaScript grammar before ES2019, so each ends \
                     the literal mid-string and turns the swap script into a syntax error. JSON \
                     escapes the first two for us; the last two it does NOT, which is exactly what \
                     the two explicit replacements are for."
                );
            }

            // --- the first decode: JSON text, NOT the body ---------------------
            let once: String = serde_json::from_str(&payload).unwrap_or_else(|e| {
                panic!(
                    "preview_swap_payload({body:?}) produced {payload:?}, which a JSON parser \
                     rejects ({e}) — {desc}. JSON's string grammar is a subset of JavaScript's, so \
                     a payload JSON cannot read is a payload JavaScript cannot read either."
                )
            });
            assert_ne!(
                once, body,
                "preview_swap_payload({body:?}) produced a literal whose VALUE is the body itself \
                 — {desc}. That is the SINGLE-ENCODING defect: `preview_patch_script` hands this \
                 value to `JSON.parse`, which is then parsing html and throws `Unrecognized token \
                 '<'` on the very first swap, leaving the previous document on screen while the \
                 user types. The value must be the body's JSON TEXT, which the script's `JSON.parse` \
                 decodes."
            );

            // --- the second decode: the body, byte for byte --------------------
            let twice: String = serde_json::from_str(&once).unwrap_or_else(|e| {
                panic!(
                    "the value of preview_swap_payload({body:?}) is {once:?}, which is not JSON text \
                     ({e}) — {desc}. `preview_patch_script`'s `JSON.parse` performs exactly this \
                     decode in the web view, so what fails here fails there."
                )
            });
            assert_eq!(
                twice, body,
                "double-decoding preview_swap_payload({body:?}) gave {twice:?} — {desc}. The two \
                 encodings and the script's one `JSON.parse` must compose to the identity, or the \
                 document that reaches the DOM is not the body core pushed."
            );
        }
    }

    /// The payload and the script are ONE mechanism: the script's `JSON.parse` is what
    /// undoes the payload's inner encoding.
    ///
    /// Property: [`preview_swap_script`] embeds the literal verbatim, inside a
    /// `JSON.parse(` call. Without this, deleting the `JSON.parse` from the script
    /// would leave [`preview_swap_payload_double_encodes_and_round_trips`] green while
    /// the web view was handed JSON text as if it were html — the two halves are only
    /// correct together, so the pairing is asserted rather than assumed.
    #[test]
    fn preview_swap_script_parses_the_literal_it_is_given() {
        let body = "<p>she said \"go\"</p>";
        let payload = preview_swap_payload(body).expect("encoding a &str cannot fail");
        let script = preview_swap_script(&payload, None);

        assert!(
            script.contains(&format!("JSON.parse({payload})")),
            "preview_swap_script did not embed the payload inside a `JSON.parse(...)` call. The \
             payload is DOUBLE encoded precisely because this parse undoes the inner half: without \
             it the DOMParser is handed JSON text — quotes, backslash escapes and all — and \
             renders the document's source instead of the document. Script was:\n{script}"
        );
        assert!(
            script.contains("window.__wolfInPlace") && script.contains(".swap(JSON.parse("),
            "preview_swap_script no longer hands the decoded body to the page logic's `swap()`. \
             The swap's parse is core's, one source for both front-ends and the DOM checker, and \
             the body swap is what preserves the reader's scroll offset (measured: 2000 px \
             preserved in 24 of 24 against 0 in 24 of 24 for a full `load_html`); this assertion \
             is what keeps this test from passing against a script that merely parses the payload \
             and drops it. Script was:\n{script}"
        );
        let versioned = preview_swap_script(&payload, Some(7));
        assert!(
            versioned.contains(&format!("JSON.parse({payload}), 7);")),
            "preview_swap_script(_, Some(7)) did not hand `swap()` the version 7 after the body. \
             The page records that version as the body it holds, and refuses every patch from \
             another (specs/edit-in-place-page.md#the-patch). Script was:\n{versioned}"
        );
    }

    /// The payload and the script are ONE mechanism: the script's `JSON.parse` is what
    /// undoes the payload's inner encoding.
    ///
    /// Property: [`preview_patch_script`] embeds the literal verbatim, inside a
    /// `JSON.parse(` call. Without this, deleting the `JSON.parse` from the script
    /// would leave [`preview_swap_payload_double_encodes_and_round_trips`] green while
    /// the web view was handed JSON text as if it were html — the two halves are only
    /// correct together, so the pairing is asserted rather than assumed.
    #[test]
    fn preview_patch_script_parses_the_literal_it_is_given() {
        let body = "<p>she said \"go\"</p>";
        let payload = preview_swap_payload(body).expect("encoding a &str cannot fail");
        let script = preview_patch_script(body, MarkdownCursor::default())
            .expect("encoding a &str cannot fail");

        assert!(
            script.contains(&format!("JSON.parse({payload})")),
            "preview_patch_script did not embed the payload inside a `JSON.parse(...)` call. The \
             payload is DOUBLE encoded precisely because this parse undoes the inner half: without \
             it the DOMParser is handed JSON text — quotes, backslash escapes and all — and \
             renders the document's source instead of the document. Script was:\n{script}"
        );
        assert!(
            script.contains("insertBefore"),
            "preview_patch_script no longer moves the parsed nodes into the page through \
             `insertBefore`, and this assertion is what keeps this test from passing against a \
             script that merely parses the payload and drops it. Script was:\n{script}"
        );
    }
}
