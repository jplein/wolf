//! Tests of the rules that read a tree's layout: `readme-entry`, the flags that drop a rule from
//! `--root`, and anchored paths in string literals and in files with no language.
//!
//! Every tree is written at run time under a scratch directory: `readme-entry` must see files named
//! `Cargo.toml` and `BUILD.bazel`, which no committed fixture may be named.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use doc_lint::run;

/// A fresh directory under Bazel's `TEST_TMPDIR`, or the system temp dir under Cargo.
fn scratch_dir(name: &str) -> PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = base.join(format!("doc-lint-{name}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("cannot create {}: {e}", dir.display()));
    dir
}

fn write_file(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("cannot create {}: {e}", parent.display()));
    }
    fs::write(path, text).unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
}

fn run_cli(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| String::from(*a)).collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run(&args, &mut out, &mut err);
    let out = String::from_utf8(out).expect("stdout must be UTF-8");
    let err = String::from_utf8(err).expect("stderr must be UTF-8");
    (code, out, err)
}

/// An expected stdout line, and what its absence would mean.
type Want<'a> = (&'a str, &'a str);

/// Runs `args` and asserts the exit code and stdout's exact lines, in order.
///
/// On failure it prints each missing line with its meaning, each unexpected line, then the whole
/// stdout and stderr. `unexpected` says what the known look-alike lines would mean.
fn assert_run(case: &str, args: &[&str], code: i32, want: &[Want], unexpected: &str) {
    let (got_code, out, err) = run_cli(args);
    let got: Vec<&str> = out.lines().collect();
    let expected: Vec<&str> = want.iter().map(|(line, _)| *line).collect();
    if got_code == code && got == expected {
        return;
    }
    let mut report = format!(
        "{case}: exit {got_code}, want {code} (0 = clean, 1 = findings, 2 = usage or I/O error)\n"
    );
    let mut left: Vec<&str> = got.clone();
    for (line, meaning) in want {
        match left.iter().position(|l| l == line) {
            Some(at) => {
                left.remove(at);
            }
            None => report.push_str(&format!("missing: {line}\n  meaning: {meaning}\n")),
        }
    }
    for line in &left {
        report.push_str(&format!("unexpected: {line}\n"));
    }
    if !left.is_empty() {
        report.push_str(&format!("  an unexpected line means: {unexpected}\n"));
    }
    if left.is_empty() && got.len() == expected.len() && got != expected {
        report.push_str("the lines are all present but out of order: findings are not sorted\n");
    }
    panic!("{report}stdout:\n{out}stderr:\n{err}");
}

/// Asserts that `args` is a usage error: exit 2, nothing on stdout, the usage text on stderr.
fn assert_usage(case: &str, args: &[&str], meaning: &str) {
    let (code, out, err) = run_cli(args);
    assert!(
        code == 2 && out.is_empty() && err.contains("usage:"),
        "{case}: want exit 2, empty stdout and `usage:` on stderr; got exit {code}. \
         {meaning}\nstdout:\n{out}stderr:\n{err}"
    );
}

