//! The GNOME half of a link clicked inside a rendered Markdown page, a preview's or an
//! edit-in-place pane's: the toast texts of a refusal and the one line of JavaScript that scrolls
//! a fragment into view. What a click means is core's `wolf_core::preview::link`, which
//! [`crate::pane_view`] calls.
//!
//! Data in, data out — `std` and `serde_json` only — so both run in the fast unit suite.
//!
//! ## [`scroll_into_view_js`] encodes ONCE, and that is the difference from
//! [`crate::pane_view`]'s body swap
//!
//! `pane_view::preview::preview_swap_payload` encodes twice because its script does
//! `JSON.parse(<literal>)` and the parse undoes the inner half. This script has no
//! parse: it embeds the literal directly as `document.getElementById(<literal>)`, so
//! a second encoding would make the id a QUOTED string — `"intro"` including the
//! quotes — and the scroll would silently target an element that does not exist.
//! The `U+2028` / `U+2029` replacements are shared, and for the reason stated there:
//! both are legal raw inside a JSON string but are line terminators to a JavaScript
//! grammar before ES2019, where they would end the literal mid-string.
//!
//! This escaper deliberately does not escape `<` or `/`. This is JavaScript SOURCE
//! handed to `evaluate_javascript`, never HTML, so a `</script>` in a fragment has
//! nothing to close.

/// The message-toast text for a refused link, where `reason` is a
/// `wolf_core::preview::link::PreviewLink::Refuse` clause.
#[must_use]
pub fn refusal_message(reason: &str) -> String {
    format!("Preview link not followed: {reason}")
}

/// What the page of an edit pane that edits in place says when a link to a local file is
/// clicked in it: it previews none, since that would make its pane a preview pane
/// (`specs/preview-trust.md#4-following-a-clicked-link`).
pub const IN_PLACE_LINKED_FILE_REFUSAL: &str =
    "link not followed: an edit pane's page opens no linked file, since previewing it would make \
     the pane a preview pane";

