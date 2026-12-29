//! The input pump: the single consumer task of the ordered input channel that
//! [`WolfCore::send_input`](crate::WolfCore::send_input) feeds.
//!
//! It applies events in batches through [`input::apply_batch`], and keeps taking input while one
//! of a batch's calls waits on Neovim, so the key that answers a prompt the call raised can reach
//! Neovim past it.
//!
//! A blocking query takes its place in the same queue as a [`Queued::Turn`]: the pump answers it
//! [`Turn::Go`] once everything ahead of it is applied, so the query reaches Neovim behind that
//! input, or [`Turn::Waiting`] when it finds Neovim waiting on the user first.
//!
//! A history move is a [`Queued::History`], which answers nothing: at its turn the pump steps the
//! pane's history, binds the entry, reverts the step when the bind fails, and follows a move that
//! lands with `wolf_sync_windows`, whose barrier folds its emit before the next item is taken.

use std::collections::VecDeque;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::AtomicU8;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use parking_lot::RwLock;
use rmpv::Value;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;
use tokio::task::{JoinError, JoinHandle};

use crate::input::{self, CallResult, InputEvent, Nvim, PageGesture, Rpc};
use crate::liveness;
use crate::nav_history::HistoryStep;
use crate::nvim::decode_waits_on_user;
use crate::preview::PreviewRenderer;
use crate::recency::{RecencyWrite, RecencyWriter};
use crate::render::{SharedSnapshot, Snapshot};
use crate::shared::{NavHistoryCell, SharedFocusLedger, TrackedCwd, WakeFn};

/// How long the input pump waits after the first event of a burst for siblings
/// to enqueue, so a synchronous run of `send_input` calls coalesces into one
/// applied batch (one RPC for fused keys, hence one redraw flush), and a run of one window's
/// [`PageView`](InputEvent::PageView)s fuses into its last.
///
/// A [`Queued::Turn`] that arrives first is not delayed: its caller is blocked on it, and
/// `WolfCore` is used from one thread, so nothing can follow it in the same burst.
pub(crate) const INPUT_COALESCE_DELAY: Duration = Duration::from_millis(8);

/// How long the input pump waits to probe again after Neovim answered that it does not wait on
/// the user. The call it is driving may still raise a prompt, as `:write` does after its
/// `BufWritePre`, and a held key or a queued turn must then learn of it.
pub(crate) const PROBE_RETRY_DELAY: Duration = Duration::from_millis(10);

/// What the message toast shows in place of a [`SaveBufferAs`](InputEvent::SaveBufferAs) the
/// pump refuses because Neovim restarted after its buffer was pinned.
pub const SAVE_AS_AFTER_RESTART: &str =
    "Save as not performed: Neovim restarted while the save dialog was open";

/// The handle the input pump applies batches to, and the restart generation it
/// belongs to. [`WolfCore::restart_nvim`](crate::WolfCore::restart_nvim) swaps both in one
/// write-lock section.
#[derive(Clone)]
pub(crate) struct PumpTarget {
    pub(crate) nvim: Nvim,
    pub(crate) generation: u64,
}

/// An item of the input queue, stamped with the restart generation current when it was sent, or
/// the one [`WolfCore::send_input_pinned`](crate::WolfCore::send_input_pinned) was given.
pub(crate) struct QueuedInput {
    pub(crate) generation: u64,
    pub(crate) event: Queued,
}

/// What [`WolfCore`](crate::WolfCore) queues for the pump.
pub(crate) enum Queued {
    /// An event from [`WolfCore::send_input`](crate::WolfCore::send_input).
    Input(InputEvent),
    /// A blocking query's place in the queue, answered once the pump reaches it.
    Turn(oneshot::Sender<Turn>),
    /// A history move of pane `win`, made at its turn and never timed out. It is state: it never
    /// passes a waiting call, and a restart does not drop it.
    History {
        /// The pane's window handle.
        win: i64,
        /// Which way it moves.
        step: HistoryStep,
    },
}

/// The pump's answer to a [`Queued::Turn`].
pub(crate) enum Turn {
    /// Everything queued ahead of the turn is applied; send the query.
    Go,
    /// Neovim waits on the user behind a call still ahead of the turn; send nothing.
    Waiting,
}

impl Queued {
    /// Whether this is typing, which a restart drops; a turn is not.
    fn is_typing(&self) -> bool {
        matches!(self, Queued::Input(event) if event.is_typing())
    }

