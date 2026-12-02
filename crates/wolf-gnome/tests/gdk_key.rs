//! Table-driven unit tests for `wolf_gnome::gdk_key`: GDK keyval + modifier state
//! -> `Option<wolf_core::KeyEvent>`.
//!
//! These run headlessly: `gdk::Key` constants and the `key_from_char` helper
//! (built on `gdk::unicode_to_keyval`) are compile-time / pure (no display
//! server, no nvim).
//!
//! Layout independence: we assert ONLY on letter casing and named keys. We do
//! NOT assert shifted-punctuation unicode (e.g. that Shift+`,` yields `<`), which
//! is keyboard-layout dependent and would be flaky. Printable characters are
//! built via `key_from_char(c)`, so the keyval already carries the exact glyph
//! regardless of layout.
//!
//! This test uses gdk4's associated `gdk::Key` constants (e.g. `gdk::Key::Return`)
//! and the `ModifierType` mask constants. If the pinned gtk-rs minor names a
//! constant differently, prefer `gdk::Key::from_name("...")` over inventing new
//! API — do not change `gdk_key`'s contract to fit the test.

use gdk::glib::translate::from_glib;
use gdk::ModifierType;

use wolf_core::{Key, KeyEvent};
use wolf_gnome::gdk_key;

fn key_from_char(c: char) -> gdk::Key {
    // gdk4-rs has no Key::from_unicode; construct the keyval exactly as GDK would
    // from a Unicode scalar, mirroring how a real keypress arrives.
    unsafe { from_glib(gdk::unicode_to_keyval(c as u32)) }
}

/// F-key numbers asserted below (named to satisfy the "no magic numbers" rule).
const F1_NUM: u8 = 1;
const F5_NUM: u8 = 5;
const F12_NUM: u8 = 12;
const F13_NUM: u8 = 13;
const F24_NUM: u8 = 24;
const F35_NUM: u8 = 35;

/// Convenience constructor for an expected `KeyEvent`.
fn ke(key: Key, ctrl: bool, shift: bool, alt: bool, meta: bool) -> Option<KeyEvent> {
    Some(KeyEvent {
        key,
        ctrl,
        shift,
        alt,
        meta,
    })
}

