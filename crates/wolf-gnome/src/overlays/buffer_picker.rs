//! The GNOME BUFFER-PICKER overlay for `wolf-gnome`.
//!
//! Trigger: the **`win.buffer-picker`** action — bound to **Ctrl+Shift+E** and
//! listed in the primary menu as "Buffer Picker…". Like the file picker and the
//! command palette, the chord is resolved from [`crate::actions::ACTION_TABLE`] by
//! a CAPTURE-phase controller ([`crate::shell`]), so it is guaranteed not to also
//! be forwarded to Neovim (see
//! `notes/wolf-gnome/the-accelerator-namespace.md`).
//!
//! The overlay is a search entry over the captive Neovim's `buflisted` buffers,
//! ranked by [`wolf_core::rank_buffers`]. `Esc` closes it, Up/Down move the
//! selection, and `Enter` (or a row click) switches the ACTIVE Neovim window to the
//! activated row's buffer through the fire-and-forget
//! [`WolfCore::switch_buffer`](wolf_core::WolfCore::switch_buffer), then closes.
//!
//! **The candidate set is fixed at open, so this module has no wake bridge at
//! all.** The snapshot is one `WolfCore::list_buffers` call — a BLOCKING RPC on the
//! GTK main thread — plus the live cwd, taken once in [`BufferPickerInner::open`]
//! and re-ranked synchronously per keystroke. Adding [`crate::picker`]'s
//! `async-channel` + `glib::spawn_future_local` drain plumbing "for symmetry" would
//! mean re-issuing that RPC on the typing path, i.e. up to one full `rpc_timeout`
//! budget of frozen main loop per key against a wedged Neovim. Do not add it.
//!
//! **Opening may be REFUSED, and the refusal is the point.** [`open_decision`] is
//! consulted before any widget is touched: only a core reading
//! [`Liveness::Alive`] is snapshotted, and every other reading — including the
//! absent core the window's close handler leaves behind — refuses, logs its reason
//! through [`refusal::refuse`](crate::refusal::refuse), and issues no RPC at all. It
//! shows no toast: every reading it refuses is a stalled or dead Neovim, whose overlay
//! already says why, or no core at all.
//!
//! **The guard cannot prevent the FIRST stall, and is not meant to.** While the
//! core still reads `Alive` nothing has observed a wedge, so the first press is
//! what discovers it: it burns one `rpc_timeout` budget, marks the core
//! `NotResponding` and raises the stall overlay. What the guard prevents is the
//! repeat freeze — every later press, and every press against a `Dead` core, costs
//! nothing. Do not "strengthen" it into something that can never raise a stall.
//!
//! Liveness is NOT re-checked after the snapshot call returns. After a timeout the
//! overlay opens with zero rows for one frame and `shell::apply_overlay`'s
//! hidden→visible transition closes it as it raises the stall overlay.
//!
//! Its pure, display-free seams are [`open_decision`], [`initial_selection`],
//! [`switch_target`] and [`row_label`], unit-tested below. The widget is a
//! [`crate::overlay_list::OverlayList`], which owns the keys, the selection and the
//! scrolling; [`initial_selection`] is the opening selection this overlay gives it,
//! because it is the one selection rule the file picker and the command palette do
//! not share.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(doc)]
use wolf_core::WolfCore;
use wolf_core::{rank_buffers, BufInfo, BufferRow, Liveness};

use crate::overlay_list::{Activation, FocusTarget, ListHeight, ListParts, OverlayList};
use crate::refusal;
use crate::tab_view::{with_core, CoreSource};

/// The maximum number of ranked rows shown in the buffer list.
const BUFFER_MAX_ROWS: usize = 200;

/// The marker appended to a MODIFIED buffer's row label by [`row_label`].
const MODIFIED_SUFFIX: &str = " •";

/// What pressing Ctrl+Shift+E does, given the captive Neovim's health.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenDecision {
    /// Snapshot the captive nvim's listed buffers (one blocking RPC) and show
    /// the overlay.
    Snapshot,
    /// Do not open, and do not issue the RPC; the string names why, as a
    /// mid-sentence clause (the [`crate::command_action`] / [`crate::palette`]
    /// convention).
    Refuse(&'static str),
}

/// Whether the buffer picker may open, given the core's liveness reading (or
/// `None` when there is no core at all).
///
/// TOTAL by construction: the implementation is a `match` over `Option<Liveness>`
/// with **no `_` arm**, so a newly appended [`Liveness`] variant fails to compile
/// here rather than silently inheriting whichever behaviour a catch-all had.
///
/// `Option<Liveness>` — not `Liveness` — is the input type precisely so the absent
/// core is a CLASSIFIED arm rather than an early return at the call site, which no
/// headless test could see.
///
/// Only [`Liveness::Alive`] is snapshotted. The snapshot is a blocking RPC on the
/// GTK main thread, so issuing one against a core already known to be wedged
/// freezes the window for a full timeout budget on every press, and one against a
/// dead handle is not reliably fast either. See the module docs for why this cannot
/// prevent the FIRST stall.
#[must_use]
pub fn open_decision(liveness: Option<Liveness>) -> OpenDecision {
    match liveness {
        Some(Liveness::Alive) => OpenDecision::Snapshot,
        Some(Liveness::NotResponding) => OpenDecision::Refuse(
            "the captive Neovim is already known not to be responding, and the candidate snapshot \
             is a blocking RPC that would freeze the window for another full timeout budget",
        ),
        Some(Liveness::Dead) => OpenDecision::Refuse(
            "the captive Neovim has died, so there is no buffer list to ask for and an RPC \
             against a dead handle is not reliably fast",
        ),
        None => OpenDecision::Refuse(
            "the core has already been taken out by the window's close handler, so there is \
             nothing left to ask",
        ),
    }
}