#[test]
fn readme_entry_reports_unlisted_sources_and_bad_entries() {
    let root = scratch_dir("readme-entry");
    write_file(&root.join("README.md"), "# Root\n\n#### `gone.rs`\n");
    write_file(&root.join("top.rs"), "fn top() {}\n");
    for name in [
        "lib.rs",
        "sub/helper.rs",
        "sub/extra.rs",
        "unlisted.rs",
        "fenced.rs",
        "nested/inner.rs",
        "nested/other.rs",
    ] {
        write_file(&root.join("pkg").join(name), "fn a() {}\n");
    }
    write_file(&root.join("pkg/script.sh"), "true\n");
    write_file(&root.join("pkg/Cargo.toml"), "");
    write_file(&root.join("pkg/BUILD.bazel"), "");
    write_file(&root.join("pkg/notes.txt"), "plain\n");
    write_file(&root.join("pkg/icon.png"), "\0");
    write_file(&root.join("pkg/data/blob.bin"), "x");
    write_file(
        &root.join("pkg/nested/README.md"),
        "# nested\n\n#### `inner.rs`\n",
    );
    // Each heading's line number is its index plus one; the expected lines below cite them.
    let readme = [
        "# pkg",
        "",
        "## Files",
        "",
        "#### `lib.rs`",
        "",
        "#### `sub/helper.rs`",
        "",
        "#### `lib.rs`",
        "",
        "#### `gone.rs`",
        "",
        "#### `../top.rs`",
        "",
        "#### `nested/inner.rs`",
        "",
        "#### `data/`",
        "",
        "#### `nodir/`",
        "",
        "#### `notes.txt`",
        "",
        "#### `wolf.setup(chan)`",
        "",
        "#### `MAX_LINES`",
        "",
        "#### `spare.rs` and more",
        "",
        "### `level3.rs`",
        "",
        "```text",
        "#### `fenced.rs`",
        "```",
    ];
    write_file(&root.join("pkg/README.md"), &(readme.join("\n") + "\n"));
    let dir = root.to_string_lossy().into_owned();

    assert_run(
        "--root over the readme-entry tree",
        &["--root", &dir],
        1,
        &[
            (
                "pkg/README.md:1: [readme-entry] fenced.rs has no #### entry",
                "a `####` line inside a fenced block counts as an entry",
            ),
            (
                "pkg/README.md:1: [readme-entry] script.sh has no #### entry",
                "a source file in a language other than Rust needs no entry",
            ),
            (
                "pkg/README.md:1: [readme-entry] sub/extra.rs has no #### entry",
                "a file in a subdirectory with no README.md is not owned by the README above it",
            ),
            (
                "pkg/README.md:1: [readme-entry] unlisted.rs has no #### entry",
                "a source file with no entry goes unreported",
            ),
            (
                "pkg/README.md:9: [readme-entry] lib.rs has a second entry; its first is at line 5",
                "a second entry for one file goes unreported",
            ),
            (
                "pkg/README.md:11: [readme-entry] gone.rs does not exist",
                "an entry naming a missing file goes unreported",
            ),
            (
                "pkg/README.md:13: [readme-entry] ../top.rs is outside pkg/",
                "an entry may name a file outside its README's directory",
            ),
            (
                "pkg/README.md:15: [readme-entry] nested/inner.rs belongs to pkg/nested/README.md",
                "an entry may describe a file that a nearer README owns",
            ),
            (
                "pkg/README.md:19: [readme-entry] nodir/ does not exist",
                "a directory entry naming no directory goes unreported",
            ),
            (
                "pkg/nested/README.md:1: [readme-entry] other.rs has no #### entry",
                "a nested README's directory is not checked against it",
            ),
        ],
        "a `Cargo.toml` or `BUILD.bazel` line: the manifests are not exempt; an `icon.png`, \
         `data/blob.bin` or `README.md` line: a file with no language needs an \
         entry; `README.md:3`: the root README.md is in scope; a line for `top.rs`: a file with \
         no README above it is owned; a line at 23, 25, 27 or 29: a heading that is no single \
         path span at level 4 is read as an entry; `data/ does not exist`: a directory entry is \
         tested as a file; `notes.txt` at 21: an existing data file's entry is refused",
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn root_flags_skip_their_rule_alone() {
    let root = scratch_dir("root-flags");
    write_file(&root.join("pkg/README.md"), "# pkg\n");
    write_file(
        &root.join("pkg/a.rs"),
        "// See notes/target.md#absent\nfn a() {}\n",
    );
    write_file(&root.join("notes/target.md"), "# Target\n");
    let dir = root.to_string_lossy().into_owned();
    let entry: Want = (
        "pkg/README.md:1: [readme-entry] a.rs has no #### entry",
        "readme-entry did not run, or the flags given drop it",
    );
    let anchor: Want = (
        "pkg/a.rs:1: [doc-anchor] comment path notes/target.md has no heading with anchor #absent",
        "doc-anchor did not run, or the flags given drop it",
    );
    let others =
        "a rule the flags name was kept, or a finding outside these two rules was reported";

    assert_run(
        "--root with no flag",
        &["--root", &dir],
        1,
        &[entry, anchor],
        others,
    );
    assert_run(
        "--root --skip-readme-entry",
        &["--root", &dir, "--skip-readme-entry"],
        1,
        &[anchor],
        others,
    );
    assert_run(
        "--root --skip-doc-anchor",
        &["--root", &dir, "--skip-doc-anchor"],
        1,
        &[entry],
        others,
    );
    assert_run(
        "--root --skip-doc-anchor --skip-readme-entry",
        &["--root", &dir, "--skip-doc-anchor", "--skip-readme-entry"],
        0,
        &[],
        others,
    );
    assert_run(
        "--root --skip-readme-entry --skip-doc-anchor",
        &["--root", &dir, "--skip-readme-entry", "--skip-doc-anchor"],
        0,
        &[],
        "the flags are accepted in one order only, or the second one is ignored",
    );
    assert_usage(
        "--root --skip-readme-entry --skip-readme-entry",
        &["--root", &dir, "--skip-readme-entry", "--skip-readme-entry"],
        "Exit 1 or 0 means a repeated flag is accepted rather than refused.",
    );
    assert_usage(
        "--root --skip-bogus",
        &["--root", &dir, "--skip-bogus"],
        "Exit 1 or 0 means an unknown flag is ignored rather than refused, so a misspelt skip \
         silently runs or drops a rule.",
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn anchored_paths_in_strings_and_plain_text_are_checked() {
    let root = scratch_dir("string-refs");
    write_file(&root.join("notes/target.md"), "# Target\n\n## Present\n");
    write_file(
        &root.join("src/s.rs"),
        concat!(
            "fn s() {\n",
            "    let _ = \"see notes/target.md#absent\";\n",
            "    let _ = \"see notes/target.md#present\";\n",
            "    let _ = \"see notes/gone.md#x\";\n",
            "    let _ = \"see notes/plain.md\";\n",
            "    let _ = \"multi\n",
            "line notes/target.md#second\";\n",
            "}\n",
        ),
    );
    write_file(
        &root.join("src/c.rs"),
        "// See notes/target.md#absent\nfn c() {}\n",
    );
    write_file(
        &root.join("tools/doc-lint/src/t.rs"),
        "fn t() {\n    let _ = \"see notes/target.md#absent\";\n}\n",
    );
    write_file(
        &root.join("tools/allow.txt"),
        "# see notes/target.md#absent\nnotes/target.md#present\n",
    );
    write_file(
        &root.join("tools/blob.bin"),
        "\0\nsee notes/target.md#absent\n",
    );
    let dir = root.to_string_lossy().into_owned();
    let gone: Want = (
        "src/s.rs:4: [doc-ref] notes/gone.md does not exist",
        "a string's anchored path to a missing file is not reported",
    );

    assert_run(
        "--root over strings and text files",
        &["--root", &dir],
        1,
        &[
            (
                "src/c.rs:1: [doc-anchor] comment path notes/target.md has no heading with \
                 anchor #absent",
                "comments are no longer checked for anchors, or their message lost `comment`",
            ),
            (
                "src/s.rs:2: [doc-anchor] string path notes/target.md has no heading with anchor \
                 #absent",
                "string literals are not read, or their message does not say `string path`",
            ),
            gone,
            (
                "src/s.rs:7: [doc-anchor] string path notes/target.md has no heading with anchor \
                 #second",
                "a later line of a multi-line string is not read, or is reported at the line the \
                 string opens on (6)",
            ),
            (
                "tools/allow.txt:1: [doc-anchor] text path notes/target.md has no heading with \
                 anchor #absent",
                "a file with no language is not read, or its message does not say `text path`",
            ),
        ],
        "`src/s.rs:3` or `tools/allow.txt:2`: a present anchor is reported; `src/s.rs:5`: an \
         anchorless path in a string is read; `tools/doc-lint/src/t.rs`: strings under \
         tools/doc-lint/ are not exempt; `tools/blob.bin`: a file holding NUL is read as text",
    );
    assert_run(
        "--root --skip-doc-anchor over strings and text files",
        &["--root", &dir, "--skip-doc-anchor"],
        1,
        &[gone],
        "a doc-anchor line: the flag does not drop doc-anchor for string or text sites",
    );

    let _ = fs::remove_dir_all(&root);
}
