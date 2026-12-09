//! Integration tests of the one tabpage a tab's Neovim holds, driving a real, hermetic nvim (no
//! mocks) through `WOLF_NVIM_BIN`.
//!
//! The captive config's lockout keeps a typed `:tab*` command or a tabpage chord from opening or
//! switching to another tabpage, and `showtabline = 0` keeps a tabpage that a script opens past
//! the lockout from drawing a Neovim tabline, which would cost the editor a grid row.
//!
//! ## Premises about the components
//!
//! - The lockout is best-effort ([Limitations](runtime/nvim/README.md#limitations)): a typed
//!   `:lua vim.cmd.tabnew()` still opens a second tabpage and makes it current, and these tests
//!   use it to reach two tabpages. `typed_tabnew_and_the_gt_chord_are_locked_out` asserts it.
//! - Window and tabpage state arrives across several flushes and out-of-band notifications, so
//!   a case polls with a generous timeout rather than waiting for a single flush.

mod common;

use std::collections::HashSet;

use common::{ch, ex_command, poll_until, probe_values, FlushWaiter};
use wolf_core::{Snapshot, WolfCore};

/// The outer/global grid id (never carries window content; always present).
const GLOBAL_GRID: u64 = 1;

/// Expected live window count on a single-window tabpage.
const ONE_WINDOW: usize = 1;

/// Tabpage count on a freshly attached core, which is the whole subject of
/// [`the_captive_config_turns_showtabline_off_at_one_tabpage`] and the baseline
/// [`a_second_tabpage_draws_no_neovim_tabline`] compares against. Named separately
/// from [`ONE_WINDOW`] because it counts a different thing.
const ONE_TABPAGE: usize = 1;
/// Tabpage count after one scripted `tabnew` — the only count at which Neovim's
/// default `showtabline` draws anything at all.
const TWO_TABPAGES: usize = 2;

/// The value `&showtabline` must hold, as a LITERAL rather than as a reference to
/// anything in `runtime/nvim/init.lua`.
///
/// Re-typed on purpose, the `markdown_render.rs` convention: an assertion must state
/// its expectation independently, so changing the captive config's value fails this
/// test rather than moving with it.
const SHOWTABLINE_OFF: i64 = 0;

/// Marker word the ONE-tabpage `showtabline` probe echoes — the whole reading of
/// [`the_captive_config_turns_showtabline_off_at_one_tabpage`], and the baseline
/// round trip of [`a_second_tabpage_draws_no_neovim_tabline`].
///
/// Unique per probe so each poll waits for ITS OWN message rather than for a value.
/// That is what keeps every red below an assertion failure carrying the text Neovim
/// actually produced, instead of a bare `poll_until` timeout that says only that
/// something never arrived.
const TABLINE_PROBE_ONE: &str = "WOLFTABPROBEONE";

/// Marker word the SECOND probe echoes, once the second tabpage is current. See
/// [`TABLINE_PROBE_ONE`].
const TABLINE_PROBE_TWO: &str = "WOLFTABPROBETWO";

/// The command line that opens a second tabpage past the lockout, which catches only a typed
/// `:tab*` command and the tabpage chords.
const SCRIPTED_TABNEW: &str = "lua vim.cmd.tabnew()";

/// The set of live nvim WINDOW handles currently in the snapshot (the `win` field
/// of every `WinInfo`, which is keyed by grid id). Order-independent.
fn window_handles(snap: &Snapshot) -> HashSet<i64> {
    snap.windows.values().map(|w| w.win).collect()
}

/// The single window handle on a single-window tabpage, or panics if there is not
/// exactly one live window.
fn only_window_handle(core: &WolfCore) -> i64 {
    let snap = core.read_snapshot();
    let handles = window_handles(&snap);
    assert_eq!(
        handles.len(),
        ONE_WINDOW,
        "expected exactly one live window; got handles {handles:?}"
    );
    *handles.iter().next().expect("one window handle")
}

/// Waits for the initial single editor window to appear after attach.
fn wait_for_initial_window(core: &WolfCore, waiter: &FlushWaiter) {
    poll_until(
        waiter,
        "the initial editor window to appear after attach",
        || !core.read_snapshot().windows.is_empty(),
        |&ok| ok,
    );
}

