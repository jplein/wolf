//! The Markdown preview's core half: the body render core pushes into the snapshot, the
//! classification of a link clicked in a preview ([`link`]), and the guard on the images a
//! preview page loads through [`PREVIEW_SCHEME`] ([`asset`]).
//!
//! Core renders the body of each buffer a page shows, a preview's source or an edit-in-place
//! window's own buffer, whenever its text or the code highlights' colours change, on the cadence
//! [`coalescer`] keeps, and publishes it as [`Snapshot::preview_bodies`]. A front-end swaps a
//! pushed body into its loaded page, and for a full load asks [`crate::WolfCore::preview_page`] for
//! the page around it.

pub mod asset;
pub mod coalescer;
pub mod link;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use tokio::runtime::Handle;

use crate::highlight_cache::HighlightCache;
use crate::markdown::Unit;
use crate::nvim::render_source_body;
use crate::pump::PumpTarget;
use crate::render::{PreviewBody, SharedSnapshot, Snapshot};
use crate::session::protocol::Published;
use crate::shared::WakeFn;
use coalescer::{PreviewCoalescer, RenderDecision};

/// The URL scheme a preview page's base and its images use, which each front-end registers a
/// handler for: `wolf-preview:///home/u/proj/alpha.md` ([`link::base_uri_for`]).
pub const PREVIEW_SCHEME: &str = "wolf-preview";

/// How many renders of one source may fail in a row for one restart generation, `changedtick`
/// and highlight epoch before core stops trying until one of them changes.
pub(crate) const PREVIEW_RENDER_ATTEMPTS: u32 = 3;

/// Renders every source a page shows that is due and publishes its body into the snapshot.
///
/// The redraw handler's effects call [`request`](Self::request) after a notification that may
/// make a source due. A pass runs on core's runtime, never on a caller's thread: its RPCs are
/// bounded by the RPC timeout and the render itself runs on the blocking pool, so a slow render
/// never stalls input or marks Neovim not responding. A failed render publishes nothing, so the
/// pane keeps the body it shows. Cloning shares the renderer.
#[derive(Clone)]
pub(crate) struct PreviewRenderer {
    inner: Arc<Inner>,
}

/// What a [`PreviewRenderer`] shares between its clones.
struct Inner {
    /// The published snapshot, which the renderer reads the due sources from and publishes into.
    snapshot: SharedSnapshot,
    /// The code-block highlights, shared with the redraw handler, which drops them.
    highlights: HighlightCache,
    /// The front-end wake, fired after each publish.
    wake: WakeFn,
    /// Core's runtime, which passes and armed sleeps run on.
    runtime: Handle,
    /// The bound on one source's render, its RPCs included.
    rpc_timeout: Duration,
    /// The current Neovim handle and restart generation, set once by
    /// [`attach_rpc`](PreviewRenderer::attach_rpc).
    rpc: OnceLock<Arc<RwLock<PumpTarget>>>,
    /// When a due source renders.
    coalescer: Mutex<PreviewCoalescer>,
    /// Held across a pass, so passes never overlap.
    pass: tokio::sync::Mutex<()>,
    /// The failed renders, which bound the retries.
    attempts: Mutex<RenderAttempts>,
    /// The last [`PreviewBody::version`] published.
    version: AtomicU64,
}

/// A source due for a render, and the `changedtick` the render will carry.
struct DueSource {
    bufnr: i64,
    tick: u64,
}