/// Which row the FIRST refresh after an open preselects: `min(1, n_rows - 1)`, and
/// `None` for an empty list.
///
/// **This is the one selection rule the overlays do NOT share.** The file
/// picker and the command palette preselect row 0, because their top row is their
/// best match. Here row 0 is the buffer the user is ALREADY in — `rank_buffers`
/// sorts by `lastused` DESC — so preselecting it would make a bare `Enter` on the
/// empty-query open appear to do nothing. Row 1 is the most-recently-used OTHER
/// buffer, which is what makes Ctrl+Shift+E ⏎ a telescope-style "switch back".
///
/// Only the first open uses this; every LATER refresh falls through to
/// [`restored_index`](crate::overlay_list::restored_index).
#[must_use]
pub(crate) fn initial_selection(n_rows: usize) -> Option<usize> {
    if n_rows == 0 {
        None
    } else {
        Some(1.min(n_rows - 1))
    }
}

/// What `Enter` does on `row`, as one total function: the `(win, bufnr)` pair to
/// switch, or `None` for "do nothing at all".
///
/// `row` is the one the list resolved through
/// [`activation_index`](crate::overlay_list::activation_index), so zero rows never
/// reach this and an absent / negative / out-of-range selection is the top row.
///
/// **An `active_win` of `Some(0)` is refused as firmly as `None` is.** That is
/// `wolf-ffi`'s rule (`WolfCoreHandle::switch_buffer` resolves
/// `active_win.unwrap_or(0)` and no-ops on `0`) and it must not be dropped here: an
/// `InputEvent::SwitchBuffer { win: 0 }` would bind the switch into whichever
/// window Neovim happens to consider current, replacing a buffer in a pane the user
/// never selected.
#[must_use]
pub fn switch_target(row: &BufferRow, active_win: Option<i64>) -> Option<(i64, i64)> {
    let win = active_win.filter(|win| *win != 0)?;
    Some((win, row.bufnr))
}

/// The label one row draws: the ranked `display`, plus [`MODIFIED_SUFFIX`] when the
/// buffer has unsaved changes.
///
/// The suffix is DISPLAY-ONLY and is never the string the query is ranked against:
/// [`rank_buffers`] ranks [`BufferRow::display`], which core computes. Appending it
/// to the ranked string instead would let a query match the marker.
#[must_use]
pub(crate) fn row_label(row: &BufferRow) -> String {
    if row.modified {
        format!("{}{MODIFIED_SUFFIX}", row.display)
    } else {
        row.display.clone()
    }
}

/// The buffer picker's snapshot, taken ONCE at [`BufferPickerInner::open`] and ranked
/// by every refresh of that open.
///
/// It is deliberately NOT cleared when the list closes: the next `open` overwrites
/// both fields before anything reads them. Clearing them "for tidiness" would only
/// add a window in which a stale, empty vector is what a reader finds.
#[derive(Default)]
struct Snapshot {
    /// The listed buffers. See the module docs: re-taking this means re-issuing a
    /// blocking RPC.
    buffers: Vec<BufInfo>,
    /// The captive nvim's working directory as of the same snapshot, which is what
    /// [`rank_buffers`] projects each absolute buffer name against.
    cwd: Option<PathBuf>,
}

/// The buffer picker's shared state. All access happens on the single GTK main
/// thread, so `RefCell` (not a `Mutex`) is sufficient.
struct BufferPickerInner {
    /// The list the picker draws its rows in.
    list: OverlayList<BufferRow>,
    /// The snapshot the list's row source ranks.
    snapshot: Rc<RefCell<Snapshot>>,
    /// Resolves the SELECTED tab's core, whose buffers the picker lists and
    /// switches. The picker closes on every tab switch, so one open never spans two.
    core: CoreSource,
}

