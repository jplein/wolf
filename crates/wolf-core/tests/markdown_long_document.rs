//! Tests of the long document, `long_document::generate`: the default document's bytes are
//! pinned, and a document holds the lines it is asked for, give or take its last block.
//!
//! | ID | Test |
//! | --- | --- |
//! | LD1 | `the_default_document_holds_its_pinned_bytes` |
//! | LD2 | `a_document_holds_the_lines_asked_for_give_or_take_its_last_block` |

use wolf_core::markdown::long_document::{generate, DEFAULT_LINES, MAX_BLOCK_LINES};

/// The byte count of `generate(DEFAULT_LINES)`.
const PINNED_BYTES: usize = 1_199_126;

/// The 64-bit FNV-1a hash of `generate(DEFAULT_LINES)`'s bytes.
const PINNED_HASH: u64 = 0x8a10_09ff_88f7_6416;

/// The 64-bit FNV-1a hash of `bytes`, which needs no crate and reads the same on every platform.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// LD1. The default document is the same bytes at every run: a change to the generator's words,
/// its seed or its rules changes its byte count or its hash.
#[test]
fn the_default_document_holds_its_pinned_bytes() {
    let doc = generate(DEFAULT_LINES);
    let (bytes, hash) = (doc.len(), fnv1a(doc.as_bytes()));
    assert_eq!(
        (bytes, hash),
        (PINNED_BYTES, PINNED_HASH),
        "generate(DEFAULT_LINES) holds {bytes} bytes of hash {hash:#018x}, not the pinned \
         {PINNED_BYTES} of {PINNED_HASH:#018x}: pin the new values only in a change that means \
         to change the document every measurement reads"
    );
}

/// LD2. A document holds the lines it is asked for, and at most its last block's more.
#[test]
fn a_document_holds_the_lines_asked_for_give_or_take_its_last_block() {
    for lines in [1, 300, 4_000, DEFAULT_LINES] {
        let got = generate(lines).lines().count();
        assert!(
            (lines..=lines + MAX_BLOCK_LINES).contains(&got),
            "generate({lines}) holds {got} lines, not from {lines} to {}, its last block's \
             MAX_BLOCK_LINES ({MAX_BLOCK_LINES}) more",
            lines + MAX_BLOCK_LINES
        );
    }
}
