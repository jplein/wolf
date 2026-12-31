//! The pure, GTK-free rulebook for the MARKDOWN PREVIEW pane: whether a Preview, Edit or
//! Edit in Place press may be issued at all, when a bound web view must be reloaded, and what
//! a preview pane's statusbar reads.
//!
//! Preview and Edit share one module because they are inverses decided against the same
//! pane mode, and a reader who has only one of them in front of them is exactly the reader
//! who inverts the gate's polarity. Data in, data out — no widget type, no
//! `webkit6::WebView`, no `WolfCore` — which is what lets the whole rulebook be unit-tested
//! headlessly, the way [`crate::nav_ui`] and [`crate::clipboard_ui`] are. The widget work
//! of carrying the answers out lives in [`crate::pane_view`].
//!
//! Its pure seams are `preview_press`, `edit_press`, `offers_edit`, `offers_edit_in_other_pane`,
//! `offers_edit_in_place`, `edit_in_place_press`, `preview_file_press`,
//! `document_update`, `needs_reload`, `arrives`, `changes_theme`, `pushed_body_update`,
//! `preview_status`, `reported_scroll`, `scroll_to_fraction_js`, `PreviewLoad`, `AppLoads`,
//! `LoadInFlight` and `FullLoad`.
//!
//! ## What a previewed document may do
//!
//! A previewed document is untrusted, and `specs/preview-trust.md` is the contract.
//! [`preview_settings`] builds the settings every preview view is created with, page script
//! markup off; it needs no display. [`AppLoads`] is the rule [`crate::pane_view`]'s
//! `decide-policy` handler applies: a navigation goes through only when it answers a load
//! the pane issued.
//!
//! ## Placement is not this seam's decision
//!
//! `WolfCore::open_preview` and `WolfCore::edit_source` act IN PLACE on the active
//! pane; `preview_in_other` and `edit_in_other` take a target window, which
//! `WolfCore::other_pane_window` chooses from core's pane tree. A pane's mode is derived from
//! whether its window appears in `Snapshot::previews`, never stored, so there is no mode
//! argument to thread — see `specs/preview.md#pane-mode`.
//!
//! [`preview_press`] therefore gates BOTH Preview entry points and [`edit_press`]
//! both Edit ones: which pane receives the bind is not part of the question either
//! answers, and splitting the seam in two would leave four rulebooks stating one
//! rule. That is why their refusal strings name "the preview helpers" rather than a
//! single Lua function. Edit opens [`edit_press`]'s gate by [`offers_edit`] and Edit in Another
//! Pane by [`offers_edit_in_other_pane`], each for a preview pane or one that edits in place.
//!
//! ## The blocking calls
//!
//! `open_preview`, `edit_source` and `preview_file` are all synchronous RPCs on the GTK
//! main thread, and Edit in Place runs `edit_source` over a preview pane, so
//! [`preview_press`], [`edit_press`], [`edit_in_place_press`] and [`preview_file_press`] are
//! liveness-gated exactly the way
//! [`crate::clipboard_ui::copy_decision`] is. The
//! inventory of this crate's blocking calls and the reasoning behind the gate live
//! in `notes/wolf-gnome/crash-and-stall-recovery.md`, and are
//! deliberately not restated here.
//!
//! Beyond liveness, [`preview_press`], [`edit_press`] and [`edit_in_place_press`] carry a
//! second gate, and [`preview_file_press`] deliberately does not.
//! [`preview_file_press`] has NONE, and that is a decision rather than an
//! omission: whether the file a clicked link names is Markdown is core's own
//! `preview_file` gate, and this front end cannot answer it without touching the
//! filesystem — which is the one thing a seam whose whole value is purity may not
//! do. A `0` from core IS the refusal, and [`crate::pane_view`] prints it.
//!
//! **Liveness is read BEFORE the buffer-kind gate**, and the order is the
//! [`crate::search_panel::activation_route`] precedence rather than an accident: a
//! user whose Neovim has wedged is told their Neovim has wedged, not that the
//! buffer they are looking at is not Markdown — a claim that is unverifiable
//! anyway, since the snapshot behind it stopped advancing when the editor did.
//!
//! ## Totality is the contract
//!
//! [`preview_press`], [`edit_press`] and [`preview_file_press`] each
//! match `Option<Liveness>` with **no `_` arm**, so appending a
//! variant to [`wolf_core::Liveness`] is an `E0004` compile error here until it is
//! classified. `Option<Liveness>` (not `Liveness`) is the input type precisely so
//! the ABSENT core, which the window's close handler leaves behind, is a classified
//! arm rather than an early return no headless test could see.
//!
//! ## The reload key is the whole load
//!
//! [`PreviewLoad`] carries the source buffer's number and its pane's theme as well as the
//! version of the body core pushed for it. The version moves on every body core pushes, an
//! edit's or a colour change's, the bufnr is what [`document_update`]'s source-switch rule
//! reads, and the theme is what its theme rule reads.
//!
//! Nothing on this path may be gated on `Snapshot::seq`: core's publish of a body, and
//! the `wolf_*` notifications that carry a preview's source, fire the wake without
//! bumping it.
//!
//! ## `document_update` is coupled to two things its signature cannot show
//!
//! [`document_update`] decides whether a freshly pushed body may be swapped
//! into the live view IN PLACE — which keeps the reader's place in the page across an
//! edit, where a full load resets it to the top — or has to go through a full
//! `load_html`. Its first rule (nothing has ever been loaded) is obvious from the code;
//! the other two are not.
//!
//! A PENDING FRAGMENT forces a full load because the cross-file scroll is applied on
//! a `LoadEvent::Finished` edge, and only a real load produces one. An in-place body
//! swap fires no load event at all, so the scroll would simply never run and the
//! reader would land at the top of the linked file instead of at the anchor.
//!
//! A CHANGED SOURCE BUFFER forces a full load because the view's base URI belongs to
//! the PREVIOUS file (`wolf_core::preview::link::base_uri_for`) and a body swap does not
//! replace it. Every relative link and image in the new document would resolve against
//! the old document's directory, and every page of a theme shares one head, so nothing else
//! tells the switch apart. The key is the source BUFNR and never the version.
//!
//! A CHANGED THEME forces a full load because the page's head is its theme's, and a body swap
//! keeps the head the page loaded with. Such a load of the same source carries the scroll the
//! page last reported across ([`changes_theme`]), since a `load_html` leaves it at the top.
//!
//! ## A full load in flight takes no body
//!
//! A body patched or swapped into a view while a full load is in flight lands in the outgoing
//! document, and the load's commit then shows its own older body. [`pushed_body_update`]
//! therefore hands the view nothing until the load's `LoadEvent::Finished`, which catches the
//! pane up with a patch, a swap or a load of its own, so the pane never hands a view two loads at
//! once ([`LoadInFlight`]). The measurements are in `notes/preview-typing-path.md#gnome`.
//!
//! ## The saved scroll is pushed by the page, never read
//!
//! `evaluate_javascript` is asynchronous, so a quit could not wait for a read of a
//! preview's scroll. Each preview view instead runs [`SCROLL_REPORT_JS`], which posts the
//! scroll fraction to the script message handler [`SCROLL_REPORT_HANDLER`] on every
//! scroll and once at load, and [`crate::pane_view`] keeps the last one
//! [`reported_scroll`] accepts. A restored scroll is applied with
//! [`scroll_to_fraction_js`] once the page has loaded, and so is the scroll the pane's history
//! recorded for a preview the pane arrives at, as [`arrives`] decides.
//!
//! ## A preview pane's statusbar does not come from `WolfCore::pane_status`
//!
//! Preview windows are omitted from `win_buffers` entirely, so core answers
//! `[No Name]` for one. [`preview_status`] builds the two lines from the preview's
//! own source path instead, and its `abs_path` is that path VERBATIM — never the
//! display path — because [`crate::pane_view`] persists exactly that field as a
//! pane-layout leaf, and a cwd-relative string there is a path relative to a
//! working directory the saved state has no record of.

use std::path::Path;

use wolf_core::{Liveness, PaneStatus, PreviewTheme};

/// The prefix a preview pane's statusbar filename carries, matching the name
/// `runtime/nvim/init.lua` gives the preview scratch buffer so the buffer picker
/// and the statusbar read the same way.
pub const PREVIEW_STATUS_PREFIX: &str = "Preview: ";

/// The name of the script message handler a preview view registers for
/// [`SCROLL_REPORT_JS`]'s reports.
pub const SCROLL_REPORT_HANDLER: &str = "wolfScroll";

/// The user script each preview view injects into its top frame at document start: it
/// posts `scrollY / (scrollHeight - innerHeight)`, or `0` when nothing scrolls, to
/// [`SCROLL_REPORT_HANDLER`] at most once per animation frame while the page scrolls,
/// and once at `load`.
pub const SCROLL_REPORT_JS: &str = "(function () {
  var queued = false;
  function report() {
    queued = false;
    var el = document.scrollingElement || document.documentElement;
    if (!el) { return; }
    var range = el.scrollHeight - window.innerHeight;
    var fraction = range > 0 ? window.scrollY / range : 0;
    window.webkit.messageHandlers.wolfScroll.postMessage(fraction);
  }
  window.addEventListener('scroll', function () {
    if (!queued) { queued = true; window.requestAnimationFrame(report); }
  }, { passive: true });
  window.addEventListener('load', report);
})();";

/// The scroll fraction a [`SCROLL_REPORT_JS`] report names: `None` when it is not
/// finite, else clamped to `[0, 1]`.
#[must_use]
pub fn reported_scroll(value: f64) -> Option<f64> {
    // `+ 0.0` turns a `-0.0` into `0.0`.
    value.is_finite().then(|| value.clamp(0.0, 1.0) + 0.0)
}

/// The script that scrolls a loaded preview to `fraction` of its scrollable height,
/// applied at once and again on the next animation frame, after layout settles.
///
/// `fraction` is clamped to `[0, 1]` and a non-finite one is `0`, so nothing but a
/// finite number in that range is ever formatted into the script.
#[must_use]
pub fn scroll_to_fraction_js(fraction: f64) -> String {
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0) + 0.0
    } else {
        0.0
    };
    format!(
        "(function (f) {{
  function apply() {{
    var el = document.scrollingElement || document.documentElement;
    if (!el) {{ return; }}
    var range = el.scrollHeight - window.innerHeight;
    window.scrollTo(0, range > 0 ? f * range : 0);
  }}
  apply();
  window.requestAnimationFrame(apply);
}})({fraction});"
    )
}

