//! Tests for `wolf-core`'s theme tracking: `Snapshot.theme: ThemeColors` holds the colours of the
//! optional `WolfCursor` and `WolfTitlebar` groups and of the standard `NormalFloat`, each
//! channel an `Option<Rgb>`, `None` when the group leaves it unset or is cleared. The groups a
//! preview page's colours fall back through, and `background`, which `ThemeColors` holds too, are
//! `preview_colours.rs`'s subject.
//!
//! They arrive in the `wolf_theme` notification, whose payload `specs/init-lua-contract.md`
//! gives under `wolf_setup_theme_tracking(chan)`. Its autocmds fire on `ColorScheme` and on
//! `OptionSet` for `background`, and it also emits once at setup, so the startup colorscheme is
//! always reported. Because that notification is SEPARATE from redraw flushes (it wakes but does
//! not bump `seq`), these tests do not assume a single flush carries it — they poll
//! `read_snapshot().theme` with a generous timeout, draining wakes as they go.
//!
//! A plain `:hi` does NOT fire the `ColorScheme` autocmd (only `:colorscheme` does, and
//! `:set background=` fires `OptionSet`), so every `:hi` mutation below is followed by an
//! explicit `:doautocmd ColorScheme` to trigger the tracker.
//!
//! All tests drive a REAL, hermetic nvim (no mocks) via `WOLF_NVIM_BIN`; the common helpers panic
//! loudly if it is unset. The plain repo `init.lua` is used (no lighthouse staged), so Neovim's
//! built-in colorscheme is active: it defines no Wolf group, and sets `NormalFloat`'s background
//! but not its foreground. The `NormalFloat` tests read the built-in values from Neovim at run
//! time rather than citing them.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{ex_command, probe_values, FlushWaiter, FLUSH_TIMEOUT};
use wolf_core::{Rgb, ThemeColors, ThemeGroup, WolfCore};

/// How long to poll for `Snapshot.theme` to reach an expected value before
/// failing. The `wolf_theme` notification arrives independently of redraw
/// flushes and nvim startup is not instantaneous, so we wait well beyond the
/// expected latency.
const THEME_TIMEOUT: Duration = FLUSH_TIMEOUT;

/// Gap between `read_snapshot` polls while waiting for the theme to settle.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long to let the initial emit-once settle before asserting that a core
/// with no Wolf groups defined reports them unset. Generous so a late
/// emit can't sneak a stale `Some(..)` past the assertion.
const STARTUP_SETTLE: Duration = Duration::from_secs(2);

// -- The runtime-`:hi` fixture colors (test 2 / test 4) -----------------------
/// `WolfCursor guifg` used by the runtime-change tests.
const CURSOR_FG: u32 = 0x0011_2233;
/// `WolfCursor guibg` used by the runtime-change tests.
const CURSOR_BG: u32 = 0x0044_5566;
/// `WolfTitlebar guibg` used by the runtime-change tests (fg left unset).
const TITLEBAR_BG: u32 = 0x000A_0B0C;

// -- The `NormalFloat` fixture colors ------------------------------------------
/// `NormalFloat guifg` of the first `:hi`.
const FLOAT_FG: u32 = 0x0010_2030;
/// `NormalFloat guibg` of the first `:hi`.
const FLOAT_BG: u32 = 0x0040_5060;
/// `NormalFloat guifg` of the second `:hi`.
const FLOAT_FG_2: u32 = 0x0070_8090;
/// `NormalFloat guibg` of the second `:hi`.
const FLOAT_BG_2: u32 = 0x00A0_B0C0;
/// `guifg` of the group `NormalFloat` is linked to.
const LINKED_FG: u32 = 0x0012_3456;
/// `guibg` of the group `NormalFloat` is linked to.
const LINKED_BG: u32 = 0x0065_4321;