    /// Whether the pump may send this past a call that waits on the user; a turn never passes.
    fn is_fast_input(&self) -> bool {
        matches!(self, Queued::Input(event) if event.is_fast_input())
    }
}

/// The pump's state. [`WolfCore::start`](crate::WolfCore::start) builds it from a struct literal
/// and spawns [`run`](Self::run).
pub(crate) struct Pump {
    /// The receiving end of the input channel.
    pub(crate) rx: UnboundedReceiver<QueuedInput>,
    /// The current handle and generation, which a restart swaps.
    pub(crate) shared_handle: Arc<RwLock<PumpTarget>>,
    /// The core's recency writer, to which every `Open` and `OpenAt` hands its record.
    pub(crate) recency: RecencyWriter,
    /// Neovim's live cwd, the directory an open is recorded under.
    pub(crate) tracked_cwd: TrackedCwd,
    /// The directory an open is recorded under before Neovim first reports its cwd.
    pub(crate) fallback_cwd: PathBuf,
    /// The render snapshot, for the toast and the prompt.
    pub(crate) snapshot: SharedSnapshot,
    /// The captive Neovim's liveness cell.
    pub(crate) liveness: Arc<AtomicU8>,
    /// The front-end wake, fired on a liveness transition.
    pub(crate) wake: WakeFn,
    /// How long a call may stay unanswered before the pump calls it a stall.
    pub(crate) rpc_timeout: Duration,
    /// The `FocusWin` tickets, the next of which each batch holding a `FocusWin` answers.
    pub(crate) focus_ledger: SharedFocusLedger,
    /// The panes' navigation history, which a [`Queued::History`] moves at its turn.
    pub(crate) nav_history: NavHistoryCell,
    /// The pointer's gesture over a page that edits in place, from a press to its release.
    pub(crate) page_gesture: PageGesture,
    /// The preview renderer, which takes each [`RawText`](InputEvent::RawText) as the pump
    /// drains it, against the snapshot published then.
    pub(crate) previews: PreviewRenderer,
}

impl Pump {
    /// Runs until the input channel closes and every event received is applied.
    ///
    /// A batch is the run of fast inputs at the front of the queue plus the one event, turn or
    /// history move after it, so it holds at most one item that is not a fast input, and that item
    /// comes last.
    /// Every item behind it waits in the queue, in arrival order, while its calls are driven.
    pub(crate) async fn run(mut self) {
        let mut queue: VecDeque<QueuedInput> = VecDeque::new();
        let mut closed = false;
        loop {
            if queue.is_empty() {
                let Some(first) = self.rx.recv().await else {
                    return;
                };
                let turn = matches!(first.event, Queued::Turn(_));
                queue.push_back(first);
                if !turn {
                    // Let any siblings enqueued in the same synchronous burst arrive.
                    tokio::time::sleep(INPUT_COALESCE_DELAY).await;
                }
            }
            while let Ok(ev) = self.rx.try_recv() {
                queue.push_back(ev);
            }
            fuse_views(&mut queue);

            let fast_run = queue.iter().take_while(|q| q.event.is_fast_input()).count();
            let take = (fast_run + 1).min(queue.len());
            let queued: Vec<QueuedInput> = queue.drain(..take).collect();

            // Read the CURRENT handle for this batch (survives a restart swap).
            let target: PumpTarget = self.shared_handle.read().clone();

            // Typing sent before the last restart's swap is dropped, so a half-typed `:` cannot reach the
            // fresh nvim as normal-mode keys; a `SaveBufferAs` is refused, and other state applies.
            let queued_len = queued.len();
            let mut batch: Vec<InputEvent> = Vec::with_capacity(queued_len);
            let mut turn = None;
            let mut history = None;
            let mut answers = 0;
            for q in queued {
                let stale = q.generation != target.generation;
                if stale && q.event.is_typing() {
                    continue;
                }
                match q.event {
                    // A restart renumbers buffers, so the pinned number may name another buffer.
                    Queued::Input(InputEvent::SaveBufferAs { .. }) if stale => {
                        batch.push(refused_save_as());
                    }
                    Queued::Input(InputEvent::RawText { win, answer }) => {
                        self.previews.answered(win, &answer);
                        answers += 1;
                    }
                    Queued::Input(event) => batch.push(event),
                    Queued::Turn(tx) => turn = Some(tx),
                    Queued::History { win, step } => history = Some((win, step)),
                }
            }
            let kept = batch.len()
                + answers
                + usize::from(turn.is_some())
                + usize::from(history.is_some());
            if kept < queued_len {
                tracing::debug!(
                    dropped = queued_len - kept,
                    "dropped typing queued before a restart"
                );
            }

            if !batch.is_empty() {
                self.apply_inputs(&mut queue, &mut closed, &target, &batch)
                    .await;
            }
            if let Some((win, step)) = history {
                self.move_history(&mut queue, &mut closed, &target, win, step)
                    .await;
            }
            if let Some(tx) = turn {
                // A receiver gone past its budget sends nothing, so its closure is ignored.
                let _ = tx.send(Turn::Go);
            }
        }
    }

