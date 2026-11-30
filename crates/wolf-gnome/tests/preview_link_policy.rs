//! Tests for the link-launch policy of `wolf_gnome::preview_link`: which clicked links reach the
//! system's launcher, and that a launch needs a user gesture (specs/preview-trust.md).
//!
//! Pure: no display, no Neovim and no compositor. Every link is one WebKit has already resolved
//! against the source [`SOURCE`], as `classify` receives it. Whether a real click carries a
//! gesture is WebKitGTK's to report; the plan measured that a real click reports one and a
//! document's scripted click does not, and the refused-link smoke in
//! `smoke_headless/preview_trust.rs` drives a real click through the view.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | GL1 | [`executable_links_preview_and_never_launch`] | classify |
//! | GL2 | [`a_file_uri_naming_another_host_is_refused`] | classify |
//! | GL3 | [`launch_schemes_reach_the_launcher`] | classify |
//! | GL4 | [`other_schemes_are_refused`] | classify |
//! | GL5 | [`a_launch_without_a_gesture_is_refused`] | gesture |
//! | GL6 | [`a_launch_with_a_gesture_stands`] | gesture |
//! | GL7 | [`a_gesture_gates_only_the_launch`] | gesture |

use wolf_gnome::preview_link::{
    classify, require_gesture, PreviewLink, NO_GESTURE_REFUSAL, SCHEME_REFUSAL,
};

/// The previewed source every link is classified against.
const SOURCE: &str = "/a/README.md";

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
