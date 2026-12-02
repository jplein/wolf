//! Headless coverage for `wolf_core::RestartBudget`, the rule that stops core restarting a tab's
//! crashed Neovim by itself: `AUTO_RESTART_LIMIT` restarts within `AUTO_RESTART_WINDOW` stop
//! automatic ones, the budget comes back once the window passes, a refusal holds for the death it
//! answered, and only a dead Neovim is decided on.
//!
//! The clock is the test's own: every `allows`, `decide` and `record` takes an `Instant` built
//! from one `t0`, so no case sleeps and none depends on the host's speed. Every offset is derived
//! from the two constants, so a change to either moves the cases with it.
//!
//! Needs no Neovim and no files.

use std::time::{Duration, Instant};

use wolf_core::{Liveness, RestartBudget, AUTO_RESTART_LIMIT, AUTO_RESTART_WINDOW};

/// The step just inside or just past an edge of the window.
const EDGE: Duration = Duration::from_millis(1);

/// A gap well inside the window, between a burst of restarts and the asks after it.
const INSIDE: Duration = Duration::from_secs(1);

/// A budget holding [`AUTO_RESTART_LIMIT`] restarts, all begun at `t0`.
fn spent_at(t0: Instant) -> RestartBudget {
    let mut budget = RestartBudget::default();
    for _ in 0..AUTO_RESTART_LIMIT {
        budget.record(t0);
    }
    budget
}

/// R1.
#[test]
fn restarts_within_the_window_stop_at_the_limit() {
    const {
        assert!(
            AUTO_RESTART_LIMIT > 0,
            "premise: AUTO_RESTART_LIMIT must allow at least one automatic restart, or a crash \
             is never recovered without the user, and this case holds vacuously"
        );
    }
    let t0 = Instant::now();
    let slots = u32::try_from(AUTO_RESTART_LIMIT + 1).expect("AUTO_RESTART_LIMIT fits a u32");
    let spacing = AUTO_RESTART_WINDOW / slots;
    let mut budget = RestartBudget::default();

    let mut last = t0;
    for i in 0..AUTO_RESTART_LIMIT {
        let at = t0 + spacing * u32::try_from(i).expect("the restart index fits a u32");
        assert!(
            budget.allows(at),
            "restart {} of {AUTO_RESTART_LIMIT}, {:?} after the first, must still be allowed: \
             false means the budget refuses before the limit, so a tab that crashed once or twice \
             waits for the user",
            i + 1,
            at - t0
        );
        budget.record(at);
        last = at;
    }

    assert!(
        !budget.allows(last),
        "after {AUTO_RESTART_LIMIT} restarts within {:?} the budget must refuse another: true \
         means the restarts are not counted, or counted outside the window, and a Neovim that \
         dies on what it reopens is restarted forever",
        last - t0
    );
    let edge = t0 + AUTO_RESTART_WINDOW - EDGE;
    assert!(
        !budget.allows(edge),
        "{EDGE:?} before the first restart leaves the window, all {AUTO_RESTART_LIMIT} are still \
         within it, so the budget must still refuse: true means a restart drops out of the count \
         before the window has passed"
    );
}

/// R2.
#[test]
fn the_budget_comes_back_once_the_window_passes() {
    let t0 = Instant::now();
    let budget = spent_at(t0);

    assert!(
        !budget.allows(t0 + AUTO_RESTART_WINDOW - EDGE),
        "{AUTO_RESTART_LIMIT} restarts at t0 must still refuse {EDGE:?} before the window \
         passes: true means the restarts were never counted"
    );
    assert!(
        budget.allows(t0 + AUTO_RESTART_WINDOW),
        "{AUTO_RESTART_LIMIT} restarts exactly AUTO_RESTART_WINDOW ({AUTO_RESTART_WINDOW:?}) old \
         are outside the window, so the budget must allow again: false means a restart is counted \
         forever, or the edge is inside the window, and a tab that once looped can never \
         restart by itself again"
    );
}

/// R3.
#[test]
fn a_refusal_holds_until_the_next_restart() {
    let t0 = Instant::now();
    let mut budget = spent_at(t0);

    assert!(
        !budget.decide(Liveness::Dead, t0 + INSIDE),
        "a death {INSIDE:?} after {AUTO_RESTART_LIMIT} restarts must be refused: true means \
         decide ignores the limit"
    );

    let later = t0 + AUTO_RESTART_WINDOW + INSIDE;
    assert!(
        budget.allows(later),
        "premise: {:?} after the restarts the window has passed and allows must be true, or the \
         refusal below holds for the wrong reason",
        later - t0
    );
    assert!(
        !budget.decide(Liveness::Dead, later),
        "the same death, asked again once the window has passed, must keep its refusal: true \
         means the answer changes with the clock, so a stopped tab's next wake (a terminal's \
         output, a tab switch) restarts the loop with nobody asking"
    );

    let restart = t0 + AUTO_RESTART_WINDOW + INSIDE * 2;
    budget.record(restart);
    assert!(
        budget.decide(Liveness::Dead, restart),
        "after the user's restart a new death must be decided afresh, and with one restart in the \
         window it is allowed: false means record kept the old refusal, so one loop stops every \
         later automatic restart of the tab"
    );
}

/// R4.
#[test]
fn only_a_dead_neovim_is_decided_on() {
    let t0 = Instant::now();
    let mut fresh = RestartBudget::default();
    for liveness in [Liveness::Alive, Liveness::NotResponding] {
        assert!(
            !fresh.decide(liveness, t0),
            "decide({liveness:?}) on an unspent budget must be false: true asks for an automatic \
             restart of a Neovim that is alive, or stalled and recoverable, and a restart loses \
             what is not in a swap file"
        );
    }

    let mut budget = spent_at(t0);
    assert!(
        !budget.decide(Liveness::Alive, t0 + INSIDE),
        "decide(Alive) on a spent budget must be false"
    );
    assert!(
        budget.decide(Liveness::Dead, t0 + AUTO_RESTART_WINDOW + INSIDE),
        "a death once the window has passed must be allowed, though the budget was spent when an \
         Alive core was asked: false means the ask while alive pinned a refusal, which would \
         refuse an unrelated crash an hour later"
    );
}
