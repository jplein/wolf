//! Which page a pane hosts in its web view, of which Markdown buffer and kind, and what a page of
//! each kind lets through.
//!
//! A page is a preview's, for a window of `Snapshot::previews`, or that of an edit pane that edits
//! in place, for a window of `Snapshot::in_place` (`specs/pane-model.md#edit-in-place`).
//! [`crate::pane_view`] hosts both through the one hosting, keyed by window: a behaviour that
//! differs by kind is a [`PageKind`] answer, never a second hosting.
//!
//! Data in, data out, so it runs in the fast unit suite.

use std::path::PathBuf;

use wolf_core::{InPlaceInfo, PreviewInfo};

/// The kind of page a pane hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKind {
    /// A preview pane's page, over its scratch buffer's grid.
    Preview,
    /// The page of an edit pane that edits in place, over its own buffer's grid.
    EditInPlace,
}

impl PageKind {
    /// Whether a press, a drag or a wheel on the pane's drawing area, which the page leaves
    /// uncovered along the statusbar strip alone, reaches Neovim. A preview's does, as over any
    /// grid. An edit-in-place pane's does not, since its page owns scrolling and takes its clicks,
    /// which reach Neovim through core's `InputEvent::PageMouse` alone
    /// (`specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll`,
    /// `specs/edit-in-place.md#clicks`).
    #[must_use]
    pub fn forwards_pointer(self) -> bool {
        self == Self::Preview
    }

    /// Whether a clicked local file previews in the page's pane. An edit-in-place page refuses it
    /// instead, since `preview_file` would turn its pane into a preview pane and drop its mode
    /// (`specs/preview-trust.md#4-following-a-clicked-link`).
    #[must_use]
    pub fn previews_linked_files(self) -> bool {
        matches!(self, Self::Preview)
    }

    /// Whether a clicked link is followed, `alt` whether Alt was held. A preview's page follows
    /// every one; an edit-in-place page follows none clicked with Alt, whose press goes to core
    /// and puts the cursor inside the link (`specs/edit-in-place.md#clicks`).
    #[must_use]
    pub fn follows_link(self, alt: bool) -> bool {
        self == Self::Preview || !alt
    }
}

/// The page one pane hosts: its kind and the Markdown buffer it renders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedPage {
    /// The page's kind.
    pub kind: PageKind,
    /// The Markdown buffer's number, which keys its pushed body.
    pub source_bufnr: i64,
    /// The buffer's file's absolute path.
    pub source_path: PathBuf,
    /// Whether the buffer is in full-width mode, which lifts the page's column cap.
    pub full_width: bool,
}

/// The page a window hosts: a preview page of `preview`, its entry in `Snapshot::previews`, when
/// there is one, else an edit-in-place page of `in_place`, its entry in `Snapshot::in_place`, else
/// none. Core reports no window in both.
#[must_use]
pub fn hosted_page(
    preview: Option<&PreviewInfo>,
    in_place: Option<&InPlaceInfo>,
) -> Option<HostedPage> {
    if let Some(info) = preview {
        return Some(HostedPage {
            kind: PageKind::Preview,
            source_bufnr: info.source_bufnr,
            source_path: info.source_path.clone(),
            full_width: info.source_full_width,
        });
    }
    in_place.map(|entry| HostedPage {
        kind: PageKind::EditInPlace,
        source_bufnr: entry.source_bufnr,
        source_path: entry.source_path.clone(),
        full_width: entry.source_full_width,
    })
}
