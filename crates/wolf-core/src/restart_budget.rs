//! How often core restarts a tab's crashed Neovim by itself: the rule both front-ends ask through
//! `WolfCore::may_auto_restart`, so neither keeps a count of its own.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::liveness::Liveness;

/// How many restarts within [`AUTO_RESTART_WINDOW`] stop automatic ones.
pub const AUTO_RESTART_LIMIT: usize = 3;

/// The sliding window over which [`AUTO_RESTART_LIMIT`] counts restarts.
pub const AUTO_RESTART_WINDOW: Duration = Duration::from_secs(60);

/// One core's recent restarts, and its answer for the current death.
#[derive(Debug, Default)]
pub struct RestartBudget {
    /// When each restart within the window began, oldest first.
    recent: VecDeque<Instant>,
    /// What [`decide`](Self::decide) answered for the current death.
    decided: Option<bool>,
}

impl RestartBudget {
    /// Whether fewer than [`AUTO_RESTART_LIMIT`] restarts began within [`AUTO_RESTART_WINDOW`]
    /// before `now`.
    #[must_use]
    pub fn allows(&self, now: Instant) -> bool {
        let within = self
            .recent
            .iter()
            .filter(|&&at| now.saturating_duration_since(at) < AUTO_RESTART_WINDOW)
            .count();
        within < AUTO_RESTART_LIMIT
    }

    /// Whether core restarts a Neovim that is `liveness` by itself at `now`: `false` unless it is
    /// `Dead`, and for a death, [`allows`](Self::allows) at the first call, then that answer until
    /// the next [`record`](Self::record), so a refusal holds once the window passes.
    pub fn decide(&mut self, liveness: Liveness, now: Instant) -> bool {
        if liveness != Liveness::Dead {
            return false;
        }
        if let Some(decided) = self.decided {
            return decided;
        }
        let decided = self.allows(now);
        self.decided = Some(decided);
        decided
    }

    /// Counts a restart that began at `now`, and drops the answer [`decide`](Self::decide) gave.
    pub fn record(&mut self, now: Instant) {
        self.recent
            .retain(|&at| now.saturating_duration_since(at) < AUTO_RESTART_WINDOW);
        self.recent.push_back(now);
        self.decided = None;
    }
}
