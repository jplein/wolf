//! Real-Neovim tests that the Markdown preview asks Neovim to highlight only the code blocks
//! whose language and text it has not highlighted since the colours last changed.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`)
//! with the plain repo `init.lua`, so Neovim's own default colorscheme is in force. Each batch
//! core sends the highlight helper is logged by its block count, through a wrapper typed in
//! Neovim; a log read through `probe_values` sees every render the test made before it. Each case
//! previews the logged buffer in another pane and reads each render from the body core pushes,
//! waiting for a version above the last one it read.
//!
//! ## Premises
//!
//! - Core calls `wolf_highlight_code_blocks` by a global lookup at every call, so the wrapper
//!   [`LOG_BATCHES_LUA`] installs sees every batch.
//! - The pinned Neovim highlights a `lua` block, with a span on the number of `local b = 2`, and
//!   answers `false` for `zzznotalang`. A block with no language renders plain. The cases assert
//!   each of these on their first render before relying on it.
//! - `nvim_set_hl` on every `@` group recolours the helper's `lua` spans, and touches no `Normal`,
//!   so the editor's default colours stay put. A plain highlight change fires no `ColorScheme`, so
//!   the case fires it with `:doautocmd ColorScheme`.
//! - Under Neovim's default colorscheme a background flip recolours the `lua` spans and fires no
//!   `ColorScheme`, and Neovim sends the attached UI its changed default colours.
//!   [`a_background_flip_drops_the_cached_highlights`] asserts the last before relying on it.
//! - `preview_in_other(0)` keeps the source's window active, so a typed `setline` edits the source.

mod common;

use std::path::Path;

use common::{ex_command, poll_until, probe_values, start_core_with_temp_md, FlushWaiter};
use wolf_core::WolfCore;

/// A document of two `lua` blocks, one in a language no parser knows and one with no language.
const CACHE_DOC: &str = "# Cache

```lua
local a = 1
```

```lua
local b = 2
```

```zzznotalang
plain text
```

```
bare fence
```
";

/// The 1-based line of [`CACHE_DOC`] holding `local b = 2`.
const SECOND_LUA_LINE: u32 = 8;

/// A document of one `lua` block.
const THEME_DOC: &str = "# Theme\n\n```lua\nlocal a = 1\n```\n";

/// A colour no colorscheme gives a `lua` token, which the case sets on every `@` group.
const SET_COLOR: &str = "color:#123456";

/// What a highlighted token's inline style starts with.
const STYLED_SPAN: &str = "<span style=\"color:#";

/// The `:lua` line that wraps the highlight helper once, logging each batch's block count to
/// `_G.wolf_test_batches`, and empties that log.
const LOG_BATCHES_LUA: &str = "lua if not _G.wolf_test_highlight then \
     _G.wolf_test_highlight = _G.wolf_highlight_code_blocks; \
     _G.wolf_highlight_code_blocks = function(blocks) \
     table.insert(_G.wolf_test_batches, #blocks); \
     return _G.wolf_test_highlight(blocks) end end; \
     _G.wolf_test_batches = {}";

/// The log of batch sizes, comma-joined: `""` before any batch.
const BATCHES_EXPR: &str = "luaeval(\"table.concat(_G.wolf_test_batches, ',')\")";

/// The `<pre>…</pre>` regions of a pushed body, in document order.
fn pre_regions(body: &str) -> Vec<String> {
    let mut regions = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find("<pre") {
        let Some(len) = rest[start..].find("</pre>") else {
            break;
        };
        let end = start + len + "</pre>".len();
        regions.push(rest[start..end].to_string());
        rest = &rest[end..];
    }
    regions
}

/// The log of batch sizes, read after every line typed before it.
fn batches(core: &WolfCore, probe: &Path) -> String {
    probe_values(core, &[BATCHES_EXPR], probe)
        .pop()
        .expect("probe_values returns one value per expression")
}

/// A core on a fixture document previewed in another pane, with the batch log installed before
/// the preview opened.
struct Logged {
    core: WolfCore,
    waiter: FlushWaiter,
    /// Keeps the fixture on disk.
    _file: tempfile::NamedTempFile,
    /// The fixture's buffer number.
    bufnr: i64,
    /// Holds the probe files.
    probe_dir: tempfile::TempDir,
}

