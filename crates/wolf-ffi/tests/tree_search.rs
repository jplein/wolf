//! Integration test for the `wolf-ffi` file-TREE bridge surface.
//!
//! This drives the RUST half of the swift-bridge file-tree surface against a
//! REAL, hermetic Neovim — NO mocks, per the project testing policy. It is the
//! sibling of `file_search.rs` (same staging,
//! reusing `tests/common/mod.rs`) but exercises the NEW tree surface added for
//! the macOS file-tree sidebar:
//!
//!   * `WolfCoreHandle::start_tree_search() -> FfiFileSearch`
//!   * `FfiFileSearch::children_of(dir: String) -> Vec<FfiTreeNode>` where
//!     `FfiTreeNode` exposes `name()`, `rel_path()`, `abs_path()`, `is_dir()`
//!   * `FfiFileSearch::rel_path_for(abs: String) -> String` (empty for no match)
//!   * free fn `wolf_ffi_ancestors_to_reveal(rel_path: String) -> Vec<String>`
//!   * `WolfCoreHandle::current_file() -> String` (empty for `None`)
//!   * `WolfCoreHandle::cwd() -> String` (nvim's live, already-canonicalized
//!     working directory; empty until nvim first reports it / after shutdown)
//!
//! ## What this asserts
//!
//! A freshly seeded, nested cwd is reported by `cwd()` (polled until non-empty,
//! then compared canonicalized to the seeded path). The nested cwd streams its
//! files in; the projected tree lists
//! directories-before-files (case-insensitive), includes dotfiles and the dotted
//! directory `.circleci` with its file, and excludes `.gitignore`d files.
//! `rel_path_for` maps a streamed entry's absolute path to
//! its display and yields `""` for an unknown path. `wolf_ffi_ancestors_to_reveal`
//! returns the ancestor dir chain. Finally `open(abs)` is round-tripped: we poll
//! `current_file()` until it equals the opened path (canonicalized, robust to the
//! macOS `/var` -> `/private/var` symlink) and confirm the core stays responsive.

mod common;

use std::path::Path;

use common::{canonicalize, poll_last, start_core, FLUSH_TIMEOUT};
use wolf_ffi::wolf_ffi_ancestors_to_reveal;

// -- seeded layout: a nested tree, a top-level file, a listed dotfile, a gitignored file --
const DIR_SRC: &str = "src";
const DIR_DOCS: &str = "docs";
/// A directory whose name begins with a period, which the tree must list like any other.
const DIR_DOTTED: &str = ".circleci";
/// The file in [`DIR_DOTTED`].
const FILE_DOTTED: &str = ".circleci/config.yml";
const FILE_MAIN: &str = "src/main.rs";
const FILE_LIB: &str = "src/lib.rs";
const FILE_INTRO: &str = "docs/intro.md";
const FILE_README: &str = "README.md";
/// A dotfile: `hidden(false)` means the traversal must still list it.
const FILE_DOTFILE: &str = ".config.md";
/// The file named in `.gitignore`; the traversal must EXCLUDE it.
const FILE_IGNORED: &str = "ignored.md";

