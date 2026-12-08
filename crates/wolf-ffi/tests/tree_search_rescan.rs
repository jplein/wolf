//! End-to-end test for the fs-event-driven RESCAN of the file-TREE bridge
//! surface (the macOS sidebar-staleness bug fix): a long-lived
//! `start_tree_search()` session must reflect a file created through the
//! captive Neovim (`:e fresh.md`, insert, `:w`) and a file deleted from disk
//! (`remove_file` + `:bdelete!`), with `version()` advancing on each swap and
//! the directories-before-files projection intact.
//!
//! Modeled on `tree_search.rs` (same staging,
//! reusing `tests/common/mod.rs`, same canonical-cwd comparisons and bounded
//! poll loops). The keystrokes ride the same `send_key` / `FfiKeyEvent` path
//! the generated Swift glue uses, mirroring `cmdline_ui.rs`.

mod common;

use std::path::Path;

use common::{
    char_key, named_key, poll_last, send_ex_command, start_core, type_str, FLUSH_TIMEOUT, KIND_ESC,
};

// -- seeded layout: a dir and a top-level file, so ordering has both kinds and delete has survivors
const DIR_DOCS: &str = "docs";
const FILE_INTRO: &str = "docs/intro.md";
const FILE_README: &str = "README.md";
/// The file created THROUGH nvim after the baseline settles, then deleted.
const FILE_FRESH: &str = "fresh.md";

