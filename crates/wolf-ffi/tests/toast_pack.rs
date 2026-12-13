//! Headless, deterministic coverage of the message toast's colours as `FfiToast` packs them:
//! the toast's background and each chunk's colours resolved over `NormalFloat`, as
//! `specs/architecture.md`, "Theming", gives them.
//!
//! Like `tests/frame_pack.rs`, it builds a [`wolf_core::Snapshot`] by hand, with no Neovim, no
//! `WolfCore` and no Swift, and asserts what [`FfiToast::from_snapshot`] produces: `NormalFloat`'s
//! background and foreground where it sets them, `Normal`'s for each channel it leaves unset, and
//! a chunk's own foreground or background over both.
//!
//! The `//crates/wolf-ffi:toast_pack` target is self-contained (no `common/`) and names
//! `//crates/wolf-core:wolf_core` directly so the test can build a `wolf_core::Snapshot`.

use wolf_core::{
    DefaultColors, HighlightTable, HlAttr, Message, Rgb, Snapshot, ThemeGroup, Toast, ToastChunk,
};
use wolf_ffi::{FfiColor, FfiToast};

/// `Normal`'s foreground, the editor's default.
const NORMAL_FG: u32 = 0x00E0_E2EA;
/// `Normal`'s background, the editor's default.
const NORMAL_BG: u32 = 0x0014_161B;
/// `NormalFloat`'s foreground.
const FLOAT_FG: u32 = 0x00FF_CC00;
/// `NormalFloat`'s background.
const FLOAT_BG: u32 = 0x0033_6699;
/// The foreground of a highlight that sets only that, as `ErrorMsg` does.
const ERROR_FG: u32 = 0x00FF_C0B9;
/// The background of a highlight that sets only that.
const CHUNK_BG: u32 = 0x0070_1020;

/// A defined highlight that sets no colour of its own.
const PLAIN_HL: u64 = 1;
/// A highlight setting only a foreground, [`ERROR_FG`].
const ERROR_HL: u64 = 2;
/// A highlight setting only a background, [`CHUNK_BG`].
const CHUNK_BG_HL: u64 = 3;

/// A chunk of `text` in highlight `attr_id`.
fn chunk(text: &str, attr_id: u64) -> ToastChunk {
    ToastChunk {
        text: text.to_owned(),
        attr_id,
    }
}

/// A snapshot whose defaults are `Normal`'s, whose theme has `NormalFloat` as `float`, and whose
/// toast shows one message of one line holding `chunks`. The highlights define [`PLAIN_HL`],
/// [`ERROR_HL`] and [`CHUNK_BG_HL`].
#[allow(
    clippy::field_reassign_with_default,
    reason = "`Snapshot` carries a crate-private field, so functional-update syntax cannot fill \
              it from another crate (E0451); `frame_pack.rs`'s `snapshot` says the same."
)]
fn snapshot(float: ThemeGroup, chunks: Vec<ToastChunk>) -> Snapshot {
    let mut highlights = HighlightTable::new();
    highlights.set_defaults(DefaultColors {
        fg: Some(Rgb::from_packed(NORMAL_FG)),
        bg: Some(Rgb::from_packed(NORMAL_BG)),
        special: None,
    });
    highlights.define(PLAIN_HL, HlAttr::default());
    highlights.define(
        ERROR_HL,
        HlAttr {
            fg: Some(Rgb::from_packed(ERROR_FG)),
            ..HlAttr::default()
        },
    );
    highlights.define(
        CHUNK_BG_HL,
        HlAttr {
            bg: Some(Rgb::from_packed(CHUNK_BG)),
            ..HlAttr::default()
        },
    );

    let mut snap = Snapshot::default();
    snap.highlights = highlights;
    snap.theme.normal_float = float;
    snap.toast = Toast {
        visible: true,
        messages: vec![Message {
            kind: "echo".to_owned(),
            id: 0,
            lines: vec![chunks],
        }],
    };
    snap
}

/// `NormalFloat` with the given channels, each a packed `0xRRGGBB`.
fn float(fg: Option<u32>, bg: Option<u32>) -> ThemeGroup {
    ThemeGroup {
        fg: fg.map(Rgb::from_packed),
        bg: bg.map(Rgb::from_packed),
    }
}

/// A packed colour, or `None` when unset.
fn colour(c: &FfiColor) -> Option<u32> {
    c.set.then_some(c.rgb)
}

/// A colour for a message: `#rrggbb`, or `unset`.
fn hex(c: Option<u32>) -> String {
    c.map_or_else(|| "unset".to_owned(), |rgb| format!("#{rgb:06x}"))
}

/// One packed chunk's text, foreground and background.
struct Packed {
    text: String,
    fg: Option<u32>,
    bg: Option<u32>,
}

/// Every chunk of `toast`'s single line, as packed.
fn chunks(toast: &FfiToast) -> Vec<Packed> {
    let lines = toast.lines();
    assert_eq!(
        lines.len(),
        1,
        "premise: the hand-built toast holds one line; the packed toast holds {}",
        lines.len()
    );
    lines[0]
        .chunks()
        .iter()
        .map(|c| Packed {
            text: c.text(),
            fg: colour(&c.fg()),
            bg: colour(&c.bg()),
        })
        .collect()
}

