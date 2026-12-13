//! The methods of the message toast, [`FfiToast`], and its [`FfiToastLine`]s and
//! [`FfiToastChunk`]s.

use crate::{guarded, pack_flags, FfiColor, FfiToast, FfiToastChunk, FfiToastLine};
use wolf_core::Snapshot;

impl FfiToast {
    /// Whether the toast is currently showing.
    #[must_use]
    pub fn visible(&self) -> bool {
        guarded(None, false, || self.visible)
    }

    /// The last message's kind (`emsg`, `echomsg`, `list_cmd`, ...), or `""`.
    #[must_use]
    pub fn kind(&self) -> String {
        guarded(None, String::new(), || self.kind.clone())
    }

    /// Every message's lines flattened in order.
    #[must_use]
    pub fn lines(&self) -> Vec<FfiToastLine> {
        guarded(None, Vec::new(), || self.lines.clone())
    }

    /// The toast's background: `NormalFloat`'s, else `Normal`'s, as
    /// [`Snapshot::toast_style`] resolves it; unset while neither is known.
    #[must_use]
    pub fn bg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || FfiColor::from_opt(self.bg))
    }

    /// The hidden default, used when the toast is empty or the core is gone.
    pub(crate) fn empty() -> Self {
        Self {
            visible: false,
            kind: String::new(),
            lines: Vec::new(),
            bg: None,
        }
    }

    /// Projects `snapshot`'s toast into the opaque bridge type, resolving each chunk's
    /// colors and the toast's background through [`Snapshot::toast_style`]. Public so the
    /// headless `tests/toast_pack.rs` can drive it.
    #[must_use]
    pub fn from_snapshot(snapshot: &Snapshot) -> Self {
        let lines = snapshot
            .toast
            .lines()
            .iter()
            .map(|line| FfiToastLine::from_line(line, snapshot))
            .collect();
        Self {
            visible: snapshot.toast.visible,
            kind: snapshot.toast.kind(),
            lines,
            bg: snapshot.toast_style(0).bg,
        }
    }
}

impl FfiToastLine {
    /// The styled chunks of this line.
    #[must_use]
    pub fn chunks(&self) -> Vec<FfiToastChunk> {
        guarded(None, Vec::new(), || self.chunks.clone())
    }

    /// Builds a line from a slice of [`wolf_core::ToastChunk`]s, resolving each
    /// chunk's colors through `snapshot`'s [`Snapshot::toast_style`].
    fn from_line(line: &[wolf_core::ToastChunk], snapshot: &Snapshot) -> Self {
        Self {
            chunks: line
                .iter()
                .map(|c| FfiToastChunk::from_chunk(c, snapshot))
                .collect(),
        }
    }
}

impl FfiToastChunk {
    /// The chunk's text.
    #[must_use]
    pub fn text(&self) -> String {
        guarded(None, String::new(), || self.text.clone())
    }

    /// The resolved foreground color.
    #[must_use]
    pub fn fg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || FfiColor::from_opt(self.fg))
    }

    /// The resolved background color.
    #[must_use]
    pub fn bg(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || FfiColor::from_opt(self.bg))
    }

    /// The resolved special (underline) color.
    #[must_use]
    pub fn special(&self) -> FfiColor {
        guarded(None, FfiColor::unset(), || FfiColor::from_opt(self.special))
    }

    /// The packed style flags (bold/italic/underline/undercurl/strikethrough).
    #[must_use]
    pub fn flags(&self) -> u8 {
        guarded(None, 0, || self.flags)
    }

    /// Projects a [`wolf_core::ToastChunk`] into the opaque bridge type,
    /// resolving its `attr_id` through `snapshot`'s [`Snapshot::toast_style`].
    fn from_chunk(chunk: &wolf_core::ToastChunk, snapshot: &Snapshot) -> Self {
        let style = snapshot.toast_style(chunk.attr_id);
        Self {
            text: chunk.text.clone(),
            fg: style.fg,
            bg: style.bg,
            special: style.special,
            flags: pack_flags(&style),
        }
    }
}