/// The Vimscript expressions that read `NormalFloat`'s fg and bg from Neovim as it resolves the
/// group through its links, `-1` for an unset channel.
const NVIM_FLOAT_EXPRS: [&str; 2] = [
    "luaeval(\"vim.api.nvim_get_hl(0, {name = 'NormalFloat', link = false}).fg or -1\")",
    "luaeval(\"vim.api.nvim_get_hl(0, {name = 'NormalFloat', link = false}).bg or -1\")",
];

/// Polls `core.read_snapshot().theme` until `pred` holds, or panics after
/// [`THEME_TIMEOUT`] with `desc` and the last observed value. Drains pending
/// wakes each iteration so the wake channel never backs up while we poll.
fn wait_for_theme<F>(core: &WolfCore, waiter: &FlushWaiter, desc: &str, pred: F)
where
    F: Fn(&ThemeColors) -> bool,
{
    let deadline = Instant::now() + THEME_TIMEOUT;
    loop {
        let theme = core.read_snapshot().theme;
        if pred(&theme) {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {THEME_TIMEOUT:?} waiting for theme: {desc}; \
                 last observed: {theme:?}"
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Waits until the snapshot's `normal_float` is `want`, panicking with `desc`, `want` and the last
/// observed theme after [`THEME_TIMEOUT`].
fn wait_for_normal_float(core: &WolfCore, waiter: &FlushWaiter, desc: &str, want: ThemeGroup) {
    wait_for_theme(
        core,
        waiter,
        &format!("{desc}: normal_float {want:?}"),
        |theme| theme.normal_float == want,
    );
}

/// A `ThemeGroup` of two packed `0xRRGGBB` channels.
fn group(fg: u32, bg: u32) -> ThemeGroup {
    ThemeGroup {
        fg: Some(Rgb::from_packed(fg)),
        bg: Some(Rgb::from_packed(bg)),
    }
}

/// One channel as [`NVIM_FLOAT_EXPRS`] reports it: `-1` is unset, else a packed `0xRRGGBB`.
fn nvim_channel(value: &str, what: &str) -> Option<Rgb> {
    let n: i64 = value.parse().unwrap_or_else(|e| {
        panic!("premise: Neovim reported {what} as {value:?}, no integer: {e}")
    });
    (n >= 0).then(|| {
        Rgb::from_packed(
            u32::try_from(n).unwrap_or_else(|e| panic!("premise: {what} {n} is no colour: {e}")),
        )
    })
}

/// `NormalFloat` as Neovim resolves it now, after every input queued before this call.
fn nvim_normal_float(core: &WolfCore, probe: &Path) -> ThemeGroup {
    let values = probe_values(core, &NVIM_FLOAT_EXPRS, probe);
    ThemeGroup {
        fg: nvim_channel(&values[0], "NormalFloat's fg"),
        bg: nvim_channel(&values[1], "NormalFloat's bg"),
    }
}

/// The expected `ThemeColors` after the runtime `:hi` fixture commands land:
/// `WolfCursor guifg=#112233 guibg=#445566`, `WolfTitlebar guibg=#0a0b0c`.
fn expected_runtime_theme() -> ThemeColors {
    ThemeColors {
        cursor: ThemeGroup {
            fg: Some(Rgb::from_packed(CURSOR_FG)),
            bg: Some(Rgb::from_packed(CURSOR_BG)),
        },
        titlebar: ThemeGroup {
            fg: None,
            bg: Some(Rgb::from_packed(TITLEBAR_BG)),
        },
        ..ThemeColors::default()
    }
}

/// Defines the two Wolf groups via `:hi` and fires `ColorScheme` so the tracker
/// re-reads them (plain `:hi` does not fire the autocmd — see module docs).
fn define_runtime_groups(core: &WolfCore) {
    ex_command(core, "hi WolfCursor guifg=#112233 guibg=#445566");
    ex_command(core, "hi WolfTitlebar guibg=#0a0b0c");
    ex_command(core, "doautocmd ColorScheme");
}

/// A core started with the plain repo `init.lua` (no lighthouse, no Wolf groups
/// defined anywhere) must report both Wolf groups unset after startup: the helper's
/// emit-once ARRIVES (it always emits) but parses both groups as unset.
#[test]
fn startup_theme_is_all_none_without_wolf_groups() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    // Give the initial emit time to arrive (it always fires once), draining
    // wakes, then assert it left the Wolf groups at the all-None default.
    let settle_deadline = Instant::now() + STARTUP_SETTLE;
    while Instant::now() < settle_deadline {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }

    let theme = core.read_snapshot().theme;
    assert_eq!(
        (theme.cursor, theme.titlebar),
        (ThemeGroup::default(), ThemeGroup::default()),
        "with no WolfCursor/WolfTitlebar defined, the startup emit must report \
         both groups unset; got {theme:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Defining the groups at runtime via `:hi` and firing `ColorScheme` updates
/// `Snapshot.theme`: cursor fg+bg both set, titlebar bg-only (fg stays `None`).
#[test]
fn runtime_hi_change_updates_theme_on_colorscheme_autocmd() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    define_runtime_groups(&core);

    let want = expected_runtime_theme();
    wait_for_theme(
        &core,
        &waiter,
        "runtime :hi groups (cursor #112233/#445566, titlebar bg #0a0b0c)",
        |theme| theme.cursor == want.cursor && theme.titlebar == want.titlebar,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A LINKED group resolves to the target's effective attributes: after
/// `:hi link WolfCursor Visual`, the tracker (reading with `link = false`)
/// reports Visual's effective bg — nvim's default colorscheme gives `Visual` a
/// background, so `theme.cursor.bg` must be `Some(..)`, not the link itself
/// (which carries no colors of its own).
#[test]
fn linked_wolf_cursor_resolves_to_effective_attributes() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    ex_command(&core, "hi link WolfCursor Visual");
    // Plain `:hi link` does not fire ColorScheme either — fire it explicitly.
    ex_command(&core, "doautocmd ColorScheme");

    wait_for_theme(
        &core,
        &waiter,
        "linked WolfCursor -> Visual to resolve to an effective bg",
        |theme| theme.cursor.bg.is_some(),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Clearing the groups falls back to unset Wolf groups (the documented
/// fallback: cursor reverts to reverse-video logic, titlebar to the `Normal` background).
/// First defines both groups and waits for them, so the clear is observed as a
/// genuine Some -> None transition rather than a never-set default.
#[test]
fn cleared_groups_fall_back_to_all_none() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    // Arrange: theme the groups and wait until the snapshot reflects them.
    let want = expected_runtime_theme();
    define_runtime_groups(&core);
    wait_for_theme(&core, &waiter, "groups defined before clearing", |theme| {
        theme.cursor == want.cursor && theme.titlebar == want.titlebar
    });

    // Act: clear both groups. `:hi clear <group>` does not fire ColorScheme, so
    // fire it explicitly (required by design — see module docs).
    ex_command(&core, "hi clear WolfCursor");
    ex_command(&core, "hi clear WolfTitlebar");
    ex_command(&core, "doautocmd ColorScheme");

    // Assert: both Wolf groups back to the all-None default.
    wait_for_theme(
        &core,
        &waiter,
        "cleared groups to report cursor and titlebar unset again",
        |theme| theme.cursor == ThemeGroup::default() && theme.titlebar == ThemeGroup::default(),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `NormalFloat` set by `:hi` is reported with both channels, a second `:hi` replaces it, and a
/// later `:colorscheme default` reports the built-in scheme's `NormalFloat` as Neovim reads it.
#[test]
fn normal_float_follows_hi_and_colorscheme() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = dir.path().join("probe.txt");

    ex_command(&core, "hi NormalFloat guifg=#102030 guibg=#405060");
    ex_command(&core, "doautocmd ColorScheme");
    wait_for_normal_float(
        &core,
        &waiter,
        "the first :hi NormalFloat",
        group(FLOAT_FG, FLOAT_BG),
    );

    ex_command(&core, "hi NormalFloat guifg=#708090 guibg=#a0b0c0");
    ex_command(&core, "doautocmd ColorScheme");
    wait_for_normal_float(
        &core,
        &waiter,
        "the second :hi NormalFloat",
        group(FLOAT_FG_2, FLOAT_BG_2),
    );

    ex_command(&core, "colorscheme default");
    let builtin = nvim_normal_float(&core, &probe);
    assert!(
        builtin.bg.is_some() && builtin.bg != Some(Rgb::from_packed(FLOAT_BG_2)),
        "premise: after :colorscheme default Neovim must report a NormalFloat bg other than the \
         second :hi's #a0b0c0, so the snapshot's change is visible; Neovim reports {builtin:?}"
    );
    wait_for_normal_float(
        &core,
        &waiter,
        &format!(":colorscheme default, where Neovim reports NormalFloat {builtin:?}"),
        builtin,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A `NormalFloat` linked to another group reports that group's colours, not the link's.
#[test]
fn linked_normal_float_reports_its_targets_colours() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    ex_command(&core, "hi WolfTestFloat guifg=#123456 guibg=#654321");
    // `hi!`: a plain `hi link` leaves a group with settings of its own unlinked.
    ex_command(&core, "hi! link NormalFloat WolfTestFloat");
    ex_command(&core, "doautocmd ColorScheme");
    wait_for_normal_float(
        &core,
        &waiter,
        "NormalFloat linked to WolfTestFloat",
        group(LINKED_FG, LINKED_BG),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A cleared `NormalFloat` reports both channels unset, so each falls back to `Normal`'s. The
/// group is set first and waited for, so the clear is observed as a change.
#[test]
fn cleared_normal_float_reports_none() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    ex_command(&core, "hi NormalFloat guifg=#102030 guibg=#405060");
    ex_command(&core, "doautocmd ColorScheme");
    wait_for_normal_float(
        &core,
        &waiter,
        ":hi NormalFloat before clearing",
        group(FLOAT_FG, FLOAT_BG),
    );

    ex_command(&core, "hi clear NormalFloat");
    ex_command(&core, "doautocmd ColorScheme");
    wait_for_normal_float(
        &core,
        &waiter,
        "the cleared NormalFloat to report both channels unset",
        ThemeGroup::default(),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Under Neovim's built-in colorscheme a background flip fires no `ColorScheme`, yet the
/// snapshot's `normal_float` follows it to the light value and back, as Neovim reads it.
#[test]
fn background_flip_under_the_builtin_colorscheme_updates_normal_float() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = dir.path().join("probe.txt");

    let premises = probe_values(&core, &["exists('g:colors_name')", "&background"], &probe);
    assert_eq!(
        premises,
        ["0", "dark"],
        "premise: the core starts under Neovim's built-in colorscheme, which sets no \
         g:colors_name, in background=dark; [exists('g:colors_name'), &background] is {premises:?}"
    );
    let dark = nvim_normal_float(&core, &probe);
    wait_for_normal_float(
        &core,
        &waiter,
        &format!("the startup emit, where Neovim reports the dark NormalFloat {dark:?}"),
        dark,
    );

    core.set_background(false);
    let light = nvim_normal_float(&core, &probe);
    assert_ne!(
        light, dark,
        "premise: the built-in NormalFloat must differ between background=light and dark, or \
         the flip is invisible; Neovim reports {light:?} for both"
    );
    wait_for_normal_float(
        &core,
        &waiter,
        &format!(
            "set_background(false) with no :doautocmd, where Neovim reports the light \
             NormalFloat {light:?} and the dark one was {dark:?}"
        ),
        light,
    );

    core.set_background(true);
    wait_for_normal_float(
        &core,
        &waiter,
        &format!(
            "set_background(true) with no :doautocmd, back to the dark NormalFloat {dark:?} \
             from the light {light:?}"
        ),
        dark,
    );

    core.shutdown().expect("shutdown should be Ok");
}
