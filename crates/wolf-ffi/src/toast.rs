//! The methods of the message toast, [`FfiToast`], and its [`FfiToastLine`]s and
//! [`FfiToastChunk`]s.

use crate::{guarded, pack_flags, FfiColor, FfiToast, FfiToastChunk, FfiToastLine};
use wolf_core::{HighlightTable, Toast};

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

    /// The hidden default, used when the toast is empty or the core is gone.
    pub(crate) fn empty() -> Self {
        Self {
            visible: false,
            kind: String::new(),
            lines: Vec::new(),
        }
    }

    /// Projects a [`wolf_core::Toast`] into the opaque bridge type, resolving
    /// each chunk's colors against `highlights` (the SAME table the frame uses).
    pub(crate) fn from_toast(toast: &Toast, highlights: &HighlightTable) -> Self {
        let lines = toast
            .lines()
            .iter()
            .map(|line| FfiToastLine::from_line(line, highlights))
            .collect();
        Self {
            visible: toast.visible,
            kind: toast.kind(),
            lines,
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
    /// chunk's colors against `highlights`.
    fn from_line(line: &[wolf_core::ToastChunk], highlights: &HighlightTable) -> Self {
        Self {
            chunks: line
                .iter()
                .map(|c| FfiToastChunk::from_chunk(c, highlights))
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
    /// resolving its `attr_id` against `highlights` (like a cell).
    fn from_chunk(chunk: &wolf_core::ToastChunk, highlights: &HighlightTable) -> Self {
        let style = highlights.resolve(chunk.attr_id);
        Self {
            text: chunk.text.clone(),
            fg: style.fg,
            bg: style.bg,
            special: style.special,
            flags: pack_flags(&style),
        }
    }
}