    /// Applies one batch's inputs, taking input meanwhile into `queue`, and queues the records of its opens.
    async fn apply_inputs(
        &mut self,
        queue: &mut VecDeque<QueuedInput>,
        closed: &mut bool,
        target: &PumpTarget,
        batch: &[InputEvent],
    ) {
        if batch.iter().any(InputEvent::is_toast_dismissing) {
            self.snapshot.clear_dismissable_toast().await;
        }
        let entering = {
            let snap = self.snapshot.read();
            batch.iter().any(|event| enters_terminal(event, &snap))
        };
        if entering {
            dismiss_toast_and_wake(&self.snapshot, &self.wake).await;
        }

        let mut driver = Driver {
            target,
            rx: &mut self.rx,
            queue,
            closed,
            shared_handle: &self.shared_handle,
            snapshot: &self.snapshot,
            liveness: &self.liveness,
            wake: &self.wake,
            rpc_timeout: self.rpc_timeout,
        };
        let outcome =
            input::apply_batch(&mut driver, &self.snapshot, &mut self.page_gesture, batch).await;
        if outcome.answered && self.shared_handle.read().generation == target.generation {
            liveness::clear_not_responding(&self.liveness, &self.wake);
        }
        // A restart drops no `FocusWin`, so each answer is the next ticket's; a refusal wakes the
        // front-end, whose sync gives the pane back.
        if let Some(accepted) = outcome.focus {
            if self.focus_ledger.lock().answer(accepted) {
                (self.wake)();
            }
        }

        // Each open is recorded under nvim's live cwd, read per batch to follow `:cd`/`:tcd`.
        for ev in batch {
            if let InputEvent::Open { path } | InputEvent::OpenAt { path, .. } = ev {
                let directory = self
                    .tracked_cwd
                    .read()
                    .clone()
                    .unwrap_or_else(|| self.fallback_cwd.clone());
                self.recency.send(RecencyWrite::File {
                    directory,
                    file: path.clone(),
                });
            }
        }
    }

    /// Moves pane `win` by `step` at its turn, taking input meanwhile into `queue`.
    ///
    /// The history cursor steps first, arming the pane's `expected`, so input applied ahead of the
    /// turn is folded against the unmoved history. The step is reverted when the bind does not
    /// land, while the batch's handle is current. The nav mutex is never held across the call.
    async fn move_history(
        &mut self,
        queue: &mut VecDeque<QueuedInput>,
        closed: &mut bool,
        target: &PumpTarget,
        win: i64,
        step: HistoryStep,
    ) {
        let Some(mv) = self.nav_history.lock().step(win, step) else {
            return;
        };
        let mut driver = Driver {
            target,
            rx: &mut self.rx,
            queue,
            closed,
            shared_handle: &self.shared_handle,
            snapshot: &self.snapshot,
            liveness: &self.liveness,
            wake: &self.wake,
            rpc_timeout: self.rpc_timeout,
        };
        let landed = match input::history_move(&mut driver, win, &mv.target).await {
            Ok(landed) => {
                if self.shared_handle.read().generation == target.generation {
                    liveness::clear_not_responding(&self.liveness, &self.wake);
                }
                landed
            }
            Err(e) => {
                tracing::warn!("history move for win {win} failed: {e}");
                false
            }
        };
        if !landed && self.shared_handle.read().generation == target.generation {
            self.nav_history.lock().revert(win, mv.to, mv.from);
        }
    }
}

/// Drops every queued [`PageView`](InputEvent::PageView) whose next queued item is a `PageView`
/// of the same window, so a run of one window's views reaches Neovim as its last.
fn fuse_views(queue: &mut VecDeque<QueuedInput>) {
    let mut i = 0;
    while i + 1 < queue.len() {
        if same_page(&queue[i], &queue[i + 1]) {
            queue.remove(i);
        } else {
            i += 1;
        }
    }
}

