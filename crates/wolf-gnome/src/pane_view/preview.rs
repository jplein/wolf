//! A preview pane's web view: created on the pane's host when the pane becomes a preview and
//! dropped when it stops, framed below the strip, and filled by the coalesced render pass.
//!
//! Its pure seams are `head_offset`, `body_inner`, `preview_swap_payload` and
//! `preview_swap_script`.
//!
//! ## A press on the page
//!
//! A preview's page, which spans its pane below the strip, gutters and side margins
//! included, is not its area's but its web view's, which WebKit's own click gesture
//! claims in the bubble phase, so the area's gesture never sees a press there.
//! The view therefore carries one more controller, a primary-button
//! `gtk::GestureClick` in the CAPTURE phase whose press runs
//! [`PaneInner::on_pane_clicked`], exactly as a strip press does. It sends Neovim no
//! mouse event: the pointer is over the page, not the scratch buffer's grid, and with
//! WebKit owning the sequence no drag or release would follow a forwarded press. It
//! NEVER claims the sequence, because a claim stops the press before WebKit sees it,
//! and the link click and the drag selection go with it.

use std::rc::Rc;
use std::time::Instant;

use adw::prelude::*;
use gtk::{gio, glib};
// Targeted, never `webkit6::prelude::*`: that glob re-exports `gtk::prelude::*`, which collides
// with `adw::prelude::*` and makes every `WidgetExt` method ambiguous.
use webkit6::prelude::{PolicyDecisionExt, WebViewExt};

use wolf_core::WolfCore;

use crate::editor_inset::EDITOR_PADDING_PX;
use crate::frame_metrics;
use crate::frame_stats::Bucket;
use crate::layout::PaneId;
use crate::preview_coalescer::RenderDecision;
use crate::preview_link::{self, PreviewLink};
use crate::preview_ui::{self, AppLoads, DocumentUpdate, PreviewFilePress, PreviewLoad};
use crate::preview_width;
use crate::refusal;

use super::{launch_uri, px, PaneInner};

/// One pane whose preview document has to be re-rendered on this pass, with
/// everything the render and the load need — all of it read in ONE `panes` borrow.
///
/// A named value rather than a `(PaneId, PreviewLoad)` tuple in
/// [`PaneInner::run_preview_render_pass`], following the [`super::PaneJoin`] /
/// [`super::PaneState`] precedent. The four fields are read at the SAME INSTANT, and that is the whole
/// reason the load strategy is decided here rather than at the load: `update`
/// depends on `loaded` and on whether a fragment is pending, and both can move
/// between the borrow and the blocking `render_preview` that follows it.
struct DueRender {
    /// The pane to load into.
    id: PaneId,
    /// The `(source_bufnr, source_tick)` pair being rendered, recorded as `loaded`
    /// once the document is on screen.
    load: PreviewLoad,
    /// The source file's absolute path, for [`preview_link::file_uri_for`]. Empty
    /// for a nameless buffer, which is exactly the case that yields no base URI.
    source_path: String,
    /// Whether this document may be swapped in place or must go through a full
    /// `load_html` ([`preview_ui::document_update`]).
    update: DocumentUpdate,
}

impl PaneInner {
    /// Brings every pane's web view into line with its preview state: creates or
    /// removes the view and frames it on this wake, then puts the RENDER half —
    /// re-loading the panes whose bound source moved — through
    /// [`Self::request_preview_render`], which may defer it.
    ///
    /// Called from [`Self::on_render_wake`] AFTER [`Self::refresh_pane_state`], which
    /// is what fills `preview` and `current_load`, and BEFORE [`Self::sync_pane_grids`].
    ///
    /// **Nothing on this path may be gated on `Snapshot::seq`.** The `wolf_windows`
    /// and `wolf_markdown_dirty` notifications that carry a preview's source and its
    /// `changedtick` fire the wake WITHOUT bumping `seq`, so a `seq` gate would
    /// suppress every reload this function exists to issue.
    pub(super) fn refresh_previews(self: &Rc<Self>) {
        let ids: Vec<PaneId> = self.panes.borrow().keys().copied().collect();
        for id in &ids {
            self.sync_preview_view(*id);
            self.apply_preview_frame(*id);
        }
        self.request_preview_render();
    }

    /// Puts one render request through [`crate::preview_coalescer::PreviewCoalescer`]: renders inline on the
    /// leading edge, and otherwise arms the one-shot that carries the burst's
    /// trailing edge.
    ///
    /// Asking [`Self::any_preview_due`] BEFORE the coalescer is what keeps a timer
    /// off the wake path entirely while the user types with no preview open: a
    /// request on every wake would arm one continuously for nothing.
    fn request_preview_render(self: &Rc<Self>) {
        // `render_preview` blocks the main thread, so it takes the presses' liveness gate. A refusal
        // touches no coalescer state. See notes/wolf-gnome/crash-and-stall-recovery.md
        let liveness = {
            let core_ref = self.core.borrow();
            core_ref.as_ref().map(WolfCore::liveness)
        };
        if !preview_ui::may_render(liveness) {
            return;
        }
        if !self.any_preview_due() {
            return;
        }

        // Own statement: edition 2021 keeps a `match` scrutinee's temporary alive, so the `Render` arm's
        // re-borrow would double-borrow panic (as in `tree_view::TreeInner::refresh_coalesced`).
        let decision = self.preview_coalescer.borrow_mut().request(Instant::now());
        match decision {
            RenderDecision::Render => self.run_preview_render_pass(),
            RenderDecision::Arm { generation, delay } => {
                // A `Weak`, like the sidebar's armed refresh: a queued fire must not
                // keep this tab's pane view alive past the page that owns it.
                let weak = Rc::downgrade(self);
                glib::timeout_add_local_once(delay, move || {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    // Own statement, for the reason above: the pass re-borrows the
                    // coalescer as its last act.
                    let performs = inner.preview_coalescer.borrow_mut().fire(generation);
                    if performs {
                        // A one-shot fires outside every `pane.wake`, so it opens its own `pane.prev` (`frame_stats`'
                        // nesting contract). The guard is named: `let _ =` would drop it at once.
                        let _guard = frame_metrics::scope(Bucket::PanePrev);
                        inner.run_preview_render_pass();
                    }
                });
            }
        }
    }

