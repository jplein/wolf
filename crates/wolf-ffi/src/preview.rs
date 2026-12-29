//! The methods of [`FfiPreview`], one open preview pane, of [`FfiInPlace`], the page of one
//! window of an edit pane that edits in place, of [`FfiPushedBody`], one body core pushed, of
//! [`FfiInPlaceFrame`], one such window's frame, and of [`FfiPreviewAsset`] and
//! [`FfiPreviewLink`], what core answers a preview's scheme handler and a clicked link.

use crate::discriminants::preview_link_kind;
use crate::{
    guarded, FfiInPlace, FfiInPlaceFrame, FfiPreview, FfiPreviewAsset, FfiPreviewLink,
    FfiPushedBody,
};
use wolf_core::markdown::patch::patch;
use wolf_core::markdown::{preview_page, PreviewTheme};
use wolf_core::preview::asset::PreviewAsset;
use wolf_core::preview::link::{base_uri_for, PreviewLink};
use wolf_core::{InPlaceInfo, MarkdownCursor, PreviewBody, PreviewInfo};

impl FfiPreview {
    /// The preview WINDOW handle (the pane the front-end overlays a web view on).
    #[must_use]
    pub fn win(&self) -> i64 {
        guarded(None, 0, || self.win)
    }

    /// The SOURCE Markdown buffer's number (passed back to
    /// [`WolfCoreHandle::pushed_body`](crate::WolfCoreHandle::pushed_body)).
    #[must_use]
    pub fn source_bufnr(&self) -> i64 {
        guarded(None, 0, || self.source_bufnr)
    }

    /// The source file's BASENAME (e.g. `"alpha.md"`), for the `Preview: <name>`
    /// pane statusbar.
    #[must_use]
    pub fn source_name(&self) -> String {
        guarded(None, String::new(), || self.source_name.clone())
    }

    /// The source file's absolute path.
    #[must_use]
    pub fn source_path(&self) -> String {
        guarded(None, String::new(), || self.source_path.clone())
    }

    /// The source file's cwd/home-relative DISPLAY path (e.g.
    /// `"crates/wolf-macos/README.md"`), for the preview pane's secondary
    /// statusbar line. Computed in
    /// [`WolfCoreHandle::previews`](crate::WolfCoreHandle::previews) via
    /// [`WolfCore::display_path`](wolf_core::WolfCore::display_path); empty for a
    /// pathless source.
    #[must_use]
    pub fn source_display_path(&self) -> String {
        guarded(None, String::new(), || self.source_display_path.clone())
    }

    /// The source buffer's current `changedtick` (`0` until the first
    /// `wolf_markdown_dirty`).
    #[must_use]
    pub fn source_tick(&self) -> u64 {
        guarded(None, 0, || self.source_tick)
    }

    /// The [`version`](wolf_core::PreviewBody::version) of the body core last pushed for the
    /// source, `0` until one is pushed. The front-end reloads the web view when it changes.
    #[must_use]
    pub fn body_version(&self) -> u64 {
        guarded(None, 0, || self.body_version)
    }

    /// The base URI the preview's page loads against,
    /// [`base_uri_for`] of the source path, or `""` when it has none.
    #[must_use]
    pub fn base_uri(&self) -> String {
        guarded(None, String::new(), || self.base_uri.clone())
    }

    /// Whether the SOURCE Markdown buffer is in FULL-WIDTH mode
    /// ([`PreviewInfo::source_full_width`]). The front-end lets this preview's content
    /// fill the inset pane when `true`, or caps it at the width of
    /// `PaneContainerView.maxGridCols` grid columns and centres it inside the page when
    /// `false`.
    #[must_use]
    pub fn source_full_width(&self) -> bool {
        guarded(None, false, || self.source_full_width)
    }

    /// The LINE of the editor cursor the preview follows — 1-based, matching the `wl-{L}-{C}`
    /// position markers `wolf_core::markdown` emits into the preview HTML. `0` while no editor
    /// pane shows the source, and until its first `wolf_markdown_cursor`, which the front-end
    /// reads as "cursor unknown" and does NOT scroll for
    /// ([`Snapshot::followed_cursor`](wolf_core::Snapshot::followed_cursor)).
    #[must_use]
    pub fn source_cursor_line(&self) -> u32 {
        guarded(None, 0, || self.source_cursor_line)
    }

