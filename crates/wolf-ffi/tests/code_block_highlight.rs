//! Real-nvim integration tests for **treesitter syntax highlighting of code blocks in the
//! Markdown preview**.
//!
//! They drive a REAL, hermetic Neovim — NO mocks, per the project testing policy — and prove
//! the END-TO-END highlight path. Opening a markdown doc with a fenced ```` ```go ```` block
//! and previewing it pushes a body with inline-styled `<span>`s with resolved colors for the
//! code tokens, while an UNKNOWN-language fence falls back to plain `<pre><code>` (no styled
//! spans). A document's YAML front matter highlights exactly as a `yaml` fence of the same
//! lines, delimiters included, in the same body.
//!
//! They combine the STAGING pattern of `tests/treesitter_highlight.rs` (copy the
//! staged `init.lua` next to recursively-copied `nvim-treesitter/` + `parsers/`
//! siblings in a temp dir T, with pre-launch parser and query sanity asserts) with the
//! preview DRIVING pattern of `tests/preview.rs` (`open_preview` → wait for the preview
//! window → `previews()` → `source_bufnr()` → a row's `body_version()` above 0 →
//! `pushed_body`).
//!
//! ## Skipping without the vendored trees
//!
//! Like `treesitter_highlight.rs`, these tests fail without a pinned nvim
//! (`nvim_bin_or_skip`) and skip without both trees (`nvim_treesitter_dir_or_none`,
//! `parsers_dir_or_none`). Each tree resolves from either provider — the Bazel-staged
//! `WOLF_TEST_*` variables first, then the Linux devShell's exports — so they
//! assert on both platforms and skip only on a host carrying neither.
//!
//! Skipping is correct for THESE fixtures, but the reason is the FIXTURES' LANGUAGES,
//! not a disabled highlighter: `wolf_highlight_code_blocks` sits at MODULE level in
//! `runtime/nvim/init.lua`, outside the vendored-tree gate, so it is live wherever
//! nvim runs and gates per LANGUAGE. With no vendored trees it answers `false` here
//! because the fixtures are `go` and `yaml`, while the languages the pinned Neovim ships
//! (`c`, `lua`, `markdown`, `markdown_inline`, `query`, `vim`, `vimdoc`) still highlight.

mod common;

use std::path::PathBuf;

use common::{
    focus_markdown_source, send_ex_command, start_core, wait_for_attach, wait_for_current_file,
    wait_for_markdown_active, wait_for_previews, wait_for_pushed_body, wait_for_window_count,
};

/// The two-pane window count reached after a typed `:vsplit`.
const TWO_PANES: usize = 2;

/// The unambiguous inline-highlight signature: a color-carrying inline span. CSS
/// uses `color: #` (WITH a space) and markers use `class="wolf-src"`, so
/// `<span style="color:#` (no space) matches ONLY a treesitter-highlighted token.
const STYLED_SPAN_SIGNATURE: &str = "<span style=\"color:#";

/// The bundle layout staged in a temp dir: `init.lua` beside copies of the `nvim-treesitter/`
/// and `parsers/` trees, the layout the captive block self-locates and gates on.
struct Bundle {
    /// The temp dir, Neovim's working dir and search root, kept alive until after `shutdown()`.
    tmp: tempfile::TempDir,
    /// The staged `init.lua`.
    init: PathBuf,
    /// The copied `nvim-treesitter/` tree.
    queries: PathBuf,
    /// The copied `parsers/` tree.
    parsers: PathBuf,
}

/// `dir`'s inner `name/` when the resolved tree holds one, else `dir` itself.
fn tree_root(dir: PathBuf, name: &str) -> PathBuf {
    let inner = dir.join(name);
    if inner.is_dir() {
        inner
    } else {
        dir
    }
}