    /// Whether any pane's bound source has moved past what its web view holds.
    ///
    /// One `panes` borrow and a `Cell` comparison per pane: no `String` clone and
    /// neither the `preview` nor the `pending_fragment` borrow the render pass
    /// takes, because this runs on EVERY wake with a preview open.
    fn any_preview_due(&self) -> bool {
        let panes = self.panes.borrow();
        panes.values().any(|p| {
            let Some(current) = p.current_load.get() else {
                return false;
            };
            preview_ui::needs_reload(Some(current), p.loaded.get())
        })
    }

    /// Renders every due pane's document and loads it into that pane's web view.
    ///
    /// **The only function in this crate that calls `WolfCore::render_preview`, and
    /// the only one that calls [`crate::preview_coalescer::PreviewCoalescer::rendered`]** — which is its last
    /// statement, so no path through it can forget to record the render.
    ///
    /// The liveness gate is read again here, and that is not a duplicate of
    /// [`Self::request_preview_render`]'s: this call can arrive from a one-shot armed
    /// milliseconds ago, into a Neovim that wedged in between. A refusal returns
    /// WITHOUT recording a render — as does the core being taken out mid-loop — so
    /// the burst stays pending and the next due wake re-arms it, at a zero delay
    /// once the staleness budget is spent.
    ///
    /// A pass that passes the gate records a render whether or not any pane turned
    /// out to be due: the due set is re-derived here rather than captured at arm
    /// time, and "nothing is due" is exactly "there is nothing pending".
    fn run_preview_render_pass(&self) {
        // Re-derived, never captured at arm time: a pane can close between the arm
        // and the fire, and `read_layout` will have removed its entry by now.
        let ids: Vec<PaneId> = self.panes.borrow().keys().copied().collect();

        let liveness = {
            let core_ref = self.core.borrow();
            core_ref.as_ref().map(WolfCore::liveness)
        };
        if !preview_ui::may_render(liveness) {
            return;
        }

        // Every field is read in this one borrow, at one instant: `update` depends on `loaded` and a
        // pending fragment, and the blocking `render_preview` sits between here and the load.
        let due: Vec<DueRender> = {
            let panes = self.panes.borrow();
            ids.iter()
                .filter_map(|id| {
                    let p = panes.get(id)?;
                    let current = p.current_load.get()?;
                    let loaded = p.loaded.get();
                    if !preview_ui::needs_reload(Some(current), loaded) {
                        return None;
                    }
                    // Each `RefCell` read is its own statement, so no borrow outlives
                    // the value it produces.
                    let source_path = p
                        .preview
                        .borrow()
                        .as_ref()
                        .map(|info| info.source_path.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let fragment_pending = p.pending_fragment.borrow().is_some();
                    Some(DueRender {
                        id: *id,
                        load: current,
                        source_path,
                        update: preview_ui::document_update(current, loaded, fragment_pending),
                    })
                })
                .collect()
        };
        for DueRender {
            id,
            load,
            source_path,
            update,
        } in due
        {
            let html = {
                let core_ref = self.core.borrow();
                let Some(core) = core_ref.as_ref() else {
                    return;
                };
                // The blocking RPC alone, with neither borrow nor load inside it.
                let render_start = frame_metrics::begin();
                let html = core.render_preview(load.source_bufnr);
                frame_metrics::end(Bucket::PrevRender, render_start);
                html
            };
            let load_start = frame_metrics::begin();
            self.load_preview_document(id, &html, &source_path, update);
            frame_metrics::end(Bucket::PrevLoad, load_start);
            // Recorded whatever the HTML, empty included; sound only because every due pane has a view.
            // See notes/crates/wolf-gnome/src/pane_view/preview.rs.md#every-due-pane-has-a-view
            if let Some(p) = self.panes.borrow().get(&id) {
                p.loaded.set(Some(load));
            }
        }
        // The one funnel, and the LAST statement of it.
        self.preview_coalescer.borrow_mut().rendered(Instant::now());
    }

    /// Creates pane `pane_id`'s web view when it becomes a preview, and removes and
    /// drops it when it stops being one. No-op when the two already agree.
    ///
    /// **Lazy, never eager.** A `WebView` spawns its own WebProcess; creating one per
    /// pane at launch would move every existing cage smoke's timing budget for panes
    /// that will never show a preview.
    ///
    /// The view is an OVERLAY child of the pane's `host`, so it composites above the
    /// `DrawingArea` and below the window-level overlay the pickers live in — GTK 4
    /// paints overlay children after the main child and all its descendants, so a
    /// picker is over a preview by construction.
    ///
    /// The signal handlers are connected HERE, on the one path that creates a view, so
    /// a view can never exist without them: `decide-policy` routes a clicked link
    /// through [`Self::on_preview_link`] and cancels every other navigation the pane
    /// did not issue, as [`Self::admit_preview_navigation`] decides
    /// (`specs/preview-trust.md`), `load-changed` applies a waiting cross-file fragment
    /// or saved scroll through [`Self::on_preview_load_finished`], and the view's own
    /// `webkit6::UserContentManager` runs [`preview_ui::SCROLL_REPORT_JS`] and hands
    /// each report to [`Self::on_scroll_report`], and a capture-phase primary
    /// `gtk::GestureClick` runs [`Self::on_pane_clicked`] on a press in the page (see
    /// the module's "A press on the page"). Each handler captures a [`Weak`] rather
    /// than the `Rc`, since the view outlives nothing but is owned by a `PaneWidgets`
    /// this `PaneInner` owns.
    ///
    /// The view is built with [`preview_ui::preview_settings`], so a document's own
    /// script never runs.
    ///
    /// [`Weak`]: std::rc::Weak
    fn sync_preview_view(self: &Rc<Self>, pane_id: PaneId) {
        let panes = self.panes.borrow();
        let Some(p) = panes.get(&pane_id) else {
            return;
        };
        let wants = p.preview.borrow().is_some();
        let has = p.web.borrow().is_some();
        if wants == has {
            return;
        }
        if wants {
            let content = webkit6::UserContentManager::new();
            content.add_script(&webkit6::UserScript::new(
                preview_ui::SCROLL_REPORT_JS,
                webkit6::UserContentInjectedFrames::TopFrame,
                webkit6::UserScriptInjectionTime::Start,
                &[],
                &[],
            ));
            if !content.register_script_message_handler(preview_ui::SCROLL_REPORT_HANDLER, None) {
                stderr_line!(
                    "wolf-gnome: the preview scroll report handler could not be registered"
                );
            }
            {
                let weak = Rc::downgrade(self);
                content.connect_script_message_received(
                    Some(preview_ui::SCROLL_REPORT_HANDLER),
                    move |_content, value| {
                        if let Some(inner) = weak.upgrade() {
                            inner.on_scroll_report(pane_id, value.to_double());
                        }
                    },
                );
            }
            let view = webkit6::WebView::builder()
                .user_content_manager(&content)
                .settings(&preview_ui::preview_settings())
                .build();
            // No focus may enter the view, matching its host: a focusable widget under `pane_area` that a
            // rebuild destroys is the wedge `focus_inside_pane_area` guards against.
            view.set_focusable(false);
            view.set_can_focus(false);
            {
                let weak = Rc::downgrade(self);
                view.connect_decide_policy(move |_view, decision, decision_type| {
                    // `PolicyDecisionType` first, not redundant with the downcast: `NewWindowAction` is the same
                    // class. See notes/wolf-gnome/following-a-link-in-the-preview.md
                    if decision_type != webkit6::PolicyDecisionType::NavigationAction {
                        return false;
                    }
                    let Some(nav) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>()
                    else {
                        decision.ignore();
                        return true;
                    };
                    let Some(action) = nav.navigation_action() else {
                        decision.ignore();
                        return true;
                    };
                    let kind = action.navigation_type();
                    let user_gesture = action.is_user_gesture();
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
                            inner.on_preview_link(pane_id, &uri, user_gesture);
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
                        // would leave the pane's own load unanswered and the preview blank.
                        return false;
                    }
                    // `true` means this handler answered the decision.
                    decision.ignore();
                    true
                });
            }
            {
                let weak = Rc::downgrade(self);
                view.connect_load_changed(move |_view, event| {
                    if event != webkit6::LoadEvent::Finished {
                        return;
                    }
                    if let Some(inner) = weak.upgrade() {
                        inner.on_preview_load_finished(pane_id);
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
            *p.web.borrow_mut() = Some(view);
        } else {
            // Taken out in its own statement, so no borrow of `web` is live across the
            // GTK teardown below.
            let existing = p.web.borrow_mut().take();
            if let Some(view) = existing {
                p.host.remove_overlay(&view);
                // These belong to the view: a fresh view has an empty document, so a stale `head_len` would
                // body-swap into a missing `<head>` and a stale fragment or scroll apply to another page.
                p.loaded.set(None);
                p.head_len.set(0);
                p.root_style.borrow_mut().clear();
                *p.app_loads.borrow_mut() = AppLoads::default();
                *p.pending_fragment.borrow_mut() = None;
                p.pending_scroll.set(None);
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

    /// Carries out what a click on a link inside pane `pane_id`'s preview means,
    /// having already answered WebKit's navigation decision.
    ///
    /// `uri` is what WebKit resolved against the document's base URI, so the
    /// relative-to-absolute arithmetic is already done and
    /// [`preview_link::classify`] only has to name the shape. The match carries no
    /// `_` arm, so a new [`PreviewLink`] variant is an `E0004` here.
    ///
    /// The pane's window handle and its bound source path are looked up PER EVENT
    /// rather than captured in the signal closure ([`Self::on_pane_press`]'s pattern):
    /// both move when the pane is rebound, and following the previous binding would
    /// repoint a pane the user is no longer looking at.
    ///
    /// `user_gesture` is the navigation's `is_user_gesture()`, and a launch needs it
    /// ([`preview_link::require_gesture`]). A link the seam refuses, and a `file:` link
    /// core declines, both say why through [`crate::refusal::refuse`]. A declined link is
    /// still never handed to the desktop's default handler; [`crate::preview_link`] states
    /// why.
    fn on_preview_link(self: &Rc<Self>, pane_id: PaneId, uri: &str, user_gesture: bool) {
        let win = self.panes.borrow().get(&pane_id).map(|p| p.win);
        let Some(win) = win else {
            return;
        };
        let source_path = self
            .panes
            .borrow()
            .get(&pane_id)
            .map(|p| {
                p.preview
                    .borrow()
                    .as_ref()
                    .map(|info| info.source_path.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .unwrap_or_default();

        let link = preview_link::classify(uri, &source_path);
        match preview_link::require_gesture(link, user_gesture) {
            PreviewLink::OpenExternally { uri } => {
                let parent = self.toplevel_window();
                launch_uri(parent.as_ref(), &uri, "preview link", &self.core);
            }
            PreviewLink::ScrollToFragment { fragment } => {
                self.scroll_preview_to_fragment(pane_id, &fragment);
            }
            PreviewLink::PreviewFile { path, fragment } => {
                // `preview_file` blocks the main thread, so it takes the same liveness gate as every other call.
                // See notes/wolf-gnome/crash-and-stall-recovery.md
                let liveness = {
                    let core_ref = self.core.borrow();
                    core_ref.as_ref().map(WolfCore::liveness)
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

    /// Sends the pane's root style again, then applies a waiting cross-file fragment,
    /// else a restored pane's saved scroll, once pane `pane_id`'s new document has
    /// finished loading.
    ///
    /// The style goes first, because one changed while the load was in flight is not in
    /// the loaded document's `<html>` tag, and a scroll must land on the capped layout.
    ///
    /// Connected to `load-changed` and reached on [`webkit6::LoadEvent::Finished`]
    /// alone. That edge is produced by a real `load_html` and NEVER by an in-place
    /// body swap, which is why [`preview_ui::document_update`] forces a full load
    /// whenever the fragment slot is occupied. A restored preview's first load is a
    /// full one, since nothing was loaded before it.
    ///
    /// Each slot is TAKEN in a statement of its own, so the scroll runs once and a
    /// later unrelated load — the next edit's re-render — does not repeat it.
    fn on_preview_load_finished(&self, pane_id: PaneId) {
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
        let fragment = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| p.pending_fragment.borrow_mut().take());
        if let Some(fragment) = fragment {
            self.scroll_preview_to_fragment(pane_id, &fragment);
            return;
        }
        let pending = self
            .panes
            .borrow()
            .get(&pane_id)
            .and_then(|p| Some((p.pending_scroll.take()?, p.web.borrow().clone()?)));
        let Some((fraction, view)) = pending else {
            return;
        };
        let script = preview_ui::scroll_to_fraction_js(fraction);
        view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
            if let Err(err) = result {
                stderr_line!("wolf-gnome: preview scroll restore failed: {err}");
            }
        });
    }

    /// Hands core the scroll fraction pane `pane_id`'s page reported, when
    /// [`preview_ui::reported_scroll`] accepts it and no restored scroll waits to apply, which
    /// core's next capture of the pane takes (`WolfCore::set_preview_scroll`).
    fn on_scroll_report(&self, pane_id: PaneId, value: f64) {
        let Some(scroll) = preview_ui::reported_scroll(value) else {
            return;
        };
        let win = self
            .panes
            .borrow()
            .get(&pane_id)
            .filter(|p| p.pending_scroll.get().is_none())
            .map(|p| p.win);
        let Some(win) = win else {
            return;
        };
        let core_ref = self.core.borrow();
        if let Some(core) = core_ref.as_ref() {
            core.set_preview_scroll(win, scroll);
        }
    }

    /// Scrolls pane `pane_id`'s preview to the element with id `fragment`.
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

    /// Frames pane `pane_id`'s web view to the whole pane below its statusbar strip, by
    /// margins on the overlay child, and sends its page the root style that caps the
    /// content when that style changed.
    ///
    /// The view spans the gutters and side margins so the page's scrollbar sits at the
    /// pane's edge and the margins scroll and click as the page. The cap is the page's,
    /// [`preview_width::root_style`] under the same [`Self::pane_cap`] an editor grid
    /// uses, so the content lands on [`Self::pane_grid_rect_for`]'s rect. That cap comes
    /// from the pane's own cached `full_width`, which for a preview pane is
    /// [`wolf_core::PreviewInfo::source_full_width`]: the SOURCE buffer's flag, never the preview
    /// window's, whose entry describes a scratch buffer nobody reads.
    pub(super) fn apply_preview_frame(&self, pane_id: PaneId) {
        let panes = self.panes.borrow();
        let Some(p) = panes.get(&pane_id) else {
            return;
        };
        let view = p.web.borrow().clone();
        let Some(view) = view else {
            return;
        };
        view.set_margin_start(0);
        view.set_margin_top(px(self.statusbar.height));
        view.set_margin_end(0);
        view.set_margin_bottom(0);
        let style = preview_width::root_style(self.pane_cap(p.full_width.get()), EDITOR_PADDING_PX);
        if *p.root_style.borrow() == style {
            return;
        }
        let script = preview_width::apply_root_style_js(&style);
        *p.root_style.borrow_mut() = style;
        view.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |result| {
            if let Err(err) = result {
                stderr_line!("wolf-gnome: preview root style failed: {err}");
            }
        });
    }

    /// Puts `html` on screen in pane `pane_id`'s web view: IN PLACE by swapping the
    /// body where that is sound, and by a full `load_html` where it is not.
    ///
    /// A full load carries the pane's root style in its `<html>` tag
    /// ([`preview_width::styled_document`]), so it never paints uncapped, while the head
    /// offset and the body are read from the raw `html`, so offsets compare raw to raw.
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
    /// ## The guards, and why the head alone is not enough
    ///
    /// `crates/wolf-core/src/nvim.rs` documents the rendered `<head>` as
    /// BYTE-IDENTICAL on every call — theme and width mode are fixed, so only the body
    /// changes. A body swap
    /// leaves the committed `<head>` in place, so a head that MOVED would mean stale
    /// CSS. A first load into a view, an absent `</head>`, an offset differing from
    /// the recorded one, a body that cannot be carved out, or a JSON encoding that
    /// fails all fall back to `load_html` and re-record the offset.
    ///
    /// That byte-identity is also precisely why the head offset cannot see a SOURCE
    /// SWITCH: two different files render to the same head at the same offset. So the
    /// caller's [`preview_ui::document_update`] is a SEPARATE conjunct ahead of it,
    /// and it is what forces a full load when the pane's source buffer changed or a
    /// cross-file fragment is waiting. Without it, following a link would swap the
    /// linked file's body into a document whose base URI still names the previous
    /// file's directory, and the waiting fragment would have no `LoadEvent::Finished`
    /// edge to fire on.
    ///
    /// ## The base URI
    ///
    /// A full load hands `load_html` [`preview_link::file_uri_for`]`(source_path)`,
    /// which names the SOURCE FILE rather than its directory — so a relative
    /// `beta.md` in the document resolves by replacing the last segment. `None` for a
    /// nameless buffer, which is passed straight through, and what a click in THAT
    /// document delivers is half documented and half measured.
    /// `webkit_web_view_load_html` says a `NULL` base "defaults to `about:blank`", so
    /// a fragment-only href is EXPECTED to arrive as `about:blank#frag` — unmeasured
    /// here, and the reason [`preview_link::classify`]'s first two rows exist. A
    /// RELATIVE href was MEASURED to arrive RAW (`uri="lnkinto.md"`), which is that
    /// table's row 9 rather than anything `about:`. Neither shape is reachable from
    /// the running application, because [`preview_link::file_uri_for`] answers `Some`
    /// for every real source path; its own docs carry the two inputs that answer
    /// `None` and why neither occurs. One observable consequence of having a file
    /// origin at all is that a relative `![](img.png)` can resolve from disk;
    /// everything else the renderer emits is inlined.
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
    /// (`specs/preview-trust.md`), and a `<script>` adopted by the body swap would not run
    /// regardless, being flagged "already started" by `DOMParser`.
    fn load_preview_document(
        &self,
        pane_id: PaneId,
        html: &str,
        source_path: &str,
        update: DocumentUpdate,
    ) {
        let Some((view, recorded, root_style)) = ({
            let panes = self.panes.borrow();
            panes.get(&pane_id).and_then(|p| {
                let view = p.web.borrow().clone()?;
                Some((view, p.head_len.get(), p.root_style.borrow().clone()))
            })
        }) else {
            return;
        };

        let head = head_offset(html);
        // The whole in-place branch or nothing: strategy allows it, head present and unmoved, and a
        // body carveable from the document.
        let swap = match (head, body_inner(html)) {
            (Some(offset), Some(body))
                if update == DocumentUpdate::InPlaceEligible
                    && recorded != 0
                    && offset == recorded =>
            {
                Some(body)
            }
            _ => None,
        };

        if let Some(body) = swap {
            match preview_swap_payload(body) {
                Ok(literal) => {
                    let script = preview_swap_script(&literal);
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
                    return;
                }
                Err(err) => {
                    stderr_line!(
                        "wolf-gnome: preview body could not be encoded ({err}); \
                         falling back to a full load"
                    );
                }
            }
        }

        let base = preview_link::file_uri_for(source_path);
        // Recorded before the load, so the `decide-policy` it raises finds it pending.
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.app_loads.borrow_mut().issue(base.as_deref());
        }
        view.load_html(
            &preview_width::styled_document(html, &root_style),
            base.as_deref(),
        );
        if let Some(p) = self.panes.borrow().get(&pane_id) {
            p.head_len.set(head.unwrap_or(0));
        }
    }
}

/// The byte offset of `</head>` in a rendered preview document, or `None` when the
/// document has no head at all (an empty string, which is what
/// `WolfCore::render_preview` answers on an RPC failure, is the common case).
///
/// `0` is never a real answer — the render always opens with a
/// `<!doctype html><html><head>` prologue — which is what lets
/// [`super::PaneWidgets::head_len`] use it as its "nothing loaded" sentinel.
fn head_offset(html: &str) -> Option<usize> {
    html.find("</head>")
}

/// The INNER html of a rendered preview document's `<body>`, or `None` when the
/// document does not have the renderer's fixed wrapper shape.
///
/// FIRST-open, LAST-close, and the asymmetry is deliberate: raw HTML passes straight
/// through pulldown-cmark, so a Markdown source can put a literal `</body>` into the
/// rendered body — but the wrapper's own closing tag is always the LAST one, and any
/// `<body` in content is always AFTER the wrapper's opening tag.
///
/// A SCAN, not a parse. The body is returned byte for byte, never sanitized or
/// re-encoded: the `.wolf-src` position markers are looked up by id and the inline
/// `style="color:#…"` highlight spans are what a re-render actually changes.
fn body_inner(html: &str) -> Option<&str> {
    let open = html.find("<body")?;
    let start = open + html[open..].find('>')? + 1;
    let end = html.rfind("</body>")?;
    if end < start {
        return None;
    }
    Some(&html[start..end])
}

/// `body` as a JavaScript string literal whose VALUE is `body`'s JSON text, ready to
/// embed in [`preview_swap_script`]'s `JSON.parse(…)`.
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

/// The body-swap script, over an already-encoded `literal` carrying the new body's
/// inner html (see [`preview_swap_payload`]).
///
/// The children are moved into a `DocumentFragment` by a `while (doc.body.firstChild)`
/// loop and committed with ONE `replaceChildren(frag)` — deliberately **not**
/// `replaceChildren.apply(body, Array.from(...))`, which spreads every top-level node
/// as an argument: a long README has thousands of them, and
/// `Function.prototype.apply` can throw `RangeError` on exactly the documents where
/// the swap matters most.
fn preview_swap_script(literal: &str) -> String {
    format!(
        "(function () {{ \
           var doc = new DOMParser().parseFromString(JSON.parse({literal}), \"text/html\"); \
           if (!doc.body || !document.body) {{ return; }} \
           var frag = document.createDocumentFragment(); \
           while (doc.body.firstChild) {{ frag.appendChild(doc.body.firstChild); }} \
           document.body.replaceChildren(frag); \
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
            desc: "empty: the render answers this on an RPC failure",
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
    /// rather than html — and [`preview_swap_script`]'s `JSON.parse` is what undoes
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
                 — {desc}. That is the SINGLE-ENCODING defect: `preview_swap_script` hands this \
                 value to `JSON.parse`, which is then parsing html and throws `Unrecognized token \
                 '<'` on the very first swap, leaving the previous document on screen while the \
                 user types. The value must be the body's JSON TEXT, which the script's `JSON.parse` \
                 decodes."
            );

            // --- the second decode: the body, byte for byte --------------------
            let twice: String = serde_json::from_str(&once).unwrap_or_else(|e| {
                panic!(
                    "the value of preview_swap_payload({body:?}) is {once:?}, which is not JSON text \
                     ({e}) — {desc}. `preview_swap_script`'s `JSON.parse` performs exactly this \
                     decode in the web view, so what fails here fails there."
                )
            });
            assert_eq!(
                twice, body,
                "double-decoding preview_swap_payload({body:?}) gave {twice:?} — {desc}. The two \
                 encodings and the script's one `JSON.parse` must compose to the identity, or the \
                 document that reaches the DOM is not the document `render_preview` produced."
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
        let script = preview_swap_script(&payload);

        assert!(
            script.contains(&format!("JSON.parse({payload})")),
            "preview_swap_script did not embed the payload inside a `JSON.parse(...)` call. The \
             payload is DOUBLE encoded precisely because this parse undoes the inner half: without \
             it the DOMParser is handed JSON text — quotes, backslash escapes and all — and \
             renders the document's source instead of the document. Script was:\n{script}"
        );
        assert!(
            script.contains("replaceChildren"),
            "preview_swap_script no longer commits through `replaceChildren`. The body swap is what \
             preserves the reader's scroll offset (measured: 2000 px preserved in 24 of 24 against \
             0 in 24 of 24 for a full `load_html`), and this assertion is what keeps this test from \
             passing against a script that merely parses the payload and drops it. Script \
             was:\n{script}"
        );
    }

    // --- The head guard: the two functions below decide three of the four conditions of
    // `PaneInner::load_preview_document`'s in-place branch, and nothing else executes them.

    /// The Markdown fixture the real-renderer tests below render. Prose and a heading:
    /// enough for a non-empty body, and carrying none of the head markers those tests
    /// assert are ABSENT from a carved body.
    const RENDER_SOURCE: &str = "# Alfa bravo\n\nCharlie delta echo.\n";

    /// A second source, differing from [`RENDER_SOURCE`] in LENGTH as well as content,
    /// so two documents cannot agree on a head offset by coincidence.
    const RENDER_SOURCE_OTHER: &str = "## Foxtrot\n\nGolf hotel india juliett kilo.\n";

    /// A document from the REAL renderer, in the exact configuration
    /// `WolfCore::render_preview` calls it with: `PreviewTheme::Default` and
    /// `WidthMode::Full`. Using the real one is the point — every claim these tests
    /// make about "the head" is a claim about `wolf-core`'s output, so measuring it
    /// against a hand-typed prologue would measure the fixture instead.
    fn rendered(source: &str) -> String {
        wolf_core::markdown::render_html(
            source,
            wolf_core::markdown::PreviewTheme::Default,
            wolf_core::markdown::WidthMode::Full,
        )
    }

    /// [`head_offset`] answers the POSITION of `</head>`, and `None` for a document
    /// that has no head — so `0` is free to mean "nothing loaded" in
    /// [`super::PaneWidgets::head_len`].
    ///
    /// Property, over the real renderer's output: `Some(n)` with `n != 0` and the
    /// document reading `</head>` at `n`. Two of the guard's four fall-backs rest on
    /// exactly this. A first load into a view is recognised by the recorded offset
    /// being the `0` sentinel, which a real document must therefore never produce; and
    /// a document with no `</head>` — the empty string is the common case, being what
    /// `WolfCore::render_preview` answers on an RPC failure — is refused outright.
    ///
    /// The `starts_with` assertion is what stops this passing on a function that finds
    /// something else. `find("<head>")` also answers a non-zero `Some`, and the guard
    /// built on it would compare OPENING-tag positions, which are identical in every
    /// possible document: the head could then change freely and the swap would still
    /// fire, putting a new body under a stylesheet that moved.
    ///
    /// The `starts_with` row tells `</head>` from `<head>`, and the `None` rows keep
    /// the `Option` from being simplified away into a sentinel.
    #[test]
    fn head_offset_answers_the_head_position_and_never_the_sentinel() {
        let html = rendered(RENDER_SOURCE);
        let offset = head_offset(&html).unwrap_or_else(|| {
            panic!(
                "head_offset found no `</head>` in a {} byte document from the real renderer. \
                 Nothing crashes when that happens — the guard simply falls back forever, which is \
                 a preview that re-loads its whole ~1 MB document on every keystroke and throws \
                 the reader back to the top each time.",
                html.len()
            )
        });

        assert_ne!(
            offset, 0,
            "head_offset answered 0 for a document from the real renderer. `PaneWidgets::head_len` \
             uses 0 as its NOTHING-LOADED sentinel, so a real document producing it would be read \
             as a first load on every wake and the body swap would never fire at all."
        );
        assert!(
            html[offset..].starts_with("</head>"),
            "head_offset answered {offset}, where the document reads {:?} rather than `</head>`. \
             The guard compares this number across renders to decide the head has not MOVED, so a \
             number that points at anything constant — `<head>`'s own position is the likely edit \
             — makes that comparison hold for every document and swaps a body under a stylesheet \
             that changed.",
            html.get(offset..offset + 16).unwrap_or("<end of document>")
        );

        let empty = head_offset("");
        assert_eq!(
            empty, None,
            "head_offset(\"\") answered a position. The empty string is what \
             `WolfCore::render_preview` answers on an RPC failure, so it arrives here on any \
             timeout — and any number would let the guard's `offset == recorded` test succeed \
             against a document that does not exist."
        );

        let headless = head_offset("<html><body><p>one</p></body></html>");
        assert_eq!(
            headless, None,
            "head_offset answered a position for a document with a body and no head. A document \
             with no `</head>` has no head to compare against, so the swap must not be permitted \
             into it: the branch leaves the committed head in place, and here there is none."
        );
    }

    /// The recorded head offset moves when the HEAD moves, and not when the body does
    /// — measured against the real renderer rather than assumed of it.
    ///
    /// `crates/wolf-core/src/nvim.rs` documents the rendered `<head>` as BYTE-IDENTICAL
    /// on every call, and that is the premise `load_preview_document`'s
    /// `offset == recorded` test stands on. It is a claim about a DEPENDENCY, so it is
    /// measured here against `wolf_core::markdown::render_html` in the configuration
    /// `render_preview` uses: two different sources give one offset, while the same
    /// source at `WidthMode::Capped` — the one parameter whose CSS lands in the head —
    /// gives a different one. Without the second half the first is satisfied by a
    /// function that answers a constant.
    ///
    /// What this does not establish, and what no test of this function can: the guard
    /// compares an OFFSET, so a head that changed without changing LENGTH is invisible
    /// to it. That is why the invariant is `wolf-core`'s to keep, and why adding a
    /// theme or width parameter to `render_preview` costs the swap.
    ///
    /// An offset that moved on every render would never match on a live edit, and
    /// the swap would silently degrade to the full `load_html` the measurement in
    /// this module exists to avoid — a regression nothing else here catches, whose
    /// only symptom is the reader losing their place on every keystroke.
    #[test]
    fn head_offset_moves_only_when_the_head_moves() {
        let one = rendered(RENDER_SOURCE);
        let two = rendered(RENDER_SOURCE_OTHER);

        let (body_one, body_two) = (body_inner(&one), body_inner(&two));
        assert_ne!(
            body_one, body_two,
            "the two fixture sources rendered to the same BODY, so the offsets below could agree \
             for a reason that has nothing to do with the head. Change RENDER_SOURCE_OTHER."
        );

        let (head_one, head_two) = (head_offset(&one), head_offset(&two));
        assert_eq!(
            head_one, head_two,
            "two documents from the real renderer, differing only in their source, report \
             different `</head>` offsets. `crates/wolf-core/src/nvim.rs` documents that head as \
             byte-identical on every call, and this is that premise made executable: if it does \
             not hold, every live edit falls back to a full `load_html`. Suspect a new \
             non-constant in `render_html`'s head — a timestamp, a source-derived title, a \
             per-render theme — before suspecting this function."
        );

        let capped = wolf_core::markdown::render_html(
            RENDER_SOURCE,
            wolf_core::markdown::PreviewTheme::Default,
            wolf_core::markdown::WidthMode::Capped,
        );
        let head_capped = head_offset(&capped);
        assert_ne!(
            head_one, head_capped,
            "the same source rendered at `WidthMode::Full` and at `WidthMode::Capped` reports the \
             SAME `</head>` offset, although the width mode's CSS is emitted INTO the head. The \
             guard's whole job is to notice a head that moved, so with these equal it would swap a \
             fresh body in under the previous stylesheet and the document would render at the \
             wrong width until something forced a full load."
        );
    }

    /// [`body_inner`] carves the rendered document's BODY, and none of the ~1 MB head
    /// that precedes it.
    ///
    /// Property, over the real renderer's output: the returned slice is the document's
    /// tail up to the wrapper's closing tags, it carries the rendered markdown, and it
    /// carries no `@font-face`, no `<style`, no `<body` and no `</head>` — the four
    /// head markers that would appear if the first-`<body` scan had landed anywhere but
    /// the wrapper's own start tag.
    ///
    /// That the head contains no `<body` is a PREMISE about `wolf-core`, not a property
    /// of this function, and this is where it is measured rather than assumed: the head
    /// embeds the font licences inside an HTML comment, and `wolf-core`'s
    /// `the_notices_cannot_terminate_an_html_comment` checks those texts for `<!--`,
    /// `-->` and `--!>` and for nothing else. A licence bump that introduced the five
    /// characters `<body` reddens this test — see
    /// [`body_inner_starts_inside_a_head_that_carries_a_literal_body_tag`] for what the
    /// function does in that case.
    ///
    /// Falsifiers, either alone: scan for `<style` instead of `<body`, and the slice
    /// arrives carrying the inlined base64 faces; or drop the `find('>')? + 1` so the
    /// slice opens on the start tag itself, which the `<body` row catches.
    #[test]
    fn body_inner_carves_the_real_documents_body_and_none_of_its_head() {
        let html = rendered(RENDER_SOURCE);
        let inner = body_inner(&html).unwrap_or_else(|| {
            panic!(
                "body_inner carved nothing out of a {} byte document from the real renderer, so \
                 the guard falls back to a full `load_html` on every keystroke. Either the \
                 renderer stopped emitting the fixed `<body …>` wrapper this scan depends on, or \
                 the scan stopped matching it.",
                html.len()
            )
        });

        assert!(
            html.ends_with(&format!("{inner}</body></html>")),
            "the carved body is not the document's tail up to its closing tags, so the slice's END \
             is wrong: `rfind(\"</body>\")` is what places it, and the wrapper's close is always \
             the document's last one. Carved {} bytes out of {}.",
            inner.len(),
            html.len()
        );
        assert!(
            inner.contains("delta"),
            "the carved body does not contain a word of the rendered source, so it is not the body \
             at all — this is the row that keeps the four absence checks below from holding \
             vacuously against an empty slice. Carved: {inner:?}"
        );

        for (what, needle) in [
            ("the inlined base64 faces", "@font-face"),
            ("the stylesheet element", "<style"),
            ("a body START TAG", "<body"),
            ("the head's own closing tag", "</head>"),
        ] {
            assert!(
                !inner.contains(needle),
                "the carved body carries {needle:?} — {what} — so the scan started inside the \
                 HEAD. What reaches the live document is then ~1 MB of stylesheet adopted as \
                 content, on the second load into a view and never on the first, which is the \
                 shape of defect this whole branch is most able to hide. Carved {} bytes out of \
                 {}.",
                inner.len(),
                html.len()
            );
        }
    }

    /// One [`body_inner`] row: a document, the carve it must produce, and the reason
    /// the row is here.
    struct BodyCase {
        desc: &'static str,
        html: &'static str,
        want: Option<&'static str>,
    }

    /// How many named rows the carve table carries — the ARRAY'S length, for exactly
    /// the reason [`NAMED_PAYLOAD_ROWS`] is: dropping a row is a compile error rather
    /// than a check that could itself be edited away.
    const NAMED_BODY_ROWS: usize = 8;

    /// The first-open / last-close asymmetry, and every shape the carve refuses.
    ///
    /// Rows 2 and 3 are the asymmetry itself, stated in the only inputs that can tell
    /// the two scans apart: a document whose CONTENT carries a literal `</body>`, and
    /// one whose content carries a literal `<body …>`. Both are reachable — raw HTML
    /// passes straight through pulldown-cmark — and neither is exotic in a Markdown
    /// file about HTML.
    const BODY_CASES: [BodyCase; NAMED_BODY_ROWS] = [
        BodyCase {
            desc: "the wrapper shape, with nothing unusual inside it",
            html: "<html><head></head><body class=\"wolf-markdown\"><p>one</p></body></html>",
            want: Some("<p>one</p>"),
        },
        BodyCase {
            desc: "LAST close: a literal </body> in the CONTENT stays inside the carve",
            html: "<html><head></head><body class=\"wolf-markdown\"><p>a</p></body>\
                   <p>b</p></body></html>",
            want: Some("<p>a</p></body><p>b</p>"),
        },
        BodyCase {
            desc: "FIRST open: a literal <body ...> in the CONTENT stays inside the carve",
            html: "<html><head></head><body class=\"wolf-markdown\"><p>a</p>\
                   <body id=\"x\"><p>b</p></body></html>",
            want: Some("<p>a</p><body id=\"x\"><p>b</p>"),
        },
        BodyCase {
            desc: "empty: the render answers this on an RPC failure",
            html: "",
            want: None,
        },
        BodyCase {
            desc: "a head and no body at all",
            html: "<html><head></head></html>",
            want: None,
        },
        BodyCase {
            desc: "a start tag no `>` ever closes",
            html: "<html><head></head><body class=\"wolf-markdown\"",
            want: None,
        },
        BodyCase {
            desc: "a start tag with no matching close",
            html: "<html><head></head><body><p>one</p></html>",
            want: None,
        },
        BodyCase {
            desc: "the close BEFORE the open, which is refused rather than reversed",
            html: "</body><body><p>one</p>",
            want: None,
        },
    ];

    /// [`body_inner`] opens at the FIRST `<body` and closes at the LAST `</body>`, and
    /// refuses every document that does not have the wrapper shape.
    ///
    /// The asymmetry is the decision this test exists for, and it is not symmetric by
    /// accident: the wrapper's closing tag is always the document's last one, so
    /// `rfind` is right there; and any `<body` in CONTENT is always after the wrapper's
    /// opening tag, so `find` is right there. Reversing either one is a silent
    /// truncation that only appears for documents carrying the other tag in their
    /// prose, which is why both rows carry one.
    ///
    /// The last row is the `end < start` refusal. Without it that pair would index a
    /// reversed range and panic inside a draw-driven refresh, which takes the window
    /// down rather than the preview.
    ///
    /// Falsifiers, one per direction: `rfind("</body>")` → `find("</body>")` fails row
    /// 2, and `find("<body")` → `rfind("<body")` fails row 3. Deleting the `end < start`
    /// guard turns row 8 into a panic rather than a failed comparison.
    #[test]
    fn body_inner_opens_at_the_first_body_and_closes_at_the_last() {
        // The row count is enforced by [`BODY_CASES`]' own type, so there is no arity
        // assertion here: one would be a tautology against the same constant.
        for case in &BODY_CASES {
            let (desc, html, want) = (case.desc, case.html, case.want);
            let got = body_inner(html);
            assert_eq!(
                got, want,
                "body_inner({html:?}) — {desc}. A wrong `Some` is swapped into the live document \
                 as content and a wrong `None` costs a full `load_html` (and the reader's scroll \
                 position) on every keystroke, so neither direction is the safe one."
            );
        }
    }

    /// A document whose HEAD carries a literal `<body` is carved from INSIDE the head,
    /// and the head guard cannot notice.
    ///
    /// This states what the function DOES rather than that it is safe, because it is
    /// not: `wolf_core::markdown::render_html` embeds the font licences in an HTML
    /// comment in the head, and `wolf-core`'s
    /// `the_notices_cannot_terminate_an_html_comment` checks those texts for `<!--`,
    /// `-->` and `--!>` and for nothing else. A licence bump introducing the five
    /// characters `<body` moves the carve's start into the head — and the second
    /// assertion is the reason that is worse than it sounds: the head offset is
    /// unchanged, so a CONSISTENTLY wrong carve passes `offset == recorded` on every
    /// render and the guard degrades to nothing. `wolf-core`'s
    /// `markup_in_stylesheet_failure` names the same hazard for the stylesheets, which
    /// it does guard; the licence texts are the half nothing covers.
    ///
    /// [`body_inner_carves_the_real_documents_body_and_none_of_its_head`] is what
    /// measures that today's head does not trip it.
    ///
    /// It has no falsifier in production, which is deliberate: the edit that reddens it
    /// is the FIX — starting the scan after `</head>` — at which point delete this test
    /// and rewrite the paragraph of [`body_inner`]'s doc it belongs to.
    #[test]
    fn body_inner_starts_inside_a_head_that_carries_a_literal_body_tag() {
        fn hazard(body: &str) -> String {
            format!(
                "<html><head><!-- font licence FAQ: put the font in <body> -->\
                 <style>@font-face{{}}</style></head>\
                 <body class=\"wolf-markdown\">{body}</body></html>"
            )
        }

        // What the carve is: the comment's terminator, the stylesheet, `</head>` and the real body tag
        // arriving as content, with the genuine body on the end.
        const CARVED_FROM_THE_HEAD: &str =
            " --><style>@font-face{}</style></head><body class=\"wolf-markdown\"><p>one</p>";

        let one = hazard("<p>one</p>");
        let carved = body_inner(&one);
        assert_eq!(
            carved,
            Some(CARVED_FROM_THE_HEAD),
            "body_inner did not carve from the FIRST `<body` in the whole document. If the scan \
             was deliberately moved past `</head>`, this test has done its job: delete it, and \
             rewrite the first-open paragraph of `body_inner`'s doc, which promises this \
             behaviour. If it was not deliberate, the carve now depends on the head's contents in \
             some new way, which is worse than either fixed rule. Document was:\n{one}"
        );

        let two = hazard("<p>two</p>");
        let (head_one, head_two) = (head_offset(&one), head_offset(&two));
        assert_eq!(
            head_one, head_two,
            "the two hazard documents report different head offsets, which would make this test's \
             point moot rather than making the hazard safe. The point is that they agree: the head \
             guard compares `</head>`'s position, that position is unmoved by a body edit, and a \
             carve that is CONSISTENTLY wrong therefore passes the guard on every render — so the \
             stylesheet is swapped in as content on the second load and forever after."
        );
    }
}
