//! Tests over trees written at run time: the flag that drops a rule from `--root`, anchored paths
//! in string literals and in files with no language, and `--files` under a `--root`.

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
fn skip_doc_anchor_drops_its_rule_alone() {
    let root = scratch_dir("skip-doc-anchor");
    write_file(
        &root.join("pkg/a.rs"),
        "// See notes/target.md#absent\n// See notes/gone.md\nfn a() {}\n",
    );
    write_file(&root.join("notes/target.md"), "# Target\n");
    let dir = root.to_string_lossy().into_owned();
    let anchor: Want = (
        "pkg/a.rs:1: [doc-anchor] comment path notes/target.md has no heading with anchor #absent",
        "doc-anchor did not run",
    );
    let gone: Want = (
        "pkg/a.rs:2: [doc-ref] notes/gone.md does not exist",
        "doc-ref did not run, or --skip-doc-anchor drops more than its own rule",
    );

    assert_run(
        "--root with no flag",
        &["--root", &dir],
        1,
        &[anchor, gone],
        "a finding outside doc-anchor and doc-ref was reported over this tree",
    );
    assert_run(
        "--root --skip-doc-anchor",
        &["--root", &dir, "--skip-doc-anchor"],
        1,
        &[gone],
        "a doc-anchor line: the flag does not drop its rule; any other: a finding outside \
         doc-anchor and doc-ref was reported",
    );
    assert_usage(
        "--root --skip-doc-anchor --skip-doc-anchor",
        &["--root", &dir, "--skip-doc-anchor", "--skip-doc-anchor"],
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

/// `--root <dir> --files` reads a relative path under `<dir>` and resolves every reference against
/// `<dir>`, even in a file outside it, as in a scratch copy of a source file. The copy's directory
/// holds a decoy of the one target the root lacks, and the cwd holds neither target.
#[test]
fn files_under_a_root_resolve_against_that_root() {
    let scratch = scratch_dir("files-root");
    let root = scratch.join("root");
    let outside = scratch.join("outside");
    let text = "// See notes/kept.md\nfn kept() {}\n\n// See notes/gone.md\nfn gone() {}\n";
    write_file(&root.join("notes/kept.md"), "# Kept\n");
    write_file(&root.join("src/q.rs"), text);
    write_file(&outside.join("q.rs"), text);
    write_file(&outside.join("notes/gone.md"), "# Gone\n");
    let dir = root.to_string_lossy().into_owned();
    let copy = outside.join("q.rs").to_string_lossy().into_owned();
    let unresolved = "line 1: references resolve against the file's own directory or the cwd, \
                      not the root: outside/ holds only the decoy, src/ and the cwd neither target";

    let gone = format!("{copy}:4: [doc-ref] notes/gone.md does not exist");
    assert_run(
        "--root --files with a path outside the root",
        &["--root", &dir, "--files", &copy],
        1,
        &[(
            gone.as_str(),
            "the root's missing target is not reported, or exit 2: --files after --root is \
             refused",
        )],
        unresolved,
    );
    assert_run(
        "--root --files with a path relative to the root",
        &["--root", &dir, "--files", "src/q.rs"],
        1,
        &[(
            "src/q.rs:4: [doc-ref] notes/gone.md does not exist",
            "the root's missing target is not reported, or exit 2: the path is read relative to \
             the cwd, not the root",
        )],
        unresolved,
    );

    let missing = scratch.join("missing").to_string_lossy().into_owned();
    let (code, out, err) = run_cli(&["--root", &missing, "--files", &copy]);
    assert!(
        code == 2 && out.is_empty() && err.contains("not a directory"),
        "--root naming no directory: want exit 2, empty stdout and `not a directory` on stderr; \
         got exit {code}. Exit 1 with doc-ref lines means references resolved against a \
         directory that does not exist.\nstdout:\n{out}stderr:\n{err}"
    );

    let _ = fs::remove_dir_all(&scratch);
}