/// Starts a core on `doc`, installs the batch log, which it checks is empty, and previews the
/// document in another pane.
fn start_logged(doc: &str) -> Logged {
    let (core, waiter, file) = start_core_with_temp_md(doc);
    ex_command(&core, LOG_BATCHES_LUA);
    let probe_dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let values = probe_values(
        &core,
        &["bufnr()", BATCHES_EXPR],
        &probe_dir.path().join("start.out"),
    );
    let bufnr: i64 = values[0]
        .parse()
        .unwrap_or_else(|e| panic!("bufnr() read {:?}, which is no number ({e})", values[0]));
    assert_eq!(
        values[1], "",
        "the batch log must be empty before any render; got {values:?}"
    );
    let source = core.preview_in_other(0);
    assert_eq!(
        source, bufnr,
        "premise: preview_in_other(0) previews the fixture's buffer {bufnr} in another pane"
    );
    Logged {
        core,
        waiter,
        _file: file,
        bufnr,
        probe_dir,
    }
}

/// The text of `region` with its tags taken out.
fn region_text(region: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in region.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    text
}

/// The first pushed body above version `after` that `done` accepts, as its version, body and
/// `<pre>` regions, which must number `count`.
fn next_render(
    logged: &Logged,
    after: u64,
    count: usize,
    desc: &str,
    done: impl Fn(&str) -> bool,
) -> (u64, String, Vec<String>) {
    let (version, body) = poll_until(
        &logged.waiter,
        &format!("a pushed body above version {after} {desc}"),
        || {
            logged
                .core
                .preview_body(logged.bufnr)
                .map(|b| (b.version, b.body.to_string()))
        },
        |b| {
            b.as_ref()
                .is_some_and(|(version, body)| *version > after && done(body))
        },
    )
    .expect("poll_until returned only once a body was pushed");
    let regions = pre_regions(&body);
    assert_eq!(
        regions.len(),
        count,
        "the render must hold {count} code blocks; got {} regions: {regions:?}",
        regions.len()
    );
    (version, body, regions)
}

/// Asserts the first render of [`CACHE_DOC`] highlights both `lua` blocks and neither other one.
fn assert_cache_doc_highlights(regions: &[String]) {
    for (i, region) in regions.iter().enumerate() {
        let styled = region.contains(STYLED_SPAN);
        assert_eq!(
            styled,
            i < 2,
            "premise: block {i} of the document must be highlighted exactly when it is one of \
             the two `lua` blocks; the `zzznotalang` and bare blocks must render plain. Its \
             region: {region}"
        );
    }
}

/// An edit outside the code blocks asks Neovim nothing, and renders the blocks as before.
#[test]
fn an_unchanged_block_is_not_asked_again() {
    let logged = start_logged(CACHE_DOC);
    let probe = logged.probe_dir.path().join("batches.out");

    let (first, _, regions) = next_render(&logged, 0, 4, "of the document", |b| {
        pre_regions(b).len() == 4
    });
    assert_cache_doc_highlights(&regions);
    let after_first = batches(&logged.core, &probe);
    assert_eq!(
        after_first, "3",
        "the first render must ask Neovim once, about the three blocks with a language. \"4\" \
         means the block with no language was asked too; another log means another batching"
    );

    ex_command(&logged.core, "call setline(1, '# Cache edited')");
    let (_, _, second) = next_render(&logged, first, 4, "holding the edited heading", |b| {
        b.contains("Cache edited")
    });
    let after_second = batches(&logged.core, &probe);
    assert_eq!(
        after_second, "3",
        "a render after an edit outside the code blocks must ask Neovim nothing. \"3,3\" means it \
         asked about the three blocks with a language again, \"3,1\" about one of them"
    );
    assert!(
        second == regions,
        "the code blocks must render as before the edit; before: {regions:?}, after: {second:?}"
    );

    logged.core.shutdown().expect("shutdown should be Ok");
}