/// The JavaScript that scrolls the element with id `fragment` into view, ready for
/// `evaluate_javascript`.
///
/// Encoded ONCE — see the module docs for why a second encoding would silently
/// target a quoted id — and `Err` only if `serde_json` cannot encode a `&str`, which
/// the caller prints and skips rather than falling back to anything.
///
/// Top-aligned (`scrollIntoView(true)`) so the preview CSS's `scroll-margin-top`
/// decides the final offset, matching the heading anchors core already emits.
///
/// # Errors
///
/// Propagates a [`serde_json::Error`] from encoding `fragment` as a JSON string.
#[must_use = "the caller must evaluate the script or print the error"]
pub fn scroll_into_view_js(fragment: &str) -> Result<String, serde_json::Error> {
    let literal = serde_json::to_string(fragment)?
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Ok(format!(
        "(function () {{ \
           var e = document.getElementById({literal}); \
           if (e) {{ e.scrollIntoView(true); }} \
         }})();"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    // === scroll_into_view_js ===

    /// The identifier the emitted script must call, as a literal.
    ///
    /// `getElementById` and not `querySelector`: a fragment is an element ID, and
    /// `querySelector` would read `#`, `.` and `[` in one as CSS syntax — so an id
    /// containing any of them would select the wrong element or throw.
    const LOOKUP_CALL: &str = "document.getElementById(";

    /// The scroll call the emitted script must make, top-aligned so the preview CSS's
    /// `scroll-margin-top` decides the final offset.
    const SCROLL_CALL: &str = "scrollIntoView(true)";

    /// The emitted script embeds the fragment as a JSON string literal, encoded ONCE,
    /// and pairs it with the two calls that make it do anything.
    ///
    /// Property 1: for every fragment the script contains the ENCODED literal, the
    /// `getElementById` call and the `scrollIntoView(true)` call — the pairing matters,
    /// because a script carrying the literal and no call is a no-op that looks correct
    /// in a diff.
    ///
    /// Property 2: the encoding is applied ONCE. `pane_view::preview::preview_swap_payload`
    /// encodes twice because its script does `JSON.parse(<literal>)`; this one embeds
    /// the literal directly, so a second encoding would make the id the QUOTED string
    /// `"intro"` — quotes included — and the scroll would silently target an element
    /// that does not exist. The script must therefore contain neither a doubly-encoded
    /// literal nor `JSON.parse` at all.
    ///
    /// Falsifiers, one clause each:
    /// * Interpolate the fragment raw — the row whose fragment carries a `"` reddens.
    /// * Drop either `U+2028` / `U+2029` replacement — that row reddens.
    /// * Emit `querySelector` instead of `getElementById` — the pairing clause reddens.
    /// * Encode twice — property 2 reddens.
    #[test]
    fn scroll_into_view_js_encodes_once_and_pairs_with_the_call() {
        let fragments = [
            ("a plain heading slug", "intro"),
            (
                "a slug carrying a DOUBLE QUOTE, which would close the literal",
                "he\"llo",
            ),
            ("a slug carrying a BACKSLASH", "back\\slash"),
            ("a slug carrying U+2028 LINE SEPARATOR", "a\u{2028}b"),
            ("a slug carrying U+2029 PARAGRAPH SEPARATOR", "a\u{2029}b"),
            (
                "a slug carrying a `<` and a `/`, which are DELIBERATELY not escaped",
                "a</b",
            ),
        ];

        for (desc, fragment) in fragments {
            let script = scroll_into_view_js(fragment).unwrap_or_else(|e| {
                panic!(
                    "scroll_into_view_js({fragment:?}) — {desc} — answered Err({e}). \
                     `serde_json::to_string` on a `&str` cannot fail, so an Err here means the \
                     function stopped encoding a plain string and the call site (which prints \
                     and skips) would silently never scroll."
                )
            });

            assert!(
                script.contains(LOOKUP_CALL),
                "the script for {fragment:?} — {desc} — does not call {LOOKUP_CALL:?}. Script \
                 was:\n{script}\nA fragment is an element ID: `querySelector` would read a `#`, \
                 a `.` or a `[` in one as CSS syntax and select the wrong element or throw, and \
                 a script with no lookup at all scrolls nowhere while still evaluating cleanly."
            );
            assert!(
                script.contains(SCROLL_CALL),
                "the script for {fragment:?} — {desc} — does not call {SCROLL_CALL:?}. Script \
                 was:\n{script}\nWithout it the script finds the element and does nothing, \
                 which is indistinguishable from a fragment that did not exist — and \
                 `evaluate_javascript` reports success either way, so nothing anywhere would \
                 notice. The `true` is load-bearing too: top alignment is what lets the preview \
                 CSS's `scroll-margin-top` decide the final offset."
            );

            let literal = serde_json::to_string(fragment)
                .expect("serde_json can encode a &str")
                .replace('\u{2028}', "\\u2028")
                .replace('\u{2029}', "\\u2029");
            assert!(
                script.contains(&literal),
                "the script for {fragment:?} — {desc} — does not carry the encoded literal \
                 {literal:?}. Script was:\n{script}\nThe literal is JavaScript SOURCE handed to \
                 `evaluate_javascript`: an unescaped `\"` closes the string and the rest of the \
                 fragment becomes syntax, and a raw U+2028 or U+2029 is a LINE TERMINATOR to a \
                 pre-ES2019 grammar and ends the literal mid-string. Either way the whole \
                 script throws and the scroll never happens."
            );
        }

        // --- Property 2: encoded once. A claim about what the script must not contain, which every row
        // above satisfies even with a double encode.
        let script = scroll_into_view_js("intro").expect("serde_json can encode a &str");
        assert!(
            script.contains("(\"intro\")"),
            "the script must pass the fragment as the bare JSON string \"intro\". It was:\n\
             {script}\nA SECOND encoding makes the argument the six-character string \
             `\"intro\"` — quotes included — so `getElementById` looks for an element whose id \
             carries literal quote marks, finds nothing, and the scroll silently does nothing. \
             This is the difference from `pane_view::preview::preview_swap_payload`, which \
             encodes twice BECAUSE its script does JSON.parse; copying that here is the likely \
             edit."
        );
        assert!(
            !script.contains("JSON.parse"),
            "the script calls JSON.parse. It was:\n{script}\nThis script embeds its literal \
             directly, so a parse means the literal was double-encoded to match — the \
             `preview_swap_payload` shape copied across. Both halves have to change together \
             or the id gains quote marks."
        );

        // The two DELIBERATE non-escapes, so nobody "completes" the escaper here.
        let raw_markup = scroll_into_view_js("a</b").expect("serde_json can encode a &str");
        assert!(
            raw_markup.contains("a</b"),
            "the script for a fragment containing `</` escaped it. It was:\n{raw_markup}\nThis \
             is JavaScript SOURCE handed to `evaluate_javascript` and never HTML, so a \
             `</script>` in a fragment has nothing to close, so the non-escape is pinned \
             rather than left to drift."
        );
    }
}