impl BufferPickerInner {
    /// Opens the picker: decides whether it may open at all, snapshots the listed
    /// buffers and the cwd, then opens the list, whose first refresh selects
    /// [`initial_selection`]'s row. No-op if already open.
    ///
    /// **Nothing is shown until the blocking call has returned, and a refusal
    /// touches no widget at all**, so a refused chord never flashes an overlay. The
    /// liveness read and the snapshot each take their own short core borrow, per
    /// this crate's borrow discipline.
    fn open(&self) {
        if self.list.is_open() {
            return;
        }
        let liveness = with_core(&self.core, |core| core.liveness());
        match open_decision(liveness) {
            OpenDecision::Refuse(reason) => {
                refusal::refuse(
                    (self.core)().as_ref(),
                    &format!("buffer picker not opened: {reason}"),
                );
                return;
            }
            OpenDecision::Snapshot => {}
        }

        // A blocking RPC, one of those notes/wolf-gnome/crash-and-stall-recovery.md lists.
        // The cwd read is RPC-free, under a borrow of its own.
        let snapshot = with_core(&self.core, |core| (core.list_buffers(), core.live_cwd()));
        let Some((buffers, cwd)) = snapshot else {
            return;
        };
        *self.snapshot.borrow_mut() = Snapshot { buffers, cwd };

        self.list.open();
    }
}

/// Switches the ACTIVE Neovim window to `row`'s buffer and has the list close. When
/// [`switch_target`] refuses, nothing is sent and the picker stays open.
///
/// SEND then CLOSE, like the file picker. The palette inverts that order because
/// a dispatched `CloseWindow` destroys the widget synchronously; nothing here
/// can, since [`WolfCore::switch_buffer`](wolf_core::WolfCore::switch_buffer) is
/// fire-and-forget.
///
/// `active_win` is bound in a statement of its own so the `SnapshotReadGuard` is
/// dropped before anything else touches the core (the
/// `shell::AppShell::read_active_win` idiom: a re-entrant read can deadlock behind a queued
/// writer).
fn switch_to_row(core: &CoreSource, row: &BufferRow) -> Activation {
    let Some(active_win) = with_core(core, |core| {
        let snapshot = core.read_snapshot();
        snapshot.active_win
    }) else {
        return Activation::Stay;
    };
    let Some((win, bufnr)) = switch_target(row, active_win) else {
        return Activation::Stay;
    };
    with_core(core, |core| core.switch_buffer(win, bufnr));
    Activation::Close
}

/// A handle to the built buffer picker, used by the shell to drive it (the
/// `win.buffer-picker` action, close-on-shutdown, the one-overlay-at-a-time rule)
/// and to query whether it currently owns the keyboard (so key forwarding to the
/// core can be suppressed).
#[derive(Clone)]
pub struct BufferPickerHandle {
    inner: Rc<BufferPickerInner>,
}

impl BufferPickerHandle {
    /// Opens the picker (idempotent), snapshotting the listed buffers — unless
    /// [`open_decision`] refuses, in which case it does nothing but log its reason
    /// through [`refusal::refuse`], with no toast: it refuses only a stalled or dead
    /// Neovim, whose overlay already says why, or no core at all.
    pub fn open(&self) {
        self.inner.open();
    }

    /// Closes the picker (idempotent), returning focus to the editor.
    pub fn close(&self) {
        self.inner.list.close();
    }

    /// Whether the picker is currently open. The app uses this to decide whether to
    /// forward keys to the core (it must not while the picker has focus).
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.inner.list.is_open()
    }
}

