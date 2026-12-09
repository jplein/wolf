//! The cells and queues core shares between the redraw handler, the input pump, the
//! terminal registry and [`crate::api::WolfCore`]: siblings of the render snapshot, never
//! part of it, so changing one bumps no snapshot `seq`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;

use crate::command::Command;
use crate::layout::LayoutIntent;

/// A shared, drainable queue of [`LayoutIntent`]s.
///
/// Owned by [`crate::api::WolfCore`] (drained via `drain_intents`) and cloned
/// into the [`RedrawHandler`](crate::redraw::RedrawHandler), whose effects push onto it when a
/// `wolf_layout` notification arrives. It is a sibling of the render snapshot (NOT part of it):
/// intents are out-of-band events, not redraw frames, so pushing one does not
/// bump the snapshot `seq`.
pub type IntentQueue = Arc<Mutex<VecDeque<LayoutIntent>>>;

/// A shared, drainable queue of [`Command`]s.
///
/// Owned by [`crate::api::WolfCore`] (drained via `drain_commands`) and cloned
/// into the [`RedrawHandler`](crate::redraw::RedrawHandler), whose effects push onto it when a
/// `wolf_command` notification arrives. Like [`IntentQueue`] it is a sibling of the render
/// snapshot (NOT part of it): commands are out-of-band, user-triggered events, so
/// pushing one does not bump the snapshot `seq`.
pub type CommandQueue = Arc<Mutex<VecDeque<Command>>>;

/// A shared cell holding the captive Neovim's current working directory.
///
/// Owned by [`crate::api::WolfCore`] and cloned into the
/// [`RedrawHandler`](crate::redraw::RedrawHandler), whose effects write it on each `wolf_cwd`
/// notification (the `WolfDir` `DirChanged` autocmd in `runtime/nvim/init.lua`). It is a sibling
/// of the render snapshot (NOT part of it): nvim's cwd is not render state, so updating it does
/// not bump the snapshot `seq`. The input pump reads it synchronously to scope the global MRU
/// store by nvim's live cwd when recording opened files; `None` means "not yet
/// reported".
pub type TrackedCwd = Arc<parking_lot::RwLock<Option<PathBuf>>>;

/// A shared cell holding every pane's navigation history (back/forward).
///
/// Owned by [`crate::api::WolfCore`] (read and moved by its `history_*` methods)
/// and cloned into the [`RedrawHandler`](crate::redraw::RedrawHandler), whose effects OBSERVE a
/// derived per-window [`NavTarget`](crate::nav_history::NavTarget) in it after every
/// `wolf_windows` that changes the windows and PRUNE a closed window's stack on `win_close`.
/// Like [`IntentQueue`] / [`TrackedCwd`] it is a sibling of the render snapshot (NOT
/// part of it): history is out-of-band app state, mutated from FFI accessors that
/// also do blocking RPC, so it must not ride on the `Clone`-per-frame
/// [`Snapshot`](crate::render::Snapshot). Updating it does not bump the snapshot `seq`.
///
/// LOCK ORDER: the redraw handler's effects take this mutex alone, after the snapshot write lock
/// drops, as `WolfCore`'s history methods do, so it is never held with the snapshot lock. Neither
/// side holds it across a blocking query or its wait for a turn.
///
/// A restart clones the SAME handler but empties this history first, because a
/// fresh nvim numbers its windows from 1000 again: a kept stack would become the
/// history of the fresh window that reuses its handle.
pub type NavHistoryCell = Arc<Mutex<crate::nav_history::NavHistory>>;

/// The front-end wake callback, invoked after each redraw `flush` and after each out-of-band
/// change a front-end reads, always with no lock held.
///
/// Runs on whichever thread made the change: a tokio worker, a terminal session's reader,
/// or the caller's own inside a `WolfCore` call. Hence `Send + Sync`, and the front-end
/// defers its pass onto its UI thread rather than running it inline.
pub type WakeFn = Arc<dyn Fn() + Send + Sync>;