/// Flattens the current toast into one string: each line's chunk texts concatenated,
/// lines joined with `\n`. `messages.rs`'s helper, re-typed here because each
/// `tests/*.rs` is its own crate.
fn toast_text(core: &WolfCore) -> String {
    let snap = core.read_snapshot();
    snap.toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Asks the captive nvim, in ONE `:echo`, how many tabpages it has and what
/// `&showtabline` is, and returns the toast text carrying the answer.
///
/// `ext_messages` is what makes this readable at all: an `:echo` lands in
/// `Snapshot.toast` (see `messages.rs`), and core exposes no option-read API. It is
/// deliberately ONE message rather than two, so both numbers describe one instant —
/// a `showtabline` of `0` reported while only one tabpage exists proves nothing.
fn tabline_probe(core: &WolfCore, waiter: &FlushWaiter, marker: &str) -> String {
    ex_command(
        core,
        &format!("echo printf('{marker} tabs=%d showtabline=%d', len(gettabinfo()), &showtabline)"),
    );
    poll_until(
        waiter,
        &format!("the {marker} :echo to surface in Snapshot.toast"),
        || toast_text(core).contains(marker),
        |&ok| ok,
    );
    toast_text(core)
}

/// Row counts of the GLOBAL grid and of `win`'s own window grid, read from ONE
/// snapshot so the pair describes a single instant.
fn grid_rows(core: &WolfCore, win: i64) -> (usize, usize) {
    let snap = core.read_snapshot();
    let global = snap
        .grids
        .get(&GLOBAL_GRID)
        .unwrap_or_else(|| {
            panic!(
                "the global grid {GLOBAL_GRID} must always be present; live grids are {:?}",
                snap.grids.keys().collect::<HashSet<_>>()
            )
        })
        .rows;
    let grid = snap.grid_for_win(win).unwrap_or_else(|| {
        panic!(
            "window {win} must resolve to a live grid to have a row count; window handles are {:?}",
            window_handles(&snap)
        )
    });
    let window = snap
        .grids
        .get(&grid)
        .unwrap_or_else(|| {
            panic!(
                "grid_for_win({win}) = {grid} must name a live grid; live grids are {:?}",
                snap.grids.keys().collect::<HashSet<_>>()
            )
        })
        .rows;
    (global, window)
}

/// **A typed `:tabnew` and the `gt` chord are locked out**: the first opens no second tabpage,
/// and the second does not leave the current one.
///
/// A tab's Neovim holds one tabpage, so the lockout cannot be seen switching away from a second
/// one unless a second exists: the case opens it with [`SCRIPTED_TABNEW`], which the lockout does
/// not catch, and asserts that it did, as a premise. `gt` from the second, and last, tabpage
/// would wrap to the first.
///
/// Each reading goes through [`probe_values`], typed after the keys it judges, so it observes
/// Neovim after those keys ran.
#[test]
fn typed_tabnew_and_the_gt_chord_are_locked_out() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    wait_for_initial_window(&core, &waiter);
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probe_dir.path().join("tabpages.txt");

    ex_command(&core, "tabnew");
    let after_typed = probe_values(&core, &["tabpagenr('$')"], &probe);
    assert_eq!(
        after_typed,
        vec![ONE_TABPAGE.to_string()],
        "after a typed `:tabnew` the captive nvim reports {after_typed:?} tabpages, where the \
         lockout must keep it at {ONE_TABPAGE}: a higher count means the typed command opened a \
         tabpage."
    );

    ex_command(&core, SCRIPTED_TABNEW);
    let after_scripted = probe_values(&core, &["tabpagenr('$')", "tabpagenr()"], &probe);
    assert_eq!(
        after_scripted,
        vec![TWO_TABPAGES.to_string(), TWO_TABPAGES.to_string()],
        "premise: after `:{SCRIPTED_TABNEW}` the captive nvim reports (tabpage count, current \
         tabpage) as {after_scripted:?}, where ({TWO_TABPAGES}, {TWO_TABPAGES}) was expected. \
         Without a second, current tabpage the `gt` assertion below cannot tell a locked chord \
         from a working one."
    );

    core.send_input(ch('g'));
    core.send_input(ch('t'));
    let after_gt = probe_values(&core, &["tabpagenr()"], &probe);
    assert_eq!(
        after_gt,
        vec![TWO_TABPAGES.to_string()],
        "after `gt` the current tabpage is {after_gt:?}, where the lockout must keep it at \
         {TWO_TABPAGES} of {TWO_TABPAGES}: 1 means the chord switched tabpages."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// **The captive config turns Neovim's own tabline off**, read at ONE tabpage —
/// where the setting draws nothing, so the reading is about the config alone.
///
/// ## Why this is a test of its own rather than the next test's first assertion
///
/// The edit that turns `showtabline` back on would make that reading panic, which
/// would stop [`a_second_tabpage_draws_no_neovim_tabline`] before it opened a second
/// tabpage, so the ROW COST that same edit produces would be observed by no test at
/// all. Split, this test names the OPTION and the next names what it COSTS.
///
/// ## Why this lives in `wolf-core` rather than in a front-end smoke
///
/// `showtabline` is a property of the SHARED captive config both front-ends
/// inherit — `runtime/nvim/init.lua` ships inside the macOS `.app` as
/// `Contents/Resources/init.lua` and is the same file this crate launches nvim
/// with. A `wolf-gnome` cage smoke could only ever observe the Linux half, and it
/// would spend compositor seconds to do it.
#[test]
fn the_captive_config_turns_showtabline_off_at_one_tabpage() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    wait_for_initial_window(&core, &waiter);

    let want = format!("{TABLINE_PROBE_ONE} tabs={ONE_TABPAGE} showtabline={SHOWTABLINE_OFF}");
    let probe = tabline_probe(&core, &waiter, TABLINE_PROBE_ONE);
    assert!(
        probe.contains(&want),
        "the captive nvim answered {probe:?}, which does not carry {want:?}. Two readings can be \
         wrong here and they mean different things. A `showtabline=1` is Neovim's DEFAULT, i.e. \
         `opt.showtabline = 0` is missing from `runtime/nvim/init.lua`: at ONE tabpage that draws \
         nothing, so nothing is broken on screen yet — `a_second_tabpage_draws_no_neovim_tabline` \
         is where the same edit costs the editor a real row. Both front-ends inherit that file, so \
         the fix is to restore the line; never a relaxation here. A `tabs=` other than \
         {ONE_TABPAGE} means this core did not start on a single tabpage, in which case the \
         reading is not about a fresh session at all."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// **A second tabpage draws NO Neovim tabline**, and therefore costs the editor
/// no row — the reason the previous test's option is set.
///
/// The lockout is best-effort, so a script can still open a second tabpage; this case
/// opens one with [`SCRIPTED_TABNEW`].
///
/// ## The artifact
///
/// Neovim's default `showtabline` is `1`: draw the tabline as soon as there is
/// more than one tabpage. Neither front-end paints grid 1 — both drive
/// `ext_messages` — so the line is INVISIBLE and still real: it costs the pane
/// grid a whole row and leaves every `WinInfo` `start_row` stale until the
/// front-end's own resize wins the row back.
///
/// ## Assertion ORDER is load-bearing
///
/// The artifact is asserted BEFORE the option is read back, which is the reverse of
/// the order the two are observed in. An option assertion placed first would panic
/// when the option is back on and take the row assertion down with it. Ordered this
/// way, this test's red IS the row cost, and the previous test's red beside it is the
/// option.
///
/// ## Assertions, classified
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | probe ONE reports ONE tabpage | PREMISE — the baseline row count must be a one-tabpage reading |
/// | 2 | probe TWO reports TWO tabpages | PREMISE — the artifact exists only at two, so the comparison is vacuous without it |
/// | 3 | grid 1's row count is unchanged | PREMISE |
/// | 4 | the WINDOW grid's row count is unchanged | **discriminator** (the artifact itself) |
/// | 5 | probe TWO reads `showtabline=0` | premise-guard for assertion 4 |
///
/// Assertion 5 is ordered after 4, so it fails alone only when `showtabline` is back on and
/// the rows do NOT move: a future Neovim paying for the tabline somewhere else, which would
/// leave assertion 4 green while the line was drawn.
///
/// Assertion 3 is stated as a premise rather than sold as a discriminator: grid 1
/// is sized by the UI attach and nvim does not resize it to make room for a tabline
/// — the tabline is drawn INSIDE it and the row is taken from the window grids
/// instead. So assertion 3 holds under BOTH settings. It is asserted because it is
/// exactly the premise assertion 4 rests on: if a future nvim ever paid for the
/// tabline out of the global grid, assertion 4 would go green while the artifact was
/// still there, and this row is what would name that.
#[test]
fn a_second_tabpage_draws_no_neovim_tabline() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    wait_for_initial_window(&core, &waiter);
    let w1 = only_window_handle(&core);

    // Probe one orders the readings first and is a premise second. Its `showtabline` value is not
    // asserted here: a panic here would mask assertion 4 (see the doc comment).
    let probe_one = tabline_probe(&core, &waiter, TABLINE_PROBE_ONE);

    // Assertion 1 (premise): one tabpage. Stopping at `showtabline=` pins the count alone, and the
    // trailing text keeps `tabs=1` from matching `tabs=10`.
    let want_one_tab = format!("{TABLINE_PROBE_ONE} tabs={ONE_TABPAGE} showtabline=");
    assert!(
        probe_one.contains(&want_one_tab),
        "the captive nvim answered {probe_one:?}, which does not carry {want_one_tab:?}. This test \
         compares a row count taken on ONE tabpage with one taken on two, so a core that started \
         on more than one makes the comparison meaningless: the baseline would ALREADY be a \
         tabline-reduced reading and assertion 4 would pass with the tabline on. Read this red as \
         \"nothing below is about `showtabline`\", not as a `showtabline` failure."
    );

    // Read both row counts after the probe's round trip, so both readings are taken at the same
    // phase: a cmdline round trip completed and nvim flushed.
    let (global_rows_before, window_rows_before) = grid_rows(&core, w1);

    ex_command(&core, SCRIPTED_TABNEW);
    poll_until(
        &waiter,
        "a fresh window, not the first tabpage's, after the scripted tabnew",
        || {
            let snap = core.read_snapshot();
            !snap.windows.is_empty() && !window_handles(&snap).contains(&w1)
        },
        |&ok| ok,
    );

    // Probe two is a full keystroke-to-flush round trip, so the new tabpage's redraw has finished.
    // Reading rows before it would race the tabline resize and let assertion 4 pass by luck.
    let probe_two = tabline_probe(&core, &waiter, TABLINE_PROBE_TWO);

    let w2 = only_window_handle(&core);
    let (global_rows_after, window_rows_after) = grid_rows(&core, w2);

    // --- Assertion 2 (PREMISE): a second tabpage really exists ------------
    let want_two_tabs = format!("{TABLINE_PROBE_TWO} tabs={TWO_TABPAGES} showtabline=");
    assert!(
        probe_two.contains(&want_two_tabs),
        "the captive nvim answered {probe_two:?}, which does not carry {want_two_tabs:?} (probe \
         ONE answered {probe_one:?}). The poll above saw a fresh window after `:{SCRIPTED_TABNEW}`, \
         so a count other than {TWO_TABPAGES} says the tabpage went away again. The artifact \
         below appears only AT two tabpages, so assertion 4 would be comparing two one-tabpage \
         readings and could not go red at all — read this as \"assertion 4 cannot be trusted \
         this run\"."
    );

    // --- Assertion 3 (PREMISE) ---------------------------------------------
    assert_eq!(
        global_rows_after, global_rows_before,
        "the global grid {GLOBAL_GRID} went from {global_rows_before} rows to {global_rows_after} \
         across the creation of a second tabpage. This is a PREMISE and not a feature claim: nvim \
         sizes grid 1 from the UI attach and draws a tabline INSIDE it, taking the row from the \
         WINDOW grids instead — which is why assertion 4 below looks at those. A change here means \
         that model no longer holds, so read this red as `assertion 4 cannot be trusted this run` \
         rather than as a `showtabline` failure."
    );

    // Assertion 4 (discriminator): ordered ahead of the option read, so a revert reddens on the row
    // the front-end pays for.
    assert_eq!(
        window_rows_after, window_rows_before,
        "the editor's window grid went from {window_rows_before} rows on the first tabpage to \
         {window_rows_after} on the second. The probes answered {probe_one:?} and {probe_two:?}. \
         A DROP of one row with `showtabline=1` in the probes is Neovim's own tabline, drawn \
         the moment a second tabpage exists: neither front-end paints grid 1, so that line is \
         invisible while still costing the editor a real row and leaving every `WinInfo` \
         `start_row` stale until the front-end's next resize. A row count that GREW means the \
         attach geometry moved under the second tabpage, since nothing in this test asks nvim for \
         a resize."
    );

    // Assertion 5 (premise guard, last): catches the option back on with the rows not moving; see
    // the doc comment's table.
    let want_off = format!("{TABLINE_PROBE_TWO} tabs={TWO_TABPAGES} showtabline={SHOWTABLINE_OFF}");
    assert!(
        probe_two.contains(&want_off),
        "with a SECOND tabpage live the captive nvim answered {probe_two:?}, which does not carry \
         {want_off:?}, while assertion 4 found the editor's window grid unchanged at \
         {window_rows_after} rows. Together the two readings say Neovim's tabline is on and is \
         being paid for somewhere this test does not look, so assertion 4 can no longer be \
         trusted as its detector."
    );

    core.shutdown().expect("shutdown should be Ok");
}
