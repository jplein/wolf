//! Tests of `lost-sentences`: what `sentence_units` reads as a sentence, which sentences
//! `lost_sentences` lists as lost or doubled over two trees written at run time, its path filter,
//! and the lines and exit codes of `run()` under `lost-sentences`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use doc_lint::{lost_sentences, run, sentence_units, SentenceChange};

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

/// A scratch `before` and `after` tree, each file given as `(path, text)`, both directories made
/// even when a side holds no file.
fn trees(name: &str, before: &[(&str, &str)], after: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    let root = scratch_dir(name);
    let (old, new) = (root.join("before"), root.join("after"));
    for (dir, files) in [(&old, before), (&new, after)] {
        fs::create_dir_all(dir).unwrap_or_else(|e| panic!("cannot create {}: {e}", dir.display()));
        for (path, text) in files {
            write_file(&dir.join(path), text);
        }
    }
    (old, new)
}

/// `lost_sentences` over the trees, as the CLI lines its changes print.
fn listed(case: &str, old: &Path, new: &Path, filters: &[&str]) -> Vec<String> {
    lost_sentences(old, new, filters)
        .unwrap_or_else(|e| panic!("{case}: lost_sentences failed: {e}"))
        .iter()
        .map(SentenceChange::to_string)
        .collect()
}

fn units(text: &str) -> Vec<String> {
    sentence_units(text).into_iter().collect()
}