#[test]
fn gdk_key_table() {
    let none = ModifierType::empty();
    let shift = ModifierType::SHIFT_MASK;
    let ctrl = ModifierType::CONTROL_MASK;
    let alt = ModifierType::ALT_MASK;
    let sup = ModifierType::SUPER_MASK;

    // (description, keyval, modifier state, expected translation)
    let cases: Vec<(&str, gdk::Key, ModifierType, Option<KeyEvent>)> = vec![
        // --- Enter / Return family ---
        (
            "Return -> Enter",
            gdk::Key::Return,
            none,
            ke(Key::Enter, false, false, false, false),
        ),
        (
            "KP_Enter -> Enter",
            gdk::Key::KP_Enter,
            none,
            ke(Key::Enter, false, false, false, false),
        ),
        // --- Other named keys ---
        (
            "Escape -> Esc",
            gdk::Key::Escape,
            none,
            ke(Key::Esc, false, false, false, false),
        ),
        (
            "Tab -> Tab",
            gdk::Key::Tab,
            none,
            ke(Key::Tab, false, false, false, false),
        ),
        (
            "ISO_Left_Tab + SHIFT -> Tab{shift:true}",
            gdk::Key::ISO_Left_Tab,
            shift,
            ke(Key::Tab, false, true, false, false),
        ),
        (
            "BackSpace -> Backspace",
            gdk::Key::BackSpace,
            none,
            ke(Key::Backspace, false, false, false, false),
        ),
        (
            "Delete -> Delete",
            gdk::Key::Delete,
            none,
            ke(Key::Delete, false, false, false, false),
        ),
        // --- Arrows ---
        (
            "Left -> Left",
            gdk::Key::Left,
            none,
            ke(Key::Left, false, false, false, false),
        ),
        (
            "Right -> Right",
            gdk::Key::Right,
            none,
            ke(Key::Right, false, false, false, false),
        ),
        (
            "Up -> Up",
            gdk::Key::Up,
            none,
            ke(Key::Up, false, false, false, false),
        ),
        (
            "Down -> Down",
            gdk::Key::Down,
            none,
            ke(Key::Down, false, false, false, false),
        ),
        // --- Home / End ---
        (
            "Home -> Home",
            gdk::Key::Home,
            none,
            ke(Key::Home, false, false, false, false),
        ),
        (
            "End -> End",
            gdk::Key::End,
            none,
            ke(Key::End, false, false, false, false),
        ),
        // --- Page Up / Page Down ---
        (
            "Page_Up -> PageUp",
            gdk::Key::Page_Up,
            none,
            ke(Key::PageUp, false, false, false, false),
        ),
        (
            "Page_Down -> PageDown",
            gdk::Key::Page_Down,
            none,
            ke(Key::PageDown, false, false, false, false),
        ),
        // --- Function keys ---
        (
            "F1 -> F(1)",
            gdk::Key::F1,
            none,
            ke(Key::F(F1_NUM), false, false, false, false),
        ),
        (
            "F5 -> F(5)",
            gdk::Key::F5,
            none,
            ke(Key::F(F5_NUM), false, false, false, false),
        ),
        (
            "F12 -> F(12)",
            gdk::Key::F12,
            none,
            ke(Key::F(F12_NUM), false, false, false, false),
        ),
        // --- Printable chars (shift contract: shift:false ALWAYS for chars) ---
        (
            "'a' -> Char('a') shift:false",
            key_from_char('a'),
            none,
            ke(Key::Char('a'), false, false, false, false),
        ),
        (
            "'A' (with SHIFT mask) -> Char('A') shift:false",
            key_from_char('A'),
            shift,
            ke(Key::Char('A'), false, false, false, false),
        ),
        (
            "'<' -> Char('<')",
            key_from_char('<'),
            none,
            ke(Key::Char('<'), false, false, false, false),
        ),
        // --- Modifiers on named keys (shift passes through for named keys) ---
        (
            "Ctrl+Left -> Left{ctrl:true}",
            gdk::Key::Left,
            ctrl,
            ke(Key::Left, true, false, false, false),
        ),
        (
            "Ctrl+Shift+Left -> Left{ctrl:true,shift:true}",
            gdk::Key::Left,
            ctrl | shift,
            ke(Key::Left, true, true, false, false),
        ),
        // --- Modifiers on printable chars ---
        (
            "Super+s -> Char('s'){meta:true,shift:false}",
            key_from_char('s'),
            sup,
            ke(Key::Char('s'), false, false, false, true),
        ),
        (
            "Alt+x -> Char('x'){alt:true}",
            key_from_char('x'),
            alt,
            ke(Key::Char('x'), false, false, true, false),
        ),
        (
            // Ctrl+letter must carry the BASE letter + ctrl flag, never a raw
            // control character (e.g. U+0001) inside Char.
            "Ctrl+a -> Char('a'){ctrl:true}",
            key_from_char('a'),
            ctrl,
            ke(Key::Char('a'), true, false, false, false),
        ),
        // --- Bare modifier / lock keys -> None ---
        ("bare Shift_L -> None", gdk::Key::Shift_L, none, None),
        ("bare Control_L -> None", gdk::Key::Control_L, none, None),
        ("bare Super_L -> None", gdk::Key::Super_L, none, None),
        ("bare Caps_Lock -> None", gdk::Key::Caps_Lock, none, None),
    ];

    for (desc, keyval, state, expected) in cases {
        let got = gdk_key(keyval, state);
        assert_eq!(got, expected, "case: {desc}");
    }
}

/// Asserts that `gdk_key(keyval, state)` is `expected`, naming what a mismatch means.
fn assert_case(desc: &str, keyval: gdk::Key, state: ModifierType, expected: Option<KeyEvent>) {
    let got = gdk_key(keyval, state);
    assert_eq!(
        got, expected,
        "case: {desc}; None means gdk_key drops the keyval, and another key means it maps onto \
         the wrong named key"
    );
}