/// Whether `a` and `b` are both a [`PageView`](InputEvent::PageView) of one window.
fn same_page(a: &QueuedInput, b: &QueuedInput) -> bool {
    match (&a.event, &b.event) {
        (
            Queued::Input(InputEvent::PageView { win: a, .. }),
            Queued::Input(InputEvent::PageView { win: b, .. }),
        ) => a == b,
        _ => false,
    }
}

/// What stands in for a [`SaveBufferAs`](InputEvent::SaveBufferAs) stamped before the last
/// restart: an [`EchoError`](InputEvent::EchoError) of [`SAVE_AS_AFTER_RESTART`], so the save
/// writes nothing and the message toast says so.
fn refused_save_as() -> InputEvent {
    tracing::warn!("{SAVE_AS_AFTER_RESTART}");
    InputEvent::EchoError {
        message: SAVE_AS_AFTER_RESTART.to_string(),
    }
}

/// Dismisses a toast that is not a `confirm` prompt, keeping a stashed confirm, and fires the
/// wake when it hid one, since no redraw flush need follow. It leaves `seq` alone, and
/// [`SharedSnapshot::dismiss_toast`] carries the dismissal into the redraw fold too.
pub(crate) async fn dismiss_toast_and_wake(snapshot: &SharedSnapshot, wake: &WakeFn) {
    let dismissed = snapshot.dismiss_toast().await;
    if dismissed {
        wake();
    }
}

/// Whether `event` takes the user into a terminal pane: a drawer toggle, whatever it does, or a
/// `FocusWin` into a window that shows a session.
fn enters_terminal(event: &InputEvent, snap: &Snapshot) -> bool {
    match event {
        InputEvent::ToggleTerminal { .. } => true,
        InputEvent::FocusWin { win } => snap
            .win_buffers
            .get(win)
            .is_some_and(|buffer| buffer.terminal.is_some()),
        _ => false,
    }
}

/// Whether Neovim is showing a prompt that waits on the user: a confirm toast, or an active
/// command line that carries a prompt string. A plain `:` command line has an empty prompt.
pub(crate) fn prompt_showing(snap: &Snapshot) -> bool {
    snap.toast.is_prompt() || (snap.cmdline.active && !snap.cmdline.prompt.is_empty())
}

/// The index in `queue` of the event a probe answer may release: the oldest fast input of
/// `generation`, past any state event or paste held ahead of it. Typing of another generation is
/// stale and skipped, and state events are never released. A queued turn is passed like a state
/// event: its query must not reach Neovim past the call ahead of it.
///
/// A paste is never released: its answer waits on the call, and as the release in flight it
/// would hold back every key behind it. A paste never stops a release either: the key that ends
/// Neovim's wait would then wait on the paste, which waits on the call.
fn releasable(queue: &VecDeque<QueuedInput>, generation: u64) -> Option<usize> {
    queue
        .iter()
        .position(|q| q.generation == generation && q.event.is_fast_input())
}

/// Awaits the task in `slot`, or never resolves when there is none. `tokio::select!` builds the
/// future of a disabled branch too, so the branch over a slot must not unwrap it.
async fn join_slot<T>(slot: &mut Option<JoinHandle<T>>) -> Result<T, JoinError> {
    match slot {
        Some(handle) => handle.await,
        None => std::future::pending().await,
    }
}

/// The [`Rpc`] one batch is applied through. While a call is unanswered it keeps receiving input,
/// releases held fast input to a Neovim that waits on a keystroke, and answers a queued turn then.
///
/// See notes/wolf-core/threading.md#threading-and-locking
struct Driver<'a> {
    target: &'a PumpTarget,
    rx: &'a mut UnboundedReceiver<QueuedInput>,
    queue: &'a mut VecDeque<QueuedInput>,
    closed: &'a mut bool,
    shared_handle: &'a RwLock<PumpTarget>,
    snapshot: &'a SharedSnapshot,
    liveness: &'a Arc<AtomicU8>,
    wake: &'a WakeFn,
    rpc_timeout: Duration,
}