/// Stages the [`Bundle`] for the test named `test`, with the pre-launch checks of the `go`
/// parser and the markdown injections query. Fails without a pinned nvim, and returns `None`
/// after a loud skip when either vendored tree is missing.
fn stage_bundle(test: &str) -> Option<Bundle> {
    common::nvim_bin_or_skip()?;

    let Some(nt_dir) = common::nvim_treesitter_dir_or_none() else {
        eprintln!(
            "\nSKIP: wolf-ffi code_block_highlight::{test} — no nvim-treesitter queries tree: \
             neither WOLF_TEST_NVIM_TREESITTER_DIR (Bazel) nor WOLF_NVIM_TREESITTER_DIR (Linux \
             devShell) resolves. No-op pass.\n"
        );
        return None;
    };

    let Some(parsers_dir) = common::parsers_dir_or_none() else {
        eprintln!(
            "\nSKIP: wolf-ffi code_block_highlight::{test} — no treesitter parsers tree: neither \
             WOLF_TEST_PARSERS_DIR (Bazel) nor WOLF_PARSERS_DIR (Linux devShell) resolves. \
             No-op pass.\n"
        );
        return None;
    };

    let tmp = tempfile::tempdir().expect("failed to create temp staging dir");
    let root = tmp.path();

    let init = root.join("init.lua");
    std::fs::copy(common::init_lua_path(), &init)
        .expect("failed to copy staged init.lua into temp dir");

    let queries = root.join("nvim-treesitter");
    common::copy_dir_recursive(&tree_root(nt_dir, "nvim-treesitter"), &queries)
        .expect("failed to recursively copy the nvim-treesitter tree into the temp dir");

    let parsers = root.join("parsers");
    common::copy_dir_recursive(&tree_root(parsers_dir, "parsers"), &parsers)
        .expect("failed to recursively copy the parsers tree into the temp dir");

    // PRE-LAUNCH sanity: catch mis-staging early with clear messages, BEFORE we pay
    // for an nvim launch.
    let go_so = parsers.join("parser").join("go.so");
    assert!(
        go_so.is_file(),
        "staged compiled go parser should exist at {go_so:?} before launch \
         (rtp resolves it as <T/parsers>/parser/go.so)"
    );
    let injections = queries
        .join("queries")
        .join("markdown")
        .join("injections.scm");
    assert!(
        injections.is_file(),
        "staged markdown injections query should exist at {injections:?} before launch \
         (rtp resolves it as <T/nvim-treesitter>/queries/markdown/injections.scm)"
    );

    Some(Bundle {
        tmp,
        init,
        queries,
        parsers,
    })
}

#[test]
fn code_block_go_highlighted_and_unknown_lang_plain() {
    let Some(bundle) = stage_bundle("code_block_go_highlighted_and_unknown_lang_plain") else {
        return;
    };
    let root = bundle.tmp.path();

    // --- Two fixtures: a highlightable go block, and an unknown-language fence -----
    let hl_md = root.join("hl.md");
    std::fs::write(&hl_md, "# H\n\n```go\npackage main\nfunc f() {}\n```\n")
        .expect("failed to write hl.md into temp dir");
    let plain_md = root.join("plain.md");
    std::fs::write(&plain_md, "# H\n\n```notalang\nsome text here\n```\n")
        .expect("failed to write plain.md into temp dir");

    let handle = start_core(&bundle.init, root);

    // --- 1. Attach ------------------------------------------------------------
    wait_for_attach(&handle);

    // --- 2. POSITIVE: hl.md's go block highlights to inline-styled spans -------
    send_ex_command(&handle, ":e hl.md");
    wait_for_markdown_active(&handle, true, "after :e hl.md");
    // Barrier on hl.md being current: the startup `Untitled.md` is already markdown, so the
    // markdown gate returns at once and the sync `open_preview` would race the buffered `:e`.
    wait_for_current_file(&handle, "hl.md");

    // open_preview() binds the scratch into the active pane, so `:vsplit` first keeps a second pane
    // editing hl.md for step 3's `:e plain.md`.
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );

    let previews = wait_for_previews(&handle, "one hl.md preview", |p| {
        p.iter().any(|row| row.source_name() == "hl.md")
    });
    let hl_bufnr = previews
        .iter()
        .find(|row| row.source_name() == "hl.md")
        .expect("a preview row for hl.md must exist")
        .source_bufnr();
    assert!(
        hl_bufnr > 0,
        "the preview row must carry hl.md's real source bufnr (> 0), got {hl_bufnr}"
    );

    let html = wait_for_pushed_body(&handle, hl_bufnr, "package");
    assert!(
        html.contains(STYLED_SPAN_SIGNATURE),
        "hl.md's pushed body must carry an inline color-styled span for the go tokens \
         (`{STYLED_SPAN_SIGNATURE}`); without one the go block rendered plain: {html}"
    );
    assert!(
        html.contains(r#"class="language-go""#),
        "hl.md's pushed body must keep the `class=\"language-go\"` code wrapper: {html}"
    );

    // --- 3. Negative: an unknown-language fence falls back to plain <pre><code>.
    // Wait for the gate to go false first, or `focus_markdown_source` reads a stale true.
    wait_for_markdown_active(
        &handle,
        false,
        "the in-place bind leaves the (non-markdown) preview scratch pane current",
    );
    focus_markdown_source(&handle);
    send_ex_command(&handle, ":e plain.md");
    wait_for_current_file(&handle, "plain.md");

    let plain_preview_bufnr = handle.open_preview();
    assert!(
        plain_preview_bufnr > 0,
        "open_preview() on plain.md must return a valid preview bufnr (> 0), got \
         {plain_preview_bufnr}"
    );

    let previews = wait_for_previews(&handle, "one plain.md preview", |p| {
        p.iter().any(|row| row.source_name() == "plain.md")
    });
    let plain_bufnr = previews
        .iter()
        .find(|row| row.source_name() == "plain.md")
        .expect("a preview row for plain.md must exist")
        .source_bufnr();
    assert!(
        plain_bufnr > 0,
        "the preview row must carry plain.md's real source bufnr (> 0), got {plain_bufnr}"
    );

    let plain_html = wait_for_pushed_body(&handle, plain_bufnr, "some text here");
    assert!(
        !plain_html.contains(STYLED_SPAN_SIGNATURE),
        "plain.md's pushed body must fall back to PLAIN <pre><code> for the \
         unknown-language fence — no inline color-styled span (`{STYLED_SPAN_SIGNATURE}`): \
         {plain_html}"
    );

    // --- 4. Shutdown ----------------------------------------------------------
    handle.shutdown();
    drop(bundle);
}

