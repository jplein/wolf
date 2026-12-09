//! Tests of core's classification of a link clicked in the Markdown preview: which links preview a
//! file, scroll, reach the system's launcher or are refused, that a launch needs a user gesture,
//! and the base URI a preview's page is loaded against (specs/preview-trust.md).
//!
//! Pure: no display and no Neovim. Every link is one the web view has already resolved against
//! the source [`SOURCE`], as `classify` receives it. Whether a real click carries a gesture is
//! WebKitGTK's to report, and the refused-link smoke in wolf-gnome's
//! `smoke_headless/preview_trust.rs` drives a real click through the view.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | L1 | [`executable_links_preview_and_never_launch`] | classify |
//! | L2 | [`a_file_uri_naming_another_host_is_refused`] | classify |
//! | L3 | [`launch_schemes_reach_the_launcher`] | classify |
//! | L4 | [`other_schemes_are_refused`] | classify |
//! | L5 | [`a_launch_without_a_gesture_is_refused`] | gesture |
//! | L6 | [`a_launch_with_a_gesture_stands`] | gesture |
//! | L7 | [`a_gesture_gates_only_the_launch`] | gesture |
//! | L8 | [`a_preview_scheme_anchor_into_the_source_scrolls`] | classify |
//! | L9 | [`a_preview_scheme_link_to_another_file_previews_it`] | classify |
//! | L10 | [`a_preview_scheme_link_naming_a_host_is_refused`] | classify |
//! | L11 | [`the_base_names_the_source_under_the_preview_scheme`] | base |

use wolf_core::preview::link::{
    base_uri_for, classify, require_gesture, PreviewLink, NO_GESTURE_REFUSAL, SCHEME_REFUSAL,
};

/// The previewed source every link is classified against.
const SOURCE: &str = "/a/README.md";

/// L1.
#[test]
fn executable_links_preview_and_never_launch() {
    let cases = [
        ("file:///a/run.command", "/a/run.command"),
        ("file:///a/Tool.app/", "/a/Tool.app/"),
        ("file:///a/bin/tool", "/a/bin/tool"),
    ];
    for (uri, path) in cases {
        let link = classify(uri, SOURCE);
        assert_eq!(
            link,
            PreviewLink::PreviewFile {
                path: path.to_owned(),
                fragment: None,
            },
            "{uri} must go to core's preview as {path}, whose decline the pane refuses, but \
             classify answered {link:?}. `OpenExternally` hands an executable to the launcher, \
             which runs it in one click; `Refuse` means a check ahead of the file rows caught it"
        );
    }
}

/// L2.
#[test]
fn a_file_uri_naming_another_host_is_refused() {
    let uri = "file://other-host/a/y.md";
    let link = classify(uri, SOURCE);
    assert!(
        matches!(link, PreviewLink::Refuse(_)),
        "{uri} names a host other than this one and must be refused, but classify answered \
         {link:?}. `PreviewFile` with /a/y.md reads that path on this machine while the document \
         names another's; `OpenExternally` hands a `file:` URI to the launcher"
    );
}

/// L3.
#[test]
fn launch_schemes_reach_the_launcher() {
    let uris = [
        "http://example.com/",
        "https://example.com/docs#install",
        "mailto:team@example.com",
        "HTTPS://example.com/docs",
    ];
    for uri in uris {
        let link = classify(uri, SOURCE);
        assert_eq!(
            link,
            PreviewLink::OpenExternally {
                uri: uri.to_owned()
            },
            "{uri} is a launch scheme and must reach the launcher verbatim, fragment included, \
             but classify answered {link:?}. `Refuse(SCHEME_REFUSAL)` on the uppercase row alone \
             means the scheme's case is not folded; on every row of one scheme, `LAUNCH_SCHEMES` \
             lost it"
        );
    }
}

/// L4.
#[test]
fn other_schemes_are_refused() {
    let uris = [
        "ssh://example.invalid/x",
        "vscode://file/a/x.md",
        "smb://example.invalid/share",
        "wolfmadeup:open",
    ];
    for uri in uris {
        let link = classify(uri, SOURCE);
        assert_eq!(
            link,
            PreviewLink::Refuse(SCHEME_REFUSAL),
            "{uri} is outside `LAUNCH_SCHEMES` and must be refused for its scheme, but classify \
             answered {link:?}. `OpenExternally` hands it to whatever application claims the \
             scheme; another refusal means a check ahead of the scheme's caught it"
        );
    }
}