/// What a preview pane's web view was last loaded from: the source buffer's
/// number, the version of the body core pushed for it, and the pane's theme.
///
/// Every field is load-bearing; see the module docs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewLoad {
    /// The bound source buffer's number.
    pub source_bufnr: i64,
    /// The [`wolf_core::PreviewBody::version`] of the body loaded.
    pub body_version: u64,
    /// The theme the page is loaded in, its pane's [`wolf_core::PaneBinding::theme`].
    pub theme: PreviewTheme,
}

/// What pressing Preview does.
#[derive(Debug, PartialEq, Eq)]
pub enum PreviewPress {
    /// Issue the BLOCKING `open_preview`, which binds the preview into the active
    /// pane.
    Open,
    /// Do nothing and issue no RPC; the string names why, as a mid-sentence clause
    /// (the [`crate::command_action`] / [`crate::nav_ui`] convention).
    Refuse(&'static str),
}

/// What pressing Edit does.
#[derive(Debug, PartialEq, Eq)]
pub enum EditPress {
    /// Issue the BLOCKING `edit_source`, which binds the source back into the
    /// active pane.
    Edit,
    /// Do nothing and issue no RPC; the string names why, as a mid-sentence clause.
    Refuse(&'static str),
}

/// What pressing Edit in Place does.
#[derive(Debug, PartialEq, Eq)]
pub enum EditInPlacePress {
    /// Issue `edit_in_place`, which makes the active pane edit in place; over a preview pane it
    /// runs Edit's BLOCKING `edit_source`.
    Enter,
    /// Do nothing and issue no call; the string names why, as a mid-sentence clause.
    Refuse(&'static str),
}

/// What following a link that names a FILE does.
#[derive(Debug, PartialEq, Eq)]
pub enum PreviewFilePress {
    /// Issue the BLOCKING `preview_file`, rebinding the pane's preview window at the
    /// linked path.
    Follow,
    /// Do nothing and issue no RPC; the string names why, as a mid-sentence clause.
    Refuse(&'static str),
}

/// Whether a Preview press may issue its BLOCKING `open_preview` at all.
///
/// TOTAL by construction: a `match` over `Option<Liveness>` with **no `_` arm**,
/// read BEFORE the `markdown_active` gate (see the module docs). Only
/// [`Liveness::Alive`] with a Markdown buffer active opens.
#[must_use]
pub fn preview_press(liveness: Option<Liveness>, markdown_active: bool) -> PreviewPress {
    match liveness {
        Some(Liveness::Alive) => {
            if markdown_active {
                PreviewPress::Open
            } else {
                PreviewPress::Refuse(
                    "the buffer being edited is not Markdown, and the preview helpers no-op on \
                     anything else, so the blocking RPC would be spent to be told nothing happened",
                )
            }
        }
        Some(Liveness::NotResponding) => PreviewPress::Refuse(
            "the captive Neovim is not responding, and opening a preview is a blocking RPC that \
             would freeze the window for another whole timeout budget",
        ),
        Some(Liveness::Dead) => PreviewPress::Refuse(
            "the captive Neovim has crashed, so there is no buffer left to render a preview of",
        ),
        None => PreviewPress::Refuse(
            "the window is shutting down and the core has already been taken out, so there is \
             nothing left to preview",
        ),
    }
}

/// Whether an Edit press may issue its BLOCKING `edit_source` at all.
///
/// TOTAL by construction, the same shape as [`preview_press`]: liveness first, then
/// the `preview_active` gate. Only [`Liveness::Alive`] with the gate open edits: Edit opens it
/// by [`offers_edit`] and Edit in Another Pane by [`offers_edit_in_other_pane`], each for a
/// preview pane or a pane that edits in place.
///
/// The `preview_active` gate is [`preview_press`]'s `markdown_active` INVERTED in
/// spirit — Preview needs a source, Edit needs a preview — and copying either
/// call's argument across is the likeliest edit in this file.
#[must_use]
pub fn edit_press(liveness: Option<Liveness>, preview_active: bool) -> EditPress {
    match liveness {
        Some(Liveness::Alive) => {
            if preview_active {
                EditPress::Edit
            } else {
                EditPress::Refuse(
                    "the active pane is not a preview, so there is no b:wolf_preview_source to \
                     return to and the edit helpers would find nothing to do",
                )
            }
        }
        Some(Liveness::NotResponding) => EditPress::Refuse(
            "the captive Neovim is not responding, and leaving a preview is a blocking RPC that \
             would freeze the window for another whole timeout budget",
        ),
        Some(Liveness::Dead) => EditPress::Refuse(
            "the captive Neovim has crashed, so there is no preview pane left to leave",
        ),
        None => EditPress::Refuse(
            "the window is shutting down and the core has already been taken out, so there is \
             nowhere to open the source",
        ),
    }
}

/// Whether the active pane offers Edit: a preview pane, or an edit pane that edits in place
/// (`specs/pane-model.md#the-edit-in-place-command`).
#[must_use]
pub fn offers_edit(preview_active: bool, in_place_active: bool) -> bool {
    preview_active || in_place_active
}

/// Whether the active pane offers Edit in Another Pane: where it offers Edit, a preview pane or
/// an edit pane that edits in place (`specs/pane-model.md#edit-in-place`).
#[must_use]
pub fn offers_edit_in_other_pane(preview_active: bool, in_place_active: bool) -> bool {
    offers_edit(preview_active, in_place_active)
}

/// Whether the active pane offers Edit in Place: a preview pane, or a plain edit pane whose
/// buffer is Markdown (`specs/pane-model.md#the-edit-in-place-command`).
#[must_use]
pub fn offers_edit_in_place(
    markdown_active: bool,
    preview_active: bool,
    in_place_active: bool,
) -> bool {
    preview_active || (markdown_active && !in_place_active)
}

/// Whether an Edit in Place press may issue `edit_in_place` at all.
///
/// TOTAL by construction, [`edit_press`]'s shape: liveness first, then `offered`,
/// [`offers_edit_in_place`]'s answer. Only [`Liveness::Alive`] with the command offered enters.
#[must_use]
pub fn edit_in_place_press(liveness: Option<Liveness>, offered: bool) -> EditInPlacePress {
    match liveness {
        Some(Liveness::Alive) => {
            if offered {
                EditInPlacePress::Enter
            } else {
                EditInPlacePress::Refuse(
                    "the active pane is neither a preview nor a plain edit pane on a Markdown \
                     buffer, so there is no page to edit in place",
                )
            }
        }
        Some(Liveness::NotResponding) => EditInPlacePress::Refuse(
            "the captive Neovim is not responding, so it would draw no page to edit in place",
        ),
        Some(Liveness::Dead) => EditInPlacePress::Refuse(
            "the captive Neovim has crashed, so there is no buffer left to edit in place",
        ),
        None => EditInPlacePress::Refuse(
            "the window is shutting down and the core has already been taken out, so there is \
             nothing left to edit in place",
        ),
    }
}

/// Whether a followed preview link may issue its BLOCKING `preview_file` at all.
///
/// TOTAL by construction, [`crate::nav_ui::nav_press`]'s shape: a `match` over
/// `Option<Liveness>` with **no `_` arm**. Only [`Liveness::Alive`] follows.
///
/// There is deliberately NO second gate, and the module docs say why: the linked
/// file's Markdown-ness belongs to core's `preview_file`, and answering it here
/// would mean a filesystem touch in a pure seam. What this function decides is only
/// whether the RPC may be spent at all.
#[must_use]
pub fn preview_file_press(liveness: Option<Liveness>) -> PreviewFilePress {
    match liveness {
        Some(Liveness::Alive) => PreviewFilePress::Follow,
        Some(Liveness::NotResponding) => PreviewFilePress::Refuse(
            "the captive Neovim is not responding, and repointing the preview is a blocking RPC \
             that would freeze the window for another whole timeout budget",
        ),
        Some(Liveness::Dead) => PreviewFilePress::Refuse(
            "the captive Neovim has crashed, so there is no preview window left to repoint at the \
             linked file",
        ),
        None => PreviewFilePress::Refuse(
            "the window is shutting down and the core has already been taken out, so there is no \
             preview window left to follow the link into",
        ),
    }
}

/// Whether a preview pane's web view has to be reloaded.
///
/// `current` is what the pane is bound to now, `loaded` what its view was last
/// loaded from; `None` on either side means "this pane is not a preview" and "this
/// pane has never been loaded" respectively. A pane that is not a preview never
/// reloads, whatever was loaded into it before.
#[must_use]
pub fn needs_reload(current: Option<PreviewLoad>, loaded: Option<PreviewLoad>) -> bool {
    match (current, loaded) {
        (None, _) => false,
        (Some(_), None) => true,
        // The whole key: the bufnr alone misses every body pushed for the previewed file.
        (Some(current), Some(loaded)) => current != loaded,
    }
}

/// How a pushed preview body must reach the live web view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentUpdate {
    /// Replace the whole document through `load_html`, re-establishing the base URI
    /// and producing the `LoadEvent::Finished` edge a pending fragment scroll needs.
    FullLoad,
    /// The body MAY be brought into the loaded page in place, keeping the reader's place
    /// in the page where a full load resets it to the top. A preview's patch may move the
    /// scroll offset to hold the cursor's line (`preview_patch_script`).
    InPlaceEligible,
}

/// Whether a pushed body may be swapped into the view in place.
///
/// Total, and the five rules are ORDERED. `loaded` of `None` is a first load and has
/// no loaded page to swap into; a pending fragment needs a real load edge; a
/// changed source buffer needs a new base URI; a theme change replaces the page's head, which
/// a body swap keeps; everything else is eligible.
///
/// What the final arm preserves, and what changing it to [`DocumentUpdate::FullLoad`]
/// would cost, was MEASURED: with the in-place swap, `window.scrollY` 2000 was
/// preserved in 24 of 24 samples across a live edit, against 0 of 24 for a full
/// `load_html`. A reader thrown back to the top of the document on every keystroke
/// is exactly what a live preview is not.
///
/// The source-switch rule keys on `source_bufnr` and never on `body_version`, which
/// moves on every push of every source. See the module docs for the base-URI and
/// load-edge couplings this signature cannot show.
#[must_use]
pub fn document_update(
    current: PreviewLoad,
    loaded: Option<PreviewLoad>,
    fragment_pending: bool,
) -> DocumentUpdate {
    let Some(loaded) = loaded else {
        return DocumentUpdate::FullLoad;
    };
    if fragment_pending {
        return DocumentUpdate::FullLoad;
    }
    if loaded.source_bufnr != current.source_bufnr {
        return DocumentUpdate::FullLoad;
    }
    if loaded.theme != current.theme {
        return DocumentUpdate::FullLoad;
    }
    DocumentUpdate::InPlaceEligible
}

/// Whether loading `current` reloads, in another theme, the document the view holds, with no
/// fragment waiting: such a full load carries the scroll the page last reported across, since a
/// `load_html` leaves it at the top.
#[must_use]
pub fn changes_theme(
    current: PreviewLoad,
    loaded: Option<PreviewLoad>,
    fragment_pending: bool,
) -> bool {
    let Some(loaded) = loaded.filter(|_| !fragment_pending) else {
        return false;
    };
    loaded.source_bufnr == current.source_bufnr && loaded.theme != current.theme
}

/// Whether loading `current` brings a view a document it did not hold: its first load, or a
/// source switch, with no cross-file fragment waiting, which wins. Such a load restores the
/// scroll the pane's history recorded for the preview it arrives at
/// (`WolfCore::history_preview_scroll`), once the page has loaded.
#[must_use]
pub fn arrives(current: PreviewLoad, loaded: Option<PreviewLoad>, fragment_pending: bool) -> bool {
    !fragment_pending && loaded.is_none_or(|loaded| loaded.source_bufnr != current.source_bufnr)
}

/// How the body core pushed for `current` reaches the view on this pass: `None` when the view's
/// document holds it already, or while `in_flight` is pending, whose `LoadEvent::Finished`
/// catches the pane up; otherwise [`document_update`]'s answer.
///
/// `loaded` is the load of the body the view's document holds, never one in flight. See the
/// module docs for why a load in flight takes no body.
#[must_use]
pub fn pushed_body_update(
    current: PreviewLoad,
    loaded: Option<PreviewLoad>,
    in_flight: LoadInFlight,
    fragment_pending: bool,
) -> Option<DocumentUpdate> {
    if in_flight.is_pending() || !needs_reload(Some(current), loaded) {
        return None;
    }
    Some(document_update(current, loaded, fragment_pending))
}

/// A preview pane's two statusbar lines, built from its source path rather than
/// from `WolfCore::pane_status` (see the module docs).
///
/// `display_path` is `core.display_path(source_path)`, passed in verbatim so this
/// stays free of the filesystem. An empty `source_path` yields a bare `"Preview"`
/// with both paths empty, since there is nothing to name and nothing to persist.
#[must_use]
pub fn preview_status(source_path: &str, display_path: &str) -> PaneStatus {
    // An empty source forces both paths empty: there is nothing to name or reopen, and a
    // `display_path` under a nameless pane would describe a file the first line cannot identify.
    if source_path.is_empty() {
        return PaneStatus {
            filename: "Preview".to_string(),
            display_path: String::new(),
            abs_path: String::new(),
        };
    }

    let basename = Path::new(source_path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(source_path);

    PaneStatus {
        filename: format!("{PREVIEW_STATUS_PREFIX}{basename}"),
        display_path: display_path.to_string(),
        // Verbatim, never the display path: `pane_view` persists this as a layout leaf, and
        // the saved state records no working directory to resolve a relativized one against.
        abs_path: source_path.to_string(),
    }
}

/// The URI WebKit reports for a document loaded with no base URI, measured on WebKitGTK: the
/// base [`AppLoads::issue`] records for an unsaved buffer's load.
pub const BLANK_BASE_URI: &str = "about:blank";

/// The loads a preview view was handed that WebKit has not yet asked about, by base URI.
///
/// A navigation is admitted only when it answers one of them: its type is `Other`, which is what
/// the pane's own `load_html` asks as, and its URI is that load's base, once. A meta refresh to
/// another URI, or one to the document itself, which asks as `Reload`, matches nothing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AppLoads {
    pending: Vec<String>,
}

impl AppLoads {
    /// Records a load handed to the view with `base_uri`, [`BLANK_BASE_URI`] when it has none.
    pub fn issue(&mut self, base_uri: Option<&str>) {
        self.pending
            .push(base_uri.unwrap_or(BLANK_BASE_URI).to_owned());
    }

