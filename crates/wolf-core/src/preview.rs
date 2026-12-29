//! The Markdown preview's core half: the body render core pushes into the snapshot, the
//! classification of a link clicked in a preview ([`link`]), and the guard on the images a
//! preview page loads through [`PREVIEW_SCHEME`] ([`asset`]).
//!
//! Core renders the body of each buffer a page shows, a preview's source or an edit-in-place
//! window's own buffer, whenever its text or the code highlights' colours change, on the cadence
//! [`coalescer`] keeps, and publishes it as [`Snapshot::preview_bodies`]. A front-end swaps a
//! pushed body into its loaded page, and for a full load loads the page
//! [`crate::markdown::preview_page`] composes around it. Core offers `init.lua` the unit table of
//! each body of a buffer an edit-in-place window shows, but one rendered again at the tick of the
//! table Neovim holds, and Neovim holds it as extmarks (specs/edit-in-place.md#the-unit-marks).
//! A table Neovim took is recorded in [`Snapshot::in_place_bodies`]. Core also writes the text of
//! each scratch a preview window shows, its newest body's preview text
//! (specs/preview-navigation.md#the-buffer). It holds the text a page answers for each
//! raw-markup block, checked against the question core asked, and renders the block's source
//! again with it (specs/raw-markup-text.md#what-core-takes).

pub mod asset;
pub mod coalescer;
pub mod link;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use tokio::runtime::Handle;

use crate::highlight_cache::HighlightCache;
use crate::markdown::preview_text::line_change;
use crate::markdown::raw_text::{self, BlockBytes, RawTexts};
use crate::nvim::{offer_unit_table, render_source_body, set_preview_text, RenderedSource};
use crate::pump::PumpTarget;
use crate::render::{
    InPlaceInfo, PreviewBody, PreviewInfo, ScratchWritten, SharedSnapshot, Snapshot,
};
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
    /// What core offered the unit marks of each buffer an edit-in-place window shows. Taken
    /// before a snapshot read and never while a snapshot guard is held, so that a pass reads the
    /// windows and records its offers with no [`PreviewRenderer::windows_reported`] between.
    unit_offers: Mutex<HashMap<i64, UnitOffer>>,
    /// The text of each source's preview scratch, keyed by the source's bufnr. Taken before a
    /// snapshot read and never while a snapshot guard is held, as `unit_offers` is.
    scratch_texts: Mutex<HashMap<i64, ScratchText>>,
    /// The sources a preview window showed at the last windows report. Taken only by
    /// [`PreviewRenderer::windows_reported`], before `scratch_texts`.
    previewed: Mutex<HashSet<i64>>,
    /// The raw-markup texts core holds for each source, keyed by the source's bufnr. Taken before
    /// a snapshot read and never while a snapshot guard is held, as `unit_offers` is.
    raw: Mutex<HashMap<i64, RawHeld>>,
}

/// How many of a source's latest bodies core keeps the raw-markup blocks of, so that an answer
/// for the body published just before the newest is still judged against its own blocks.
const RAW_BODIES: usize = 2;

/// The raw-markup texts core holds for one source (specs/raw-markup-text.md#what-core-takes).
#[derive(Default)]
struct RawHeld {
    /// The texts, by each block's source bytes, which a render takes whole.
    texts: RawTexts,
    /// How many answers brought a block text with a node.
    accepted: u64,
    /// The count of [`RawHeld::accepted`] the newest body was rendered with.
    rendered: u64,
    /// The [`PreviewBody::version`] and the raw-markup blocks of the source's latest bodies,
    /// the newest last.
    bodies: Vec<(u64, Vec<BlockBytes>)>,
}

/// The text core keeps for one source's preview scratch: the newest body's, and what it last
/// wrote there.
#[derive(Default)]
struct ScratchText {
    /// The [`PreviewBody::version`] and the preview text's lines of the source's newest body,
    /// while a page shows the source.
    newest: Option<(u64, Arc<Vec<String>>)>,
    /// How many windows reports have shown the source in a preview window when the report
    /// before showed it in none.
    showings: u64,
    /// Core's last write of the scratch.
    written: Option<ScratchWrite>,
}