/// The `<pre` … `</pre>` regions of `body`, in document order.
fn pre_regions(body: &str) -> Vec<&str> {
    let mut regions = Vec::new();
    let mut from = 0;
    while let Some(open) = body[from..].find("<pre").map(|at| from + at) {
        let Some(close) = body[open..].find("</pre>") else {
            panic!("the `<pre` at {open} is never closed: {body}");
        };
        let end = open + close + "</pre>".len();
        regions.push(&body[open..end]);
        from = end;
    }
    regions
}

/// `region` with every ` data-wolf-unit="…"` attribute removed: a block's unit tag names its
/// lines, so two blocks of the same text on different lines differ there and nowhere else.
fn without_unit_tags(region: &str) -> String {
    const OPEN: &str = " data-wolf-unit=\"";
    let mut kept = String::with_capacity(region.len());
    let mut rest = region;
    while let Some(at) = rest.find(OPEN) {
        let after = &rest[at + OPEN.len()..];
        let Some(len) = after.find('"') else {
            break;
        };
        kept.push_str(&rest[..at]);
        rest = &after[len + 1..];
    }
    kept.push_str(rest);
    kept
}

#[test]
fn front_matter_highlights_as_its_yaml_fence() {
    let Some(bundle) = stage_bundle("front_matter_highlights_as_its_yaml_fence") else {
        return;
    };
    let root = bundle.tmp.path();

    let yaml_so = bundle.parsers.join("parser").join("yaml.so");
    assert!(
        yaml_so.is_file(),
        "staged compiled yaml parser should exist at {yaml_so:?} before launch \
         (rtp resolves it as <T/parsers>/parser/yaml.so)"
    );
    let yaml_highlights = bundle
        .queries
        .join("queries")
        .join("yaml")
        .join("highlights.scm");
    assert!(
        yaml_highlights.is_file(),
        "staged yaml highlights query should exist at {yaml_highlights:?} before launch \
         (rtp resolves it as <T/nvim-treesitter>/queries/yaml/highlights.scm)"
    );

    // The same four lines twice: as the document's front matter, then inside a `yaml` fence.
    std::fs::write(
        root.join("fm.md"),
        "---\nkey-a: a\nkey-b: b\n---\n\n```yaml\n---\nkey-a: a\nkey-b: b\n---\n```\n",
    )
    .expect("failed to write fm.md into temp dir");

    let handle = start_core(&bundle.init, root);
    wait_for_attach(&handle);
    send_ex_command(&handle, ":e fm.md");
    wait_for_current_file(&handle, "fm.md");
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on fm.md must return a valid preview bufnr (> 0), got {preview_bufnr}"
    );

    let previews = wait_for_previews(&handle, "one fm.md preview", |p| {
        p.iter().any(|row| row.source_name() == "fm.md")
    });
    let fm_bufnr = previews
        .iter()
        .find(|row| row.source_name() == "fm.md")
        .expect("a preview row for fm.md must exist")
        .source_bufnr();
    assert!(
        fm_bufnr > 0,
        "the preview row must carry fm.md's real source bufnr (> 0), got {fm_bufnr}"
    );

    let html = wait_for_pushed_body(&handle, fm_bufnr, "key-b");
    let regions = pre_regions(&html);
    assert_eq!(
        regions.len(),
        2,
        "fm.md's pushed body must hold two `<pre>` blocks, the front matter's then the fence's; \
         it holds {}. One is the front matter rendered as Markdown. Body: {html}",
        regions.len()
    );
    let (front, fenced) = (regions[0], regions[1]);
    assert!(
        fenced.contains(STYLED_SPAN_SIGNATURE),
        "premise: the `yaml` fence highlights, carrying `{STYLED_SPAN_SIGNATURE}`; it rendered \
         plain, so the comparison below proves nothing. Fence: {fenced}"
    );
    assert_eq!(
        without_unit_tags(front),
        without_unit_tags(fenced),
        "the front matter's block must equal the `yaml` fence of its lines byte for byte, each \
         with its unit tags removed, since the two blocks stand on different lines. A front \
         matter without `{STYLED_SPAN_SIGNATURE}` went unhighlighted; one with other spans was \
         highlighted as other text or another language"
    );

    handle.shutdown();
    drop(bundle);
}
