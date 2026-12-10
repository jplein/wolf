//! The redraw handler: decodes Neovim's notifications, folds them into the snapshot state and
//! carries out what each causes.
//!
//! Implements [`nvim_rs::Handler`] over the child-process writer, in three parts:
//!
//! - [`decode`] turns each notification into a typed [`Event`], doing all the parsing and the
//!   filesystem work, such as canonicalizing a path.
//! - [`fold`] applies each event with the pure [`RedrawFold`], whose state is the whole
//!   [`Snapshot`](crate::render::Snapshot), and returns a [`FoldOutcome`].
//! - `effects` carries the outcome out: it publishes into the shared snapshot under one write
//!   lock, then reaches the rest of core with no snapshot lock held, then fires the front-end
//!   wake. The snapshot lock is never held across an `.await`; the fold's own lock is, as the
//!   handler's `fold` field says.

pub mod decode;
mod effects;
pub mod fold;

use std::sync::Arc;

use async_trait::async_trait;
use nvim_rs::compat::tokio::Compat;
use nvim_rs::{Handler, Neovim};
use rmpv::Value;
use tokio::process::ChildStdin;

pub use decode::{
    redraw_events, CurrentFile, Event, GridLineCell, HistoryEntry, LuaNotification, LuaRequest,
    RedrawEvent, WindowReport, WindowShows,
};
pub use effects::publish;
pub(crate) use effects::{catch_up, Effects, PendingRecord, PublishFields};
pub use fold::{Effect, Facet, FoldOutcome, NavStep, RedrawFold};

use crate::open_channel::WaitRegistry;
use crate::session::protocol::RecordedEvent;
use decode::{wait_ids, Decoder, REDRAW_EVENT};

/// `nvim-rs` [`Handler`] that decodes, folds and carries out each notification.
///
/// A restart's clone of the handler shares the decoder, the fold and every cell, once the dead
/// process's loop has ended.
#[derive(Clone)]
pub struct RedrawHandler {
    /// The decoder, holding the open-file real paths.
    decoder: Arc<parking_lot::Mutex<Decoder>>,
    /// Async because [`Effects::perform`] awaits the snapshot write lock with the fold held.
    fold: Arc<tokio::sync::Mutex<RedrawFold>>,
    /// What an outcome reaches.
    effects: Effects,
}

impl RedrawHandler {
    /// Creates a handler carrying outcomes out through `effects`, its fold starting from what
    /// `effects.snapshot` publishes.
    #[must_use]
    pub(crate) fn new(effects: Effects) -> Self {
        Self {
            decoder: Arc::default(),
            fold: Arc::new(tokio::sync::Mutex::new(RedrawFold::new(&effects.snapshot))),
            effects,
        }
    }

    /// The fold, which a session server takes for an attach.
    pub(crate) fn fold(&self) -> &Arc<tokio::sync::Mutex<RedrawFold>> {
        &self.fold
    }

    /// The core's wait registry, shared with this handler.
    pub(crate) fn waits(&self) -> WaitRegistry {
        self.effects.waits.clone()
    }
}

#[async_trait]
impl Handler for RedrawHandler {
    type Writer = Compat<ChildStdin>;

    async fn handle_notify(&self, name: String, args: Vec<Value>, _neovim: Neovim<Self::Writer>) {
        let mut fold = self.fold.lock().await;
        // Under the fold lock, so no session client attaches between this check and the record.
        let tapped = self.effects.snapshot.attached_tap().is_some();
        let raw = (tapped && name == REDRAW_EVENT).then(|| args.clone());
        let Some(event) = self.decoder.lock().decode(&name, args) else {
            return;
        };
        let recorded = tapped.then(|| match raw {
            Some(args) => RecordedEvent::Redraw(args),
            None => RecordedEvent::Decoded(event.clone()),
        });
        // A reset or a dismissal made since the last notification precedes this one's events.
        let (reset_before, dismissal_before) = catch_up(&self.effects.snapshot, &mut fold);
        let outcome = fold.apply(event);
        let record = recorded.map(|event| PendingRecord {
            event,
            reset_before,
            dismissal_before,
        });
        self.effects.perform(&mut fold, outcome, record).await;
    }

    async fn handle_request(
        &self,
        name: String,
        args: Vec<Value>,
        _neovim: Neovim<Self::Writer>,
    ) -> Result<Value, Value> {
        match LuaRequest::from_name(&name) {
            Some(LuaRequest::Barrier) => Ok(Value::Nil),
            Some(LuaRequest::WaitLive) => {
                let live = self.effects.waits.live(&wait_ids(args.first()));
                Ok(Value::Array(live.into_iter().map(Value::from).collect()))
            }
            None => Err(Value::from(format!("unknown request: {name}"))),
        }
    }
}