    /// The COLUMN of the editor cursor the preview follows — a 0-based CHARACTER column (NOT a
    /// byte column), matching the marker scheme's `C`. The front-end rounds it DOWN to a
    /// multiple of `wolf_core::markdown::MARKER_COLUMN_STRIDE` to build the anchor
    /// id. `0` whenever [`source_cursor_line`](Self::source_cursor_line) is.
    #[must_use]
    pub fn source_cursor_col(&self) -> u32 {
        guarded(None, 0, || self.source_cursor_col)
    }

    /// Whether the pane's current history entry recorded a scroll for this preview
    /// ([`WolfCore::history_preview_scroll`](wolf_core::WolfCore::history_preview_scroll)),
    /// which the front-end restores when its pane arrives at the preview.
    #[must_use]
    pub fn has_history_scroll(&self) -> bool {
        guarded(None, false, || self.history_scroll.is_some())
    }

    /// That recorded scroll, the fraction of the page above the viewport, or `0.0` when
    /// [`has_history_scroll`](Self::has_history_scroll) is `false`.
    #[must_use]
    pub fn history_scroll(&self) -> f64 {
        guarded(None, 0.0, || self.history_scroll.unwrap_or(0.0))
    }

    /// Projects one [`PreviewInfo`] (keyed by the preview window `win`) plus its
    /// joined `source_tick` and `body_version`, the `cursor` it follows, and its cwd/home-relative
    /// `source_display_path` (computed by the caller via
    /// [`WolfCore::display_path`](wolf_core::WolfCore::display_path)) into the
    /// bridge-friendly flat row, with no history scroll, which the caller fills. The basename is
    /// derived from `source_path`'s final component (empty for a pathless source).
    pub(crate) fn from_preview(
        win: i64,
        info: &PreviewInfo,
        source_tick: u64,
        body_version: u64,
        source_display_path: String,
        cursor: MarkdownCursor,
    ) -> Self {
        let source_name = info
            .source_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let source_path = info.source_path.to_string_lossy().into_owned();
        let base_uri = base_uri_for(&source_path).unwrap_or_default();
        Self {
            win,
            source_bufnr: info.source_bufnr,
            source_path,
            source_name,
            source_display_path,
            source_tick,
            body_version,
            base_uri,
            source_full_width: info.source_full_width,
            source_cursor_line: cursor.line,
            source_cursor_col: cursor.col,
            history_scroll: None,
        }
    }
}

impl FfiInPlace {
    /// The WINDOW handle of the edit pane whose page this is (the pane the front-end overlays a
    /// web view on).
    #[must_use]
    pub fn win(&self) -> i64 {
        guarded(None, 0, || self.win)
    }

    /// The Markdown buffer's number (passed back to
    /// [`WolfCoreHandle::pushed_body`](crate::WolfCoreHandle::pushed_body)).
    #[must_use]
    pub fn source_bufnr(&self) -> i64 {
        guarded(None, 0, || self.source_bufnr)
    }

    /// The buffer's file's absolute path.
    #[must_use]
    pub fn source_path(&self) -> String {
        guarded(None, String::new(), || self.source_path.clone())
    }

    /// The [`version`](wolf_core::PreviewBody::version) of the body core last pushed for the
    /// buffer, `0` until one is pushed. A front-end reloads the page of a window with no frame
    /// when it changes; a framed window's page takes the body its frame names
    /// ([`FfiInPlaceFrame::body_version`]).
    #[must_use]
    pub fn body_version(&self) -> u64 {
        guarded(None, 0, || self.body_version)
    }

    /// The base URI the page loads against, [`base_uri_for`] of the buffer's path, or `""` when
    /// it has none.
    #[must_use]
    pub fn base_uri(&self) -> String {
        guarded(None, String::new(), || self.base_uri.clone())
    }

    /// Whether the buffer is in FULL-WIDTH mode ([`InPlaceInfo::source_full_width`]), which the
    /// front-end reads as it reads [`FfiPreview::source_full_width`].
    #[must_use]
    pub fn source_full_width(&self) -> bool {
        guarded(None, false, || self.source_full_width)
    }

