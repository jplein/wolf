//! YAML: `#` comments at a line start or after a blank, quoted scalars and block scalar bodies.

use super::{at, line_end, skip_quoted, Sink};

pub(super) fn lex(b: &[u8], sink: &mut Sink) {
    // The current line's first offset, and the column of its first node once one has started.
    let mut start = 0;
    let mut node_col: Option<usize> = None;
    // Whether a node may start here, where a quote, `|` or `>` opens a scalar, not plain text.
    let mut node = true;
    // Open `[` and `{`, inside which `,` ends a node; outside them it is plain text.
    let mut flow = 0usize;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            i += 1;
            start = i;
            node_col = None;
            node = true;
        } else if c == b' ' || c == b'\t' {
            i += 1;
        } else if c == b'#' && (i == 0 || is_blank(b[i - 1])) {
            let end = line_end(b, i);
            sink.line(i, end, "#", false);
            i = end;
        } else if (c == b':' && is_blank(at(b, i + 1))) || (flow > 0 && c == b',') {
            node = true;
            i += 1;
        } else if flow > 0 && (c == b']' || c == b'}') {
            flow -= 1;
            node = false;
            i += 1;
        } else if !node || ((c == b'-' || c == b'?') && is_blank(at(b, i + 1))) {
            i += 1;
        } else if c == b'&' || c == b'!' {
            i = token_end(b, i);
        } else if c == b'[' || c == b'{' {
            flow += 1;
            i += 1;
        } else if c == b'|' || c == b'>' {
            let parent = node_col.unwrap_or((i - start).saturating_sub(1));
            i = block_scalar(b, i, parent, sink);
            start = i;
            node_col = None;
        } else if c == b'"' || c == b'\'' {
            node_col = node_col.or(Some(i - start));
            node = false;
            let end = if c == b'"' {
                skip_quoted(b, i, b'"', true, false)
            } else {
                single_quoted_end(b, i)
            };
            sink.string(i, end);
            if let Some(p) = b[i..end].iter().rposition(|&x| x == b'\n') {
                start = i + p + 1;
            }
            i = end;
        } else {
            node_col = node_col.or(Some(i - start));
            node = false;
            i += 1;
        }
    }
}

/// Lexes the block scalar whose `|` or `>` is at `i` and returns the offset lexing resumes at. A
/// comment may end its header, and its body is every later line that is blank or indented past
/// `parent`, the column of the node that holds it.
fn block_scalar(b: &[u8], i: usize, parent: usize, sink: &mut Sink) -> usize {
    let header_end = line_end(b, i);
    let mut j = i + 1;
    while j < header_end && matches!(b[j], b'+' | b'-' | b'0'..=b'9') {
        j += 1;
    }
    while j < header_end && matches!(b[j], b' ' | b'\t') {
        j += 1;
    }
    if j < header_end && b[j] == b'#' && matches!(b[j - 1], b' ' | b'\t') {
        sink.line(j, header_end, "#", false);
    }
    let body = (header_end + 1).min(b.len());
    let mut k = body;
    while k < b.len() {
        let end = line_end(b, k);
        let text = &b[k..end];
        let indent = text.iter().take_while(|&&x| x == b' ').count();
        let blank = text.iter().all(|&x| x == b' ' || x == b'\t');
        if !blank && indent <= parent {
            break;
        }
        k = (end + 1).min(b.len());
    }
    sink.string(body, k);
    k
}

/// Just past the `'` closing the single-quoted scalar opened at `i`, in which `''` is a quote.
fn single_quoted_end(b: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() {
        if b[j] != b'\'' {
            j += 1;
        } else if at(b, j + 1) == b'\'' {
            j += 2;
        } else {
            return j + 1;
        }
    }
    b.len()
}

/// The end of the anchor or tag at `i`: the next blank, or the end of the text.
fn token_end(b: &[u8], i: usize) -> usize {
    b[i..]
        .iter()
        .position(|&x| is_blank(x))
        .map_or(b.len(), |p| i + p)
}

/// A space, a tab or a line end; `at` reads 0 past the text's end, which counts as one too.
fn is_blank(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0)
}
