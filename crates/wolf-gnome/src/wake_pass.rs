//! What one core wake of a tab runs, and which of its sessions are shown. Pure: no GTK and no
//! core state.
//!
//! The rules are `specs/terminal-panes.md`'s render contract; [`crate::shell`] applies them.

use std::collections::{BTreeMap, BTreeSet};

use wolf_core::TerminalId;

use crate::layout::PaneId;
use crate::pane_zoom;

/// What one core wake of a tab runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakePass {
    /// The tab's whole refresh: the editor pass, then every pane whose sample moved.
    Full,
    /// Only the terminal panes whose frame moved.
    Terminals,
    /// Nothing: a background tab's wake that changed nothing it shows.
    Skip,
}

/// What a wake runs, from the snapshot's `generation`, the one the tab's last full pass read
/// (`None` before the first), whether work waits that only the full pass does, and whether the
/// tab is its window's selected one.
#[must_use]
pub fn wake_pass(
    generation: u64,
    painted: Option<u64>,
    work_queued: bool,
    selected: bool,
) -> WakePass {
    if painted != Some(generation) || work_queued {
        WakePass::Full
    } else if selected {
        WakePass::Terminals
    } else {
        WakePass::Skip
    }
}

/// The sessions to mark shown: those of the panes the pane area shows, all of `panes` or the
/// one `zoomed` leaves alone, and none when the tab is not `selected`.
#[must_use]
pub fn shown_sessions(
    selected: bool,
    zoomed: Option<PaneId>,
    panes: &BTreeMap<PaneId, Option<TerminalId>>,
) -> BTreeSet<TerminalId> {
    if !selected {
        return BTreeSet::new();
    }
    let bound: Vec<PaneId> = panes.keys().copied().collect();
    let alone = pane_zoom::shown_alone(zoomed, &bound);
    panes
        .iter()
        .filter(|(id, _)| alone.is_none_or(|a| a == **id))
        .filter_map(|(_, session)| *session)
        .collect()
}