/// Changing one block's text asks Neovim about that block alone, and renders its new text.
#[test]
fn only_a_changed_block_is_asked_again() {
    let logged = start_logged(CACHE_DOC);
    let probe = logged.probe_dir.path().join("batches.out");

    let (first, _, regions) = next_render(&logged, 0, 4, "of the document", |b| {
        pre_regions(b).len() == 4
    });
    assert_cache_doc_highlights(&regions);
    assert!(
        regions[1].contains(">2</span>"),
        "premise: the second `lua` block's number `2` must be a highlighted token; its region: {}",
        regions[1]
    );
    assert_eq!(
        batches(&logged.core, &probe),
        "3",
        "the first render must ask Neovim once, about the three blocks with a language"
    );

    ex_command(
        &logged.core,
        &format!("call setline({SECOND_LUA_LINE}, 'local b = 3')"),
    );
    let (_, _, regions) = next_render(
        &logged,
        first,
        4,
        "whose second block holds the edited `local b = 3`",
        |b| {
            pre_regions(b)
                .get(1)
                .is_some_and(|r| region_text(r).contains("local b = 3"))
        },
    );
    let log = batches(&logged.core, &probe);
    assert_eq!(
        log, "3,1",
        "the render after the edit must ask Neovim about the changed block alone. \"3\" means \
         it asked nothing, so the changed block kept the highlights of its old text; \"3,3\" \
         means every block with a language was asked again"
    );
    assert!(
        regions[1].contains(">3</span>") && !regions[1].contains(">2</span>"),
        "the changed block must render its new number `3` highlighted, and not its old `2`; its \
         region: {}",
        regions[1]
    );

    logged.core.shutdown().expect("shutdown should be Ok");
}

/// Recolouring the highlight groups and firing `ColorScheme` reaches the next push.
#[test]
fn a_colorscheme_event_drops_the_cached_highlights() {
    let logged = start_logged(THEME_DOC);

    let (first, _, regions) = next_render(&logged, 0, 1, "of the document", |b| {
        pre_regions(b).len() == 1
    });
    assert!(
        regions[0].contains(STYLED_SPAN) && !regions[0].contains(SET_COLOR),
        "premise: the first render must highlight the `lua` block in colours other than \
         {SET_COLOR}; its region: {}",
        regions[0]
    );

    ex_command(
        &logged.core,
        &format!(
            "lua for _, name in ipairs(vim.fn.getcompletion('@', 'highlight')) do \
             vim.api.nvim_set_hl(0, name, {{ fg = 0x{} }}) end",
            &SET_COLOR["color:#".len()..]
        ),
    );
    ex_command(&logged.core, "doautocmd ColorScheme");

    next_render(
        &logged,
        first,
        1,
        &format!(
            "whose `lua` block carries {SET_COLOR} after every `@` group was recoloured and \
             ColorScheme fired; never means no body was pushed with the new colours"
        ),
        |b| {
            pre_regions(b)
                .first()
                .is_some_and(|r| r.contains(SET_COLOR))
        },
    );

    logged.core.shutdown().expect("shutdown should be Ok");
}

/// A background flip, which fires no `ColorScheme` under Neovim's default colorscheme, reaches
/// the next push.
#[test]
fn a_background_flip_drops_the_cached_highlights() {
    let logged = start_logged(THEME_DOC);

    let (first, _, regions) = next_render(&logged, 0, 1, "of the document", |b| {
        pre_regions(b).len() == 1
    });
    let dark = regions[0].clone();
    assert!(
        dark.contains(STYLED_SPAN),
        "premise: the first render must highlight the `lua` block; its region: {dark}"
    );
    let baseline = logged.core.read_snapshot().highlights.defaults;

    logged.core.set_background(false);
    poll_until(
        &logged.waiter,
        &format!(
            "premise: the snapshot's default colours to differ from {baseline:?} after the flip \
             to a light background; never means Neovim sent no changed default colours"
        ),
        || logged.core.read_snapshot().highlights.defaults,
        |defaults| *defaults != baseline,
    );

    next_render(
        &logged,
        first,
        1,
        &format!(
            "whose `lua` block is highlighted and differs from the dark background's {dark:?} \
             after the flip; never means no body was pushed with the new colours"
        ),
        |b| {
            pre_regions(b)
                .first()
                .is_some_and(|r| r.contains(STYLED_SPAN) && *r != dark)
        },
    );

    logged.core.shutdown().expect("shutdown should be Ok");
}