impl PreviewRenderer {
    /// A renderer over `snapshot` that renders with `highlights` on `runtime`, bounds a render by
    /// `rpc_timeout` and fires `wake` after a publish. It renders nothing before
    /// [`attach_rpc`](Self::attach_rpc).
    pub(crate) fn new(
        snapshot: SharedSnapshot,
        highlights: HighlightCache,
        wake: WakeFn,
        runtime: Handle,
        rpc_timeout: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                snapshot,
                highlights,
                wake,
                runtime,
                rpc_timeout,
                rpc: OnceLock::new(),
                coalescer: Mutex::new(PreviewCoalescer::new()),
                pass: tokio::sync::Mutex::new(()),
                attempts: Mutex::new(RenderAttempts::default()),
                version: AtomicU64::new(0),
            }),
        }
    }

    /// Gives the renderer the shared Neovim handle and restart generation, then renders what a
    /// notification made due before it.
    pub(crate) fn attach_rpc(&self, target: Arc<RwLock<PumpTarget>>) {
        let _ = self.inner.rpc.set(target);
        self.request();
    }

    /// Renders the due sources, at once or on an armed sleep as the coalescer decides, and does
    /// nothing when none is due.
    pub(crate) fn request(&self) {
        let Some(generation) = self.target().map(|(_, generation)| generation) else {
            return;
        };
        if self.due(generation).is_empty() {
            return;
        }
        let decision = self.inner.coalescer.lock().request(Instant::now());
        let this = self.clone();
        match decision {
            RenderDecision::Render => {
                self.inner.runtime.spawn(async move { this.pass().await });
            }
            RenderDecision::Arm { generation, delay } => {
                self.inner.runtime.spawn(async move {
                    tokio::time::sleep(delay).await;
                    let performs = this.inner.coalescer.lock().fire(generation);
                    if performs {
                        this.pass().await;
                    }
                });
            }
        }
    }

    /// The Neovim handle and the restart generation, or `None` before
    /// [`attach_rpc`](Self::attach_rpc).
    fn target(&self) -> Option<(crate::input::Nvim, u64)> {
        self.inner.rpc.get().map(|target| {
            let target = target.read();
            (target.nvim.clone(), target.generation)
        })
    }

    /// The sources due under restart `generation`, from one snapshot read.
    fn due(&self, generation: u64) -> Vec<DueSource> {
        let epoch = self.inner.highlights.epoch();
        let snap = self.inner.snapshot.read();
        let attempts = self.inner.attempts.lock();
        due_sources(&snap, &attempts, generation, epoch)
    }

    /// Renders each due source and publishes each success, then requests again for whatever an
    /// edit during the pass or a failure left due.
    async fn pass(&self) {
        let guard = self.inner.pass.lock().await;
        if let Some((nvim, generation)) = self.target() {
            for source in self.due(generation) {
                let epoch = self.inner.highlights.epoch();
                let render = render_source_body(&nvim, source.bufnr, &self.inner.highlights);
                let key = (generation, source.tick, epoch);
                match tokio::time::timeout(self.inner.rpc_timeout, render).await {
                    Ok(Ok((body, units))) => {
                        self.inner.attempts.lock().succeeded(source.bufnr);
                        self.publish(generation, source, epoch, body, units).await;
                    }
                    Ok(Err(e)) => {
                        tracing::warn!("preview render of buffer {} failed: {e}", source.bufnr);
                        self.inner.attempts.lock().failed(source.bufnr, key);
                    }
                    Err(_) => {
                        tracing::warn!("preview render of buffer {} timed out", source.bufnr);
                        self.inner.attempts.lock().failed(source.bufnr, key);
                    }
                }
            }
        }
        self.inner.coalescer.lock().rendered(Instant::now());
        drop(guard);
        self.request();
    }

    /// Publishes `body` with `units`, its unit table, rendered for `source` under restart
    /// `generation` at highlight `epoch`, unless a restart has happened since or no page, a
    /// preview's or an edit-in-place window's, shows the source any more, then wakes the
    /// front-end.
    async fn publish(
        &self,
        generation: u64,
        source: DueSource,
        epoch: u64,
        body: String,
        units: Vec<Unit>,
    ) {
        if self.target().map(|(_, current)| current) != Some(generation) {
            return;
        }
        {
            let mut snap = self.inner.snapshot.write_async().await;
            let source_bufnr = source.bufnr;
            let shown = snap.page_sources();
            if !shown.contains(&source_bufnr) {
                return;
            }
            let version = self.inner.version.fetch_add(1, Ordering::SeqCst) + 1;
            let body = PreviewBody {
                version,
                tick: source.tick,
                body: Arc::from(body),
                epoch,
                units: Arc::new(units),
            };
            snap.preview_bodies.insert(source_bufnr, body.clone());
            snap.preview_bodies.retain(|bufnr, _| shown.contains(bufnr));
            self.inner
                .snapshot
                .tap_published(|| Published::PreviewBody {
                    source_bufnr,
                    body,
                    kept: shown,
                });
        }
        (self.inner.wake)();
    }
}

