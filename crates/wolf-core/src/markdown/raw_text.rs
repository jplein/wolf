//! The text of raw-markup blocks, which a page reads off its DOM and core holds
//! (specs/raw-markup-text.md).
//!
//! [`question`] answers what core asks a window's page about the raw-markup blocks of the body
//! it shows, and the renderer checks the page's answer against it before it holds the text in a
//! [`RawTexts`], keyed by each block's source bytes. [`super::render_body_with_raw`] renders a
//! body with the texts held, and lists each raw-markup block it met as a [`RawBlock`].

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::render::Snapshot;

/// One text node a page answered for a raw-markup block: its text as the DOM holds it, whether a
/// line of the page starts at it, and whether the page keeps its white space
/// (specs/raw-markup-text.md#what-the-page-reads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawNode {
    /// The node's text, its `data`.
    pub text: String,
    /// Whether a line of the page starts at the node.
    pub starts_line: bool,
    /// Whether the page keeps the node's white space, as in a `pre`.
    pub kept: bool,
}

/// The text nodes core holds for raw-markup blocks, keyed by each block's source bytes, so that a
/// block whose bytes a later body holds again keeps its text (specs/raw-markup-text.md#the-question).
/// Cloning shares the map until one clone changes it.
#[derive(Clone, Debug, Default)]
pub struct RawTexts {
    held: Arc<HashMap<String, Arc<[RawNode]>>>,
}

impl RawTexts {
    /// Holds `nodes` as the text of every block whose source bytes are `block`.
    pub fn insert(&mut self, block: &str, nodes: Vec<RawNode>) {
        Arc::make_mut(&mut self.held).insert(block.to_owned(), nodes.into());
    }

    /// The nodes held for a block whose source bytes are `block`, `None` for none.
    #[must_use]
    pub fn get(&self, block: &str) -> Option<&[RawNode]> {
        self.held.get(block).map(|nodes| &**nodes)
    }

    /// Keeps only the texts of the blocks whose source bytes `keep` accepts.
    pub(crate) fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        if self.held.keys().all(|block| keep(block)) {
            return;
        }
        Arc::make_mut(&mut self.held).retain(|block, _| keep(block));
    }
}

/// One raw-markup block a render met, in document order: its unit's index, its source bytes,
/// whether it holds nothing but HTML comments and white space, and whether the render held text
/// for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawBlock {
    /// The index of the block's unit in the body's unit table.
    pub unit: usize,
    /// The block's bytes in the source: the range of its `Start(HtmlBlock)` event.
    pub source: Range<usize>,
    /// Whether the block holds nothing but HTML comments and white space, which core never asks
    /// about (specs/raw-markup-text.md#the-question).
    pub comment_only: bool,
    /// Whether the render held text for the block.
    pub texted: bool,
}

/// How many bytes of text a page may answer for each byte of a block's source: a NUL byte
/// becomes `U+FFFD`'s three, and no character reference writes more than three for each of its
/// own (specs/raw-markup-text.md#what-core-takes).
pub const RAW_TEXT_GROWTH: usize = 3;

/// One block of a body core may hold an answer for: its unit's lines and its source bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BlockBytes {
    /// The unit's first line, 1-based.
    pub(crate) first: u32,
    /// The unit's last line, 1-based and inclusive.
    pub(crate) last: u32,
    /// The block's source bytes, which key its text.
    pub(crate) bytes: String,
}

/// What core asks window `win`'s page about: the source and the version of the body it asks of,
/// and each raw-markup block it asks about, by its unit's lines, with whether the page is to read
/// it.
pub(crate) struct Asked {
    /// The source buffer the body renders.
    pub(crate) source_bufnr: i64,
    /// The body's [`crate::render::PreviewBody::version`].
    pub(crate) version: u64,
    /// Each block, as `(first, last, read)`, in unit order.
    pub(crate) asks: Vec<(u32, u32, bool)>,
}