/// One write of a preview scratch.
struct ScratchWrite {
    /// The restart generation the write was made under.
    generation: u64,
    /// The source's [`ScratchText::showings`] when the write was due.
    showings: u64,
    /// The [`PreviewBody::version`] of the body whose text it wrote.
    version: u64,
    /// The lines the scratch held after it, `None` when unknown.
    lines: Option<Arc<Vec<String>>>,
    /// The scratch's buffer number and `changedtick` the helper answered, `(0, 0)` for none.
    held: (i64, i64),
}

/// What core offered the unit marks of one buffer an edit-in-place window shows.
#[derive(Default)]
struct UnitOffer {
    /// The [`PreviewBody::version`] of the body whose unit table core last offered.
    offered: u64,
    /// The version of the body whose table the marks came from, while Neovim holds one. With
    /// [`InPlaceBodies::marks`](crate::render::InPlaceBodies::marks), it decides that a body
    /// rendered again at the marks' tick is not offered; it goes with the offer at the windows
    /// report that forgets the buffer, so a take recorded in the snapshot after it never does.
    held: Option<u64>,
}

/// A source due for a render, and the `changedtick` the snapshot reports for it, which keys its
/// failed renders.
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
                unit_offers: Mutex::new(HashMap::new()),
                scratch_texts: Mutex::new(HashMap::new()),
                previewed: Mutex::new(HashSet::new()),
                raw: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Gives the renderer the shared Neovim handle and restart generation, then renders what a
    /// notification made due before it.
    pub(crate) fn attach_rpc(&self, target: Arc<RwLock<PumpTarget>>) {
        let _ = self.inner.rpc.set(target);
        self.request();
    }

    /// Renders the due sources, offers the unit tables Neovim is due and writes the scratches
    /// that are due, at once or on an armed sleep as the coalescer decides, and does nothing when
    /// none is due.
    pub(crate) fn request(&self) {
        let Some(generation) = self.target().map(|(_, generation)| generation) else {
            return;
        };
        if self.due(generation).is_empty() && !self.offers_due() && !self.writes_due(generation) {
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
        let texted: HashSet<i64> = self
            .inner
            .raw
            .lock()
            .iter()
            .filter(|(_, held)| held.accepted > held.rendered)
            .map(|(bufnr, _)| *bufnr)
            .collect();
        let snap = self.inner.snapshot.read();
        let attempts = self.inner.attempts.lock();
        due_sources(&snap, &attempts, generation, epoch, &texted)
    }

    /// Takes `answer`, what window `win`'s page answered to core's question about its raw-markup
    /// blocks, when the input pump reaches it, as specs/raw-markup-text.md#what-core-takes says.
    ///
    /// It is checked against the question [`raw_text::question`] answers in the published
    /// snapshot: an answer that does not parse or names another body's version is refused whole,
    /// and each block is refused on its own when the body lacks it, the question did not ask it,
    /// core holds text for its bytes or it is past a bound. A block that passes is held, and one
    /// with a node marks its source due for a render. Each refusal is logged at `debug`.
    pub(crate) fn answered(&self, win: i64, answer: &str) {
        let Some(parsed) = raw_text::parse_answer(answer) else {
            tracing::debug!("window {win}'s raw-markup answer is not the spec's JSON");
            return;
        };
        let texted = {
            let mut raw = self.inner.raw.lock();
            let snap = self.inner.snapshot.read();
            let Some(asked) = raw_text::asked(&snap, win) else {
                tracing::debug!("window {win} shows no body to answer about");
                return;
            };
            drop(snap);
            if parsed.version != asked.version {
                tracing::debug!(
                    "window {win}'s raw-markup answer names body {}, and its question body {}",
                    parsed.version,
                    asked.version
                );
                return;
            }
            let held = raw.entry(asked.source_bufnr).or_default();
            let blocks: &[BlockBytes] = held
                .bodies
                .iter()
                .find(|(version, _)| *version == asked.version)
                .map_or(&[], |(_, blocks)| blocks.as_slice());
            let mut texts = held.texts.clone();
            let mut texted = false;
            for (first, last, nodes) in parsed.blocks {
                match raw_text::check_block((first, last, &nodes), blocks, &asked.asks, &texts) {
                    Ok(bytes) => {
                        texted |= !nodes.is_empty();
                        let bytes = bytes.to_owned();
                        texts.insert(&bytes, nodes);
                    }
                    Err(why) => {
                        tracing::debug!(
                            "window {win}'s raw-markup answer for {first}-{last} refused: {why:?}"
                        );
                    }
                }
            }
            held.texts = texts;
            if texted {
                held.accepted += 1;
            }
            texted
        };
        if texted {
            self.request();
        }
    }

    /// Forgets the offers of each buffer no window of `in_place` shows, since `init.lua` cleared
    /// its marks at the window scan that `in_place`'s report carried, so a buffer that comes back
    /// is offered its table again. Counts a showing of each source a window of `previews` shows
    /// that the report before showed in no preview window, so that its scratch, which Neovim may
    /// have emptied or made again meanwhile, is written whole. The redraw handler calls it after
    /// it publishes each report.
    pub(crate) fn windows_reported(
        &self,
        in_place: &HashMap<i64, InPlaceInfo>,
        previews: &HashMap<i64, PreviewInfo>,
    ) {
        let shown: HashSet<i64> = in_place.values().map(|entry| entry.source_bufnr).collect();
        self.inner
            .unit_offers
            .lock()
            .retain(|bufnr, _| shown.contains(bufnr));
        let previewed: HashSet<i64> = previews.values().map(|p| p.source_bufnr).collect();
        let mut before = self.inner.previewed.lock();
        let mut texts = self.inner.scratch_texts.lock();
        for bufnr in previewed.difference(&before) {
            texts.entry(*bufnr).or_default().showings += 1;
        }
        *before = previewed;
    }

    /// Whether a buffer an edit-in-place window shows has a body whose unit table core has not
    /// offered Neovim.
    fn offers_due(&self) -> bool {
        let offers = self.inner.unit_offers.lock();
        let snap = self.inner.snapshot.read();
        !due_offers(&snap, &offers).is_empty()
    }

    /// Renders each due source and publishes each success, offers Neovim the unit tables it is
    /// due, writes the scratches that are due, then requests again for whatever an edit during the
    /// pass or a failure left due.
    async fn pass(&self) {
        let guard = self.inner.pass.lock().await;
        if let Some((nvim, generation)) = self.target() {
            for source in self.due(generation) {
                let epoch = self.inner.highlights.epoch();
                let (texts, accepted) = {
                    let raw = self.inner.raw.lock();
                    let held = raw.get(&source.bufnr);
                    (
                        held.map(|held| held.texts.clone()).unwrap_or_default(),
                        held.map_or(0, |held| held.accepted),
                    )
                };
                let render = render_source_body(&nvim, source.bufnr, &self.inner.highlights, texts);
                let key = (generation, source.tick, epoch);
                match tokio::time::timeout(self.inner.rpc_timeout, render).await {
                    Ok(Ok(rendered)) => {
                        self.inner.attempts.lock().succeeded(source.bufnr);
                        self.publish(generation, source, epoch, rendered, accepted)
                            .await;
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
            self.offer_tables(&nvim, generation).await;
            self.write_texts(&nvim, generation).await;
        }
        self.inner.coalescer.lock().rendered(Instant::now());
        drop(guard);
        self.request();
    }

    /// Offers `nvim` the unit table of each body [`due_offers`] names, recording each offer before
    /// it is sent and, once Neovim takes a table, the body its marks came from, in the renderer and,
    /// unless a restart has happened since restart `generation`, in the snapshot, where the take is
    /// tapped as [`Published::UnitTable`].
    async fn offer_tables(&self, nvim: &crate::input::Nvim, generation: u64) {
        let due = {
            let mut offers = self.inner.unit_offers.lock();
            let snap = self.inner.snapshot.read();
            let due = due_offers(&snap, &offers);
            for (bufnr, body) in &due {
                offers.entry(*bufnr).or_default().offered = body.version;
            }
            due
        };
        for (bufnr, body) in due {
            let offer = offer_unit_table(nvim, bufnr, body.tick, &body.units);
            let taken = match tokio::time::timeout(self.inner.rpc_timeout, offer).await {
                Ok(Ok(taken)) => taken,
                Ok(Err(e)) => {
                    tracing::warn!("offering buffer {bufnr}'s unit table failed: {e}");
                    false
                }
                Err(_) => {
                    tracing::warn!("offering buffer {bufnr}'s unit table timed out");
                    false
                }
            };
            {
                let mut offers = self.inner.unit_offers.lock();
                let Some(offer) = offers
                    .get_mut(&bufnr)
                    .filter(|offer| offer.offered == body.version)
                else {
                    continue;
                };
                if !taken {
                    tracing::debug!(
                        "Neovim dropped buffer {bufnr}'s unit table of body {}, keeping the marks \
                         of body {:?}",
                        body.version,
                        offer.held
                    );
                    continue;
                }
                offer.held = Some(body.version);
            }
            self.record_take(generation, bufnr, body.version).await;
        }
    }

    /// Records in the snapshot that Neovim took the unit table of `bufnr`'s body `version`, and
    /// taps it, unless a restart has happened since restart `generation` or the take would change
    /// nothing. It fires no wake: a take changes no frame, and the refits it causes bring their own
    /// flush.
    async fn record_take(&self, generation: u64, bufnr: i64, version: u64) {
        if self.target().map(|(_, current)| current) != Some(generation)
            || !self.inner.snapshot.read().takes_unit_table(bufnr, version)
        {
            return;
        }
        let mut snap = self.inner.snapshot.write_async().await;
        if !snap.takes_unit_table(bufnr, version) {
            return;
        }
        snap.take_unit_table(bufnr, version);
        self.inner.snapshot.tap_published(|| Published::UnitTable {
            source_bufnr: bufnr,
            version,
        });
    }

    /// Whether a scratch a preview window shows is due a write under restart `generation`.
    fn writes_due(&self, generation: u64) -> bool {
        let texts = self.inner.scratch_texts.lock();
        let snap = self.inner.snapshot.read();
        !due_writes(&snap, &texts, generation).is_empty()
    }

    /// Writes each scratch [`due_writes`] names with its source's newest text, and records each
    /// write unless a restart has happened since restart `generation`. A write the helper refuses,
    /// or one that fails, is recorded with no lines, so the scratch is due again only at a new
    /// body, which it takes whole. Each record also goes to [`Snapshot::scratch_writes`], through
    /// [`PreviewRenderer::record_write`].
    async fn write_texts(&self, nvim: &crate::input::Nvim, generation: u64) {
        let due = {
            let texts = self.inner.scratch_texts.lock();
            let snap = self.inner.snapshot.read();
            due_writes(&snap, &texts, generation)
        };
        for write in due {
            let held = self.write_text(nvim, &write).await;
            if self.target().map(|(_, current)| current) != Some(generation) {
                return;
            }
            self.inner
                .scratch_texts
                .lock()
                .entry(write.bufnr)
                .or_default()
                .written = Some(ScratchWrite {
                generation,
                showings: write.showings,
                version: write.version,
                lines: held.map(|_| Arc::clone(&write.lines)),
                held: held.unwrap_or((0, 0)),
            });
            let written = held.map(|(scratch_bufnr, tick)| ScratchWritten {
                scratch_bufnr,
                tick: u64::try_from(tick).unwrap_or_default(),
                version: write.version,
            });
            self.record_write(write.bufnr, written).await;
        }
    }

    /// Sets source `bufnr`'s [`Snapshot::scratch_writes`] entry to `written`, or drops it for
    /// `None`, taps it and wakes the front-end, unless that would change nothing
    /// (specs/preview-navigation.md#the-matches).
    async fn record_write(&self, bufnr: i64, written: Option<ScratchWritten>) {
        if self.inner.snapshot.read().scratch_writes.get(&bufnr) == written.as_ref() {
            return;
        }
        {
            let mut snap = self.inner.snapshot.write_async().await;
            if !snap.set_scratch_written(bufnr, written) {
                return;
            }
            self.inner
                .snapshot
                .tap_published(|| Published::ScratchWritten {
                    source_bufnr: bufnr,
                    written,
                });
        }
        (self.inner.wake)();
    }

    /// Brings `write`'s scratch to its newest text: the run of lines that changed since the text
    /// core last wrote there, or the whole text when that is unknown or the helper refuses the
    /// run. Answers the scratch's buffer number and `changedtick` after it, `None` when the
    /// helper wrote nothing or the call failed.
    async fn write_text(&self, nvim: &crate::input::Nvim, write: &DueWrite) -> Option<(i64, i64)> {
        if let Some(before) = &write.before {
            let Some(change) = line_change(before, &write.lines) else {
                return Some(write.held);
            };
            let first = i64::try_from(change.first).unwrap_or(i64::MAX);
            let last = i64::try_from(change.last).unwrap_or(i64::MAX);
            match self
                .call_helper(nvim, write.bufnr, write.held, first, last, &change.lines)
                .await?
            {
                (0, _) => {}
                held => return Some(held),
            }
        }
        match self
            .call_helper(nvim, write.bufnr, (0, 0), 0, -1, &write.lines)
            .await?
        {
            (0, _) => None,
            held => Some(held),
        }
    }

    /// [`set_preview_text`] of `lines` over `first` to `last` of source `bufnr`'s scratch under
    /// `held`, bounded by the RPC timeout, or `None` when it fails or times out.
    async fn call_helper(
        &self,
        nvim: &crate::input::Nvim,
        bufnr: i64,
        held: (i64, i64),
        first: i64,
        last: i64,
        lines: &[String],
    ) -> Option<(i64, i64)> {
        let call = set_preview_text(nvim, bufnr, held, first, last, lines);
        match tokio::time::timeout(self.inner.rpc_timeout, call).await {
            Ok(Ok(answer)) => Some(answer),
            Ok(Err(e)) => {
                tracing::warn!("writing buffer {bufnr}'s preview text failed: {e}");
                None
            }
            Err(_) => {
                tracing::warn!("writing buffer {bufnr}'s preview text timed out");
                None
            }
        }
    }

    /// Publishes `rendered`, the body rendered for `source` under restart `generation` at
    /// highlight `epoch` with the raw-markup texts of `accepted` answers, with its unit table and
    /// the tick of its text, unless a restart has happened since or no page, a preview's or an
    /// edit-in-place window's, shows the source any more, then keeps its preview text as the
    /// source's newest and wakes the front-end.
    ///
    /// Before the body is published, the renderer records its raw-markup blocks, so an answer the
    /// pump reaches meanwhile is judged against them, and keeps only the texts of the blocks the
    /// body holds (specs/raw-markup-text.md#what-core-takes).
    async fn publish(
        &self,
        generation: u64,
        source: DueSource,
        epoch: u64,
        rendered: RenderedSource,
        accepted: u64,
    ) {
        if self.target().map(|(_, current)| current) != Some(generation) {
            return;
        }
        let source_bufnr = source.bufnr;
        let version = self.inner.version.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut raw = self.inner.raw.lock();
            let held = raw.entry(source_bufnr).or_default();
            held.rendered = accepted;
            let kept: HashSet<&str> = rendered.raw.iter().map(|b| b.bytes.as_str()).collect();
            held.texts.retain(|bytes| kept.contains(bytes));
            held.bodies.push((version, rendered.raw.clone()));
            let extra = held.bodies.len().saturating_sub(RAW_BODIES);
            held.bodies.drain(..extra);
        }
        let shown = {
            let mut snap = self.inner.snapshot.write_async().await;
            let shown = snap.page_sources();
            if !shown.contains(&source_bufnr) {
                return;
            }
            let body = PreviewBody {
                version,
                tick: rendered.tick,
                body: Arc::from(rendered.body),
                epoch,
                units: Arc::new(rendered.units),
                projection: Arc::new(rendered.projection),
                parts: Arc::new(Some(rendered.parts)),
                text_map: Arc::new(rendered.text.map),
            };
            snap.push_body(source_bufnr, body.clone(), &shown);
            self.inner
                .snapshot
                .tap_published(|| Published::PreviewBody {
                    source_bufnr,
                    body,
                    kept: shown.clone(),
                });
            shown
        };
        self.inner
            .raw
            .lock()
            .retain(|bufnr, _| shown.contains(bufnr));
        {
            let mut texts = self.inner.scratch_texts.lock();
            for (bufnr, text) in texts.iter_mut() {
                if !shown.contains(bufnr) {
                    text.newest = None;
                }
            }
            texts.entry(source_bufnr).or_default().newest =
                Some((version, Arc::new(rendered.text.lines)));
        }
        (self.inner.wake)();
    }
}

/// The sources of `snap`'s pages that are due: no body is published for one, or its body
/// renders an older `changedtick` than the snapshot reports or another highlight `epoch`, or
/// `texted` names it, since an answer brought raw-markup text its newest body was not rendered
/// with, and [`RenderAttempts`] still allows a render under restart `generation`.
///
/// A body's tick is its text's own, which runs ahead of the report when an edit lands in a
/// buffer that is not current, since Neovim reports the edit only once the buffer is current.
/// A tick only rises, so such a body is current, and a body due whenever its tick differs from
/// the report's would render again on every pass.
fn due_sources(
    snap: &Snapshot,
    attempts: &RenderAttempts,
    generation: u64,
    epoch: u64,
    texted: &HashSet<i64>,
) -> Vec<DueSource> {
    let mut due: Vec<DueSource> = Vec::new();
    for bufnr in snap.page_sources() {
        if bufnr <= 0 {
            continue;
        }
        let tick = snap.markdown_ticks.get(&bufnr).copied().unwrap_or(0);
        let stale = match snap.preview_bodies.get(&bufnr) {
            None => true,
            Some(body) => body.tick < tick || body.epoch != epoch || texted.contains(&bufnr),
        };
        if stale && attempts.allows(bufnr, (generation, tick, epoch)) {
            due.push(DueSource { bufnr, tick });
        }
    }
    due
}

/// The bodies whose unit table Neovim is due: the body of each buffer an edit-in-place window of
/// `snap` shows, once and in buffer order, whose version `offers` does not record as offered.
///
/// A body whose version is the buffer's [`InPlaceBodies::marks`](crate::render::InPlaceBodies)
/// while `offers` records a take is left out: [`Snapshot::push_body`] moved the marks to it, so
/// it was rendered again at the tick of the table Neovim holds, and has that table.
fn due_offers(snap: &Snapshot, offers: &HashMap<i64, UnitOffer>) -> Vec<(i64, PreviewBody)> {
    let mut shown: Vec<i64> = snap
        .in_place
        .values()
        .map(|entry| entry.source_bufnr)
        .collect();
    shown.sort_unstable();
    shown.dedup();
    shown
        .into_iter()
        .filter_map(|bufnr| {
            let body = snap.preview_bodies.get(&bufnr)?;
            let offer = offers.get(&bufnr);
            let offered = offer.map(|offer| offer.offered);
            let marks = snap.in_place_bodies.get(&bufnr).map(|held| held.marks);
            let held = offer.is_some_and(|offer| offer.held.is_some());
            let has_table = held && marks == Some(body.version);
            (offered != Some(body.version) && !has_table).then(|| (bufnr, body.clone()))
        })
        .collect()
}

/// A scratch due a write: its source, and the newest body's version and text, with the lines and
/// the guard of core's last write there when it was made under the same restart generation and
/// since the source's latest showing.
struct DueWrite {
    bufnr: i64,
    version: u64,
    /// The source's [`ScratchText::showings`] when the write was due.
    showings: u64,
    lines: Arc<Vec<String>>,
    /// The lines core last wrote, `None` when unknown.
    before: Option<Arc<Vec<String>>>,
    /// The buffer number and `changedtick` core's last write answered.
    held: (i64, i64),
}

/// The scratches due a write under restart `generation`: of each source a preview window of
/// `snap` shows, once and in buffer order, that has a newest text in `texts` and that core last
/// wrote under another generation, before the source's latest showing, or from another body.
fn due_writes(
    snap: &Snapshot,
    texts: &HashMap<i64, ScratchText>,
    generation: u64,
) -> Vec<DueWrite> {
    let mut shown: Vec<i64> = snap.previews.values().map(|p| p.source_bufnr).collect();
    shown.sort_unstable();
    shown.dedup();
    shown
        .into_iter()
        .filter_map(|bufnr| {
            let text = texts.get(&bufnr)?;
            let (version, lines) = text.newest.clone()?;
            let written = text.written.as_ref().filter(|written| {
                written.generation == generation && written.showings == text.showings
            });
            if written.is_some_and(|written| written.version == version) {
                return None;
            }
            Some(DueWrite {
                bufnr,
                version,
                showings: text.showings,
                lines,
                before: written.and_then(|written| written.lines.clone()),
                held: written.map_or((0, 0), |written| written.held),
            })
        })
        .collect()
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