#[test]
fn tree_search_rescan_reflects_write_and_delete() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let init_lua = common::init_lua_path();

    // Seed a fresh temp cwd; keep `tmp` alive until after `shutdown()` (it is
    // nvim's working dir + search root), then drop it explicitly at the end.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::create_dir_all(tmp.path().join(DIR_DOCS)).expect("failed to create docs/");
    std::fs::write(tmp.path().join(FILE_INTRO), "# intro\n").expect("failed to seed docs/intro.md");
    std::fs::write(tmp.path().join(FILE_README), "# readme\n").expect("failed to seed README.md");

    // Canonicalize for path comparisons: a macOS temp dir under `/var` resolves to `/private/var`,
    // and wolf-core may report either form.
    let canonical_cwd = tmp
        .path()
        .canonicalize()
        .expect("failed to canonicalize temp cwd");

    let handle = start_core(&init_lua, tmp.path());

    // Readiness gate before driving keys: `cwd()` stays empty until nvim's first `wolf_cwd`
    // report, so poll it non-empty, as `tree_search` does.
    let reported_cwd = poll_last(|| handle.cwd(), |reported_cwd| !reported_cwd.is_empty());
    assert!(
        !reported_cwd.is_empty(),
        "cwd() should report nvim's live working directory within {FLUSH_TIMEOUT:?}"
    );
    let canonical_reported = Path::new(&reported_cwd)
        .canonicalize()
        .expect("cwd() should report a path that exists on disk");
    assert_eq!(
        canonical_reported, canonical_cwd,
        "cwd() should equal the seeded cwd after nvim settles its directory \
         (reported={reported_cwd:?}, seeded={canonical_cwd:?})"
    );

    // The tree gets its OWN long-lived `FfiFileSearch` via `start_tree_search()`.
    let tree = handle.start_tree_search();

    // --- baseline: root children stream in from a background worker; poll until both appear.
    let top = poll_last(
        || tree.children_of(String::new()),
        |top| {
            top.iter().any(|n| n.is_dir() && n.name() == DIR_DOCS)
                && top.iter().any(|n| !n.is_dir() && n.name() == FILE_README)
        },
    );
    assert!(
        top.iter().any(|n| n.is_dir() && n.name() == DIR_DOCS)
            && top.iter().any(|n| !n.is_dir() && n.name() == FILE_README),
        "baseline root children should hold docs/ and README.md within \
         {FLUSH_TIMEOUT:?} (got {:?})",
        top.iter()
            .map(|n| (n.name(), n.is_dir()))
            .collect::<Vec<_>>()
    );

    // Capture the version BEFORE the write, so the rescan's swap is provable as
    // an advance past this point.
    let v_pre: u64 = tree.version();

    // --- write flow: `:e fresh.md`, insert, `:w`. BufWritePost triggers the debounced rescan,
    // which must surface a new root node.
    send_ex_command(&handle, &format!(":e {FILE_FRESH}"));
    handle.send_key(char_key('i'));
    type_str(&handle, "hello");
    handle.send_key(named_key(KIND_ESC));
    send_ex_command(&handle, ":w");

    // Require the node and a version advance: the version wakes the Swift side into
    // `scheduleRefresh()`, so a node without a bump is invisible in the real UI.
    let top = poll_last(
        || tree.children_of(String::new()),
        |top| top.iter().any(|n| !n.is_dir() && n.name() == FILE_FRESH) && tree.version() > v_pre,
    );
    let fresh_seen = top.iter().any(|n| !n.is_dir() && n.name() == FILE_FRESH);
    assert!(
        fresh_seen,
        "a file node {FILE_FRESH:?} should appear at the root after :w \
         (got {:?})",
        top.iter()
            .map(|n| (n.name(), n.is_dir()))
            .collect::<Vec<_>>()
    );
    let v_post = tree.version();
    assert!(
        v_post > v_pre,
        "version() must advance past the pre-write value once the rescan swaps \
         (pre={v_pre}, post={v_post})"
    );
    let fresh_node = top
        .iter()
        .find(|n| n.name() == FILE_FRESH)
        .expect("fresh.md node was just asserted present");
    assert_eq!(
        fresh_node.rel_path(),
        FILE_FRESH,
        "the new top-level file's rel_path should be its bare name"
    );

    // --- delete flow: remove from disk before `:bdelete!`, so the BufDelete-triggered rescan
    // walks a tree that no longer holds the file.
    std::fs::remove_file(tmp.path().join(FILE_FRESH)).expect("failed to remove fresh.md");
    send_ex_command(&handle, ":bdelete!");

    let top = poll_last(
        || tree.children_of(String::new()),
        |top| !top.iter().any(|n| n.name() == FILE_FRESH),
    );
    let fresh_gone = !top.iter().any(|n| n.name() == FILE_FRESH);
    assert!(
        fresh_gone,
        "the {FILE_FRESH:?} node should disappear after remove_file + :bdelete! \
         (got {:?})",
        top.iter()
            .map(|n| (n.name(), n.is_dir()))
            .collect::<Vec<_>>()
    );

    // --- the projection invariants survive the swaps -------------------------
    // The survivors are all still there…
    assert!(
        top.iter().any(|n| n.is_dir() && n.name() == DIR_DOCS),
        "docs/ must survive the rescans (got {:?})",
        top.iter().map(|n| n.name()).collect::<Vec<_>>()
    );
    assert!(
        top.iter().any(|n| !n.is_dir() && n.name() == FILE_README),
        "README.md must survive the rescans (got {:?})",
        top.iter().map(|n| n.name()).collect::<Vec<_>>()
    );
    // …and every directory node still precedes every file node, exactly as the
    // initial-stream ordering assertion in `tree_search` demands.
    let first_file_idx = top.iter().position(|n| !n.is_dir());
    let last_dir_idx = top.iter().rposition(|n| n.is_dir());
    if let (Some(first_file), Some(last_dir)) = (first_file_idx, last_dir_idx) {
        assert!(
            last_dir < first_file,
            "directories must still sort before files after the rescan swaps \
             (last_dir={last_dir}, first_file={first_file}, nodes={:?})",
            top.iter()
                .map(|n| (n.name(), n.is_dir()))
                .collect::<Vec<_>>()
        );
    }

    // --- Shutdown: clean teardown -------------------------------------------
    handle.shutdown();
    drop(tree);
    drop(tmp);
}