/// What core asks window `win`'s page about in `snap`, as [`question`] writes it, or `None` for a
/// window with no body.
pub(crate) fn asked(snap: &Snapshot, win: i64) -> Option<Asked> {
    let (source_bufnr, body, frame) = if let Some(preview) = snap.previews.get(&win) {
        let body = snap.preview_bodies.get(&preview.source_bufnr)?;
        (preview.source_bufnr, body, None)
    } else {
        let (frame, body) = snap.in_place_frame(win)?;
        (frame.source_bufnr, body, Some(frame))
    };
    let newest = snap
        .preview_bodies
        .get(&source_bufnr)
        .is_some_and(|newest| newest.version == body.version);
    let asks = body
        .projection
        .pending()
        .iter()
        .filter_map(|&unit| body.units.get(unit as usize))
        .map(|unit| {
            let active = frame.is_some_and(|f| {
                unit.first_line <= f.table_last && unit.last_line >= f.table_first
            });
            (unit.first_line, unit.last_line, newest && !active)
        })
        .collect();
    Some(Asked {
        source_bufnr,
        version: body.version,
        asks,
    })
}

/// The question core answers window `win`'s page in `snap`, as
/// specs/raw-markup-text.md#the-question says: `{"version":v,"asks":[[first,last,read],…]}`, the
/// raw-markup blocks of the body the window shows that the body has no text for, in unit order,
/// `read` true where the page is to read the block. The body is a preview window's source's
/// newest, or an edit-in-place window's frame's, and `read` is false in a body that is not its
/// source's newest, and in a block that shares a line with the frame's range. `None` for a window
/// with no such body.
#[must_use]
pub fn question(snap: &Snapshot, win: i64) -> Option<String> {
    let asked = asked(snap, win)?;
    let asks: Vec<serde_json::Value> = asked
        .asks
        .iter()
        .map(|&(first, last, read)| serde_json::json!([first, last, read]))
        .collect();
    Some(serde_json::json!({ "version": asked.version, "asks": asks }).to_string())
}

/// A node of a page's answer on the wire, as `[text, starts_line, kept]`.
type NodeWire = (String, bool, bool);

/// A page's answer, as specs/raw-markup-text.md#the-answer writes it.
#[derive(serde::Deserialize)]
struct AnswerWire {
    version: u64,
    blocks: Vec<(u32, u32, Vec<NodeWire>)>,
}

/// A page's answer, parsed: the version of the body it read and each block's nodes.
pub(crate) struct Answer {
    /// The version of the body the page read.
    pub(crate) version: u64,
    /// Each block, as its unit's first and last line and its nodes.
    pub(crate) blocks: Vec<(u32, u32, Vec<RawNode>)>,
}

/// `answer` parsed, or `None` for one that is not the spec's JSON.
pub(crate) fn parse_answer(answer: &str) -> Option<Answer> {
    let wire: AnswerWire = serde_json::from_str(answer).ok()?;
    let blocks = wire
        .blocks
        .into_iter()
        .map(|(first, last, nodes)| {
            let nodes = nodes
                .into_iter()
                .map(|(text, starts_line, kept)| RawNode {
                    text,
                    starts_line,
                    kept,
                })
                .collect();
            (first, last, nodes)
        })
        .collect();
    Some(Answer {
        version: wire.version,
        blocks,
    })
}

/// Why core refuses one block of an answer (specs/raw-markup-text.md#what-core-takes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// No raw-markup unit of the body has the block's lines.
    Lacks,
    /// The question did not list the block with `read` true.
    NotAsked,
    /// Core holds text for the block's bytes, and the first answer stands.
    Held,
    /// The block has more nodes than its source has bytes, an empty node, or more text than
    /// [`RAW_TEXT_GROWTH`] times its source's bytes.
    PastBound,
}

/// The check of one block of an answer, `(first, last, nodes)`, against the blocks of the body it
/// names, `blocks`, the question's `asks` and the texts core holds: the block's bytes when it
/// passes, else why it is refused.
pub(crate) fn check_block<'b>(
    (first, last, nodes): (u32, u32, &[RawNode]),
    blocks: &'b [BlockBytes],
    asks: &[(u32, u32, bool)],
    held: &RawTexts,
) -> Result<&'b str, Refusal> {
    let block = blocks
        .iter()
        .find(|b| b.first == first && b.last == last)
        .ok_or(Refusal::Lacks)?;
    if !asks.contains(&(first, last, true)) {
        return Err(Refusal::NotAsked);
    }
    if held.get(&block.bytes).is_some() {
        return Err(Refusal::Held);
    }
    let bytes = block.bytes.len();
    let text: usize = nodes.iter().map(|n| n.text.len()).sum();
    if nodes.len() > bytes
        || nodes.iter().any(|n| n.text.is_empty())
        || text > RAW_TEXT_GROWTH.saturating_mul(bytes)
    {
        return Err(Refusal::PastBound);
    }
    Ok(&block.bytes)
}