#[test]
fn tree_search_projects_children_and_reveals_current_file() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let init_lua = common::init_lua_path();

    // Seed the layout above in a temp cwd. It is nvim's working dir and search root, so `tmp`
    // stays alive until after `shutdown()`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::create_dir_all(tmp.path().join(DIR_SRC)).expect("failed to create src/");
    std::fs::create_dir_all(tmp.path().join(DIR_DOCS)).expect("failed to create docs/");
    std::fs::create_dir_all(tmp.path().join(DIR_DOTTED)).expect("failed to create .circleci/");
    std::fs::write(tmp.path().join(FILE_DOTTED), "version: 2\n")
        .expect("failed to seed .circleci/config.yml");
    std::fs::write(tmp.path().join(FILE_MAIN), "fn main() {}\n")
        .expect("failed to seed src/main.rs");
    std::fs::write(tmp.path().join(FILE_LIB), "// lib\n").expect("failed to seed src/lib.rs");
    std::fs::write(tmp.path().join(FILE_INTRO), "# intro\n").expect("failed to seed docs/intro.md");
    std::fs::write(tmp.path().join(FILE_README), "# readme\n").expect("failed to seed README.md");
    std::fs::write(tmp.path().join(FILE_DOTFILE), "dotfile\n").expect("failed to seed .config.md");
    std::fs::write(tmp.path().join(".gitignore"), format!("{FILE_IGNORED}\n"))
        .expect("failed to seed .gitignore");
    std::fs::write(tmp.path().join(FILE_IGNORED), "ignored\n").expect("failed to seed ignored.md");

    // Canonicalize for path assertions: a macOS temp dir under `/var` resolves to `/private/var`,
    // and wolf-core may report either form.
    let canonical_cwd = tmp
        .path()
        .canonicalize()
        .expect("failed to canonicalize temp cwd");

    let handle = start_core(&init_lua, tmp.path());

    // --- cwd() stays empty until nvim's `wolf_cwd` report lands just after start, so poll.
    // A later `:cd` re-root is flaky headless and is left to manual smoke.
    let reported_cwd = poll_last(|| handle.cwd(), |reported_cwd| !reported_cwd.is_empty());
    assert!(
        !reported_cwd.is_empty(),
        "cwd() should report nvim's live working directory within {FLUSH_TIMEOUT:?} \
         (it stays empty until nvim's first DirChanged/wolf_cwd notification)"
    );
    // Canonicalize the reported cwd too, against the macOS /var -> /private/var symlink.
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

    // --- children_of("") streams in from a background worker: poll until the top level appears.
    let top = poll_last(
        || tree.children_of(String::new()),
        |top| {
            let dirs_present = top.iter().any(|n| n.is_dir() && n.name() == DIR_SRC)
                && top.iter().any(|n| n.is_dir() && n.name() == DIR_DOCS)
                && top.iter().any(|n| n.is_dir() && n.name() == DIR_DOTTED);
            let readme_present = top.iter().any(|n| !n.is_dir() && n.name() == FILE_README);
            dirs_present && readme_present
        },
    );

    // --- version() is > 0 once entries have streamed; kept to prove it never decreases later.
    let v1: u64 = tree.version();
    assert!(
        v1 > 0,
        "version() should be > 0 after entries have streamed in (got {v1})"
    );

    // Directories come before files, each group ordered case-insensitively by name.
    let dir_names: Vec<String> = top
        .iter()
        .filter(|n| n.is_dir())
        .map(|n| n.name())
        .collect();
    let file_names: Vec<String> = top
        .iter()
        .filter(|n| !n.is_dir())
        .map(|n| n.name())
        .collect();

    // The seeded dirs, in case-insensitive name order (".circleci" < "docs" < "src").
    assert_eq!(
        dir_names,
        vec![
            DIR_DOTTED.to_string(),
            DIR_DOCS.to_string(),
            DIR_SRC.to_string()
        ],
        "top-level dirs should be .circleci, docs, src in case-insensitive order (got \
         {dir_names:?}); .circleci missing means a directory whose name begins with a period \
         was hidden"
    );

    // All directory nodes must precede all file nodes in the streamed order.
    let first_file_idx = top.iter().position(|n| !n.is_dir());
    let last_dir_idx = top.iter().rposition(|n| n.is_dir());
    if let (Some(first_file), Some(last_dir)) = (first_file_idx, last_dir_idx) {
        assert!(
            last_dir < first_file,
            "every directory must sort before every file (last_dir={last_dir}, \
             first_file={first_file}, nodes={:?})",
            top.iter()
                .map(|n| (n.name(), n.is_dir()))
                .collect::<Vec<_>>()
        );
    }

    // The top-level file AND the dotfile are present (dotfiles are listed).
    assert!(
        file_names.iter().any(|n| n == FILE_README),
        "top level should contain {FILE_README:?} (got files {file_names:?})"
    );
    assert!(
        file_names.iter().any(|n| n == FILE_DOTFILE),
        "top level should contain the dotfile {FILE_DOTFILE:?} (got files {file_names:?})"
    );

    // The gitignored file must be ABSENT at the top level (and is a file name, so
    // it would surface here if listed).
    assert!(
        !top.iter().any(|n| n.name() == FILE_IGNORED),
        "the gitignored file {FILE_IGNORED:?} must not appear in the tree (nodes={:?})",
        top.iter().map(|n| n.name()).collect::<Vec<_>>()
    );
    assert!(
        !top.iter().any(|n| n.rel_path() == FILE_IGNORED),
        "the gitignored file {FILE_IGNORED:?} must not appear by rel_path either"
    );

    // --- children_of(".circleci") yields its one file -----------------------
    let dotted_children: Vec<(String, String, bool)> = tree
        .children_of(DIR_DOTTED.to_string())
        .iter()
        .map(|n| (n.name(), n.rel_path(), n.is_dir()))
        .collect();
    assert_eq!(
        dotted_children,
        vec![("config.yml".to_string(), FILE_DOTTED.to_string(), false)],
        "children_of(\".circleci\") should be its file config.yml, as (name, rel_path, is_dir)"
    );

    // --- children_of("src") yields exactly the two leaf files ---------------
    let src_children = tree.children_of(DIR_SRC.to_string());
    let src_names: Vec<String> = src_children.iter().map(|n| n.name()).collect();
    // Case-insensitive name order: "lib.rs" < "main.rs".
    assert_eq!(
        src_names,
        vec!["lib.rs".to_string(), "main.rs".to_string()],
        "children_of(\"src\") should be exactly lib.rs, main.rs (got {src_names:?})"
    );
    for node in &src_children {
        assert!(
            !node.is_dir(),
            "src children are leaf files; {:?} should not be a dir",
            node.name()
        );
        let rel = node.rel_path();
        assert!(
            rel.starts_with("src/"),
            "child rel_path should start with \"src/\" (got {rel:?})"
        );
        let abs = node.abs_path();
        let abs_path = Path::new(&abs);
        assert!(
            abs_path.is_absolute(),
            "child abs_path should be absolute (got {abs:?})"
        );
        // Robust against the macOS /var -> /private/var symlink: compare the
        // canonicalized path against the canonicalized cwd.
        let canonical_abs = abs_path
            .canonicalize()
            .expect("each streamed child's abs_path should exist on disk");
        assert!(
            canonical_abs.starts_with(&canonical_cwd),
            "child abs_path should live under the cwd (abs={canonical_abs:?}, \
             cwd={canonical_cwd:?})"
        );
    }

    // --- children_of("src") returns identical nodes across calls with no snapshot change.
    let src_children_again_a = tree.children_of(DIR_SRC.to_string());
    let src_children_again_b = tree.children_of(DIR_SRC.to_string());
    let project = |nodes: &[wolf_ffi::FfiTreeNode]| -> Vec<(String, String, bool)> {
        nodes
            .iter()
            .map(|n| (n.name(), n.rel_path(), n.is_dir()))
            .collect()
    };
    assert_eq!(
        project(&src_children_again_a),
        project(&src_children_again_b),
        "two consecutive children_of(\"src\") calls with no snapshot change must \
         return identical (name, rel_path, is_dir) tuples"
    );
    // And they must still match the original streamed children snapshot.
    assert_eq!(
        project(&src_children_again_a),
        project(&src_children),
        "repeated children_of(\"src\") must equal the first snapshot's children"
    );

    // --- version() is non-decreasing across calls with no reset --------------
    let v2: u64 = tree.version();
    assert!(
        v2 >= v1,
        "version() must be non-decreasing after more streaming/settling \
         (v1={v1}, later={v2})"
    );
    // And two consecutive reads with no intervening reset stay non-decreasing.
    let v3: u64 = tree.version();
    assert!(
        v3 >= v2,
        "two consecutive version() reads must be non-decreasing (v2={v2}, v3={v3})"
    );

    // --- rel_path_for(abs) maps a streamed node's exact abs_path to its `/`-separated display.
    let main_abs = src_children
        .iter()
        .find(|n| n.name() == "main.rs")
        .map(|n| n.abs_path())
        .expect("src/main.rs should be a streamed child of src");
    assert_eq!(
        tree.rel_path_for(main_abs.clone()),
        FILE_MAIN.to_string(),
        "rel_path_for(<abs of src/main.rs>) should be its display {FILE_MAIN:?}"
    );

    // A non-existent absolute path maps to the empty string.
    let bogus_abs = tmp
        .path()
        .join("does/not/exist.md")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        tree.rel_path_for(bogus_abs),
        String::new(),
        "rel_path_for(<unknown abs>) should be the empty string"
    );

    // --- wolf_ffi_ancestors_to_reveal ---------------------------------------
    assert_eq!(
        wolf_ffi_ancestors_to_reveal(FILE_MAIN.to_string()),
        vec![DIR_SRC.to_string()],
        "ancestors_to_reveal(\"src/main.rs\") should be [\"src\"]"
    );
    assert_eq!(
        wolf_ffi_ancestors_to_reveal(FILE_README.to_string()),
        Vec::<String>::new(),
        "ancestors_to_reveal(\"README.md\") should be empty"
    );

    // --- open(abs) then poll current_file() until it equals the opened path -
    handle.open(main_abs.clone());

    // Canonicalize the opened path once for comparison.
    let canonical_opened = Path::new(&main_abs)
        .canonicalize()
        .expect("opened path src/main.rs should exist on disk");

    let current = poll_last(
        || handle.current_file(),
        |current| canonicalize(current) == canonical_opened,
    );
    assert_eq!(
        canonicalize(&current),
        canonical_opened,
        "current_file() should equal the opened path after :e \
         (current={current:?}, opened={main_abs:?})"
    );

    // --- core stays responsive after open -----------------------------------
    let frame = poll_last(|| handle.read_frame(), |frame| frame.cols() > 0);
    assert!(
        frame.cols() > 0,
        "core should stay responsive after open() (frame cols, got {})",
        frame.cols()
    );

    // --- Shutdown: clean teardown -------------------------------------------
    handle.shutdown();

    // Explicitly clean up the temp cwd now that the
    // session is fully torn down.
    drop(tree);
    drop(tmp);
}