    /// Whether a navigation to `uri` answers a pending load, `is_other` being whether its type is
    /// `Other`. An admitted load is no longer pending; a refusal leaves every load pending.
    pub fn admit(&mut self, is_other: bool, uri: &str) -> bool {
        if !is_other {
            return false;
        }
        let Some(at) = self.pending.iter().position(|pending| pending == uri) else {
            return false;
        };
        self.pending.remove(at);
        true
    }
}

/// The full load a preview view was handed that has not reached `LoadEvent::Finished`, and
/// whether its `LoadEvent::Started` has arrived since.
///
/// WebKitGTK reports no load-changed event for a load that a navigation cancels before it starts,
/// whether the pane issued that navigation or refused it, so the pane never issues a second load
/// while one is pending, and [`Self::refuse`] drops one that a refused navigation has cancelled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadInFlight {
    load: Option<PreviewLoad>,
    started: bool,
}

impl LoadInFlight {
    /// Records `load`, a full load just handed to the view, as pending and not started.
    pub fn issue(&mut self, load: PreviewLoad) {
        self.load = Some(load);
        self.started = false;
    }

    /// Records the view's `LoadEvent::Started`, after which [`Self::refuse`] keeps the load.
    pub fn start(&mut self) {
        self.started = true;
    }

    /// Takes the pending load, at its `LoadEvent::Finished` the load of the body the view's
    /// document holds.
    pub fn finish(&mut self) -> Option<PreviewLoad> {
        self.load.take()
    }

    /// Answers a navigation the pane refused: drops a pending load that has not started, which
    /// that navigation cancelled, and returns whether it dropped one for the pane to issue again.
    pub fn refuse(&mut self) -> bool {
        if self.started {
            return false;
        }
        self.load.take().is_some()
    }

    /// Whether a full load is pending, during which the view takes no pushed body.
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.load.is_some()
    }
}

/// The full loads a page's view was handed through `load_html`, as WebKitGTK reports them: a load
/// handed before the last one's `Started` replaces it with no event of its own, and one handed
/// after it cancels that one, which still reports its `Finished` before the new load's `Started`.
/// So the full load in flight ends at a `Finished` that follows the `Started` of the last load
/// handed, or when the view's web process ends, and the cancel's `load-failed` is no finish.
///
/// `crates/wolf-gnome/tests/smoke_headless/preview_loads.rs` measures both under `cage`:
/// `nix develop --command cargo test -p wolf-gnome --test smoke_headless -- preview_loads::`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FullLoad {
    /// None in flight.
    #[default]
    Idle,
    /// A load handed to the view whose `Started` has not come.
    Handed,
    /// The last load handed, started and not yet finished.
    Started,
}

impl FullLoad {
    /// Takes a load handed to the view.
    pub fn hand(&mut self) {
        *self = Self::Handed;
    }

    /// Takes a `Started` the view reported.
    pub fn started(&mut self) {
        *self = Self::Started;
    }

    /// Takes the end of the view's web process, which reports no `Finished` for the load in
    /// flight: none is in flight after it.
    pub fn web_process_ended(&mut self) {
        *self = Self::default();
    }

    /// Takes a `Finished` the view reported, answering whether it is the last load's: `false`
    /// while the last load handed has not started, when the `Finished` is that of a load it
    /// superseded.
    pub fn finished(&mut self) -> bool {
        if *self == Self::Handed {
            return false;
        }
        *self = Self::Idle;
        true
    }

    /// Whether a full load is in flight.
    #[must_use]
    pub fn in_flight(self) -> bool {
        self != Self::Idle
    }
}

/// Whether a page's view may be presented, swapped into or asked: it holds a load, `loaded`, and
/// no full load is in flight to it, by `full_load`. The last load's finish presents the page, so
/// nothing reaches the page that load replaces.
#[must_use]
pub fn page_settled(loaded: Option<PreviewLoad>, full_load: FullLoad) -> bool {
    loaded.is_some() && !full_load.in_flight()
}