/// Asserts each `(description, keyval, state, expected)` case with [`assert_case`].
fn assert_cases(cases: &[(&str, gdk::Key, ModifierType, Option<KeyEvent>)]) {
    for &(desc, keyval, state, expected) in cases {
        assert_case(desc, keyval, state, expected);
    }
}

#[test]
fn insert_keys_map_to_insert() {
    let none = ModifierType::empty();
    let shift = ModifierType::SHIFT_MASK;
    assert_cases(&[
        (
            "Insert -> Insert",
            gdk::Key::Insert,
            none,
            ke(Key::Insert, false, false, false, false),
        ),
        (
            "KP_Insert -> Insert",
            gdk::Key::KP_Insert,
            none,
            ke(Key::Insert, false, false, false, false),
        ),
        (
            "Shift+Insert -> Insert{shift:true}",
            gdk::Key::Insert,
            shift,
            ke(Key::Insert, false, true, false, false),
        ),
    ]);
}

/// Keypad navigation keyvals, which GDK sends with Num Lock off, map onto the main cluster's
/// named keys.
#[test]
fn keypad_navigation_keys_map_to_named_keys() {
    let none = ModifierType::empty();
    let ctrl = ModifierType::CONTROL_MASK;
    assert_cases(&[
        (
            "KP_Home -> Home",
            gdk::Key::KP_Home,
            none,
            ke(Key::Home, false, false, false, false),
        ),
        (
            "KP_End -> End",
            gdk::Key::KP_End,
            none,
            ke(Key::End, false, false, false, false),
        ),
        (
            "KP_Page_Up -> PageUp",
            gdk::Key::KP_Page_Up,
            none,
            ke(Key::PageUp, false, false, false, false),
        ),
        (
            "KP_Page_Down -> PageDown",
            gdk::Key::KP_Page_Down,
            none,
            ke(Key::PageDown, false, false, false, false),
        ),
        (
            "KP_Left -> Left",
            gdk::Key::KP_Left,
            none,
            ke(Key::Left, false, false, false, false),
        ),
        (
            "KP_Right -> Right",
            gdk::Key::KP_Right,
            none,
            ke(Key::Right, false, false, false, false),
        ),
        (
            "KP_Up -> Up",
            gdk::Key::KP_Up,
            none,
            ke(Key::Up, false, false, false, false),
        ),
        (
            "KP_Down -> Down",
            gdk::Key::KP_Down,
            none,
            ke(Key::Down, false, false, false, false),
        ),
        (
            "KP_Delete -> Delete",
            gdk::Key::KP_Delete,
            none,
            ke(Key::Delete, false, false, false, false),
        ),
        (
            "Ctrl+KP_Left -> Left{ctrl:true}",
            gdk::Key::KP_Left,
            ctrl,
            ke(Key::Left, true, false, false, false),
        ),
    ]);
}

/// `F13` to `F24` map to `Key::F` with their number, as does `F35`, GDK's last function key.
#[test]
fn function_keys_f13_to_f24_and_f35() {
    let none = ModifierType::empty();
    let keyvals = [
        gdk::Key::F13,
        gdk::Key::F14,
        gdk::Key::F15,
        gdk::Key::F16,
        gdk::Key::F17,
        gdk::Key::F18,
        gdk::Key::F19,
        gdk::Key::F20,
        gdk::Key::F21,
        gdk::Key::F22,
        gdk::Key::F23,
        gdk::Key::F24,
    ];
    let nums: Vec<u8> = (F13_NUM..=F24_NUM).collect();
    assert_eq!(
        keyvals.len(),
        nums.len(),
        "the F13..=F24 keyval list must pair one keyval with each number"
    );
    for (keyval, n) in keyvals.into_iter().zip(nums) {
        assert_case(
            &format!("F{n} -> F({n})"),
            keyval,
            none,
            ke(Key::F(n), false, false, false, false),
        );
    }
    assert_case(
        "F35 -> F(35)",
        gdk::Key::F35,
        none,
        ke(Key::F(F35_NUM), false, false, false, false),
    );
}
