//! Tests of the guard under which core serves a preview's images through the `wolf-preview` URL
//! scheme: which request paths it takes from a URI, the root it serves from, which requests it
//! refuses, and which file types it serves (specs/preview-trust.md).
//!
//! Headless: no Neovim. The files live in `tempfile` directories, and each refused request names a
//! file that exists, so a refusal is the guard's and never a missing file's.
//!
//! | ID | Test |
//! | --- | --- |
//! | G1 | [`a_parent_component_is_refused_even_inside_the_root`] |
//! | G2 | [`an_absolute_request_is_refused_even_inside_the_root`] |
//! | G3 | [`a_symlink_out_of_the_root_is_refused`] |
//! | G4 | [`an_image_inside_the_root_resolves`] |
//! | G5 | [`asset_paths_come_from_the_preview_scheme_alone`] |
//! | G6 | [`the_root_is_the_working_directory_holding_the_source`] |
//! | G7 | [`only_image_types_are_served`] |

use std::fs;
use std::path::{Path, PathBuf};

use wolf_core::preview::asset::{asset_mime, asset_path_for, asset_root, resolve_asset};

/// A project root holding `img.png`, `sub/deep.png`, `alias.png` (a symlink to `img.png`) and
/// `link.png` (a symlink to `secret.png` in a directory beside the root).
struct Project {
    /// Holds the root and the directory beside it.
    _dir: tempfile::TempDir,
    /// The root, as `tempfile` spells it.
    root: PathBuf,
}

/// Builds the [`Project`].
fn project() -> Project {
    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let root = dir.path().join("root");
    let outside = dir.path().join("outside");
    fs::create_dir_all(root.join("sub")).expect("failed to create root/sub");
    fs::create_dir_all(&outside).expect("failed to create outside");
    fs::write(root.join("img.png"), b"inside").expect("failed to write img.png");
    fs::write(root.join("sub/deep.png"), b"deep").expect("failed to write sub/deep.png");
    fs::write(outside.join("secret.png"), b"secret").expect("failed to write secret.png");
    std::os::unix::fs::symlink(root.join("img.png"), root.join("alias.png"))
        .expect("failed to link alias.png");
    std::os::unix::fs::symlink(outside.join("secret.png"), root.join("link.png"))
        .expect("failed to link link.png");
    Project { _dir: dir, root }
}

/// `path` canonicalized. Panics when it does not resolve.
fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|e| panic!("premise: {} resolves: {e}", path.display()))
}

/// G1.
#[test]
fn a_parent_component_is_refused_even_inside_the_root() {
    let p = project();
    assert!(
        p.root.join("sub/../img.png").is_file(),
        "premise: sub/../img.png names a file inside the root"
    );
    let got = resolve_asset(&p.root, Path::new("sub/../img.png"));
    assert_eq!(
        got, None,
        "a request with a `..` component must be refused even where it lands inside the root, \
         but resolve_asset answered {got:?}"
    );
}

/// G2.
#[test]
fn an_absolute_request_is_refused_even_inside_the_root() {
    let p = project();
    let request = canonical(&p.root).join("img.png");
    let got = resolve_asset(&p.root, &request);
    assert_eq!(
        got,
        None,
        "an absolute request must be refused even where it names a file inside the root, here {}, \
         but resolve_asset answered {got:?}",
        request.display()
    );
}

/// G3.
#[test]
fn a_symlink_out_of_the_root_is_refused() {
    let p = project();
    let got = resolve_asset(&p.root, Path::new("link.png"));
    assert_eq!(
        got, None,
        "link.png, a symlink in the root to a file outside it, must be refused, but resolve_asset \
         answered {got:?}"
    );
    let alias = resolve_asset(&p.root, Path::new("alias.png"));
    assert_eq!(
        alias,
        Some(canonical(&p.root.join("img.png"))),
        "alias.png, a symlink that stays inside the root, must resolve to img.png; None means \
         every symlink is refused, not those that leave the root"
    );
}

/// G4.
#[test]
fn an_image_inside_the_root_resolves() {
    let p = project();
    for request in ["img.png", "sub/deep.png"] {
        let got = resolve_asset(&p.root, Path::new(request));
        assert_eq!(
            got,
            Some(canonical(&p.root.join(request))),
            "{request}, a file inside the root, must resolve to its canonical path, but \
             resolve_asset answered {got:?}"
        );
    }
    let got = resolve_asset(&p.root, Path::new("sub"));
    assert_eq!(
        got, None,
        "sub, a directory, must not resolve: only a regular file is served"
    );
}

/// G5.
#[test]
fn asset_paths_come_from_the_preview_scheme_alone() {
    let served = [
        ("wolf-preview:///a/b%20c.png", "/a/b c.png"),
        ("wolf-preview:///a/x.png?v=1#top", "/a/x.png"),
    ];
    for (uri, path) in served {
        let got = asset_path_for(uri);
        assert_eq!(
            got,
            Some(PathBuf::from(path)),
            "{uri} must name {path}, decoded, with no query or fragment, but asset_path_for \
             answered {got:?}"
        );
    }
    for uri in [
        "file:///a/x.png",
        "wolf-preview://h/a/x.png",
        "https://h/a/x.png",
    ] {
        let got = asset_path_for(uri);
        assert_eq!(
            got, None,
            "{uri} must name no asset: only a wolf-preview URI with an empty authority does, but \
             asset_path_for answered {got:?}"
        );
    }
}

/// G6.
#[test]
fn the_root_is_the_working_directory_holding_the_source() {
    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let proj = dir.path().join("proj");
    let other = dir.path().join("other");
    fs::create_dir_all(proj.join("docs")).expect("failed to create proj/docs");
    fs::create_dir_all(&other).expect("failed to create other");
    let inside = proj.join("docs/a.md");
    let outside = other.join("b.md");
    fs::write(&inside, "# A\n").expect("failed to write a.md");
    fs::write(&outside, "# B\n").expect("failed to write b.md");
    let cwd = canonical(&proj);

    let got = asset_root(&inside, Some(&cwd));
    assert_eq!(
        got,
        Some(proj.clone()),
        "a source below the working directory {} must be served from that directory, spelt as \
         the source spells it, but asset_root answered {got:?}; the source's own directory means \
         no ancestor was tried",
        cwd.display()
    );
    let got = asset_root(&outside, Some(&cwd));
    assert_eq!(
        got,
        Some(other.clone()),
        "a source outside the working directory must be served from its own directory, but \
         asset_root answered {got:?}"
    );
    let got = asset_root(&inside, None);
    assert_eq!(
        got,
        Some(proj.join("docs")),
        "with no working directory a source is served from its own directory, but asset_root \
         answered {got:?}"
    );
    let got = asset_root(Path::new("rel.md"), Some(&cwd));
    assert_eq!(
        got, None,
        "a relative source must have no root, so nothing is served for it, but asset_root \
         answered {got:?}"
    );
}

/// G7.
#[test]
fn only_image_types_are_served() {
    let served = [
        ("A.PNG", "image/png"),
        ("a.jpg", "image/jpeg"),
        ("a.jpeg", "image/jpeg"),
        ("a.svg", "image/svg+xml"),
    ];
    for (name, mime) in served {
        let got = asset_mime(Path::new(name));
        assert_eq!(
            got,
            Some(mime),
            "{name} is an image and must be served as {mime}, but asset_mime answered {got:?}"
        );
    }
    for name in ["notes.txt", "page.html", "doc.md", "noext"] {
        let got = asset_mime(Path::new(name));
        assert_eq!(
            got, None,
            "{name} is no image and must not be served, but asset_mime answered {got:?}"
        );
    }
}