/// A launch [`classify`] answers for an `https` link.
fn https_launch() -> PreviewLink {
    PreviewLink::OpenExternally {
        uri: "https://example.com/".to_owned(),
    }
}

/// L5.
#[test]
fn a_launch_without_a_gesture_is_refused() {
    let link = require_gesture(https_launch(), false);
    assert_eq!(
        link,
        PreviewLink::Refuse(NO_GESTURE_REFUSAL),
        "a launch from a navigation no user gesture caused, such as a document's scripted click, \
         must be refused, but require_gesture answered {link:?}. `OpenExternally` lets a \
         document launch a link with no click at all"
    );
}

/// L6.
#[test]
fn a_launch_with_a_gesture_stands() {
    let link = require_gesture(https_launch(), true);
    assert_eq!(
        link,
        https_launch(),
        "a launch a user's click caused must stand unchanged, but require_gesture answered \
         {link:?}. `Refuse` means no clicked link ever reaches the browser"
    );
}

/// L7.
#[test]
fn a_gesture_gates_only_the_launch() {
    let cases = [
        PreviewLink::PreviewFile {
            path: "/a/y.md".to_owned(),
            fragment: Some("intro".to_owned()),
        },
        PreviewLink::ScrollToFragment {
            fragment: "intro".to_owned(),
        },
        PreviewLink::Refuse(SCHEME_REFUSAL),
    ];
    for case in cases {
        let link = require_gesture(case.clone(), false);
        assert_eq!(
            link, case,
            "without a gesture, a link that launches nothing must come back unchanged, but \
             require_gesture answered {link:?}. `Refuse(NO_GESTURE_REFUSAL)` means the gesture \
             gate also stops previews and anchors, which a launch alone needs"
        );
    }
}

/// L8.
#[test]
fn a_preview_scheme_anchor_into_the_source_scrolls() {
    let base = base_uri_for(SOURCE).expect("premise: an absolute source has a base URI");
    for uri in [
        "wolf-preview:///a/README.md#intro".to_owned(),
        format!("{base}#intro"),
    ] {
        let link = classify(&uri, SOURCE);
        assert_eq!(
            link,
            PreviewLink::ScrollToFragment {
                fragment: "intro".to_owned()
            },
            "{uri}, an anchor resolved against the page's own base, must scroll to `intro`, but \
             classify answered {link:?}. `Refuse(SCHEME_REFUSAL)` means the preview scheme is \
             refused as a foreign one, so no in-page anchor works"
        );
    }
}

/// L9.
#[test]
fn a_preview_scheme_link_to_another_file_previews_it() {
    let uri = "wolf-preview:///a/docs/b%20c.md#x";
    let link = classify(uri, SOURCE);
    assert_eq!(
        link,
        PreviewLink::PreviewFile {
            path: "/a/docs/b c.md".to_owned(),
            fragment: Some("x".to_owned()),
        },
        "{uri}, a relative link resolved against the page's base, must preview /a/docs/b c.md at \
         `x`, but classify answered {link:?}. A path holding %20 means it was not decoded; \
         `Refuse` means the preview scheme is not read as a local file"
    );
}

/// L10.
#[test]
fn a_preview_scheme_link_naming_a_host_is_refused() {
    let uri = "wolf-preview://h/a/x.md";
    let link = classify(uri, SOURCE);
    assert!(
        matches!(link, PreviewLink::Refuse(reason) if reason != SCHEME_REFUSAL),
        "{uri} names a host and must be refused for it, but classify answered {link:?}. \
         `PreviewFile` with /a/x.md reads that path on this machine while the link names another \
         host; `Refuse(SCHEME_REFUSAL)` means the preview scheme is refused as a foreign one"
    );
}

/// L11.
#[test]
fn the_base_names_the_source_under_the_preview_scheme() {
    let base = base_uri_for("/a/b c#.md");
    assert_eq!(
        base.as_deref(),
        Some("wolf-preview:///a/b%20c%23.md"),
        "the base of /a/b c#.md must be the preview scheme, an empty authority and the path with \
         its space and `#` percent-encoded; `file:///…` gives the page the file origin it must \
         not have, and a raw `#` cuts the path at a fragment"
    );
    for source in ["", "rel.md"] {
        assert_eq!(
            base_uri_for(source),
            None,
            "a source {source:?} that is not absolute must have no base, or its first segment \
             becomes the URI's authority"
        );
    }
}