/// The sources of `snap`'s pages that are due: no body is published for one, or its body
/// renders another `changedtick` or highlight `epoch`, and [`RenderAttempts`] still allows a
/// render under restart `generation`.
fn due_sources(
    snap: &Snapshot,
    attempts: &RenderAttempts,
    generation: u64,
    epoch: u64,
) -> Vec<DueSource> {
    let mut due: Vec<DueSource> = Vec::new();
    for bufnr in snap.page_sources() {
        if bufnr <= 0 {
            continue;
        }
        let tick = snap.markdown_ticks.get(&bufnr).copied().unwrap_or(0);
        let stale = match snap.preview_bodies.get(&bufnr) {
            None => true,
            Some(body) => body.tick != tick || body.epoch != epoch,
        };
        if stale && attempts.allows(bufnr, (generation, tick, epoch)) {
            due.push(DueSource { bufnr, tick });
        }
    }
    due
}

/// What one source's failed renders are counted against: the restart generation, the
/// `changedtick` and the highlight epoch.
type AttemptKey = (u64, u64, u64);

/// The failed renders in a row of each source, counted for one [`AttemptKey`], which bound how
/// often a source that keeps failing is tried again.
#[derive(Default)]
struct RenderAttempts {
    /// Per source bufnr, the key of its latest failures and their count.
    failures: HashMap<i64, (AttemptKey, u32)>,
}

impl RenderAttempts {
    /// Whether `source` may render for `key`: fewer than [`PREVIEW_RENDER_ATTEMPTS`] renders
    /// have failed for it, or none for this key.
    fn allows(&self, source: i64, key: AttemptKey) -> bool {
        match self.failures.get(&source) {
            Some((failed_key, count)) if *failed_key == key => *count < PREVIEW_RENDER_ATTEMPTS,
            _ => true,
        }
    }

    /// Counts a failed render of `source` for `key`, starting over when the key changed.
    fn failed(&mut self, source: i64, key: AttemptKey) {
        let entry = self.failures.entry(source).or_insert((key, 0));
        if entry.0 != key {
            *entry = (key, 0);
        }
        entry.1 += 1;
    }

    /// Forgets `source`'s failures after it rendered.
    fn succeeded(&mut self, source: i64) {
        self.failures.remove(&source);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The source every case renders.
    const SOURCE: i64 = 4;
    /// The key every case fails under: restart generation 0, tick 7, epoch 0.
    const KEY: AttemptKey = (0, 7, 0);

    /// R1.
    #[test]
    fn a_failed_render_is_tried_again_up_to_the_bound() {
        let mut attempts = RenderAttempts::default();
        for failed in 0..PREVIEW_RENDER_ATTEMPTS {
            assert!(
                attempts.allows(SOURCE, KEY),
                "after {failed} failed renders, fewer than the bound {PREVIEW_RENDER_ATTEMPTS}, \
                 the source must be tried again, or one failure leaves the pane stale for good"
            );
            attempts.failed(SOURCE, KEY);
        }
        assert!(
            !attempts.allows(SOURCE, KEY),
            "after {PREVIEW_RENDER_ATTEMPTS} failed renders for one key the source must not be \
             tried again until the key changes, or a source that always fails renders forever"
        );
        assert!(
            attempts.allows(SOURCE, (0, 8, 0)),
            "an edit, a new changedtick, must let the source render again"
        );
    }

    /// R2.
    #[test]
    fn a_success_clears_the_failures() {
        let mut attempts = RenderAttempts::default();
        for _ in 0..PREVIEW_RENDER_ATTEMPTS {
            attempts.failed(SOURCE, KEY);
        }
        attempts.succeeded(SOURCE);
        assert!(
            attempts.allows(SOURCE, KEY),
            "a success must clear the source's failures, so a later failure for the same key \
             starts counting from zero"
        );
    }
}
