//! The guard under which core serves a preview's images through [`PREVIEW_SCHEME`]
//! (`specs/preview-trust.md#5-the-image-url-scheme`).
//!
//! A preview page's base is [`super::link::base_uri_for`] of its source, so a relative
//! `![](img.png)` resolves to a `wolf-preview:` URI naming the image's absolute path. Each
//! front-end's scheme handler hands that URI to [`crate::WolfCore::preview_asset`], which takes
//! the request path from it ([`asset_path_for`]), makes it relative to the preview's root
//! ([`asset_root`]), resolves it under the guard ([`resolve_asset`]) and serves it only when it
//! is an image ([`asset_mime`]) of at most [`PREVIEW_ASSET_MAX_BYTES`].

use std::path::{Component, Path, PathBuf};

use super::link::{percent_decode, scheme_of};
use super::PREVIEW_SCHEME;

/// The largest image core serves to a preview, in bytes: a larger file is answered as not found.
pub const PREVIEW_ASSET_MAX_BYTES: u64 = 32 * 1024 * 1024;

/// An image served to a preview's scheme handler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewAsset {
    /// The image's MIME type, from [`asset_mime`].
    pub mime: &'static str,
    /// The file's bytes.
    pub bytes: Vec<u8>,
}

/// The absolute, percent-decoded path a [`PREVIEW_SCHEME`] URI names, without its query and
/// fragment, or `None` for any other scheme and for a URI whose authority is not empty.
///
/// `wolf-preview:///a/b%20c.png?v=1#top` names `/a/b c.png`. A `?` or `#` in a file name reaches
/// here percent-encoded, so cutting at the first of either loses no path byte.
#[must_use]
pub fn asset_path_for(uri: &str) -> Option<PathBuf> {
    let scheme = scheme_of(uri)?;
    if !scheme.eq_ignore_ascii_case(PREVIEW_SCHEME) {
        return None;
    }
    let path = uri[scheme.len() + 1..].strip_prefix("//")?;
    if !path.starts_with('/') {
        return None;
    }
    let end = path.find(['?', '#']).unwrap_or(path.len());
    Some(PathBuf::from(percent_decode(&path[..end])))
}

/// The directory a preview of `source` is served images from, in `source`'s own spelling.
///
/// It is the nearest ancestor of `source`'s directory whose canonical path is the canonical
/// `tab_cwd`, so a document anywhere in the tab's project reaches the project's images; else
/// `source`'s own directory. `None` for a `source` that is not absolute, which then has no root
/// and is served nothing. The spelling is `source`'s because the request path, taken from the
/// page's base, is spelt the same way.
#[must_use]
pub fn asset_root(source: &Path, tab_cwd: Option<&Path>) -> Option<PathBuf> {
    if !source.is_absolute() {
        return None;
    }
    let dir = source.parent()?;
    let cwd = tab_cwd.and_then(|cwd| std::fs::canonicalize(cwd).ok());
    if let Some(cwd) = cwd {
        let project = dir
            .ancestors()
            .find(|ancestor| std::fs::canonicalize(ancestor).is_ok_and(|c| c == cwd));
        if let Some(project) = project {
            return Some(project.to_path_buf());
        }
    }
    Some(dir.to_path_buf())
}

/// The MIME type core serves `path` as, from its extension, compared case-insensitively, or
/// `None` for a file that is no image type core serves.
#[must_use]
pub fn asset_mime(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "svg" => Some("image/svg+xml"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}

/// The canonical path of the regular file `request` names under `root`, or `None` when the guard
/// refuses it.
///
/// `request` is relative to `root`. Refused: an absolute `request`, any `..` component, even one
/// that lands inside the root, a target whose canonical path leaves the canonical root, as
/// through a symlink, and anything but a regular file.
#[must_use]
pub fn resolve_asset(root: &Path, request: &Path) -> Option<PathBuf> {
    if request.is_absolute() {
        return None;
    }
    if request.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let root = std::fs::canonicalize(root).ok()?;
    let target = std::fs::canonicalize(root.join(request)).ok()?;
    if !target.starts_with(&root) {
        return None;
    }
    target.is_file().then_some(target)
}