impl Driver<'_> {
    /// Whether the batch's handle is still the current one, so its stall or answer counts.
    fn current(&self) -> bool {
        self.shared_handle.read().generation == self.target.generation
    }

    /// Takes the releasable event out of the queue and spawns its apply, or returns `None` when
    /// nothing is releasable.
    fn release(&mut self) -> Option<JoinHandle<()>> {
        let index = releasable(self.queue, self.target.generation)?;
        let Queued::Input(event) = self.queue.remove(index)?.event else {
            return None;
        };
        let mut nvim = self.target.nvim.clone();
        let snapshot = self.snapshot.clone_handle();
        Some(tokio::spawn(async move {
            if event.is_toast_dismissing() {
                snapshot.clear_dismissable_toast().await;
            }
            // A `PageMouse` is never fast input, so none is released and none needs the gesture.
            if let Err(e) =
                input::apply(&mut nvim, &snapshot, &mut PageGesture::default(), &event).await
            {
                tracing::warn!("released input apply failed: {e}");
            }
        }))
    }

    /// Whether the queue holds a turn, which a probe must answer when Neovim waits on the user.
    fn turn_queued(&self) -> bool {
        self.queue
            .iter()
            .any(|q| matches!(q.event, Queued::Turn(_)))
    }

    /// Answers every queued turn [`Turn::Waiting`] and takes it out of the queue, since its query
    /// would wait behind a call that waits on the user.
    fn withdraw_turns(&mut self) {
        let mut kept = VecDeque::with_capacity(self.queue.len());
        for q in self.queue.drain(..) {
            match q.event {
                // A receiver gone past its budget sends nothing, so its closure is ignored.
                Queued::Turn(tx) => drop(tx.send(Turn::Waiting)),
                event => kept.push_back(QueuedInput {
                    generation: q.generation,
                    event,
                }),
            }
        }
        *self.queue = kept;
    }
}

