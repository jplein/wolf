//! Real-Neovim tests that the Markdown preview asks Neovim to highlight only the code blocks
//! whose language and text it has not highlighted since the colours last changed.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`)
//! with the plain repo `init.lua`, so Neovim's own default colorscheme is in force. Each batch
//! core sends the highlight helper is logged by its block count, through a wrapper typed in
//! Neovim; a log read through `probe_values` sees every render the test made before it.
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
//! - `render_preview` reaches Neovim ahead of queued input, so each render follows a
//!   `probe_values` read, which returns only once every typed line before it has run.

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

/// The `<pre>…</pre>` regions of `html`'s body, in document order.
fn pre_regions(html: &str) -> Vec<String> {
    let body = html.find("<body").map_or("", |start| &html[start..]);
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

/// A core on a fixture document, with the batch log installed and empty.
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

/// Starts a core on `doc` and installs the batch log, which it checks is empty.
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
    Logged {
        core,
        waiter,
        _file: file,
        bufnr,
        probe_dir,
    }
}

/// The `<pre>` regions of a render of `bufnr`, which must be non-empty and hold `count` regions.
fn render_regions(core: &WolfCore, bufnr: i64, count: usize) -> (String, Vec<String>) {
    let html = core.render_preview(bufnr);
    assert!(
        !html.is_empty(),
        "render_preview({bufnr}) returned an empty document, so the render failed"
    );
    let regions = pre_regions(&html);
    assert_eq!(
        regions.len(),
        count,
        "the render must hold {count} code blocks; got {} regions: {regions:?}",
        regions.len()
    );
    (html, regions)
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

/// Rendering an unchanged document again asks Neovim nothing, and renders the same HTML.
#[test]
fn an_unchanged_document_asks_neovim_once() {
    let Logged {
        core,
        bufnr,
        probe_dir,
        ..
    } = start_logged(CACHE_DOC);
    let probe = probe_dir.path().join("batches.out");

    let (first, regions) = render_regions(&core, bufnr, 4);
    assert_cache_doc_highlights(&regions);
    let after_first = batches(&core, &probe);
    assert_eq!(
        after_first, "3",
        "the first render must ask Neovim once, about the three blocks with a language. \"4\" \
         means the block with no language was asked too; another log means another batching"
    );

    let (second, _) = render_regions(&core, bufnr, 4);
    let after_second = batches(&core, &probe);
    assert_eq!(
        after_second, "3",
        "a second render of the unchanged document must ask Neovim nothing. \"3,3\" means it \
         asked about the three blocks with a language again, \"3,1\" about one of them"
    );
    assert!(
        second == first,
        "the second render must equal the first; the first is {} bytes, the second {}",
        first.len(),
        second.len()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Changing one block's text asks Neovim about that block alone, and renders its new text.
#[test]
fn only_a_changed_block_is_asked_again() {
    let Logged {
        core,
        bufnr,
        probe_dir,
        ..
    } = start_logged(CACHE_DOC);
    let probe = probe_dir.path().join("batches.out");

    let (_, regions) = render_regions(&core, bufnr, 4);
    assert_cache_doc_highlights(&regions);
    assert!(
        regions[1].contains(">2</span>"),
        "premise: the second `lua` block's number `2` must be a highlighted token; its region: {}",
        regions[1]
    );
    assert_eq!(
        batches(&core, &probe),
        "3",
        "the first render must ask Neovim once, about the three blocks with a language"
    );

    ex_command(
        &core,
        &format!("call setline({SECOND_LUA_LINE}, 'local b = 3')"),
    );
    assert_eq!(
        batches(&core, &probe),
        "3",
        "the edit must ask Neovim for no highlights before the next render"
    );

    let (_, regions) = render_regions(&core, bufnr, 4);
    let log = batches(&core, &probe);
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

    core.shutdown().expect("shutdown should be Ok");
}

/// Recolouring the highlight groups and firing `ColorScheme` reaches the next renders.
#[test]
fn a_colorscheme_event_drops_the_cached_highlights() {
    let Logged {
        core,
        waiter,
        bufnr,
        ..
    } = start_logged(THEME_DOC);

    let (_, regions) = render_regions(&core, bufnr, 1);
    assert!(
        regions[0].contains(STYLED_SPAN) && !regions[0].contains(SET_COLOR),
        "premise: the first render must highlight the `lua` block in colours other than \
         {SET_COLOR}; its region: {}",
        regions[0]
    );

    ex_command(
        &core,
        &format!(
            "lua for _, name in ipairs(vim.fn.getcompletion('@', 'highlight')) do \
             vim.api.nvim_set_hl(0, name, {{ fg = 0x{} }}) end",
            &SET_COLOR["color:#".len()..]
        ),
    );
    ex_command(&core, "doautocmd ColorScheme");

    poll_until(
        &waiter,
        &format!(
            "a render's `lua` block to carry {SET_COLOR} after every `@` group was recoloured and \
             ColorScheme fired; never means the render kept the highlights from before"
        ),
        || {
            pre_regions(&core.render_preview(bufnr))
                .into_iter()
                .next()
                .unwrap_or_default()
        },
        |region| region.contains(SET_COLOR),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A background flip, which fires no `ColorScheme` under Neovim's default colorscheme, reaches
/// the next renders.
#[test]
fn a_background_flip_drops_the_cached_highlights() {
    let Logged {
        core,
        waiter,
        bufnr,
        ..
    } = start_logged(THEME_DOC);

    let (_, regions) = render_regions(&core, bufnr, 1);
    let dark = regions[0].clone();
    assert!(
        dark.contains(STYLED_SPAN),
        "premise: the first render must highlight the `lua` block; its region: {dark}"
    );
    let baseline = core.read_snapshot().highlights.defaults;

    core.set_background(false);
    poll_until(
        &waiter,
        &format!(
            "premise: the snapshot's default colours to differ from {baseline:?} after the flip \
             to a light background; never means Neovim sent no changed default colours"
        ),
        || core.read_snapshot().highlights.defaults,
        |defaults| *defaults != baseline,
    );

    poll_until(
        &waiter,
        &format!(
            "a render's `lua` block to be highlighted and differ from the dark background's \
             {dark:?} after the flip; never means the render kept the highlights from before"
        ),
        || {
            pre_regions(&core.render_preview(bufnr))
                .into_iter()
                .next()
                .unwrap_or_default()
        },
        |region| region.contains(STYLED_SPAN) && *region != dark,
    );

    core.shutdown().expect("shutdown should be Ok");
}
