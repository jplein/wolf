//! Targets: the pane an other-pane command binds into, and the terminals put back after a Neovim
//! restart.

use crate::layout::FocusDir;
use crate::pane_model::{PaneId, PaneTree};
use crate::terminal::TerminalId;

/// The bounds [`other_pane_target`] resolves neighbours over, as `focus_target` does: the rule is
/// scale-invariant.
const UNIT: f64 = 1.0;

/// The side an other-pane command prefers: Preview in Another Pane the right, Edit in Another
/// Pane the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum OtherSide {
    /// The pane to the left of the active pane.
    Left,
    /// The pane to the right of the active pane.
    Right,
}

/// Where an other-pane command binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtherPaneTarget {
    /// No other pane exists, so core is asked to split.
    Split,
    /// This existing pane.
    Existing(PaneId),
}

/// The pane an other-pane command from `active` binds into, preferring `side`:
///
/// 1. `None` when `active` is no leaf of `tree`, such as the drawer.
/// 2. [`OtherPaneTarget::Split`] for a lone leaf.
/// 3. The neighbour on the preferred side.
/// 4. Otherwise the next leaf for [`OtherSide::Right`], or the previous one for
///    [`OtherSide::Left`], depth-first, wrapping.
#[must_use]
pub fn other_pane_target(
    active: PaneId,
    side: OtherSide,
    tree: &PaneTree,
) -> Option<OtherPaneTarget> {
    let leaves = tree.leaves();
    let index = leaves.iter().position(|&id| id == active)?;
    if leaves.len() == 1 {
        return Some(OtherPaneTarget::Split);
    }
    let dir = match side {
        OtherSide::Right => FocusDir::Right,
        OtherSide::Left => FocusDir::Left,
    };
    if let Some(neighbor) = tree.neighbor(active, dir, UNIT, UNIT) {
        return Some(OtherPaneTarget::Existing(neighbor));
    }
    let offset = match side {
        OtherSide::Right => 1,
        OtherSide::Left => leaves.len() - 1,
    };
    Some(OtherPaneTarget::Existing(
        leaves[(index + offset) % leaves.len()],
    ))
}

/// One step that puts a terminal back after a Neovim restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalRestore {
    /// Show this session in a new vertical split.
    Split(TerminalId),
    /// Reopen the drawer, which starts a new shell when its session died.
    Drawer,
}

/// The steps that put a tab's terminals back after a restart: each of `splits` still in `live`,
/// once, in ascending id order, then [`TerminalRestore::Drawer`] when the drawer was open.
///
/// Pane topology does not survive a restart, so the splits come back as new vertical splits, and
/// the drawer comes last so no split lands inside it.
#[must_use]
pub fn terminal_restore(
    splits: &[TerminalId],
    drawer_open: bool,
    live: &[TerminalId],
) -> Vec<TerminalRestore> {
    let mut ids: Vec<TerminalId> = splits
        .iter()
        .copied()
        .filter(|id| live.contains(id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut steps: Vec<TerminalRestore> = ids.into_iter().map(TerminalRestore::Split).collect();
    if drawer_open {
        steps.push(TerminalRestore::Drawer);
    }
    steps
}