    /// The LINE of the window's own cursor ([`InPlaceInfo::cursor`]) — 1-based, matching the
    /// `wl-{L}-{C}` position markers. `0` until the window reports one, which the front-end reads
    /// as "cursor unknown" and does NOT scroll for.
    #[must_use]
    pub fn cursor_line(&self) -> u32 {
        guarded(None, 0, || self.cursor_line)
    }

    /// The COLUMN of the window's own cursor — a 0-based CHARACTER column (NOT a byte column),
    /// matching the marker scheme's `C`. `0` whenever [`cursor_line`](Self::cursor_line) is.
    #[must_use]
    pub fn cursor_col(&self) -> u32 {
        guarded(None, 0, || self.cursor_col)
    }

    /// Projects one [`InPlaceInfo`] (keyed by the window `win`) plus its joined `body_version`
    /// into the bridge-friendly flat row.
    pub(crate) fn from_in_place(win: i64, info: &InPlaceInfo, body_version: u64) -> Self {
        let source_path = info.source_path.to_string_lossy().into_owned();
        let base_uri = base_uri_for(&source_path).unwrap_or_default();
        Self {
            win,
            source_bufnr: info.source_bufnr,
            source_path,
            body_version,
            base_uri,
            source_full_width: info.source_full_width,
            cursor_line: info.cursor.line,
            cursor_col: info.cursor.col,
        }
    }
}

impl FfiPushedBody {
    /// The body's HTML, which a front-end swaps into a loaded page; `""` for none.
    #[must_use]
    pub fn html(&self) -> String {
        guarded(None, String::new(), || {
            self.body
                .as_ref()
                .map_or_else(String::new, |body| body.body.to_string())
        })
    }

    /// The whole page around the body in the theme named `theme`, with `root_style` on its
    /// `<html>` tag, for a full load, as [`preview_page`] composes it; `""` for none. A name no
    /// theme has reads as Traditional ([`PreviewTheme::from_name`]).
    #[must_use]
    pub fn page(&self, theme: String, root_style: String) -> String {
        guarded(None, String::new(), || {
            let theme = PreviewTheme::from_name(&theme);
            self.body.as_ref().map_or_else(String::new, |body| {
                preview_page(theme, &body.body, &root_style)
            })
        })
    }

    /// The patch from `older`'s body to this one, as [`patch`] answers it, which a front-end
    /// that kept `older` for the body its page holds hands the page; `""` for none, as when
    /// either holds no body.
    #[must_use]
    pub fn patch(&self, older: &FfiPushedBody) -> String {
        guarded(None, String::new(), || {
            patch_between(older.body.as_ref(), self.body.as_ref())
        })
    }
}

/// [`patch`] from `older` to `newer`, `""` when either is missing or core answers none.
fn patch_between(older: Option<&PreviewBody>, newer: Option<&PreviewBody>) -> String {
    match (older, newer) {
        (Some(older), Some(newer)) => patch(older, newer).unwrap_or_default(),
        _ => String::new(),
    }
}

impl FfiInPlaceFrame {
    /// The [`PreviewBody::version`](wolf_core::PreviewBody::version) of the body the frame names,
    /// which a front-end swaps into the page it presents the frame on; `0` for no frame.
    #[must_use]
    pub fn body_version(&self) -> u64 {
        guarded(None, 0, || {
            self.body.as_ref().map_or(0, |body| body.version)
        })
    }

    /// The frame's presentation, the JSON `ACTIVE_RANGE_SCRIPT`'s `present()` takes, as
    /// [`wolf_core::markdown::presentation::build`] answers it; `""` while the window has no
    /// frame, no grid or no published grid frame.
    #[must_use]
    pub fn presentation(&self) -> String {
        guarded(None, String::new(), || self.presentation.clone())
    }

    /// The string the page logic's `paint()` takes for the frame's page, as
    /// [`wolf_core::markdown::projection::search_paint`] answers it; `""` while core answers none,
    /// as while the window has no frame or its matches wait for the body at their tick.
    #[must_use]
    pub fn paint(&self) -> String {
        guarded(None, String::new(), || self.paint.clone())
    }

    /// The question core answers the frame's page about its raw-markup blocks, as
    /// [`wolf_core::markdown::raw_text::question`] answers it, for the page's `read(q, v)`; `""`
    /// for none.
    #[must_use]
    pub fn question(&self) -> String {
        guarded(None, String::new(), || self.question.clone())
    }