fn set(items: &[&str]) -> Vec<String> {
    items
        .iter()
        .map(|s| s.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[test]
fn sentence_units_drop_markers_links_and_bold() {
    let cases: &[(&str, &[&str], &str)] = &[
        (
            "## Two words. Next one.",
            &["Two words.", "Next one."],
            "a `##` left in the unit means heading markers are kept",
        ),
        (
            "- **Bold** item.",
            &["Bold item."],
            "a `-` left means list markers are kept, `**` that bold is",
        ),
        (
            "* Star.",
            &["Star."],
            "a `*` left means star bullets are kept",
        ),
        (
            "1. First.",
            &["First."],
            "a `1.` left means numbered markers are kept",
        ),
        (
            "See [the spec](x.md#y) now.",
            &["See [] now."],
            "any text or target inside the brackets means a link is kept, so a retargeted link \
             reads as a lost sentence",
        ),
        (
            "![alt](a.png) here.",
            &["[] here."],
            "a `!` or the alt text left means an image is read as text beside a link",
        ),
        (
            "A  b\tc.",
            &["A b c."],
            "a double space or a tab left means whitespace runs are not made one space",
        ),
    ];
    for (input, want, meaning) in cases {
        assert_eq!(
            units(input),
            set(want),
            "sentence_units({input:?}) gave the left set, want the right: {meaning}"
        );
    }
}

#[test]
fn sentence_units_split_only_before_an_opener() {
    let line = "One. Two! Three? `four` five. [x](y) six. (seven) eight. \"nine\" ten.";
    assert_eq!(
        units(line),
        set(&[
            "One.",
            "Two!",
            "Three?",
            "`four` five.",
            "[] six.",
            "(seven) eight.",
            "\"nine\" ten.",
        ]),
        "a sentence ends at . ! or ? before a capital, a backtick, [, ( or \": fewer units mean \
         an opener does not split, a unit holding two sentences names which"
    );
    assert_eq!(
        units("e.g. lower case. 3 more. Four."),
        set(&["e.g. lower case. 3 more.", "Four."]),
        "a split before a lowercase letter or a digit cuts a sentence at an abbreviation or a \
         number, so one edit would read as several sentences lost"
    );
}

#[test]
fn table_row_is_one_unit_and_its_rule_row_none() {
    assert_eq!(
        units("| a. B | c |"),
        set(&["| a. B | c |"]),
        "a table row is one unit whole: two units mean it was split at `. B` as prose"
    );
    for rule in ["| --- | :-: |", "---"] {
        assert_eq!(
            units(rule),
            Vec::<String>::new(),
            "{rule:?} is a rule row and holds no sentence, so realigning a table loses nothing"
        );
    }
}

#[test]
fn last_verified_line_is_no_sentence() {
    let (old, new) = trees(
        "last-verified",
        &[("a.md", "Kept sentence.\n\nLast verified at commit `aaa`.\n")],
        &[("a.md", "Kept sentence.\n\nLast verified at commit `bbb`.\n")],
    );
    assert_eq!(
        listed("last verified", &old, &new, &[]),
        Vec::<String>::new(),
        "a note's verified-at line changes its commit at every check, and is no sentence: a lost \
         line naming `aaa` means it is read as one"
    );
}

#[test]
fn fenced_code_is_no_sentence() {
    let before = "Kept.\n\n```\nCode line. More.\n```\n\n~~~\nTilde line.\n~~~\n\n\
                  ````\n```\nInside four.\n````\n";
    let after = "Kept.\n\n```\nCode changed.\n```\n\n~~~\nTilde changed.\n~~~\n\n\
                 ````\n```\nInside changed.\n````\n";
    let (old, new) = trees("fenced", &[("a.md", before)], &[("a.md", after)]);
    assert_eq!(
        listed("fenced", &old, &new, &[]),
        Vec::<String>::new(),
        "fenced code holds no sentence: a lost `Code line.` or `Tilde line.` means a fence is \
         read as prose, a lost `Inside four.` that a ``` line closed the ```` fence"
    );
}

#[test]
fn sentence_removed_from_every_file_is_lost() {
    let (old, new) = trees(
        "removed",
        &[("d.md", "Gone sentence.\n")],
        &[("d.md", "x.\n")],
    );
    let changes = lost_sentences(&old, &new, &[]).expect("both trees are directories");
    assert_eq!(
        changes,
        vec![SentenceChange {
            path: "d.md".to_string(),
            unit: "Gone sentence.".to_string(),
            holders: 0,
        }],
        "d.md's only sentence is in no file after the change, so it is lost with 0 holders; a \
         change for `x.` means a sentence the change added is listed"
    );
    assert_eq!(
        changes[0].to_string(),
        "lost d.md: Gone sentence.",
        "the line the CLI prints for a lost sentence"
    );
}

#[test]
fn sentence_moved_to_another_file_is_not_lost() {
    let (old, new) = trees(
        "moved",
        &[("b.md", "Moved sentence. Kept.\n")],
        &[("b.md", "Kept.\n"), ("c.md", "Moved sentence.\n")],
    );
    assert_eq!(
        listed("moved", &old, &new, &[]),
        Vec::<String>::new(),
        "the sentence left b.md for a new c.md, so a file still holds it and once"
    );
}

#[test]
fn link_target_change_loses_nothing() {
    let (old, new) = trees(
        "retarget",
        &[("a.md", "See [the spec](x.md#one) here.\n")],
        &[("a.md", "See [the spec](y.md#two) here.\n")],
    );
    assert_eq!(
        listed("retarget", &old, &new, &[]),
        Vec::<String>::new(),
        "only the link's target changed, which points elsewhere and loses no sentence: a lost \
         line quoting `x.md#one` means the link was compared whole"
    );
}

#[test]
fn copied_sentence_is_doubled() {
    let (old, new) = trees(
        "copied",
        &[
            ("f.md", "Copied once.\n"),
            ("h.md", "Twice held.\n"),
            ("i.md", "Twice held.\n"),
        ],
        &[
            ("f.md", "Copied once. Added.\n"),
            ("g.md", "Copied once.\n"),
            ("h.md", "Twice held. More.\n"),
            ("i.md", "Twice held.\n"),
        ],
    );
    assert_eq!(
        listed("copied", &old, &new, &[]),
        vec!["doubled f.md (2 files): Copied once.".to_string()],
        "f.md's sentence went from one file to two, so it is doubled; a line for h.md means a \
         sentence two files held before and still hold is read as doubled, and no line that a \
         copy is never listed"
    );
}

#[test]
fn deleted_file_loses_its_sentences_and_a_new_file_lists_none() {
    let (old, new) = trees(
        "deleted",
        &[("gone.md", "Only here. Also here.\n")],
        &[("new.md", "Fresh words.\n")],
    );
    assert_eq!(
        listed("deleted", &old, &new, &[]),
        vec![
            "lost gone.md: Also here.".to_string(),
            "lost gone.md: Only here.".to_string(),
        ],
        "a deleted file's sentences are in no file after it, sorted by sentence; a line for \
         new.md means a file with no sentences before is listed"
    );
}

#[test]
fn filter_limits_the_files_listed() {
    let (old, new) = trees(
        "filter",
        &[
            ("d.md", "Gone sentence.\n"),
            ("e.md", "Also gone.\n"),
            ("docs/x.md", "Docs gone.\n"),
        ],
        &[("d.md", "x.\n"), ("e.md", "y.\n"), ("docs/x.md", "z.\n")],
    );
    assert_eq!(
        listed("unfiltered", &old, &new, &[]),
        vec![
            "lost d.md: Gone sentence.".to_string(),
            "lost docs/x.md: Docs gone.".to_string(),
            "lost e.md: Also gone.".to_string(),
        ],
        "with no filter every changed file is listed, sorted by path"
    );
    assert_eq!(
        listed("filter d.md", &old, &new, &["d.md"]),
        vec!["lost d.md: Gone sentence.".to_string()],
        "a file filter lists that file alone: a line for e.md or docs/x.md means the filter is \
         ignored"
    );
    for filter in ["docs", "./docs/"] {
        assert_eq!(
            listed("filter docs", &old, &new, &[filter]),
            vec!["lost docs/x.md: Docs gone.".to_string()],
            "the directory filter {filter:?} lists the files under it alone"
        );
    }
}

#[test]
fn filter_leaves_every_file_searched() {
    let (old, new) = trees(
        "filter-search",
        &[("b.md", "Moved sentence. Kept.\n")],
        &[("b.md", "Kept.\n"), ("c.md", "Moved sentence.\n")],
    );
    assert_eq!(
        listed("filter b.md", &old, &new, &["b.md"]),
        Vec::<String>::new(),
        "the filter b.md limits what is listed, not where a sentence is sought: a lost `Moved \
         sentence.` means c.md, outside the filter, was not searched"
    );
}

#[test]
fn filter_naming_no_markdown_file_is_an_error() {
    let (old, new) = trees("filter-none", &[("a.md", "A.\n")], &[("a.md", "B.\n")]);
    assert_eq!(
        lost_sentences(&old, &new, &["nope.md"]),
        Err("nope.md: no Markdown file of either tree".to_string()),
        "a filter that names no Markdown file is a mistyped path, and listing nothing for it \
         would read as nothing lost"
    );
}

#[test]
fn cli_reports_counts_and_exit_status() {
    let same = [("a.md", "Same sentence.\n")];
    let (old, new) = trees("cli-same", &same, &same);
    let (code, out, err) = run_cli(&[
        "lost-sentences",
        &old.to_string_lossy(),
        &new.to_string_lossy(),
    ]);
    assert_eq!(
        (code, out.as_str()),
        (0, "0 lost, 0 doubled\n"),
        "unchanged trees: exit 0 and the counts alone; stderr:\n{err}"
    );

    let a_before = "Intro sentence. See [the spec](x.md#one) here.\n\nLast verified at commit \
                    `aaa`.\n\n```\nCode line. More.\n```\n\n| a | b |\n| --- | --- |\n";
    let a_after = "Intro sentence. See [the spec](y.md#two) here.\n\nLast verified at commit \
                   `bbb`.\n\n```\nCode changed.\n```\n\n| a | b |\n| :-- | --- |\n";
    let (old, new) = trees(
        "cli-changed",
        &[
            ("a.md", a_before),
            ("b.md", "Moved sentence. Kept.\n"),
            ("d.md", "Gone sentence.\n"),
            ("e.md", "Also gone.\n"),
            ("f.md", "Copied once. Other.\n"),
        ],
        &[
            ("a.md", a_after),
            ("b.md", "Kept.\n"),
            ("c.md", "Moved sentence.\n"),
            ("d.md", "x.\n"),
            ("e.md", "y.\n"),
            ("f.md", "Copied once.\n"),
            ("g.md", "Copied once.\n"),
        ],
    );
    let (before, after) = (old.to_string_lossy(), new.to_string_lossy());
    let (code, out, err) = run_cli(&["lost-sentences", &before, &after]);
    assert_eq!(
        (code, out.as_str()),
        (
            1,
            "lost d.md: Gone sentence.\nlost e.md: Also gone.\ndoubled f.md (2 files): Copied \
             once.\nlost f.md: Other.\n3 lost, 1 doubled\n"
        ),
        "a change that loses and doubles sentences: exit 1, each change sorted by path then \
         sentence, then the counts; a line for a.md means a link target, the verified-at line, \
         fenced code or a rule row was read as a sentence; stderr:\n{err}"
    );

    let (code, out, err) = run_cli(&["lost-sentences", &before]);
    assert!(
        code == 2 && out.is_empty() && err.contains("usage:"),
        "lost-sentences with one tree: want exit 2, empty stdout and `usage:` on stderr; got exit \
         {code}\nstdout:\n{out}stderr:\n{err}"
    );

    let missing = old.with_file_name("missing");
    let missing = missing.to_string_lossy();
    let (code, out, err) = run_cli(&["lost-sentences", &missing, &after]);
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            2,
            "",
            format!("doc-lint: {missing}: not a directory\n").as_str()
        ),
        "a tree that does not exist is an I/O error, exit 2 naming it, and no counts"
    );

    let (code, out, err) = run_cli(&["lost-sentences", &before, &after, "nope.md"]);
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            2,
            "",
            "doc-lint: nope.md: no Markdown file of either tree\n"
        ),
        "a filter naming no Markdown file is an error, exit 2 naming it, and no counts"
    );
}
