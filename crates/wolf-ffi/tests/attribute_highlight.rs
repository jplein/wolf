//! Integration test for **per-cell text ATTRIBUTES + the special (underline)
//! color** crossing the FFI bridge.
//!
//! This drives a REAL, hermetic Neovim — NO mocks, per the project testing policy —
//! and proves that when a highlight group carrying bold/italic/underline attributes
//! AND a `special` (underline) color is applied to a buffer cell, the resolved
//! [`wolf_ffi`] `FfiCell` exposes BOTH the correct packed `flags()` bits AND the
//! `special()` color across the bridge. It is the primary guard for the macOS
//! front-end's attribute-painting work (`FfiCell::special()` is a new accessor).
//!
//! ## What this proves
//!
//! After putting a single `X` in the buffer, defining a `WolfAttr` highlight group
//! with `bold=true, italic=true, underline=true, special='#00ff00', fg='#ffffff'`,
//! and applying it to the `X` via `vim.fn.matchadd`, the cell whose `text() == "X"`
//! has the BOLD, ITALIC and UNDERLINE flag bits set and reports `special().set ==
//! true` with `special().rgb == 0x0000FF00`.

mod common;

use common::{poll_last, send_ex_command, start_attached};

// -- Style-flag bit layout, copied verbatim from `src/discriminants.rs`'s `mod flag` (the
// single source of truth the test asserts against — do not diverge). --
/// Bold bit.
const BOLD: u8 = 1 << 0;
/// Italic bit.
const ITALIC: u8 = 1 << 1;
/// Underline bit.
const UNDERLINE: u8 = 1 << 2;

/// The special (underline) color the `WolfAttr` group defines, packed as
/// 0x00RRGGBB (`#00ff00` → `0x0000FF00`).
const EXPECTED_SPECIAL: u32 = 0x0000_FF00;

/// The single known glyph the highlight is applied to.
const MARKED_CHAR: &str = "X";

#[test]
fn attribute_highlight_flags_and_special_cross_ffi() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd (it is nvim's working dir + search root, so it must outlive the session).
    let cwd = common::fresh_cwd();
    let handle = start_attached(&cwd);

    // Glyph, highlight group and matchadd in one `;`-separated `:lua` line, so it rides the same
    // send_key path Swift uses. A plain `&str`, not `format!`, so braces stay single.
    let lua_cmd = ":lua vim.api.nvim_buf_set_lines(0,0,-1,false,{'X'}); \
         vim.api.nvim_set_hl(0,'WolfAttr',{bold=true,italic=true,underline=true,special='#00ff00',fg='#ffffff'}); \
         vim.fn.matchadd('WolfAttr','X')";
    send_ex_command(&handle, lua_cmd);

    // Poll for the `X` cell's styled repaint, which may lag the command by a frame or two.
    let want = BOLD | ITALIC | UNDERLINE;
    let marked = poll_last(
        || {
            handle
                .read_frame()
                .cells()
                .into_iter()
                .find(|c| c.text() == MARKED_CHAR)
                .map(|cell| (cell.flags(), cell.special()))
        },
        |marked| {
            marked
                .as_ref()
                .is_some_and(|(flags, special)| flags & want == want && special.set)
        },
    );
    let (got_flags, special) = marked.unwrap_or_else(|| {
        panic!("the buffer's '{MARKED_CHAR}' glyph should appear as a cell in the frame")
    });
    let got_special_set = special.set;
    let got_special_rgb = special.rgb;

    assert!(
        got_flags & BOLD != 0,
        "the WolfAttr group's bold=true should set the BOLD flag bit (flags {got_flags:#010b})"
    );
    assert!(
        got_flags & ITALIC != 0,
        "the WolfAttr group's italic=true should set the ITALIC flag bit (flags {got_flags:#010b})"
    );
    assert!(
        got_flags & UNDERLINE != 0,
        "the WolfAttr group's underline=true should set the UNDERLINE flag bit (flags {got_flags:#010b})"
    );
    assert!(
        got_special_set,
        "the WolfAttr group's special='#00ff00' should surface as a SET special color"
    );
    assert_eq!(
        got_special_rgb, EXPECTED_SPECIAL,
        "the special color should pack to 0x00RRGGBB exactly (#00ff00 -> 0x0000FF00)"
    );

    // --- Shutdown: clean teardown -------------------------------------------
    handle.shutdown();
}