impl Rpc for Driver<'_> {
    /// Issues the call, and drives it to its answer while taking input.
    ///
    /// While a fast input or a turn is held, it asks Neovim for its mode, read as
    /// [`decode_waits_on_user`] reads it. An answer that reads as waiting on the user releases the
    /// oldest held fast input and answers every queued turn [`Turn::Waiting`]. Any other answer,
    /// as from a call that runs `:sleep` or `vim.wait`, releases nothing and clears no stall, and
    /// it asks again after [`PROBE_RETRY_DELAY`].
    ///
    /// The call is pinned and never dropped, since dropping a pending nvim-rs call kills the io
    /// loop. Probes and releases are spawned tasks, which a dropped `JoinHandle` only detaches.
    async fn request(&mut self, method: &str, args: Vec<Value>) -> CallResult {
        let nvim = self.target.nvim.clone();
        let mut call = std::pin::pin!(nvim.call(method, args));
        let budget = tokio::time::sleep(self.rpc_timeout);
        let mut budget = std::pin::pin!(budget);
        let mut probe: Option<JoinHandle<CallResult>> = None;
        let mut in_flight: Option<JoinHandle<()>> = None;
        let mut probing = true;
        let retry = tokio::time::sleep(PROBE_RETRY_DELAY);
        let mut retry = std::pin::pin!(retry);
        let mut retrying = false;

        // Poll once before any probe: the first poll writes the request unless another writer
        // holds the pipe, so a probe follows the call to Neovim.
        let mut answer = match std::future::poll_fn(|cx| Poll::Ready(call.as_mut().poll(cx))).await
        {
            Poll::Ready(result) => Some(result),
            Poll::Pending => None,
        };

        loop {
            if in_flight.is_none() {
                if let Some(result) = answer.take() {
                    return result;
                }
            }
            if answer.is_none()
                && probing
                && !retrying
                && probe.is_none()
                && in_flight.is_none()
                && (releasable(self.queue, self.target.generation).is_some() || self.turn_queued())
            {
                let nvim = self.target.nvim.clone();
                probe = Some(tokio::spawn(async move {
                    nvim.call("nvim_get_mode", Vec::new()).await
                }));
            }

            tokio::select! {
                biased;
                result = &mut call, if answer.is_none() => answer = Some(result),
                _ = join_slot(&mut in_flight), if in_flight.is_some() => in_flight = None,
                result = join_slot(&mut probe), if probe.is_some() && answer.is_none() => {
                    probe = None;
                    match result {
                        Ok(Ok(mode)) if mode.as_ref().is_ok_and(decode_waits_on_user) => {
                            // Neovim waits on the user, so a held key may answer it.
                            if self.current() {
                                liveness::clear_not_responding(self.liveness, self.wake);
                            }
                            in_flight = self.release();
                            self.withdraw_turns();
                        }
                        Ok(Ok(_)) => {
                            // Busy or running its event loop: hold everything and ask again.
                            retry.as_mut().reset(tokio::time::Instant::now() + PROBE_RETRY_DELAY);
                            retrying = true;
                        }
                        // A transport failure answers the call too; stop probing until it does.
                        _ => probing = false,
                    }
                }
                () = &mut retry, if retrying => retrying = false,
                received = self.rx.recv(), if !*self.closed => match received {
                    Some(q) => self.queue.push_back(q),
                    None => *self.closed = true,
                },
                () = &mut budget, if answer.is_none() => {
                    let showing = prompt_showing(&self.snapshot.read());
                    if self.current() {
                        if showing {
                            liveness::clear_not_responding(self.liveness, self.wake);
                        } else {
                            liveness::mark_not_responding(self.liveness, self.wake);
                        }
                    }
                    budget
                        .as_mut()
                        .reset(tokio::time::Instant::now() + self.rpc_timeout);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use tokio::sync::oneshot;

    use super::{prompt_showing, releasable, Queued, QueuedInput};
    use crate::input::{InputEvent, Key, KeyEvent, ScrollDirection, ScrollEvent};
    use crate::render::{Message, Snapshot};

    fn key(c: char) -> InputEvent {
        InputEvent::Key(KeyEvent {
            key: Key::Char(c),
            ctrl: false,
            shift: false,
            alt: false,
            meta: false,
        })
    }

    fn queued(generation: u64, event: InputEvent) -> QueuedInput {
        QueuedInput {
            generation,
            event: Queued::Input(event),
        }
    }

    fn queue(events: Vec<QueuedInput>) -> VecDeque<QueuedInput> {
        events.into_iter().collect()
    }

    #[test]
    fn a_confirm_toast_is_a_prompt() {
        let mut snap = Snapshot::new(80, 24);
        snap.toast.messages.push(Message {
            kind: "confirm".to_string(),
            ..Message::default()
        });
        assert!(prompt_showing(&snap));
    }

    #[test]
    fn an_active_cmdline_with_a_prompt_is_a_prompt() {
        let mut snap = Snapshot::new(80, 24);
        snap.cmdline.active = true;
        snap.cmdline.prompt = "Do you really want to write to it (y/n)?".to_string();
        assert!(prompt_showing(&snap));
    }

    #[test]
    fn an_active_colon_cmdline_is_not_a_prompt() {
        let mut snap = Snapshot::new(80, 24);
        snap.cmdline.active = true;
        snap.cmdline.firstc = ":".to_string();
        assert!(!prompt_showing(&snap));
    }

    #[test]
    fn an_inactive_cmdline_is_not_a_prompt() {
        let mut snap = Snapshot::new(80, 24);
        snap.cmdline.prompt = "(y/n)".to_string();
        assert!(!prompt_showing(&snap));
    }

    #[test]
    fn release_takes_the_oldest_fast_typing_past_a_state_event() {
        let q = queue(vec![
            queued(3, InputEvent::SetBackground { dark: true }),
            queued(
                3,
                InputEvent::Scroll(ScrollEvent {
                    direction: ScrollDirection::Down,
                    grid: 2,
                    row: 0,
                    col: 0,
                }),
            ),
            queued(3, key('y')),
        ]);
        assert_eq!(releasable(&q, 3), Some(1));
    }

    #[test]
    fn release_passes_a_held_paste() {
        let paste = || {
            queued(
                3,
                InputEvent::Paste {
                    text: "pasted".to_string(),
                },
            )
        };
        assert_eq!(
            releasable(&queue(vec![paste(), queued(3, key('y'))]), 3),
            Some(1)
        );
        assert_eq!(releasable(&queue(vec![paste()]), 3), None);
    }

    #[test]
    fn release_passes_a_queued_turn() {
        let turn = || QueuedInput {
            generation: 3,
            event: Queued::Turn(oneshot::channel().0),
        };
        assert_eq!(releasable(&queue(vec![turn()]), 3), None);
        assert_eq!(
            releasable(&queue(vec![turn(), queued(3, key('y'))]), 3),
            Some(1)
        );
    }

    #[test]
    fn stale_typing_is_skipped_and_left_queued() {
        let q = queue(vec![queued(2, key('x')), queued(3, key('y'))]);
        assert_eq!(releasable(&q, 3), Some(1));
        assert_eq!(q.len(), 2, "selection must not take the stale key out");
        assert_eq!(releasable(&queue(vec![queued(2, key('x'))]), 3), None);
    }
}
