//! Tests for `wolf_gnome::pane_view::preview_patch_script`, the script a preview's in-place update
//! evaluates: that it carries core's patch rule, `wolf_core::markdown::PREVIEW_PATCH_JS`, which
//! WolfKeyMap's `__wolfUpdate` wraps through the bridge too, so the front-ends patch by one rule.
//!
//! Pure: no display, no Neovim and no WebKit. What the script does to a page is the question of
//! `smoke_headless/preview_patch.rs`.

use wolf_core::markdown::PREVIEW_PATCH_JS;
use wolf_core::MarkdownCursor;
use wolf_gnome::pane_view::preview_patch_script;

/// The script holds core's rule verbatim, for the cursor-unknown sentinel and for a cursor on a
/// line, so a rule of the script's own, which could drift from core's, fails here.
#[test]
fn the_update_script_carries_cores_patch_rule() {
    assert!(
        PREVIEW_PATCH_JS.contains("var patch = function"),
        "premise: core's PREVIEW_PATCH_JS declares no `patch`, so a script that holds it holds no \
         rule: {PREVIEW_PATCH_JS}"
    );
    for cursor in [
        MarkdownCursor::default(),
        MarkdownCursor { line: 41, col: 250 },
    ] {
        let script =
            preview_patch_script("<p>one</p>", cursor).expect("encoding a &str cannot fail");
        assert!(
            script.contains(PREVIEW_PATCH_JS),
            "preview_patch_script for {cursor:?} does not hold core's PREVIEW_PATCH_JS verbatim, \
             so GNOME patches by a rule of its own, which can drift from the one __wolfUpdate \
             wraps. Script was:\n{script}"
        );
    }
}