/// With `NormalFloat` setting both channels, the toast's background is `NormalFloat`'s, and a
/// chunk whose highlight sets no foreground, the default one or a defined plain one, is drawn in
/// `NormalFloat`'s foreground.
#[test]
fn toast_takes_normal_floats_background_and_foreground() {
    let snap = snapshot(
        float(Some(FLOAT_FG), Some(FLOAT_BG)),
        vec![chunk("zzdefault", 0), chunk("zzplain", PLAIN_HL)],
    );

    let toast = FfiToast::from_snapshot(&snap);
    assert!(toast.visible(), "premise: the hand-built toast is visible");

    let bg = colour(&toast.bg());
    assert_eq!(
        bg,
        Some(FLOAT_BG),
        "the toast's background must be NormalFloat's {}; it is {}, where Normal's is {} and \
         unset means neither reached it",
        hex(Some(FLOAT_BG)),
        hex(bg),
        hex(Some(NORMAL_BG))
    );

    for c in chunks(&toast) {
        assert_eq!(
            c.fg,
            Some(FLOAT_FG),
            "chunk {:?} sets no foreground, so it must take NormalFloat's {}; it has {}, where \
             Normal's is {}",
            c.text,
            hex(Some(FLOAT_FG)),
            hex(c.fg),
            hex(Some(NORMAL_FG))
        );
    }
}

/// Each channel `NormalFloat` leaves unset falls back to `Normal`'s, the other channel keeping
/// `NormalFloat`'s; with both unset the toast is in `Normal`'s colours.
#[test]
fn each_unset_normal_float_channel_falls_back_to_normal() {
    let cases = [
        ("fg only", float(Some(FLOAT_FG), None), FLOAT_FG, NORMAL_BG),
        ("bg only", float(None, Some(FLOAT_BG)), NORMAL_FG, FLOAT_BG),
        ("neither", ThemeGroup::default(), NORMAL_FG, NORMAL_BG),
    ];
    for (name, group, want_fg, want_bg) in cases {
        let snap = snapshot(group, vec![chunk("zzplain", PLAIN_HL)]);
        let toast = FfiToast::from_snapshot(&snap);

        let bg = colour(&toast.bg());
        assert_eq!(
            bg,
            Some(want_bg),
            "NormalFloat {name} ({group:?}): the toast's background must be {}; it is {}, where \
             NormalFloat's is {}, Normal's {} and unset means no fallback reached it",
            hex(Some(want_bg)),
            hex(bg),
            hex(Some(FLOAT_BG)),
            hex(Some(NORMAL_BG))
        );

        let packed = chunks(&toast);
        assert_eq!(
            packed.len(),
            1,
            "premise: the hand-built line holds one chunk"
        );
        assert_eq!(
            packed[0].fg,
            Some(want_fg),
            "NormalFloat {name} ({group:?}): a plain chunk's foreground must be {}; it is {}, \
             where NormalFloat's is {}, Normal's {} and unset means no fallback reached it",
            hex(Some(want_fg)),
            hex(packed[0].fg),
            hex(Some(FLOAT_FG)),
            hex(Some(NORMAL_FG))
        );
    }
}

/// A chunk whose highlight sets its own foreground, as an `ErrorMsg` one does, keeps it over
/// `NormalFloat`'s, and one that sets its own background keeps that while taking `NormalFloat`'s
/// foreground.
#[test]
fn a_chunks_own_colours_win_over_normal_float() {
    let snap = snapshot(
        float(Some(FLOAT_FG), Some(FLOAT_BG)),
        vec![chunk("zzerror", ERROR_HL), chunk("zzchunkbg", CHUNK_BG_HL)],
    );
    let toast = FfiToast::from_snapshot(&snap);
    let packed = chunks(&toast);
    assert_eq!(
        packed.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
        ["zzerror", "zzchunkbg"],
        "premise: the packed line holds the two hand-built chunks in order"
    );

    let error = &packed[0];
    assert_eq!(
        error.fg,
        Some(ERROR_FG),
        "a chunk whose highlight sets fg {} must keep it; it has {}, where NormalFloat's is {}",
        hex(Some(ERROR_FG)),
        hex(error.fg),
        hex(Some(FLOAT_FG))
    );

    let own_bg = &packed[1];
    assert_eq!(
        own_bg.bg,
        Some(CHUNK_BG),
        "a chunk whose highlight sets bg {} must keep it; it has {}, where NormalFloat's is {}",
        hex(Some(CHUNK_BG)),
        hex(own_bg.bg),
        hex(Some(FLOAT_BG))
    );
    assert_eq!(
        own_bg.fg,
        Some(FLOAT_FG),
        "a chunk whose highlight sets only a bg must take NormalFloat's fg {}; it has {}, where \
         Normal's is {}",
        hex(Some(FLOAT_FG)),
        hex(own_bg.fg),
        hex(Some(NORMAL_FG))
    );
}