/// Builds the buffer-picker widgets as an overlay child of `overlay`, wires all
/// signals, and returns a [`BufferPickerHandle`]. The picker starts hidden; call
/// [`BufferPickerHandle::open`] (which the `win.buffer-picker` action does) to show
/// it.
///
/// `area` resolves the focus-return widget at CLOSE time — the SELECTED tab's
/// cmdline strip, never a pane drawing area (`notes/wolf-gnome/window-structure.md`).
/// See [`FocusTarget`] for why it is a closure.
#[must_use]
pub fn build(overlay: &gtk::Overlay, area: FocusTarget, core: CoreSource) -> BufferPickerHandle {
    let snapshot = Rc::new(RefCell::new(Snapshot::default()));

    let source = {
        let snapshot = Rc::clone(&snapshot);
        Box::new(move |query: &str| {
            // The snapshot borrow is held for the ranking call and nothing else. Issues no RPC.
            let snapshot = snapshot.borrow();
            rank_buffers(
                &snapshot.buffers,
                snapshot.cwd.as_deref(),
                query,
                BUFFER_MAX_ROWS,
            )
        })
    };
    let activate = {
        let core = core.clone();
        Box::new(move |row: BufferRow| switch_to_row(&core, &row))
    };
    let list = OverlayList::build(
        overlay,
        ListParts {
            area,
            height: ListHeight::Natural,
            open_selection: initial_selection,
            source,
            label: row_label,
            activate,
            on_close: None,
            placeholder: None,
        },
    );

    BufferPickerHandle {
        inner: Rc::new(BufferPickerInner {
            list,
            snapshot,
            core,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::HashSet;
    use std::path::Path;

    use wolf_core::{rank_buffers, BufInfo, BufferRow, Liveness, NO_NAME};

    // === The whole input domain of `open_decision` ===

    /// Every liveness state the core can report. Mirrors
    /// `liveness_ui::tests::ALL_LIVENESS`, which is the other total table over
    /// this enum.
    const ALL_LIVENESS: [Liveness; 3] = [Liveness::Alive, Liveness::NotResponding, Liveness::Dead];

    /// Every input [`open_decision`] is total over: the three liveness readings
    /// plus the ABSENT core (`None`), which a tab's `CoreCell`
    /// yields once its core has been taken out.
    ///
    /// `None` is a CLASSIFIED arm rather than an early return at the call site
    /// precisely so it appears in this table; a `let Some(core) = …else { return }`
    /// would be invisible to every test in this module.
    const ALL_OPEN_INPUTS: [Option<Liveness>; 4] = [
        Some(Liveness::Alive),
        Some(Liveness::NotResponding),
        Some(Liveness::Dead),
        None,
    ];

    /// What an [`OpenCase`] row expects [`open_decision`] to return.
    ///
    /// The refusal is matched on its CLASS, not on its reason string: the reasons
    /// are documentation, and their real contract (non-empty, distinct,
    /// clause-shaped) is asserted by [`refuse_reasons_are_distinct_and_non_empty`]
    /// — the `palette::tests::WantAction` precedent.
    #[derive(Clone, Copy)]
    enum WantOpen {
        /// `OpenDecision::Snapshot` — the blocking `list_buffers` RPC is issued.
        Snapshot,
        /// `OpenDecision::Refuse(_)` — no RPC, no overlay.
        Refuse,
    }

    /// One `open_decision` table row.
    struct OpenCase {
        desc: &'static str,
        liveness: Option<Liveness>,
        want: WantOpen,
    }

    /// Pins the open decision for every reading the core can produce: only a LIVE
    /// core is snapshotted, and every other input refuses without issuing the RPC.
    ///
    /// The row-count assertion is what makes the table non-vacuous: the domain is
    /// the three liveness states plus the absent core, so a row that quietly went
    /// missing cannot hide behind the three that remain.
    #[test]
    fn open_decision_table() {
        let cases = [
            OpenCase {
                desc: "a live core is snapshotted: this is the only arm that issues the RPC",
                liveness: Some(Liveness::Alive),
                want: WantOpen::Snapshot,
            },
            OpenCase {
                desc: "a wedged core refuses: blocking on it is the entire hazard",
                liveness: Some(Liveness::NotResponding),
                want: WantOpen::Refuse,
            },
            OpenCase {
                desc: "a dead core refuses: an RPC against a dead handle is not reliably fast",
                liveness: Some(Liveness::Dead),
                want: WantOpen::Refuse,
            },
            OpenCase {
                desc: "no core at all (post-shutdown) refuses: there is nothing to ask",
                liveness: None,
                want: WantOpen::Refuse,
            },
        ];

        assert_eq!(
            ALL_OPEN_INPUTS.len(),
            ALL_LIVENESS.len() + 1,
            "ALL_OPEN_INPUTS must hold one entry per liveness state plus the absent core \
             ({} + 1), but holds {}. The two consts drove apart, so the table below is no longer \
             measured against the real input domain and a whole arm of `open_decision` could go \
             unclassified.",
            ALL_LIVENESS.len(),
            ALL_OPEN_INPUTS.len()
        );
        assert_eq!(
            cases.len(),
            ALL_OPEN_INPUTS.len(),
            "the open_decision table must carry exactly one row per input `open_decision` is \
             total over: {} rows (three liveness readings plus the absent core), not {}. A missing \
             row means an arm nothing checks — and the arm most likely to be dropped is \
             NotResponding, whose refusal is the only thing that stops every later Ctrl+Shift+E \
             re-blocking the GTK main loop against a wedged Neovim.",
            ALL_OPEN_INPUTS.len(),
            cases.len()
        );

        for case in &cases {
            let got = open_decision(case.liveness);
            match case.want {
                WantOpen::Snapshot => assert!(
                    matches!(got, OpenDecision::Snapshot),
                    "case: {} — open_decision({:?}) returned {got:?}, but this input MUST be \
                     Snapshot. A refusal here makes Ctrl+Shift+E do nothing at all on a perfectly \
                     healthy editor, and prints a reason for a hazard that is not present.",
                    case.desc,
                    case.liveness
                ),
                WantOpen::Refuse => assert!(
                    matches!(got, OpenDecision::Refuse(_)),
                    "case: {} — open_decision({:?}) returned {got:?}, but this input MUST refuse. \
                     A Snapshot here issues `WolfCore::list_buffers` — a BLOCKING RPC on the GTK \
                     main thread — against a core that is known not to answer: every press of \
                     Ctrl+Shift+E then freezes the window for a full `rpc_timeout` budget, which \
                     is the exact regression this guard exists to prevent.",
                    case.desc,
                    case.liveness
                ),
            }
        }
    }

    /// The rule stated over the WHOLE domain rather than over one table row, so a
    /// failure names the rule instead of quoting an index. Mirrors
    /// `liveness_ui::tests::only_dead_auto_restarts`.
    #[test]
    fn only_a_live_core_is_snapshotted() {
        let mut snapshotting: Vec<Option<Liveness>> = Vec::new();
        for input in ALL_OPEN_INPUTS {
            if matches!(open_decision(input), OpenDecision::Snapshot) {
                snapshotting.push(input);
            }
        }

        let expected = [Some(Liveness::Alive)];
        assert_eq!(
            snapshotting.as_slice(),
            expected.as_slice(),
            "exactly ONE of the four inputs may be snapshotted — a core reading Alive. An EXTRA \
             entry means a blocking `list_buffers` is issued against a core already known to be \
             wedged or dead, so every Ctrl+Shift+E after the first stall re-freezes the main loop. \
             An entry MISSING means the picker can never open at all, since Alive is the only \
             state a healthy editor ever reports."
        );
    }

    /// Whether `reason` opens like a SENTENCE (`Xy…`) rather than as a mid-sentence
    /// clause. Copied from `palette.rs`'s helper of the same name, including its
    /// deliberate allowance for an ALL-CAPS opener such as `GNOME`.
    fn is_sentence_cased(reason: &str) -> bool {
        let mut chars = reason.chars();
        let (Some(first), Some(second)) = (chars.next(), chars.next()) else {
            return false;
        };
        first.is_uppercase() && second.is_lowercase()
    }

    /// The three refusal reasons are non-empty, mutually DISTINCT, and read as a
    /// mid-sentence clause.
    ///
    /// Distinctness is the load-bearing half, for the same reason it is in
    /// `command_action::unimplemented_reasons_are_distinct_and_non_empty`: the
    /// reason is the whole of what a reader sees when the chord does nothing, and
    /// two arms sharing a string make "the editor is wedged" indistinguishable
    /// from "the editor has crashed" — two states with completely different
    /// routes back.
    #[test]
    fn refuse_reasons_are_distinct_and_non_empty() {
        let probes = [
            (
                "a wedged (NotResponding) core",
                Some(Liveness::NotResponding),
            ),
            ("a dead core", Some(Liveness::Dead)),
            ("an absent core, after shutdown took it out", None),
        ];

        let mut seen: HashSet<&'static str> = HashSet::new();
        for (source, liveness) in probes {
            let decision = open_decision(liveness);
            let OpenDecision::Refuse(reason) = decision else {
                panic!(
                    "{source} produced {decision:?} rather than a refusal, so this test cannot \
                     check the reason it exists to check. Either that arm now snapshots (in which \
                     case `open_decision_table` and `only_a_live_core_is_snapshotted` are also \
                     red, and one of them is the finding) or the probe no longer selects the arm \
                     it names."
                )
            };

            assert!(
                !reason.trim().is_empty(),
                "the refusal reason for {source} is empty. It is printed as \
                 \"wolf-gnome: buffer picker not opened: {{reason}}\", so an empty one makes a \
                 deliberate refusal indistinguishable from a chord that silently did nothing."
            );
            assert!(
                !is_sentence_cased(reason),
                "the refusal reason for {source} is sentence-cased ({reason:?}). It is \
                 interpolated MID-SENTENCE into the printed diagnostic, exactly as \
                 `command_action.rs`'s and `palette.rs`'s reasons are, so it must start lowercase \
                 (an ALL-CAPS proper noun such as \"GNOME\" is fine)."
            );
            assert!(
                seen.insert(reason),
                "the refusal reason for {source} ({reason:?}) duplicates another arm's reason. \
                 The reasons must be DISTINCT so the printed line names the real cause: a wedged \
                 Neovim is recoverable and a dead one is not, and an absent core means the window \
                 is already tearing down. One shared string collapses all three into a message \
                 that cannot be acted on."
            );
        }
    }

    // === initial_selection ===

    /// One `initial_selection` table row.
    struct InitialCase {
        desc: &'static str,
        n_rows: usize,
        expected: Option<usize>,
    }

    /// Which row the FIRST refresh after `open` preselects.
    ///
    /// This is the one selection rule the overlays do NOT share, and the
    /// reason is the whole point of a buffer picker: row 0 is the buffer the user
    /// is already in, so a bare `Enter` on the empty-query open must switch to the
    /// most-recently-used OTHER buffer, which is `min(1, n_rows - 1)`.
    #[test]
    fn initial_selection_table() {
        let cases = [
            InitialCase {
                desc: "no rows => nothing to preselect, and Enter must be a true no-op",
                n_rows: 0,
                expected: None,
            },
            InitialCase {
                desc: "exactly one row (only the current buffer) => that row, clamped",
                n_rows: 1,
                expected: Some(0),
            },
            InitialCase {
                desc: "two rows => row 1, the most-recently-used OTHER buffer",
                n_rows: 2,
                expected: Some(1),
            },
            InitialCase {
                desc: "five rows => still row 1; it is min(1, n-1), never a deeper index",
                n_rows: 5,
                expected: Some(1),
            },
        ];

        for case in &cases {
            assert_eq!(
                initial_selection(case.n_rows),
                case.expected,
                "case: {} — initial_selection({}) must be {:?}. With zero rows a Some here makes \
                 the first refresh select into an empty ListBox; with rows present a None leaves \
                 the overlay open with nothing selected, so a bare Enter does nothing.",
                case.desc,
                case.n_rows,
                case.expected
            );
        }

        // The rule over every list long enough to bite: `restored_index(true, None, n)` (always row 0)
        // would reopen the buffer you are already in instead of switching.
        for n_rows in 2..=8 {
            assert_ne!(
                initial_selection(n_rows),
                Some(0),
                "initial_selection({n_rows}) preselected row 0. Row 0 is the buffer the user is \
                 ALREADY in (rank_buffers sorts by lastused DESC), so a bare Enter would switch \
                 to the current buffer and the chord would appear to do nothing at all. Whenever \
                 there are two or more rows the preselection must be row 1."
            );
            assert_eq!(
                initial_selection(n_rows),
                Some(1),
                "initial_selection({n_rows}) must be Some(1) for every list of two or more rows: \
                 the rule is min(1, n - 1), so the count past two changes nothing."
            );
        }
    }

    // === switch_target ===

    /// The `bufnr` of the row [`switch_target_table`] switches to.
    ///
    /// Equal neither to [`FIXTURE_WIN`] nor to `0`, so a result that swapped the
    /// tuple's two halves, or passed the window through as the buffer, fails the
    /// table instead of passing it.
    const FIXTURE_BUFNR: i64 = 7;

    /// The `active_win` handle the switching row passes in. Not `0`, which
    /// `switch_target` must refuse.
    const FIXTURE_WIN: i64 = 1000;

    /// One `switch_target` table row.
    struct SwitchCase {
        desc: &'static str,
        active_win: Option<i64>,
        expected: Option<(i64, i64)>,
    }

    /// Pins what `Enter` does on the row the list resolved, for every active window the
    /// snapshot can hand in.
    #[test]
    fn switch_target_table() {
        let row = BufferRow {
            bufnr: FIXTURE_BUFNR,
            display: "fixture0.md".to_string(),
            modified: false,
        };
        let cases = [
            SwitchCase {
                desc: "an active window => the row's buffer, into that window",
                active_win: Some(FIXTURE_WIN),
                expected: Some((FIXTURE_WIN, FIXTURE_BUFNR)),
            },
            SwitchCase {
                desc: "no active window in the snapshot => nothing to switch",
                active_win: None,
                expected: None,
            },
            SwitchCase {
                desc: "an active window of 0 => refused, exactly as wolf-ffi refuses it",
                active_win: Some(0),
                expected: None,
            },
        ];

        for case in &cases {
            let got = switch_target(&row, case.active_win);
            assert_eq!(
                got, case.expected,
                "case: {} — switch_target(<row bufnr {FIXTURE_BUFNR}>, active_win = {:?}) \
                 returned {got:?}, expected {:?}. With an active_win of None or 0 a Some here \
                 is a hazard: wolf-ffi resolves `active_win.unwrap_or(0)` and no-ops on 0 \
                 precisely because a window handle of 0 would bind the switch into whichever \
                 window Neovim happens to consider current, so the user's buffer would be \
                 replaced in a pane they never selected. With a usable active_win a None here \
                 makes Enter switch nothing.",
                case.desc, case.active_win, case.expected
            );
        }
    }

    // === row_label ===

    /// One `row_label` table row.
    struct LabelCase {
        desc: &'static str,
        display: &'static str,
        modified: bool,
    }

    /// The label a row draws: the ranked `display`, plus [`MODIFIED_SUFFIX`] when
    /// and only when the buffer is modified.
    ///
    /// The suffix is DISPLAY-ONLY and is never part of the string the query is
    /// ranked against — `rank_buffers` ranks `BufferRow::display`, computed in
    /// core — so the expectations below are always the display plus a suffix,
    /// never a relabelled display.
    #[test]
    fn row_label_table() {
        let cases = [
            LabelCase {
                desc: "an unmodified file row is its display, verbatim",
                display: "notes/todo.md",
                modified: false,
            },
            LabelCase {
                desc: "a modified file row carries the marker",
                display: "notes/todo.md",
                modified: true,
            },
            LabelCase {
                desc: "the unnamed-buffer placeholder passes through unchanged",
                display: NO_NAME,
                modified: false,
            },
            LabelCase {
                desc: "the unnamed-buffer placeholder still takes the marker when modified",
                display: NO_NAME,
                modified: true,
            },
        ];

        // An empty suffix would make `modified: true` and `false` identical strings, and every row below
        // would pass with the marker deleted.
        assert!(
            !MODIFIED_SUFFIX.is_empty(),
            "MODIFIED_SUFFIX is empty, so a modified buffer's row is drawn exactly like an \
             unmodified one — the user has no way to see unsaved work from the picker — and every \
             row of this table would pass with the suffix logic deleted entirely."
        );

        for case in &cases {
            let row = BufferRow {
                bufnr: FIXTURE_BUFNR,
                display: case.display.to_string(),
                modified: case.modified,
            };
            let got = row_label(&row);
            let expected = if case.modified {
                format!("{}{MODIFIED_SUFFIX}", case.display)
            } else {
                case.display.to_string()
            };

            assert_eq!(
                got, expected,
                "case: {} — row_label for display {:?} (modified = {}) produced {got:?}, expected \
                 {expected:?}. The label must START with the ranked display and add nothing but \
                 the modified marker: a row whose text is not the display the query was matched \
                 against reads as though the picker selected a different buffer.",
                case.desc, case.display, case.modified
            );
            assert!(
                got.starts_with(case.display),
                "case: {} — row_label produced {got:?}, which does not begin with the row's own \
                 display {:?}. The suffix is appended; it never replaces or reformats the display.",
                case.desc,
                case.display
            );
            assert_eq!(
                got.contains(MODIFIED_SUFFIX),
                case.modified,
                "case: {} — row_label produced {got:?}; the modified marker {MODIFIED_SUFFIX:?} \
                 must be present for a modified buffer and ABSENT otherwise. A marker on every row \
                 is the same as no marker at all.",
                case.desc
            );
        }
    }

    // === The cage smoke's premise, made executable in the fast suite ===

    /// The buffer-picker cage smoke's TARGET file (its `BUFPICK_FILE_TARGET`) —
    /// the one `BUFPICK_QUERY` must select, opened FIRST in the scenario.
    ///
    /// The four consts below are duplicated from `tests/smoke_headless/editor.rs` rather
    /// than shared, because that binary is a separate crate — the
    /// `palette.rs::SMOKE_QUERY` precedent.
    /// [`buffer_rows_for_the_smoke_query_select_exactly_the_target`] is what keeps
    /// the two from drifting: it proves in the FAST suite that this query still
    /// selects exactly this row out of exactly this buffer list, so a ranking or
    /// ordering change reddens `cargo test -p wolf-gnome` in seconds instead of
    /// making a fifteen-second cage smoke stochastic.
    const SMOKE_TARGET: &str = "bpzulu.md";

    /// The smoke's PRESELECT file (its `BUFPICK_FILE_PRESELECT`), opened SECOND —
    /// so it is row 1 of the empty-query list and therefore the row
    /// [`initial_selection`] picks. A picker that ignored the query entirely would
    /// activate this one.
    const SMOKE_PRESELECT: &str = "bpyankee.md";

    /// The smoke's CURRENT file (its `BUFPICK_FILE_CURRENT`), opened THIRD — the
    /// buffer showing when the chord fires, and therefore row 0.
    const SMOKE_CURRENT: &str = "bpxray.md";

    /// The startup buffer the captive Neovim always has open. Not a smoke const:
    /// it is here so the fixture is the FOUR-buffer list the scenario really
    /// produces rather than a three-buffer idealisation.
    const SMOKE_STARTUP: &str = "Untitled.md";

    /// The query the smoke types into the buffer picker's search entry (its
    /// `BUFPICK_QUERY`).
    const SMOKE_QUERY: &str = "bpzulu";

    /// A stand-in for the smoke's temp working directory, so `rank_buffers`
    /// projects each absolute buffer name down to its basename exactly as it does
    /// under `cage`.
    const SMOKE_CWD: &str = "/w/project";

    /// The four buffers the smoke's captive Neovim holds when the chord fires, in
    /// the order the scenario `:e`s them.
    ///
    /// `lastused` is a WHOLE-SECOND unix timestamp, so the fixture gives the four
    /// buffers distinct, increasing seconds. That is what the scenario's `MRU_GAP`
    /// sleep buys: three `:e`s inside one second would all tie, `rank_buffers`
    /// would fall back to `bufnr` ASC, and the order would INVERT — which is
    /// exactly what the smoke's readback premise exists to catch at run time and
    /// what this fixture models here.
    fn smoke_buffers() -> Vec<BufInfo> {
        [
            (1_i64, SMOKE_STARTUP, 1_000_i64),
            (2, SMOKE_TARGET, 1_002),
            (3, SMOKE_PRESELECT, 1_004),
            (4, SMOKE_CURRENT, 1_006),
        ]
        .into_iter()
        .map(|(bufnr, name, lastused)| BufInfo {
            bufnr,
            name: format!("{SMOKE_CWD}/{name}"),
            lastused,
            modified: false,
        })
        .collect()
    }

    /// The cage smoke's premise, made executable: with the scenario's four buffers
    /// in the scenario's MRU order, the empty-query list opens on the CURRENT file
    /// with the PRESELECT file at row 1, the target is neither of those, and the
    /// typed query narrows the list to exactly the target.
    ///
    /// Every clause is load-bearing for the smoke's discriminator. The smoke
    /// asserts that the target's heading is on screen and the preselect's is not.
    /// If the target were row 0 or row 1, a picker that ignored the query entirely
    /// would still activate it and the smoke would pass forever without the
    /// filtering ever working; if the query matched two rows, which one `Enter`
    /// activated would depend on ranking tie-breaks.
    #[test]
    fn buffer_rows_for_the_smoke_query_select_exactly_the_target() {
        let buffers = smoke_buffers();
        let cwd = Path::new(SMOKE_CWD);

        let target_bufnr = buffers
            .iter()
            .find(|buf| buf.name.ends_with(SMOKE_TARGET))
            .map(|buf| buf.bufnr)
            .unwrap_or_else(|| {
                panic!(
                    "the fixture holds no buffer named {SMOKE_TARGET:?}, so this test cannot check \
                     the smoke premise it exists to check. `smoke_buffers` and the SMOKE_* consts \
                     drifted apart."
                )
            });

        // --- The unfiltered list: the MRU order the smoke's readback asserts ---
        let unfiltered = rank_buffers(&buffers, Some(cwd), "", BUFFER_MAX_ROWS);
        let displays: Vec<&str> = unfiltered.iter().map(|row| row.display.as_str()).collect();

        assert!(
            unfiltered.len() > 1,
            "the empty-query list holds {} row(s), so there is nothing for the query to narrow \
             DOWN to and the \"exactly one row\" assertion below would hold even with the ranking \
             deleted. Rows were: {displays:?}",
            unfiltered.len()
        );
        assert_eq!(
            unfiltered.len(),
            buffers.len(),
            "the empty query returned {} row(s) for {} listed buffers. `rank_buffers` must return \
             ALL buffers MRU-first for an empty query — the buffer the user is currently in \
             included — so a short list here means candidates are being dropped before the picker \
             ever ranks them, and the smoke's premise is measured against a different list than \
             the one the app shows. Rows were: {displays:?}",
            unfiltered.len(),
            buffers.len()
        );
        assert_eq!(
            displays.first().copied(),
            Some(SMOKE_CURRENT),
            "row 0 of the empty-query list is {:?}, not the CURRENT file {SMOKE_CURRENT:?}. \
             `rank_buffers` sorts by lastused DESC, so the buffer opened last must be row 0. If \
             this fails, the sort order changed (or the fixture's timestamps stopped increasing in \
             scenario order) and the smoke's readback premise would fail under cage for the same \
             reason. Rows were: {displays:?}",
            displays.first()
        );
        assert_eq!(
            displays.get(1).copied(),
            Some(SMOKE_PRESELECT),
            "row 1 of the empty-query list is {:?}, not the PRESELECT file {SMOKE_PRESELECT:?}. \
             Row 1 is the row `initial_selection` preselects, so it is the row a picker that \
             ignored the typed query would activate — the smoke's must-NOT-contain assertion is \
             written against exactly this file's heading. Rows were: {displays:?}",
            displays.get(1)
        );
        assert_eq!(
            initial_selection(unfiltered.len()),
            Some(1),
            "`initial_selection` does not preselect row 1 for a {}-row list, so the row a \
             query-ignoring picker would activate is no longer {SMOKE_PRESELECT:?} and the cage \
             smoke's must-NOT-contain term names the wrong file.",
            unfiltered.len()
        );

        let target_index = displays
            .iter()
            .position(|display| *display == SMOKE_TARGET)
            .unwrap_or_else(|| {
                panic!(
                    "the empty-query list does not contain the target {SMOKE_TARGET:?} at all, so \
                     the query below could not select it however well the ranking worked. Rows \
                     were: {displays:?}"
                )
            });
        assert!(
            target_index >= 2,
            "the target {SMOKE_TARGET:?} is at index {target_index} of the empty-query list, but \
             it must be at index 2 or later. At index 0 or 1 it is the row `initial_selection` \
             would preselect, so a picker that IGNORED the typed query entirely would still \
             activate it and the cage smoke would pass permanently while proving nothing about \
             filtering. Rows were: {displays:?}"
        );

        // --- The query itself -------------------------------------------------
        let ranked = rank_buffers(&buffers, Some(cwd), SMOKE_QUERY, BUFFER_MAX_ROWS);
        let ranked_displays: Vec<&str> = ranked.iter().map(|row| row.display.as_str()).collect();

        assert_eq!(
            ranked.len(),
            1,
            "`rank_buffers` returned {} row(s) for the smoke's query {SMOKE_QUERY:?}, not exactly \
             one. `rank_matches` keeps every entry the query is a case-insensitive SUBSEQUENCE of, \
             so a second match makes which buffer `Enter` activates depend on ranking tie-breaks \
             and the cage smoke stochastic rather than red. Rows were: {ranked_displays:?}",
            ranked.len()
        );
        assert_eq!(
            ranked_displays.first().copied(),
            Some(SMOKE_TARGET),
            "the sole row matching {SMOKE_QUERY:?} is {:?}, not the target {SMOKE_TARGET:?}. The \
             smoke asserts that file's HEADING is on screen after Enter, so a different row here \
             means the smoke's positive assertion names a file the picker would never open.",
            ranked_displays.first()
        );
        assert_eq!(
            ranked[0].bufnr, target_bufnr,
            "the sole row matching {SMOKE_QUERY:?} carries bufnr {}, not the target's {target_bufnr}. \
             `switch_target` sends exactly this number to Neovim, so a mismatch switches the pane \
             to some other buffer while the row on screen still reads {SMOKE_TARGET:?}.",
            ranked[0].bufnr
        );
    }
}