/// The settings every preview view is created with: page script markup off, so a document's
/// script elements and handler attributes never run, while the scripts the app injects and
/// evaluates keep running.
///
/// Built through `glib::Object::builder` rather than a gtk-rs constructor, so it needs no
/// initialised GTK and no display.
#[must_use]
pub fn preview_settings() -> webkit6::Settings {
    gtk::glib::Object::builder::<webkit6::Settings>()
        .property("enable-javascript-markup", false)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::HashSet;
    use std::path::Path;

    // === The whole input domain ===

    /// A one-clause name for a liveness reading, used in every failure message
    /// below.
    ///
    /// The `match` here is deliberately `_`-FREE, and that is its whole purpose
    /// beyond the prose: [`preview_press_table`], [`edit_press_table`],
    /// [`edit_in_place_press_table`] and [`preview_file_press`]'s table all name their inputs
    /// through it, so appending a variant to [`wolf_core::Liveness`] is an `E0004` in this test
    /// module rather than a row that silently went missing from every table at once.
    fn liveness_name(liveness: Option<Liveness>) -> &'static str {
        match liveness {
            Some(Liveness::Alive) => "a live core",
            Some(Liveness::NotResponding) => "a wedged (NotResponding) core",
            Some(Liveness::Dead) => "a dead core",
            None => "no core at all (the close handler took it out)",
        }
    }

    /// Every input the gated seams are total over: the three readings a core
    /// can produce, plus the ABSENT core the window's close handler leaves behind.
    const ALL_LIVENESS_INPUTS: [Option<Liveness>; 4] = [
        Some(Liveness::Alive),
        Some(Liveness::NotResponding),
        Some(Liveness::Dead),
        None,
    ];

    /// How many inputs each gated seam is total over, written as a LITERAL rather
    /// than as `ALL_LIVENESS_INPUTS.len()`, and that is the whole point of it — the
    /// `clipboard_ui::tests::NAMED_LIVENESS_INPUTS` precedent. Comparing a table's
    /// length to the length of the array the table was built from is a TAUTOLOGY:
    /// both shrink together, so the check passes while the sweep covers less than
    /// the domain it claims to.
    const NAMED_LIVENESS_INPUTS: usize = 4;

    /// Both buffer-kind gates, so a press table can be stated over the full
    /// `(liveness, gate)` product.
    const ALL_GATES: [bool; 2] = [true, false];

    /// Whether `reason` opens like a SENTENCE (`Xy…`) rather than as a mid-sentence
    /// clause. Copied from `clipboard_ui.rs`'s helper of the same name, including
    /// its deliberate allowance for an ALL-CAPS opener such as `GNOME`.
    fn is_sentence_cased(reason: &str) -> bool {
        let mut chars = reason.chars();
        let (Some(first), Some(second)) = (chars.next(), chars.next()) else {
            return false;
        };
        first.is_uppercase() && second.is_lowercase()
    }

    // === preview_press ===

    /// What a press-table row expects.
    ///
    /// A refusal is matched on its CLASS, not on its reason string: the reasons are
    /// documentation and their real contract is asserted by
    /// [`refusal_reasons_are_distinct_and_mid_sentence`] — the
    /// `clipboard_ui::tests::WantCopy` precedent.
    #[derive(Clone, Copy)]
    enum WantPress {
        /// The BLOCKING RPC is issued.
        Act,
        /// No RPC at all.
        Refuse,
    }

    /// One press-table row. Shared by every gated press seam, since the shape is identical.
    struct PressCase {
        liveness: Option<Liveness>,
        /// `markdown_active` for Preview, `preview_active` for Edit, `offered` for Edit in Place.
        gate: bool,
        want: WantPress,
    }

    /// The `(liveness, gate)` product every gated press seam is total over, stated once.
    ///
    /// The only accepting row is a live core with its gate open; the seven others
    /// refuse. Written out rather than generated, so a row cannot be lost to the
    /// same edit that would lose the generator.
    const PRESS_CASES: &[PressCase] = &[
        PressCase {
            liveness: Some(Liveness::Alive),
            gate: true,
            want: WantPress::Act,
        },
        PressCase {
            liveness: Some(Liveness::Alive),
            gate: false,
            want: WantPress::Refuse,
        },
        PressCase {
            liveness: Some(Liveness::NotResponding),
            gate: true,
            want: WantPress::Refuse,
        },
        PressCase {
            liveness: Some(Liveness::NotResponding),
            gate: false,
            want: WantPress::Refuse,
        },
        PressCase {
            liveness: Some(Liveness::Dead),
            gate: true,
            want: WantPress::Refuse,
        },
        PressCase {
            liveness: Some(Liveness::Dead),
            gate: false,
            want: WantPress::Refuse,
        },
        PressCase {
            liveness: None,
            gate: true,
            want: WantPress::Refuse,
        },
        PressCase {
            liveness: None,
            gate: false,
            want: WantPress::Refuse,
        },
    ];

    /// Pins the Preview press for every `(Option<Liveness>, markdown_active)` input.
    ///
    /// Two properties, and the second is the one no other test can see.
    ///
    /// 1. Only a live core with a Markdown buffer active may issue the BLOCKING
    ///    `open_preview`; the other seven inputs refuse and issue nothing.
    /// 2. LIVENESS IS READ FIRST. A dead or wedged core refuses with the SAME reason
    ///    whether or not the Markdown gate is open, which is only true if the gate is
    ///    never consulted on those arms. Otherwise a user whose Neovim has crashed
    ///    is told their buffer is not Markdown — about a snapshot that stopped
    ///    advancing when the editor did.
    #[test]
    fn preview_press_table() {
        assert_eq!(
            PRESS_CASES.len(),
            NAMED_LIVENESS_INPUTS * ALL_GATES.len(),
            "the press table must carry one row per (liveness, gate) input the seam is total over: \
             {NAMED_LIVENESS_INPUTS} liveness inputs (three readings plus the absent core) times \
             {} gate values is {}, not {}. The row most likely to go missing is a non-Alive core \
             with the gate CLOSED, which is exactly the pair that measures the precedence rule.",
            ALL_GATES.len(),
            NAMED_LIVENESS_INPUTS * ALL_GATES.len(),
            PRESS_CASES.len()
        );
        assert_eq!(
            ALL_LIVENESS_INPUTS.len(),
            NAMED_LIVENESS_INPUTS,
            "ALL_LIVENESS_INPUTS carries {} entries but the seam is total over \
             {NAMED_LIVENESS_INPUTS}. If `wolf_core::Liveness` gained a variant, `liveness_name` \
             and the `_`-free matches in this module are an E0004 already and this constant is the \
             second thing to update.",
            ALL_LIVENESS_INPUTS.len()
        );

        // --- 1: the decision itself ------------------------------------------
        for case in PRESS_CASES {
            let got = preview_press(case.liveness, case.gate);
            match case.want {
                WantPress::Act => assert_eq!(
                    got,
                    PreviewPress::Open,
                    "preview_press({}, markdown_active = {}) returned {got:?}, but this input MUST \
                     open. A refusal here makes the Preview command do nothing at all on a \
                     perfectly healthy editor showing a Markdown file, and prints a reason for a \
                     hazard that is not present.",
                    liveness_name(case.liveness),
                    case.gate
                ),
                WantPress::Refuse => assert!(
                    matches!(got, PreviewPress::Refuse(_)),
                    "preview_press({}, markdown_active = {}) returned {got:?}, but this input MUST \
                     refuse. An Open funnels through `WolfCore::open_preview` into \
                     `block_on_queued` — a BLOCKING call on the GTK main thread — against a core \
                     known not to answer or already taken out, so every press freezes the window \
                     for another full `rpc_timeout` budget. With the Markdown gate CLOSED the \
                     hazard is different and just as real: `wolf_open_preview` returns 0 for a \
                     non-Markdown buffer, so the RPC is spent to be told nothing happened.",
                    liveness_name(case.liveness),
                    case.gate
                ),
            }
        }

        // --- 2: liveness is read BEFORE the Markdown gate ---------------------
        for liveness in ALL_LIVENESS_INPUTS {
            if liveness == Some(Liveness::Alive) {
                continue;
            }
            let with_gate = preview_press(liveness, true);
            let without_gate = preview_press(liveness, false);
            assert_eq!(
                with_gate,
                without_gate,
                "preview_press for {} answered {with_gate:?} with the Markdown gate OPEN and \
                 {without_gate:?} with it CLOSED. The two must be identical: liveness is read \
                 first, so the gate is never consulted on this arm. A difference means the gate is \
                 tested first, and the user whose Neovim has crashed or wedged is told their \
                 buffer is not Markdown — a claim read out of a snapshot that stopped advancing \
                 when the editor did.",
                liveness_name(liveness)
            );
        }
        let alive_gate_shut = preview_press(Some(Liveness::Alive), false);
        assert!(
            matches!(alive_gate_shut, PreviewPress::Refuse(_)),
            "a LIVE core with a non-Markdown buffer active returned {alive_gate_shut:?} rather \
             than a refusal, so the clause above compares two refusals that mean nothing. This is \
             the one arm where the Markdown gate must decide: `wolf_open_preview` no-ops on a \
             non-Markdown buffer, and issuing the blocking RPC to learn that is the cost."
        );
    }

    // === edit_press ===

    /// Pins the Edit press for every `(Option<Liveness>, preview_active)` input.
    ///
    /// [`preview_press_table`]'s two properties, mirrored. The gate is
    /// `preview_active` here: `wolf_edit_source` reads `b:wolf_preview_source` off
    /// the current buffer and returns 0 unless it is a preview scratch, so an Edit
    /// from an ordinary buffer spends a blocking RPC to be told nothing happened.
    #[test]
    fn edit_press_table() {
        // --- 1: the decision itself ------------------------------------------
        for case in PRESS_CASES {
            let got = edit_press(case.liveness, case.gate);
            match case.want {
                WantPress::Act => assert_eq!(
                    got,
                    EditPress::Edit,
                    "edit_press({}, preview_active = {}) returned {got:?}, but this input MUST \
                     edit. A refusal here makes Edit do nothing at all from a healthy preview \
                     pane, the way back from it to the source's grid.",
                    liveness_name(case.liveness),
                    case.gate
                ),
                WantPress::Refuse => assert!(
                    matches!(got, EditPress::Refuse(_)),
                    "edit_press({}, preview_active = {}) returned {got:?}, but this input MUST \
                     refuse. `WolfCore::edit_source` is a BLOCKING call on the GTK main thread, so \
                     an Edit against a core known not to answer freezes the window for another \
                     full `rpc_timeout` budget; with the preview gate CLOSED the RPC is spent to \
                     be told `wolf_edit_source` found no `b:wolf_preview_source` and did nothing.",
                    liveness_name(case.liveness),
                    case.gate
                ),
            }
        }

        // --- 2: liveness is read BEFORE the preview gate ----------------------
        for liveness in ALL_LIVENESS_INPUTS {
            if liveness == Some(Liveness::Alive) {
                continue;
            }
            let with_gate = edit_press(liveness, true);
            let without_gate = edit_press(liveness, false);
            assert_eq!(
                with_gate,
                without_gate,
                "edit_press for {} answered {with_gate:?} with the preview gate OPEN and \
                 {without_gate:?} with it CLOSED. The two must be identical: liveness is read \
                 first, so the gate is never consulted on this arm. A difference means a user \
                 whose Neovim has crashed is told they are not in a preview pane.",
                liveness_name(liveness)
            );
        }
        let alive_gate_shut = edit_press(Some(Liveness::Alive), false);
        assert!(
            matches!(alive_gate_shut, EditPress::Refuse(_)),
            "a LIVE core with an ordinary (non-preview) buffer active returned {alive_gate_shut:?} \
             rather than a refusal, so the clause above compares two refusals that mean nothing. \
             This is the one arm where the preview gate must decide."
        );
    }

    // === offers_edit, offers_edit_in_other_pane, offers_edit_in_place ===

    /// One kind of active pane, as the shell reads it, and the page commands it offers.
    struct OfferCase {
        pane: &'static str,
        markdown_active: bool,
        preview_active: bool,
        in_place_active: bool,
        edit: bool,
        edit_in_other_pane: bool,
        edit_in_place: bool,
    }

    /// Every kind of active pane `specs/pane-model.md#the-edit-in-place-command` names.
    const OFFER_CASES: &[OfferCase] = &[
        OfferCase {
            pane: "a plain edit pane on Markdown",
            markdown_active: true,
            preview_active: false,
            in_place_active: false,
            edit: false,
            edit_in_other_pane: false,
            edit_in_place: true,
        },
        OfferCase {
            pane: "a plain edit pane on another buffer",
            markdown_active: false,
            preview_active: false,
            in_place_active: false,
            edit: false,
            edit_in_other_pane: false,
            edit_in_place: false,
        },
        OfferCase {
            pane: "an edit pane in place on Markdown",
            markdown_active: true,
            preview_active: false,
            in_place_active: true,
            edit: true,
            edit_in_other_pane: true,
            edit_in_place: false,
        },
        OfferCase {
            pane: "an edit pane in place on another buffer",
            markdown_active: false,
            preview_active: false,
            in_place_active: true,
            edit: true,
            edit_in_other_pane: true,
            edit_in_place: false,
        },
        OfferCase {
            pane: "a preview pane",
            markdown_active: false,
            preview_active: true,
            in_place_active: false,
            edit: true,
            edit_in_other_pane: true,
            edit_in_place: true,
        },
        OfferCase {
            pane: "a terminal pane, the drawer or no pane",
            markdown_active: false,
            preview_active: false,
            in_place_active: false,
            edit: false,
            edit_in_other_pane: false,
            edit_in_place: false,
        },
    ];

    /// Pins which of Edit, Edit in Another Pane and Edit in Place each kind of active pane offers:
    /// Edit and Edit in Another Pane from a preview and from a pane in place, Edit in Place from a
    /// preview and from a plain pane on Markdown.
    #[test]
    fn the_page_commands_each_kind_of_pane_offers() {
        for case in OFFER_CASES {
            let edit = offers_edit(case.preview_active, case.in_place_active);
            let edit_in_other_pane =
                offers_edit_in_other_pane(case.preview_active, case.in_place_active);
            let edit_in_place = offers_edit_in_place(
                case.markdown_active,
                case.preview_active,
                case.in_place_active,
            );
            assert_eq!(
                (edit, edit_in_other_pane, edit_in_place),
                (case.edit, case.edit_in_other_pane, case.edit_in_place),
                "over {} (markdown_active = {}, preview_active = {}, in_place_active = {}), \
                 (offers_edit, offers_edit_in_other_pane, offers_edit_in_place) answered \
                 ({edit}, {edit_in_other_pane}, {edit_in_place}), not ({}, {}, {}). Edit in \
                 Place is offered only where it changes the pane, and Edit and Edit in Another \
                 Pane wherever the pane shows a page.",
                case.pane,
                case.markdown_active,
                case.preview_active,
                case.in_place_active,
                case.edit,
                case.edit_in_other_pane,
                case.edit_in_place
            );
        }
    }

    // === edit_in_place_press ===

    /// Pins the Edit in Place press for every `(Option<Liveness>, offered)` input.
    ///
    /// [`preview_press_table`]'s two properties, mirrored. The gate is `offered`, what
    /// [`offers_edit_in_place`] answers, and liveness is read first because over a preview pane
    /// `edit_in_place` runs Edit's BLOCKING `edit_source`.
    #[test]
    fn edit_in_place_press_table() {
        // --- 1: the decision itself ------------------------------------------
        for case in PRESS_CASES {
            let got = edit_in_place_press(case.liveness, case.gate);
            match case.want {
                WantPress::Act => assert_eq!(
                    got,
                    EditInPlacePress::Enter,
                    "edit_in_place_press({}, offered = {}) returned {got:?}, but this input MUST \
                     enter. A refusal here makes Edit in Place do nothing at all from a healthy \
                     pane that offers it.",
                    liveness_name(case.liveness),
                    case.gate
                ),
                WantPress::Refuse => assert!(
                    matches!(got, EditInPlacePress::Refuse(_)),
                    "edit_in_place_press({}, offered = {}) returned {got:?}, but this input MUST \
                     refuse. Over a preview pane `WolfCore::edit_in_place` runs the BLOCKING \
                     `edit_source` on the GTK main thread, so a press against a core known not to \
                     answer freezes the window for another full `rpc_timeout` budget; with the \
                     command not offered there is no page for it to bring.",
                    liveness_name(case.liveness),
                    case.gate
                ),
            }
        }

        // --- 2: liveness is read BEFORE the gate ------------------------------
        for liveness in ALL_LIVENESS_INPUTS {
            if liveness == Some(Liveness::Alive) {
                continue;
            }
            let with_gate = edit_in_place_press(liveness, true);
            let without_gate = edit_in_place_press(liveness, false);
            assert_eq!(
                with_gate,
                without_gate,
                "edit_in_place_press for {} answered {with_gate:?} with the command OFFERED and \
                 {without_gate:?} with it NOT offered. The two must be identical: liveness is \
                 read first, so the gate is never consulted on this arm. A difference means a \
                 user whose Neovim has crashed is told their pane has no page to edit in place.",
                liveness_name(liveness)
            );
        }
        let alive_gate_shut = edit_in_place_press(Some(Liveness::Alive), false);
        assert!(
            matches!(alive_gate_shut, EditInPlacePress::Refuse(_)),
            "a LIVE core over a pane that does not offer Edit in Place returned \
             {alive_gate_shut:?} rather than a refusal, so the clause above compares two \
             refusals that mean nothing. This is the one arm where the gate must decide."
        );
    }

    // === preview_file_press ===

    /// A followed preview link issues its BLOCKING `preview_file` for a live core and
    /// for nothing else.
    ///
    /// Property: [`preview_file_press`] answers [`PreviewFilePress::Follow`] for
    /// `Some(Liveness::Alive)` ALONE, over the whole `Option<Liveness>` domain. Stated
    /// as an exact SET as well as per input —
    /// because "Alive follows" on its own is satisfied by a seam that follows for
    /// everything, the wedged core of the last paragraph below included.
    ///
    /// This seam takes ONE argument, and that is the decision the module docs record:
    /// whether the linked file is Markdown belongs to core's own `preview_file` gate,
    /// and answering it here would mean a filesystem touch in a seam whose whole value
    /// is purity. A `0` from core IS the refusal, and [`crate::pane_view`] prints it.
    /// So there is no `(liveness, gate)` product to sweep here, and no second gate
    /// whose ORDER against the liveness read could be got wrong — which is why this
    /// test has no counterpart to [`preview_press_table`]'s property 2.
    ///
    /// A wedged core must not follow: every link click in every preview would then
    /// spend a blocking RPC against a Neovim known not to answer, freezing the GTK
    /// main loop for another full `rpc_timeout` budget — and unlike a chord, a click
    /// is something a reader does while simply reading.
    #[test]
    fn preview_file_press_is_alive_only() {
        let following: Vec<Option<Liveness>> = ALL_LIVENESS_INPUTS
            .into_iter()
            .filter(|liveness| preview_file_press(*liveness) == PreviewFilePress::Follow)
            .collect();
        let only_alive = [Some(Liveness::Alive)];

        assert_eq!(
            following.as_slice(),
            only_alive.as_slice(),
            "exactly ONE of the {NAMED_LIVENESS_INPUTS} liveness inputs may follow a preview \
             link — a core reading Alive. An EXTRA entry means the blocking `preview_file` is \
             issued against a core already known to be wedged, dead or taken out. An entry \
             MISSING means a clicked link never repoints the pane at all, which is the whole \
             feature, and the click would appear to do nothing with a printed reason naming a \
             hazard that is not present."
        );

        for liveness in ALL_LIVENESS_INPUTS {
            let got = preview_file_press(liveness);
            if liveness == Some(Liveness::Alive) {
                assert_eq!(
                    got,
                    PreviewFilePress::Follow,
                    "preview_file_press for {} must Follow. Stated per input as well as over the \
                     whole domain so a failure names the reading rather than quoting a slice.",
                    liveness_name(liveness)
                );
            } else {
                assert!(
                    matches!(got, PreviewFilePress::Refuse(_)),
                    "preview_file_press for {} returned {got:?}, but this input MUST refuse: \
                     `WolfCore::preview_file` funnels through `block_on_queued` on the GTK main \
                     thread.",
                    liveness_name(liveness)
                );
            }
        }

        assert_eq!(
            ALL_LIVENESS_INPUTS.len(),
            NAMED_LIVENESS_INPUTS,
            "ALL_LIVENESS_INPUTS carries {} entries but the gate is total over \
             {NAMED_LIVENESS_INPUTS}; a shrunk array makes the sweep above cover less than the \
             domain it claims to.",
            ALL_LIVENESS_INPUTS.len()
        );
    }

    // === The refusal strings ===

    /// How many refusal reasons this module carries, as a LITERAL: one per arm of each seam that
    /// has a gate ([`preview_press`], [`edit_press`], [`edit_in_place_press`]), and one per
    /// non-`Alive` arm of the seam that has none ([`preview_file_press`], whose `Alive` arm
    /// always follows).
    ///
    /// A literal rather than anything derived from the sweep below, for the reason
    /// [`NAMED_LIVENESS_INPUTS`] is one: a count computed from the probes shrinks with
    /// them, so a seam dropped from the sweep would leave the total agreeing with
    /// itself.
    const NAMED_REFUSAL_REASONS: usize = 15;

    /// Every refusal reason this module can print is non-empty, reads as a
    /// mid-sentence clause, and is DISTINCT from every other.
    ///
    /// Distinctness is the load-bearing half, and it is asserted ACROSS the seams
    /// as well as within each. The reason is the whole of what a reader sees when a
    /// command appears to do nothing, and it is printed as `preview not opened:
    /// {reason}` / `source not edited: {reason}` / `source not edited in place: {reason}` /
    /// `Preview link not followed: {reason}`. Two arms sharing a string
    /// make "the editor is wedged" indistinguishable from "the editor has crashed" —
    /// two states with completely different routes back, one of which resolves by
    /// itself — and one shared ACROSS seams makes a link that did nothing read exactly
    /// like a Preview that did nothing, which are different investigations.
    ///
    /// Every seam is swept in ONE test rather than one test each, because
    /// distinctness is a property of the whole module: a per-seam test checks a seam's
    /// strings against each other and leaves them free to collide with another seam's,
    /// which is the collision a reader is least able to spot — two files apart, two
    /// prefixes apart, and identical on the line the user actually reads.
    ///
    /// [`preview_file_press`]'s `Alive` arm is asserted to FOLLOW rather than skipped
    /// silently, so "this seam has no reason for its `Alive` arm" is measured
    /// rather than assumed — it is the one seam here with no second gate.
    #[test]
    fn refusal_reasons_are_distinct_and_mid_sentence() {
        let probes = [
            (
                "a live core whose active buffer fails the gate",
                Some(Liveness::Alive),
                false,
            ),
            (
                "a wedged (NotResponding) core",
                Some(Liveness::NotResponding),
                true,
            ),
            ("a dead core", Some(Liveness::Dead), true),
            ("an absent core, after shutdown took it out", None, true),
        ];

        // The one seam with no second gate: its Alive arm acts, so it contributes no reason there.
        // Checked here so the count below rests on a check rather than a belief.
        assert_eq!(
            preview_file_press(Some(Liveness::Alive)),
            PreviewFilePress::Follow,
            "preview_file_press(Alive) refused. It has NO buffer-kind gate — the linked file's \
             Markdown-ness is core's own `preview_file` gate and this seam cannot answer it \
             without touching the filesystem — so its live arm must always follow. If it now \
             refuses it contributes a reason no probe reads, and the count below is wrong for \
             a reason that has nothing to do with distinctness."
        );

        let mut seen: HashSet<&'static str> = HashSet::new();
        let mut collected = 0_usize;

        for (source, liveness, gate) in probes {
            // Rendered BEFORE the destructuring, because none of the press types is
            // `Copy` and the `else` arm must be able to name what it actually got.
            let preview = preview_press(liveness, gate);
            let preview_shown = format!("{preview:?}");
            let PreviewPress::Refuse(preview_reason) = preview else {
                panic!(
                    "preview_press for {source} produced {preview_shown} rather than a refusal, so \
                     this test cannot check the reason it exists to check. Either that arm now \
                     issues the blocking open (in which case `preview_press_table` is also red, \
                     and that is the finding) or the probe no longer selects the arm it names."
                )
            };
            let edit = edit_press(liveness, gate);
            let edit_shown = format!("{edit:?}");
            let EditPress::Refuse(edit_reason) = edit else {
                panic!(
                    "edit_press for {source} produced {edit_shown} rather than a refusal, so this \
                     test cannot check the reason it exists to check. Either that arm now issues \
                     the blocking edit (in which case `edit_press_table` is also red) or the probe \
                     no longer selects the arm it names."
                )
            };

            let edit_in_place = edit_in_place_press(liveness, gate);
            let edit_in_place_shown = format!("{edit_in_place:?}");
            let EditInPlacePress::Refuse(edit_in_place_reason) = edit_in_place else {
                panic!(
                    "edit_in_place_press for {source} produced {edit_in_place_shown} rather than a \
                     refusal, so this test cannot check the reason it exists to check. Either that \
                     arm now enters (in which case `edit_in_place_press_table` is also red) or the \
                     probe no longer selects the arm it names."
                )
            };

            let mut reasons = vec![
                ("preview", preview_reason),
                ("edit", edit_reason),
                ("edit in place", edit_in_place_reason),
            ];

            // The link seam's `Alive` probe acts and gives no reason. Skipped by liveness, not probe index,
            // so a reordered probe list cannot silently drop a different arm.
            if liveness != Some(Liveness::Alive) {
                let link = preview_file_press(liveness);
                let link_shown = format!("{link:?}");
                let PreviewFilePress::Refuse(link_reason) = link else {
                    panic!(
                        "preview_file_press for {source} produced {link_shown} rather than a \
                         refusal, so this test cannot check the reason it exists to check. Either \
                         that arm now issues the blocking preview_file (in which case \
                         `preview_file_press_is_alive_only` is also red) or the probe no longer \
                         selects the arm it names."
                    )
                };
                reasons.push(("preview link", link_reason));
            }

            for (seam, reason) in reasons {
                collected += 1;
                assert!(
                    !reason.trim().is_empty(),
                    "the {seam} refusal reason for {source} is empty. It is printed as \
                     \"wolf-gnome: {seam} not performed: {{reason}}\", so an empty one makes a \
                     deliberate refusal indistinguishable from a command that silently did \
                     nothing."
                );
                assert!(
                    !is_sentence_cased(reason),
                    "the {seam} refusal reason for {source} is sentence-cased ({reason:?}). It is \
                     interpolated MID-SENTENCE into the printed diagnostic, exactly as \
                     `command_action.rs`'s, `nav_ui.rs`'s and `clipboard_ui.rs`'s reasons are, so \
                     it must start lowercase (an ALL-CAPS proper noun such as \"GNOME\" is fine)."
                );
                assert!(
                    seen.insert(reason),
                    "the {seam} refusal reason for {source} ({reason:?}) duplicates another arm's \
                     reason. All {NAMED_REFUSAL_REASONS} must be DISTINCT so the printed line \
                     names the real blocker: a wedged Neovim is recoverable and a dead one is \
                     not, an absent core means the window is already tearing down, and a closed \
                     buffer-kind gate is not a core problem at all. Across seams the collapse is \
                     worse still, because each prefix names a different surface — a command, \
                     its inverses and a CLICK inside a rendered document — \
                     and the reason is the only part of the line that says which one refused."
                );
            }
        }

        assert_eq!(
            collected, NAMED_REFUSAL_REASONS,
            "the sweep collected {collected} refusal reason(s), not the \
             {NAMED_REFUSAL_REASONS} this module carries (every arm of preview_press, edit_press \
             and edit_in_place_press, and the non-Alive arms of preview_file_press). FEWER means \
             a seam \
             stopped being probed and its strings are unguarded; MORE means one gained an arm \
             nothing here classified."
        );
        assert_eq!(
            seen.len(),
            NAMED_REFUSAL_REASONS,
            "the {NAMED_REFUSAL_REASONS} probed refusals produced {} distinct reason(s). See the \
             per-probe message above for which pair collapsed.",
            seen.len()
        );
    }

    // === needs_reload ===

    /// The source buffer a preview pane is bound to first.
    const SOURCE_A: PreviewLoad = PreviewLoad {
        source_bufnr: 7,
        body_version: 5,
        theme: PreviewTheme::Traditional,
    };

    /// A DIFFERENT source buffer at the SAME body version, which a version-only gate
    /// cannot tell from [`SOURCE_A`].
    const SOURCE_B_SAME_VERSION: PreviewLoad = PreviewLoad {
        source_bufnr: 12,
        body_version: 5,
        theme: PreviewTheme::Traditional,
    };

    /// The SAME source buffer one edit later.
    const SOURCE_A_EDITED: PreviewLoad = PreviewLoad {
        source_bufnr: 7,
        body_version: 6,
        theme: PreviewTheme::Traditional,
    };

    /// One [`needs_reload`] table row.
    struct ReloadCase {
        desc: &'static str,
        current: Option<PreviewLoad>,
        loaded: Option<PreviewLoad>,
        want: bool,
    }

    /// How many named rows the reload table carries, as a literal.
    const NAMED_RELOAD_ROWS: usize = 6;

    /// Pins when a preview pane's web view is reloaded.
    ///
    /// Property: reload exactly when the pane IS a preview and its live load, the
    /// `(source_bufnr, body_version, theme)` of `PreviewLoad`, differs from what was loaded.
    /// The fixtures here share one theme; a theme change's case is
    /// `a_theme_change_needs_a_reload` in `crates/wolf-gnome/tests/pane_views.rs`.
    ///
    /// **Row 4 is the row that keeps the bufnr in the key**: a reused preview pane switching
    /// sources presents a NEW buffer, which must reload whatever the version. The symptom
    /// of missing it is quiet: the previous document stays on screen under the new file's
    /// statusbar, so the preview looks alive and is simply wrong.
    ///
    /// Row 6 is what keeps row 4 from being satisfied by the opposite mistake. Rows
    /// 1 to 5 are ALL satisfied by a gate that compares `source_bufnr` alone, which
    /// would stop reloading on every edit of the file being previewed — the single
    /// most common thing a live preview has to do.
    /// Row 4 is the only row a gate comparing `body_version` alone gets wrong.
    #[test]
    fn needs_reload_table() {
        let cases = [
            ReloadCase {
                desc: "the pane is not a preview at all: nothing to reload",
                current: None,
                loaded: None,
                want: false,
            },
            ReloadCase {
                desc: "FIRST BIND: a preview with nothing loaded yet must load",
                current: Some(SOURCE_A),
                loaded: None,
                want: true,
            },
            ReloadCase {
                desc: "identical pair: no redundant load",
                current: Some(SOURCE_A),
                loaded: Some(SOURCE_A),
                want: false,
            },
            ReloadCase {
                desc: "SAME VERSION, DIFFERENT BUFFER: a reused preview pane switching sources",
                current: Some(SOURCE_B_SAME_VERSION),
                loaded: Some(SOURCE_A),
                want: true,
            },
            ReloadCase {
                desc: "the preview was dropped: current is None, so nothing reloads",
                current: None,
                loaded: Some(SOURCE_A),
                want: false,
            },
            ReloadCase {
                desc: "SAME BUFFER, ADVANCED VERSION: a body pushed for the previewed file",
                current: Some(SOURCE_A_EDITED),
                loaded: Some(SOURCE_A),
                want: true,
            },
        ];

        assert_eq!(
            cases.len(),
            NAMED_RELOAD_ROWS,
            "the reload table must carry its {NAMED_RELOAD_ROWS} named rows, not {}. Rows 4 and 6 \
             are the pair that measures the key's bufnr and version: row 4 alone is satisfied by \
             a version-only gate's opposite, and rows 1 to 5 without row 6 are all satisfied by a \
             bufnr-only gate. Neither is redundant.",
            cases.len()
        );

        for case in &cases {
            assert_eq!(
                needs_reload(case.current, case.loaded),
                case.want,
                "needs_reload(current = {:?}, loaded = {:?}) must be {} — {}. A missing reload \
                 leaves the PREVIOUS document on screen under the new file's statusbar, so the \
                 preview looks alive and is simply wrong; a spurious one reloads the page on \
                 every wake, and nothing on this path is debounced by `Snapshot::seq` (a \
                 pushed body fires the wake without bumping it).",
                case.current,
                case.loaded,
                case.want,
                case.desc
            );
        }

        // The key's bufnr and version, each stated on its own so a failure names which one
        // stopped being read rather than quoting a row index.
        assert!(
            needs_reload(Some(SOURCE_B_SAME_VERSION), Some(SOURCE_A)),
            "a preview pane rebound from buffer {} to buffer {} at the SAME body version ({}) must \
             reload: it is what a reused preview pane does every time the user previews a second \
             file. A gate keyed on the version alone answers false here and leaves the FIRST \
             file's page on screen.",
            SOURCE_A.source_bufnr,
            SOURCE_B_SAME_VERSION.source_bufnr,
            SOURCE_A.body_version
        );
        assert!(
            needs_reload(Some(SOURCE_A_EDITED), Some(SOURCE_A)),
            "a body pushed for the previewed buffer ({} -> version {}) must reload. A gate keyed on the \
             buffer number alone answers false here, and the live preview stops being live: it \
             would update only when the user previewed a different file.",
            SOURCE_A.source_bufnr,
            SOURCE_A_EDITED.body_version
        );

        // Non-vacuity for the two fixtures the rows above lean on.
        assert_ne!(
            SOURCE_A.source_bufnr, SOURCE_B_SAME_VERSION.source_bufnr,
            "precondition: the two fixtures must name DIFFERENT buffers, or row 4 is an identical \
             pair wearing a different name"
        );
        assert_eq!(
            SOURCE_A.body_version, SOURCE_B_SAME_VERSION.body_version,
            "precondition: the two fixtures must share a body version, or row 4 is an ordinary \
             version-advance row and the defect it exists for goes unmeasured"
        );
    }

    // === document_update ===

    /// A source at body version `0`, which no pushed body carries: `refresh_pane_state`
    /// sets no load before core pushes one.
    ///
    /// It is here because `0` is the value most likely to be special-cased by an
    /// "optimization" that treats an unknown version as "nothing has changed".
    const SOURCE_C_VERSION_ZERO: PreviewLoad = PreviewLoad {
        source_bufnr: 9,
        body_version: 0,
        theme: PreviewTheme::Traditional,
    };

    /// A [`DocumentUpdate`] as the name a failure quotes.
    ///
    /// A name rather than the value itself because [`DocumentUpdate`] deliberately
    /// derives no `Hash` — nothing in production keys a map on it — and the range
    /// assertion below needs a set. The `match` is `_`-FREE, so appending a variant is
    /// an `E0004` here rather than a strategy that silently stops being swept.
    fn update_name(update: DocumentUpdate) -> &'static str {
        match update {
            DocumentUpdate::FullLoad => "FullLoad",
            DocumentUpdate::InPlaceEligible => "InPlaceEligible",
        }
    }

    /// One [`document_update`] table row.
    struct UpdateCase {
        desc: &'static str,
        current: PreviewLoad,
        loaded: Option<PreviewLoad>,
        fragment_pending: bool,
        want: DocumentUpdate,
    }

    /// How many named rows the document-update table carries, as a literal.
    const NAMED_UPDATE_ROWS: usize = 8;

    /// Pins how a freshly pushed body reaches the live web view.
    ///
    /// Property 1: each named shape gets the strategy the rules give it. Property 2:
    /// the range over the sweep is EXACTLY both variants.
    ///
    /// Property 2 is BELT-AND-BRACES against `document_update` and a guard on this
    /// TABLE, exactly as core's link classification table records for its
    /// own range assertion. A `document_update` that answered
    /// [`DocumentUpdate::FullLoad`] for everything does not reach it: the range is
    /// accumulated inside the loop and row 3 fails first. What property 2 does catch,
    /// and catches alone, is a TRIMMED table — delete the three `InPlaceEligible` rows
    /// and lower [`NAMED_UPDATE_ROWS`] to match, and the length assertion and property 1
    /// both stay green while the strategy that preserves the reader's scroll offset
    /// stops being swept at all.
    ///
    /// **Rows 3 and 5 are the pair that measures the KEY.** Row 3 is a live edit of the
    /// file on screen and MUST stay in place; row 5 is a reused preview pane switching
    /// sources at the SAME body version, and MUST reload. A rule keyed on the version
    /// answers BOTH wrong — row 5 by
    /// reading a source switch as an in-place edit, row 3 by reading an edit as a
    /// source switch — and the final arm turned into a full load answers row 3 wrong.
    /// Neither row alone can see both, which is why they are a pair and not a
    /// duplicate.
    ///
    /// **Row 4 is the fragment coupling**, and it is the one this signature cannot
    /// show: a cross-file scroll is applied on a `LoadEvent::Finished` edge, and an
    /// in-place body swap fires no load event at all — so with the clause gone the
    /// scroll simply never runs and the reader lands at the top of the linked file
    /// instead of at the anchor, with no error anywhere.
    ///
    /// PREMISE, stated rather than assumed: rules 2 and 3 both answer `FullLoad`, so
    /// their ORDER against each other is unobservable and this table deliberately makes
    /// no claim about it. Rule 1 must precede both structurally — there is nothing to
    /// compare against until `loaded` is `Some` — which Rust enforces rather than this
    /// test.
    ///
    /// Falsifiers, and which row each one actually reports — the loop aborts on its
    /// FIRST failure, so "reddens" without "first" is not a usable prediction:
    /// * Change the final arm to [`DocumentUpdate::FullLoad`] — rows 3, 6 and 7 all
    ///   fail and row 3 is reported. What that costs was MEASURED in unit 17:
    ///   `window.scrollY` 2000 was preserved in 24 of 24 samples across a live edit
    ///   with the in-place swap, against 0 of 24 for a full `load_html`.
    /// * DELETE rule 3 — this is the edit that isolates row 5, and MEASURED it is the
    ///   row reported. (Row 8 fails under it too and is reached later; nothing else
    ///   moves, because every other row either answers through rule 1 or 2 or wants
    ///   `InPlaceEligible` anyway.)
    /// * Compare `body_version` instead of `source_bufnr` in rule 3 — rows 3 AND 5 both
    ///   fail, and MEASURED the report names row 3. It falsifies the PAIR without
    ///   isolating either half, so it is not evidence about row 5; the deletion above
    ///   is.
    /// * Delete the `fragment_pending` clause — row 4 reddens and nothing else does
    ///   (row 2 still answers `FullLoad` through rule 1, which is what isolates it).
    #[test]
    fn document_update_table() {
        let cases = [
            UpdateCase {
                desc: "FIRST LOAD: nothing has ever been loaded, so there is no committed \
                       <head> to swap a body under",
                current: SOURCE_A,
                loaded: None,
                fragment_pending: false,
                want: DocumentUpdate::FullLoad,
            },
            UpdateCase {
                desc: "first load WITH a fragment waiting: rule 1 already answers, so rule 2 \
                       cannot be what decides this row",
                current: SOURCE_A,
                loaded: None,
                fragment_pending: true,
                want: DocumentUpdate::FullLoad,
            },
            UpdateCase {
                desc: "SAME source, NEW version: a live edit of the file on screen — the row that \
                       preserves the reader's scroll offset",
                current: SOURCE_A_EDITED,
                loaded: Some(SOURCE_A),
                fragment_pending: false,
                want: DocumentUpdate::InPlaceEligible,
            },
            UpdateCase {
                desc: "the same edit with a CROSS-FILE fragment waiting: the scroll needs a \
                       LoadEvent::Finished edge, which only a real load produces",
                current: SOURCE_A_EDITED,
                loaded: Some(SOURCE_A),
                fragment_pending: true,
                want: DocumentUpdate::FullLoad,
            },
            UpdateCase {
                desc: "DIFFERENT source, SAME version: a reused preview pane switching files, \
                       which needs a new BASE URI",
                current: SOURCE_B_SAME_VERSION,
                loaded: Some(SOURCE_A),
                fragment_pending: false,
                want: DocumentUpdate::FullLoad,
            },
            UpdateCase {
                desc: "an identical pair: the same document re-rendered, still eligible",
                current: SOURCE_A,
                loaded: Some(SOURCE_A),
                fragment_pending: false,
                want: DocumentUpdate::InPlaceEligible,
            },
            UpdateCase {
                desc: "the `0` version on both sides: an unknown version is not a source \
                       switch",
                current: SOURCE_C_VERSION_ZERO,
                loaded: Some(SOURCE_C_VERSION_ZERO),
                fragment_pending: false,
                want: DocumentUpdate::InPlaceEligible,
            },
            UpdateCase {
                desc: "the `0` version against a DIFFERENT buffer: still a source switch, \
                       decided on the bufnr and not on the version",
                current: SOURCE_C_VERSION_ZERO,
                loaded: Some(SOURCE_A),
                fragment_pending: false,
                want: DocumentUpdate::FullLoad,
            },
        ];

        assert_eq!(
            cases.len(),
            NAMED_UPDATE_ROWS,
            "the document-update table must carry its {NAMED_UPDATE_ROWS} named rows, not {}. \
             Rows 3, 4 and 5 are the three that name one rule each, and no two of them can be \
             collapsed: 3 is the FIRST row the final arm decides (6 and 7 follow it), 4 the only \
             row the fragment clause decides, and 5 the FIRST row that separates the bufnr from \
             the version (8 follows it). The loop reports its first failure, so those two \
             \"first\"s are what the falsifier list in the doc comment predicts.",
            cases.len()
        );

        let mut seen: HashSet<&'static str> = HashSet::new();
        for case in &cases {
            let got = document_update(case.current, case.loaded, case.fragment_pending);
            assert_eq!(
                got, case.want,
                "document_update(current = {:?}, loaded = {:?}, fragment_pending = {}) must be \
                 {:?}, got {got:?} — {}. A wrong FullLoad costs the reader their scroll position \
                 on every keystroke (MEASURED: 2000 preserved in 24 of 24 samples in place, 0 of \
                 24 through load_html). A wrong InPlaceEligible is quieter and worse: the view's \
                 BASE URI still belongs to the previous file, so every relative link in the new \
                 document resolves against the old document's directory and core is handed a path \
                 that does not exist — and because every page of a theme shares one head, nothing else sees \
                 the switch.",
                case.current, case.loaded, case.fragment_pending, case.want, case.desc
            );
            seen.insert(update_name(got));
        }

        // --- Property 2: the range, a claim about this table's coverage (see the doc comment). The names
        // are literals, since a list derived from the enum the same way would be a tautology.
        let both: HashSet<&'static str> = ["FullLoad", "InPlaceEligible"].into_iter().collect();
        assert_eq!(
            seen, both,
            "document_update's range over all {NAMED_UPDATE_ROWS} rows must be exactly both \
             variants. A MISSING variant means no row left in the table exercises that strategy: \
             every surviving row pins one and they all passed, so the only way to get here is by \
             DELETING the rows that carried it and lowering NAMED_UPDATE_ROWS to match. Restore \
             them rather than shrinking this set. Losing InPlaceEligible leaves nothing measuring \
             the swap that preserves the reader's scroll offset on a live edit; losing FullLoad \
             leaves nothing measuring the first load, the source switch that re-establishes the \
             base URI, or the load edge a pending cross-file fragment scrolls on."
        );

        // The fixtures rows 3 and 5 lean on, checked here as in `needs_reload_table`, because a fixture
        // edited for that table would silently disarm this one.
        assert_ne!(
            SOURCE_A.source_bufnr, SOURCE_B_SAME_VERSION.source_bufnr,
            "precondition: the two fixtures must name DIFFERENT buffers, or row 5 is an identical \
             pair wearing a different name and the bufnr rule goes unmeasured"
        );
        assert_eq!(
            SOURCE_A.body_version, SOURCE_B_SAME_VERSION.body_version,
            "precondition: the two fixtures must share a body version, or row 5 is satisfied by a \
             version comparison too and stops separating the two keys"
        );
        assert_eq!(
            SOURCE_A.source_bufnr, SOURCE_A_EDITED.source_bufnr,
            "precondition: row 3's two loads must name the SAME buffer, or it is a source switch \
             wearing an edit's name"
        );
        assert_ne!(
            SOURCE_A.body_version, SOURCE_A_EDITED.body_version,
            "precondition: row 3's two loads must differ in their version, or it is an identical pair \
             and says nothing about a live edit"
        );
    }

    // === preview_status ===

    /// A source living under the window's working directory. Its basename shares no
    /// text with any directory segment above it, so a `filename` built from the
    /// wrong component is visible in the failure rather than passing by accident.
    const SOURCE_UNDER_CWD: &str = "/proj/notes/design.md";

    /// [`SOURCE_UNDER_CWD`] as `core.display_path` renders it.
    const DISPLAY_UNDER_CWD: &str = "notes/design.md";

    /// A source OUTSIDE the working directory, which `core.display_path` leaves
    /// absolute.
    const SOURCE_OUTSIDE_CWD: &str = "/opt/shared/handbook.md";

    /// A path with no file-name component at all.
    const SOURCE_NO_FILE_NAME: &str = "/";

    /// A [`PaneStatus`] written out field by field.
    fn status(filename: &str, display_path: &str, abs_path: &str) -> PaneStatus {
        PaneStatus {
            filename: filename.to_string(),
            display_path: display_path.to_string(),
            abs_path: abs_path.to_string(),
        }
    }

    /// One [`preview_status`] table row.
    struct StatusCase {
        desc: &'static str,
        source_path: &'static str,
        display_path: &'static str,
        expected: PaneStatus,
    }

    /// Pins a preview pane's two statusbar lines.
    ///
    /// Property: `filename` is [`PREVIEW_STATUS_PREFIX`] followed by the source's
    /// BASENAME (the whole string when it has none), `display_path` is passed
    /// through verbatim, and `abs_path` is the source path verbatim — except for an
    /// empty source, which is a bare `"Preview"` with both paths empty.
    ///
    /// PREMISE, measured below rather than assumed: `std::path::Path::file_name`
    /// answers `None` for `"/"`. The fallback branch exists for exactly that answer,
    /// so a test that assumed it without measuring would be pinning a branch it had
    /// not shown was reachable.
    ///
    /// The expected filenames are written as LITERALS while
    /// [`PREVIEW_STATUS_PREFIX`] is pinned separately, so editing the constant alone
    /// reddens this test instead of moving the expectation with it. The prefix is a
    /// contract with `runtime/nvim/init.lua`, which names the preview scratch buffer
    /// the same way, and with the cage smoke that reads it back through OCR.
    ///
    /// Row 1's filename is the basename: the whole `source_path` is what the second
    /// line already says, so the statusbar would show the path twice and the
    /// filename line, clipped to its own pane, the least useful end of it.
    #[test]
    fn preview_status_table() {
        assert_eq!(
            PREVIEW_STATUS_PREFIX, "Preview: ",
            "the statusbar prefix is a contract: `runtime/nvim/init.lua` names the preview scratch \
             buffer \"Preview: <cwd-relative path>\", so the buffer picker and this statusbar must \
             read the same way, and the cage smoke recognises the pane by OCR-ing this exact text. \
             The trailing SPACE is part of it — without it the filename reads \"Preview:design.md\"."
        );

        // The premise the no-file-name row rests on, measured against the real std.
        assert!(
            Path::new(SOURCE_NO_FILE_NAME).file_name().is_none(),
            "precondition: `Path::new({SOURCE_NO_FILE_NAME:?}).file_name()` must be None, or the \
             fallback row below never reaches the branch it exists to pin and would pass whatever \
             that branch did."
        );
        assert_eq!(
            Path::new(SOURCE_UNDER_CWD)
                .file_name()
                .and_then(|n| n.to_str()),
            Some("design.md"),
            "precondition: the basename of {SOURCE_UNDER_CWD:?} must be \"design.md\", or the \
             expectations below are describing a different string than the seam can produce."
        );

        let cases = [
            StatusCase {
                desc: "a source UNDER the cwd: the basename above, the relative path beneath",
                source_path: SOURCE_UNDER_CWD,
                display_path: DISPLAY_UNDER_CWD,
                expected: status("Preview: design.md", DISPLAY_UNDER_CWD, SOURCE_UNDER_CWD),
            },
            StatusCase {
                desc: "a source OUTSIDE the cwd: the display path stays absolute, verbatim",
                source_path: SOURCE_OUTSIDE_CWD,
                display_path: SOURCE_OUTSIDE_CWD,
                expected: status(
                    "Preview: handbook.md",
                    SOURCE_OUTSIDE_CWD,
                    SOURCE_OUTSIDE_CWD,
                ),
            },
            StatusCase {
                desc: "an EMPTY display path: the second line is blank, the first still names the \
                       file",
                source_path: SOURCE_UNDER_CWD,
                display_path: "",
                expected: status("Preview: design.md", "", SOURCE_UNDER_CWD),
            },
            StatusCase {
                // The display path is deliberately non-empty, so this measures "an empty source forces both
                // paths empty" rather than "an empty input gave an empty output".
                desc: "an EMPTY source: a bare \"Preview\", with BOTH paths forced empty",
                source_path: "",
                display_path: DISPLAY_UNDER_CWD,
                expected: status("Preview", "", ""),
            },
            StatusCase {
                desc: "a source with NO file-name component: the whole string is the name",
                source_path: SOURCE_NO_FILE_NAME,
                display_path: SOURCE_NO_FILE_NAME,
                expected: status("Preview: /", SOURCE_NO_FILE_NAME, SOURCE_NO_FILE_NAME),
            },
        ];

        for case in &cases {
            let got = preview_status(case.source_path, case.display_path);
            assert_eq!(
                got, case.expected,
                "preview_status({:?}, {:?}) must be {:?}, got {got:?} — {}. `WolfCore::pane_status` \
                 answers \"[No Name]\" for a preview window (preview windows are omitted from \
                 win_buffers entirely), so these three strings are the ONLY thing a preview pane's \
                 statusbar has to draw with.",
                case.source_path, case.display_path, case.expected, case.desc
            );
        }

        // --- The discriminating negatives: the two near-misses that matter, stated against the value
        // the seam returns, in case the expectations above are ever loosened.
        let under_cwd = preview_status(SOURCE_UNDER_CWD, DISPLAY_UNDER_CWD);
        assert_ne!(
            under_cwd.filename, "design.md",
            "the filename must carry the {PREVIEW_STATUS_PREFIX:?} prefix. Without it a preview \
             pane's statusbar is indistinguishable from the SOURCE pane's beside it, which is the \
             one thing a two-pane preview layout needs its statusbars to tell apart."
        );
        assert_ne!(
            under_cwd.filename,
            format!("{PREVIEW_STATUS_PREFIX}{SOURCE_UNDER_CWD}"),
            "the filename must carry the BASENAME, not the whole path. The second line already \
             shows the path, and this line is clipped to its own pane rather than ellipsised — so \
             a full path here shows the least identifying end of it and repeats what is directly \
             beneath."
        );

        let empty = preview_status("", DISPLAY_UNDER_CWD);
        assert!(
            !empty.filename.starts_with(PREVIEW_STATUS_PREFIX),
            "an empty source must give a BARE \"Preview\" ({:?} was returned). The prefix ends in \
             a colon and a space, which announces a name that is about to follow; with nothing \
             after it the statusbar reads as a truncated string rather than as a pane with no \
             source yet.",
            empty.filename
        );
        assert!(
            !empty.filename.ends_with(' '),
            "an empty source's filename ({:?}) ends in a space, so it is the prefix with the name \
             removed rather than the bare word the rule asks for.",
            empty.filename
        );
    }

    /// `abs_path` is the source path VERBATIM, never the display path.
    ///
    /// Property: whatever relativization `core.display_path` performed for the
    /// second line, `abs_path` carries the raw path through untouched.
    ///
    /// [`preview_status_table`] overlaps this: two of its five rows hand in a source
    /// and a display path that differ, so it would also redden. This states the rule
    /// on its own, with a source whose two forms are chosen to DISAGREE, so the
    /// failure names the PERSISTENCE consequence instead of pointing at a table row
    /// — and it adds the two assertions a whole-value equality cannot express, that
    /// the field is not the display path and that it is absolute.
    ///
    /// [`crate::pane_view`] persists this field as a pane-layout leaf path, so a
    /// relativized value is a path relative to a working directory the saved state
    /// has no record of: the next launch reopens it against whatever cwd it happens to
    /// have, or fails to reopen it at all.
    #[test]
    fn preview_status_carries_the_raw_path_for_persistence() {
        assert_ne!(
            SOURCE_UNDER_CWD, DISPLAY_UNDER_CWD,
            "precondition: the raw path and the display path must DIFFER, or this test cannot tell \
             which of the two `abs_path` was built from"
        );

        let got = preview_status(SOURCE_UNDER_CWD, DISPLAY_UNDER_CWD);

        assert_eq!(
            got.abs_path, SOURCE_UNDER_CWD,
            "abs_path must be the source path verbatim, the path core's capture \
             (`wolf_core::saved_tab`) saves for a preview leaf, and the saved state records no \
             working directory to resolve a relative one against — so a display path here is \
             silently unopenable on the next launch."
        );
        assert_ne!(
            got.abs_path, got.display_path,
            "abs_path came back equal to display_path ({:?}) for a source whose two forms differ. \
             The display path is the RELATIVIZED one; persisting it loses the only absolute \
             reference the pane had.",
            got.display_path
        );
        assert!(
            got.abs_path.starts_with('/'),
            "abs_path ({:?}) is not absolute. Whatever else changed, the field's whole purpose is \
             to be the one string a later launch can reopen without knowing where the window was \
             rooted.",
            got.abs_path
        );
        assert_eq!(
            got.display_path, DISPLAY_UNDER_CWD,
            "display_path must be passed through verbatim. This seam performs no path arithmetic \
             of its own — `core.display_path` already decided between cwd-relative, ~-prefixed and \
             absolute — so rewriting it here would give the preview pane a different second line \
             from every editor pane beside it."
        );
    }
}