    /// The HTML of the body the frame names; `""` for none.
    #[must_use]
    pub fn html(&self) -> String {
        guarded(None, String::new(), || {
            self.body
                .as_ref()
                .map_or_else(String::new, |body| body.body.to_string())
        })
    }

    /// The body the frame names, which a front-end keeps for the page it swaps it into, to ask
    /// a later frame's [`patch`](Self::patch) from; empty for no frame.
    #[must_use]
    pub fn body(&self) -> FfiPushedBody {
        guarded(None, FfiPushedBody::default(), || FfiPushedBody {
            body: self.body.clone(),
        })
    }

    /// The patch from `older`'s body to the one the frame names, as [`FfiPushedBody::patch`]
    /// answers it; `""` for none.
    #[must_use]
    pub fn patch(&self, older: &FfiPushedBody) -> String {
        guarded(None, String::new(), || {
            patch_between(older.body.as_ref(), self.body.as_ref())
        })
    }
}

impl FfiPreviewAsset {
    /// Whether core served the image.
    #[must_use]
    pub fn found(&self) -> bool {
        guarded(None, false, || self.found)
    }

    /// The image's MIME type, `""` when not found.
    #[must_use]
    pub fn mime(&self) -> String {
        guarded(None, String::new(), || self.mime.clone())
    }

    /// The image's bytes, empty when not found.
    #[must_use]
    pub fn bytes(&self) -> Vec<u8> {
        guarded(None, Vec::new(), || self.bytes.clone())
    }

    /// Projects core's answer, `None` as not found.
    pub(crate) fn from_asset(asset: Option<PreviewAsset>) -> Self {
        asset.map_or_else(Self::default, |asset| Self {
            found: true,
            mime: asset.mime.to_owned(),
            bytes: asset.bytes,
        })
    }
}

impl FfiPreviewLink {
    /// The `preview_link_kind` discriminant of the classification.
    #[must_use]
    pub fn kind(&self) -> u8 {
        guarded(None, preview_link_kind::REFUSE, || self.kind)
    }

    /// The URI to hand the launcher, for `OPEN_EXTERNALLY`; `""` otherwise.
    #[must_use]
    pub fn uri(&self) -> String {
        guarded(None, String::new(), || self.uri.clone())
    }

    /// The decoded fragment, `""` when [`has_fragment`](Self::has_fragment) is false.
    #[must_use]
    pub fn fragment(&self) -> String {
        guarded(None, String::new(), || {
            self.fragment.clone().unwrap_or_default()
        })
    }

    /// Whether the link carried a fragment: always for `SCROLL_TO_FRAGMENT`, and for a
    /// `PREVIEW_FILE` that names one.
    #[must_use]
    pub fn has_fragment(&self) -> bool {
        guarded(None, false, || self.fragment.is_some())
    }

    /// The decoded path to preview, for `PREVIEW_FILE`; `""` otherwise.
    #[must_use]
    pub fn path(&self) -> String {
        guarded(None, String::new(), || self.path.clone())
    }

    /// Why the link is not followed, a mid-sentence clause, for `REFUSE`; `""` otherwise.
    #[must_use]
    pub fn reason(&self) -> String {
        guarded(None, String::new(), || self.reason.clone())
    }

    /// Projects core's classification.
    pub(crate) fn from_link(link: PreviewLink) -> Self {
        let mut out = Self {
            kind: preview_link_kind::REFUSE,
            uri: String::new(),
            fragment: None,
            path: String::new(),
            reason: String::new(),
        };
        match link {
            PreviewLink::OpenExternally { uri } => {
                out.kind = preview_link_kind::OPEN_EXTERNALLY;
                out.uri = uri;
            }
            PreviewLink::ScrollToFragment { fragment } => {
                out.kind = preview_link_kind::SCROLL_TO_FRAGMENT;
                out.fragment = Some(fragment);
            }
            PreviewLink::PreviewFile { path, fragment } => {
                out.kind = preview_link_kind::PREVIEW_FILE;
                out.path = path;
                out.fragment = fragment;
            }
            PreviewLink::Refuse(reason) => {
                out.kind = preview_link_kind::REFUSE;
                out.reason = reason.to_owned();
            }
        }
        out
    }

    /// A refusal with no reason, what a panicking classification answers.
    pub(crate) fn refused() -> Self {
        Self::from_link(PreviewLink::Refuse(""))
    }
}
