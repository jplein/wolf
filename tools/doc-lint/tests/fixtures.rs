//! Fixture-driven tests for doc-lint: per-language sidecars, repo mode, `same-code`, and the CLI.
//!
//! The fixture layout and the sidecar format are described in `tools/doc-lint/tests/README.md`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use doc_lint::{check_root, language_for, lint_source, run, strip_comments, Finding, WalkConfig};

/// The `Debug` name of every `Language` variant. Each must have at least one fixture under `lang/`,
/// so a language whose fixtures were deleted or never mapped fails here rather than going untested.
const ALL_LANGUAGES: [&str; 11] = [
    "C", "Css", "HashLine", "Lua", "Nix", "Rust", "Shell", "Starlark", "Swift", "Toml", "Yaml",
];

/// The fixture root: `DOC_LINT_FIXTURES` when set (Bazel, relative to the runfiles root), else the
/// source tree's `tests/fixtures` (Cargo).
fn fixtures_dir() -> PathBuf {
    let dir = match std::env::var_os("DOC_LINT_FIXTURES") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures")),
    };
    assert!(
        dir.is_dir(),
        "fixture dir {} does not exist: under Bazel the DOC_LINT_FIXTURES env or the `data` glob \
         of the rust_test is miswired; under Cargo tests/fixtures is missing",
        dir.display()
    );
    dir
}

/// The fixture root as a path relative to the working directory, for CLI output that echoes the
/// paths it was given. Cargo runs integration tests from the package root; Bazel runs them from
/// the runfiles root, where `DOC_LINT_FIXTURES` is already relative.
fn relative_fixtures_dir() -> String {
    let dir = std::env::var("DOC_LINT_FIXTURES").unwrap_or_else(|_| "tests/fixtures".to_string());
    assert!(
        Path::new(&dir).is_dir(),
        "relative fixture dir {dir} is not a directory from the cwd {:?}: Cargo is expected to run \
         this test from the package root, Bazel from the runfiles root",
        std::env::current_dir()
    );
    dir
}

/// Every regular file under `dir`, recursively, sorted. Follows symlinks on purpose: Bazel stages
/// the fixtures as a runfiles tree of symlinks.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = fs::read_dir(&current)
            .unwrap_or_else(|e| panic!("cannot read fixture dir {}: {e}", current.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|e| panic!("cannot list {}: {e}", current.display()))
                .path();
            let meta = fs::metadata(&path)
                .unwrap_or_else(|e| panic!("cannot stat fixture {}: {e}", path.display()));
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// `path` relative to `root`, with `/` separators.
fn slash_relative(root: &Path, path: &Path) -> String {
    let rel = path
        .strip_prefix(root)
        .unwrap_or_else(|_| panic!("{} is not under {}", path.display(), root.display()));
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn write_file(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("cannot create {}: {e}", parent.display()));
    }
    fs::write(path, text).unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
}

/// Parses a sidecar: one `LINE RULE` pair per non-blank line; an empty file means no findings.
fn parse_sidecar(text: &str, sidecar: &Path) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(number), Some(rule), None) = (parts.next(), parts.next(), parts.next()) else {
            panic!(
                "{}:{}: malformed sidecar line {line:?}; the format is `LINE RULE`",
                sidecar.display(),
                index + 1
            );
        };
        let number: usize = number.parse().unwrap_or_else(|_| {
            panic!(
                "{}:{}: {number:?} is not a line number",
                sidecar.display(),
                index + 1
            )
        });
        out.push((number, rule.to_string()));
    }
    out.sort();
    out
}

/// The `(line, rule id)` multiset of `findings`, sorted. A duplicate report is a mismatch too.
fn line_rule_pairs(findings: &[Finding]) -> Vec<(usize, String)> {
    let mut pairs: Vec<(usize, String)> = findings
        .iter()
        .map(|f| (f.line, f.rule.id().to_string()))
        .collect();
    pairs.sort();
    pairs
}

fn render(findings: &[Finding]) -> String {
    if findings.is_empty() {
        return "    (none)".to_string();
    }
    findings
        .iter()
        .map(|f| format!("    {f}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A fresh scratch directory: under `TEST_TMPDIR` for Bazel, else the system temp dir.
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

/// Copies `from` to `to` as regular files, dereferencing symlinks, so that a walk that never follows
/// symlinks still sees the fixture under Bazel, whose runfiles are symlinks.
fn copy_tree(from: &Path, to: &Path) {
    for file in files_under(from) {
        let dest = to.join(slash_relative(from, &file));
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .unwrap_or_else(|e| panic!("cannot create {}: {e}", parent.display()));
        }
        fs::copy(&file, &dest).unwrap_or_else(|e| {
            panic!("cannot copy {} to {}: {e}", file.display(), dest.display())
        });
    }
}

// ---- per-language fixtures ----

/// Every file under `lang/` with a known language is linted with `lint_source`, and its
/// `(line, rule)` findings must equal its `<file>.expected` sidecar exactly.
///
/// Fails loudly, rather than passing vacuously, when: no fixture is found; a fixture with a known
/// language has no sidecar; a sidecar exists for a file with no language or no source; a
/// `Language` variant has no fixture; or the no-language control `lang/other/notes.txt` is absent.
#[test]
fn language_fixtures_match_their_sidecars() {
    let root = fixtures_dir();
    let lang_dir = root.join("lang");
    let files = files_under(&lang_dir);
    assert!(
        !files.is_empty(),
        "no fixtures under {}: the fixture data is not staged (Bazel `data` glob) or was deleted",
        lang_dir.display()
    );

    let mut checked = 0usize;
    let mut languages = BTreeSet::new();
    let mut skipped = Vec::new();
    let mut failures = Vec::new();

    for path in &files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(source_name) = name.strip_suffix(".expected") {
            let source = path.with_file_name(source_name);
            assert!(
                source.is_file(),
                "sidecar {} has no source fixture {}: a stale sidecar would hide a deleted case",
                path.display(),
                source.display()
            );
            continue;
        }

        let display = slash_relative(&root, path);
        let sidecar = path.with_file_name(format!("{name}.expected"));
        let Some(lang) = language_for(path) else {
            assert!(
                !sidecar.exists(),
                "{display} has a sidecar but language_for() maps it to None: either the \
                 file-name mapping for it was dropped, or the sidecar does not belong there"
            );
            skipped.push(display);
            continue;
        };

        assert!(
            sidecar.is_file(),
            "{display} has a known language ({lang:?}) but no sidecar {}: every linted \
             fixture needs one, even if empty, so an unexpected mapping cannot pass silently",
            sidecar.display()
        );
        let expected = parse_sidecar(&read(&sidecar), &sidecar);
        let findings = lint_source(&display, &read(path), lang);

        for finding in &findings {
            assert_eq!(
                finding.path, display,
                "lint_source must report the display path it was given, not another path"
            );
        }

        let got = line_rule_pairs(&findings);
        if got != expected {
            failures.push(format!(
                "{display} ({lang:?}):\n  expected (line, rule): {expected:?}\n  got (line, rule):      \
                 {got:?}\n  findings:\n{}",
                render(&findings)
            ));
        }
        languages.insert(format!("{lang:?}"));
        checked += 1;
    }

    assert!(
        checked > 0,
        "no fixture under {} mapped to a language, so nothing was linted",
        lang_dir.display()
    );
    assert!(
        failures.is_empty(),
        "{} of {checked} language fixture(s) disagree with their sidecars:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );

    let want: BTreeSet<String> = ALL_LANGUAGES.iter().map(|s| s.to_string()).collect();
    assert_eq!(
        languages, want,
        "the set of languages exercised by lang/ fixtures differs from every Language variant: a \
         missing entry means a language lost its fixtures or its file-name mapping"
    );
    assert!(
        skipped.iter().any(|s| s == "lang/other/notes.txt"),
        "the no-language control lang/other/notes.txt was not seen as skipped; skipped: {skipped:?}"
    );
}

/// Trailing whitespace after a 100-char comment is trimmed before measuring, and a CRLF line
/// ending is stripped. Built in code because the fixture files cannot carry trailing whitespace
/// reliably (editors and formatters strip it).
#[test]
fn trailing_whitespace_and_carriage_returns_do_not_count_toward_width() {
    let hundred = "// seg01abcd seg02abcd seg03abcd seg04abcd seg05abcd seg06abcd seg07abcd \
                   seg08abcd seg09abcd seg10ab";
    assert_eq!(
        hundred.chars().count(),
        100,
        "test premise: the base line is 100 chars"
    );
    let rust = language_for(Path::new("x.rs")).expect("x.rs must map to a language");

    let spaces = format!("{hundred}     \nfn a() {{}}\n");
    let findings = lint_source("spaces.rs", &spaces, rust);
    assert!(
        findings.is_empty(),
        "100 chars plus trailing spaces must pass: a width finding means trailing whitespace \
         is not trimmed before measuring; got:\n{}",
        render(&findings)
    );

    let tabs = format!("{hundred}\t \t\nfn a() {{}}\n");
    let findings = lint_source("tabs.rs", &tabs, rust);
    assert!(
        findings.is_empty(),
        "100 chars plus trailing tabs must pass: trailing whitespace includes tabs; got:\n{}",
        render(&findings)
    );

    let crlf = format!("{hundred}\r\n// two\r\nfn a() {{}}\r\n");
    let findings = lint_source("crlf.rs", &crlf, rust);
    assert!(
        findings.is_empty(),
        "a 100-char line ending in CRLF must pass: a width finding means \\r was counted; got:\n{}",
        render(&findings)
    );

    let control = format!("{hundred}x     \nfn a() {{}}\n");
    let pairs = line_rule_pairs(&lint_source("control.rs", &control, rust));
    assert_eq!(
        pairs,
        vec![(1, "comment-width".to_string())],
        "control: 101 visible chars plus trailing spaces must still fail comment-width, or the \
         passes above prove nothing"
    );
}

// ---- repo mode ----

const THREE_LINE_COMMENT: &str = "// one\n// two\n// three\nfn x() {}\n";
const THREE_HASH_COMMENT: &str = "# one\n# two\n# three\nx\n";

/// The code-count messages the repo fixture's counts note owes, each quoting its match as the
/// source spells it.
const COUNT_TWO_SMOKES: &str =
    "count \"two smokes\": it goes false when the next one is added; name the members or drop the \
     count";
const COUNT_THE_ONE_ROUTE: &str =
    "count \"The one route\": it goes false when the next one is added; name the members or drop \
     the count";

/// The registry-range message for the range the fixtures plant, from zero to thirty in an ellipsis.
const RANGE_ZERO_THIRTY: &str =
    "range \"`0` … `30`\": it goes false when the registry gains a member; name or link the \
     registry instead";

/// `check_root` over `repo/` reports exactly the planted findings: doc-ref and doc-anchor from
/// comments (doc comments included, strings and placeholders excluded), notes-orphan and
/// notes-unlinked for mirrors, md-link and md-anchor for Markdown, workflow-ref from a source
/// comment but not from the Markdown in `docs/history.md`, and nothing from skipped dirs, skipped
/// prefixes or symlinks. A `.swift` path gets doc-ref but never doc-anchor, so `src/a.rs` reports
/// its missing one alone. code-count reads `notes/` Markdown outside code spans and fences, and
/// never `notes/retrospectives/` or Markdown outside `notes/`. Under `.claude/`, every file of
/// `.claude/skills/regina/`, `.claude/agents/` and `.claude/commands/` is checked: their `.md`
/// files get md-link and md-anchor, and their `.rs`, `flow.yaml` and `regina.conf.template` the
/// comment rules, while the files of `.claude/` itself and `.claude/skills/other/` report nothing.
///
/// item-ref fails a span in a source comment or in Markdown naming an item that no file whose
/// path ends in the span's path declares in code, and registry-range fails two token spans joined
/// as a range, quotations excepted; both read Markdown outside fences and never
/// `notes/retrospectives/`. A link into a Swift file's mirror gets doc-anchor, since the path ends
/// at the last `.md`, and the Swift file linking its own mirror reports nothing.
///
/// readme-file-section fails a README heading of any level whose whole title is one code span
/// holding a path, but never one naming a function or a constant, a title with other words, a
/// heading in a fence, the fixture's root README or a README under a skipped prefix.
/// decisions-link fails a decisions file whose README does not link it back, and a README linking
/// a decisions file that does not link back, a link's fragment aside; a name with the collision
/// suffix `-decisions-2.md` is a decisions file, while a report named `-decisions-report.md` or a
/// file below the root of `notes/` is not.
///
/// The fixture is copied to a scratch dir first, since Bazel's runfiles are symlinks and the
/// walk never follows them. The space-named dir, `node_modules/`, `.workspace/`, the generated
/// dir, the `.claude/` tree and the symlinks are created at run time. Bazel runfiles have
/// historically rejected paths with spaces, `node_modules/` is commonly ignored by a global
/// gitignore, which would drop it from commits, and Claude Code loads skills from a nested
/// `.claude/skills/`, which a committed fixture would plant in the repository.
#[test]
fn repo_mode_reports_exactly_the_planted_findings() {
    let scratch = scratch_dir("repo");
    let root = scratch.join("root");
    copy_tree(&fixtures_dir().join("repo"), &root);
    assert!(
        root.join("src/a.rs").is_file() && root.join("docs/x.md").is_file(),
        "the repo fixture did not copy: src/a.rs or docs/x.md is missing under {}",
        root.display()
    );

    write_file(
        &root.join("docs/dir with space/f.md"),
        "# F\n\nThe target of a percent-encoded link.\n",
    );
    write_file(&root.join("node_modules/x.rs"), THREE_LINE_COMMENT);
    write_file(&root.join(".workspace/x.rs"), THREE_LINE_COMMENT);
    write_file(
        &root.join(".claude/skills/regina/x.md"),
        "# X\n\nMissing: [m](missing.md).\n\nAbsent: [a](#nope).\n\n\
         Present: [p](../../../docs/x.md#x).\n",
    );
    for md in [
        ".claude/skills/regina/agents/y.md",
        ".claude/agents/z.md",
        ".claude/commands/c.md",
        ".claude/c.md",
        ".claude/skills/other/o.md",
    ] {
        write_file(&root.join(md), "[m](missing.md)\n");
    }
    write_file(&root.join(".claude/skills/regina/x.rs"), THREE_LINE_COMMENT);
    for rs in [".claude/x.rs", ".claude/skills/other/o.rs"] {
        write_file(&root.join(rs), THREE_LINE_COMMENT);
    }
    for hash in [
        ".claude/skills/regina/flow.yaml",
        ".claude/skills/regina/regina.conf.template",
    ] {
        write_file(&root.join(hash), THREE_HASH_COMMENT);
    }
    write_file(
        &root.join("crates/wolf-ffi/generated/g.swift"),
        THREE_LINE_COMMENT,
    );
    let outside = scratch.join("outside");
    write_file(&outside.join("bad.rs"), THREE_LINE_COMMENT);
    std::os::unix::fs::symlink(&outside, root.join("linked"))
        .expect("cannot create the directory symlink fixture");
    std::os::unix::fs::symlink(outside.join("bad.rs"), root.join("src/linked_file.rs"))
        .expect("cannot create the file symlink fixture");

    let findings = check_root(&root, &WalkConfig::repo_default());

    let mut got: Vec<(String, usize, String)> = findings
        .iter()
        .map(|f| (f.path.clone(), f.line, f.rule.id().to_string()))
        .collect();
    got.sort();
    let mut want: Vec<(String, usize, String)> = [
        (".claude/agents/z.md", 1, "md-link"),
        (".claude/commands/c.md", 1, "md-link"),
        (".claude/skills/regina/agents/y.md", 1, "md-link"),
        (".claude/skills/regina/flow.yaml", 1, "comment-lines"),
        (
            ".claude/skills/regina/regina.conf.template",
            1,
            "comment-lines",
        ),
        (".claude/skills/regina/x.rs", 1, "comment-lines"),
        (".claude/skills/regina/x.md", 3, "md-link"),
        (".claude/skills/regina/x.md", 5, "md-anchor"),
        ("docs/x.md", 7, "md-link"),
        ("docs/x.md", 13, "md-anchor"),
        ("docs/x.md", 28, "md-link"),
        ("notes/src/a.rs.md", 21, "notes-unlinked"),
        ("notes/src/deleted.rs.md", 1, "notes-orphan"),
        ("src/a.rs", 10, "doc-ref"),
        ("src/a.rs", 13, "doc-anchor"),
        ("notes/counts.md", 5, "code-count"),
        ("notes/counts.md", 13, "code-count"),
        ("src/a.rs", 16, "doc-ref"),
        ("src/a.rs", 29, "doc-ref"),
        ("src/history.rs", 2, "workflow-ref"),
        ("src/a.rs", 32, "doc-anchor"),
        ("src/items.rs", 18, "item-ref"),
        ("src/items.rs", 21, "item-ref"),
        ("src/items.rs", 25, "item-ref"),
        ("src/items.rs", 30, "item-ref"),
        ("src/items.rs", 33, "item-ref"),
        ("docs/items.md", 5, "item-ref"),
        ("docs/ranges.md", 3, "registry-range"),
        ("four/README.md", 3, "readme-file-section"),
        ("three/README.md", 3, "readme-file-section"),
        ("notes/oneway-decisions.md", 1, "decisions-link"),
        ("cites/README.md", 1, "decisions-link"),
        ("notes/paired-decisions-2.md", 1, "decisions-link"),
    ]
    .iter()
    .map(|(p, l, r)| (p.to_string(), *l, r.to_string()))
    .collect();
    want.sort();
    assert_eq!(
        got,
        want,
        "check_root findings differ from the planted set (paths are root-relative). An extra \
         src/a.rs doc-anchor or notes-unlinked on a Dup or foo heading means the slug kept \
         backticks or skipped the -1 suffix; a missing src/a.rs:16 means doc comments are not \
         scanned; anything under node_modules, .workspace, crates/wolf-ffi/generated, linked or \
         src/linked_file.rs means a skip rule or the no-symlink rule is broken; a missing \
         src/history.rs:2 means workflow-ref does not run in root mode, and any workflow-ref in \
         docs/history.md means Markdown is scanned for it. A missing .claude/skills/regina, \
         .claude/agents or .claude/commands finding means that prefix is not walked, and a \
         md-link on .claude/skills/regina/x.md:7 means a link out of it resolves against the \
         wrong directory; a missing .claude/skills/regina x.rs, flow.yaml or \
         regina.conf.template finding means only a prefix's Markdown is walked, or the YAML or \
         the template name has no language; any finding on .claude/c.md, .claude/x.rs or under \
         .claude/skills/other means the rest of .claude/ is walked. A missing src/a.rs:29 means \
         doc-ref skips .swift paths, and a doc-anchor on src/a.rs:26 means an anchor is taken \
         after .swift. A missing notes/counts.md:5 or :13 means code-count skips notes/ \
         Markdown; one at :7 means code spans are not blanked, at :10 that fences are scanned; \
         any code-count in notes/retrospectives/counts.md or docs/counts.md means the \
         retrospectives prefix is not exempt or Markdown outside notes/ is scanned. A missing \
         src/items.rs:18, :21, :25, :30 or :33 means item-ref does not read source comments in \
         root mode, resolves a basename by equality alone, reads a declaration from a comment \
         or a string, refuses a trailing (), or skips doc comments; an item-ref at \
         src/items.rs:1, :4, :5 or :8 means a basename is not matched as a path suffix or only \
         one candidate is consulted, and at :11, :12 or :15 that a second segment, a module path \
         or a skipped prefix is read as a reference. A missing docs/items.md:5 or \
         docs/ranges.md:3 means the Markdown half of item-ref or registry-range does not run; \
         one at docs/items.md:8 or docs/ranges.md:8 means fences are scanned, at \
         docs/ranges.md:5 that a quoted range is reported, and any finding in \
         notes/retrospectives/refs.md that the retrospectives prefix is not exempt. A doc-ref at \
         src/a.rs:32 or crates/x/Present.swift:2, in place of the src/a.rs:32 doc-anchor, means \
         a path is cut at its first .swift rather than its last .md. A missing four/README.md:3 \
         or three/README.md:3 means that heading level is not read as a file section; any \
         finding on names/README.md means a function (:3), a constant (:5), a title with other \
         words (:7) or a fenced heading (:10) is read as a path; one at README.md:3 means the \
         root README is not exempt, and one under tools/lint/testdata that the prefix is walked. \
         A missing notes/oneway-decisions.md:1 or cites/README.md:1 means that side of the link \
         is not checked; a finding on notes/paired-decisions.md or paired/README.md means a \
         fragment is not dropped or the back-link is not read. A missing \
         notes/paired-decisions-2.md:1 means the collision suffix is not matched, and a finding \
         on notes/config-decisions-report.md or notes/deep/nested-decisions.md that the \
         decisions name pattern is too broad. Findings:\n{}",
        render(&findings)
    );

    let messages = [
        (".claude/skills/regina/x.md", 3, "missing.md does not exist"),
        ("src/a.rs", 10, "notes/src/missing.rs.md does not exist"),
        (
            "src/a.rs",
            13,
            "comment path notes/src/a.rs.md has no heading with anchor #nope",
        ),
        (
            "docs/x.md",
            13,
            "docs/x.md has no heading with anchor #nope",
        ),
        ("src/a.rs", 16, "specs/nope.md does not exist"),
        ("src/a.rs", 29, "crates/x/Missing.swift does not exist"),
        ("notes/counts.md", 5, COUNT_TWO_SMOKES),
        ("notes/counts.md", 13, COUNT_THE_ONE_ROUTE),
        (
            "notes/src/deleted.rs.md",
            1,
            "notes/src/deleted.rs.md mirrors src/deleted.rs, which does not exist",
        ),
        (
            "notes/src/a.rs.md",
            21,
            "heading \"Unlinked\" (#unlinked) is not linked from any comment in src/a.rs",
        ),
        (
            "src/history.rs",
            2,
            "workflow reference \"OD4\": it cites a planning document that is not in the repo; \
             state the reason in present tense or delete it",
        ),
        (
            "src/a.rs",
            32,
            "comment path notes/crates/x/Present.swift.md has no heading with anchor #absent",
        ),
        (
            "src/items.rs",
            18,
            "\"items.rs::nowhere\": no items.rs in the tree declares nowhere",
        ),
        (
            "src/items.rs",
            30,
            "\"gone.rs::x\": no .rs file in the tree ends in gone.rs",
        ),
        (
            "src/items.rs",
            33,
            "\"items.rs::absent()\": no items.rs in the tree declares absent",
        ),
        (
            "docs/items.md",
            5,
            "\"items.rs::lost\": no items.rs in the tree declares lost",
        ),
        ("docs/ranges.md", 3, RANGE_ZERO_THIRTY),
        (
            "four/README.md",
            3,
            "heading \"`nvim.rs`\" is a section for nvim.rs; a README has no section per file",
        ),
        (
            "notes/oneway-decisions.md",
            1,
            "notes/oneway-decisions.md links no README.md that links back to it",
        ),
        (
            "cites/README.md",
            1,
            "cites/README.md links the decisions file notes/paired-decisions.md, which does not \
             link back",
        ),
    ];
    for (path, line, message) in messages {
        let finding = findings
            .iter()
            .find(|f| f.path == path && f.line == line)
            .unwrap_or_else(|| panic!("no finding at {path}:{line}"));
        assert_eq!(
            finding.message, message,
            "message wording at {path}:{line} differs from the documented rule text"
        );
    }

    let _ = fs::remove_dir_all(&scratch);
}

/// No `walk_prefixes` walk starts through a symlink. In root A, `.claude/skills/regina/` is
/// real and `.claude/agents` links to a directory outside the root: only the real file's md-link
/// is reported, which is the positive control. In root B, `.claude/skills` is itself the link,
/// so nothing at all is reported. The symlinks are created at run time.
#[test]
fn repo_mode_never_follows_a_symlinked_walk_prefix() {
    let scratch = scratch_dir("prefix-symlink");
    let cfg = WalkConfig::repo_default();
    let broken = "[m](missing.md)\n";

    let root_a = scratch.join("root-a");
    write_file(&root_a.join(".claude/skills/regina/w.md"), broken);
    let outside_a = scratch.join("outside-a/agents");
    write_file(&outside_a.join("x.md"), broken);
    std::os::unix::fs::symlink(&outside_a, root_a.join(".claude/agents"))
        .expect("cannot create the .claude/agents symlink fixture");

    let findings_a = check_root(&root_a, &cfg);
    let got_a: Vec<(String, usize, String)> = findings_a
        .iter()
        .map(|f| (f.path.clone(), f.line, f.rule.id().to_string()))
        .collect();
    assert_eq!(
        got_a,
        vec![(
            ".claude/skills/regina/w.md".to_string(),
            1,
            "md-link".to_string()
        )],
        "root A: want only the md-link in the real .claude/skills/regina/w.md. With it missing, \
         the prefix is not walked at all, so the symlink case below proves nothing; with a \
         .claude/agents/x.md finding, the walk followed the .claude/agents symlink. Findings:\n{}",
        render(&findings_a)
    );

    let root_b = scratch.join("root-b");
    fs::create_dir_all(root_b.join(".claude"))
        .unwrap_or_else(|e| panic!("cannot create {}: {e}", root_b.display()));
    let outside_b = scratch.join("outside-b/skills");
    write_file(&outside_b.join("regina/y.md"), broken);
    std::os::unix::fs::symlink(&outside_b, root_b.join(".claude/skills"))
        .expect("cannot create the .claude/skills symlink fixture");

    let findings_b = check_root(&root_b, &cfg);
    assert!(
        findings_b.is_empty(),
        "root B: .claude/skills is a symlink, so .claude/skills/regina/ is reached only through \
         it and must not be walked; a .claude/skills/regina/y.md finding means a prefix \
         component's symlink was followed. Findings:\n{}",
        render(&findings_b)
    );

    let _ = fs::remove_dir_all(&scratch);
}

// ---- strip and same-code ----

fn same_code_path(name: &str) -> PathBuf {
    fixtures_dir().join("same_code").join(name)
}

/// Strips `name` using the language of its own file name, as `same-code` does for `<new>`.
fn stripped(name: &str) -> String {
    let path = same_code_path(name);
    let lang =
        language_for(&path).unwrap_or_else(|| panic!("{} must map to a language", path.display()));
    strip_comments(&read(&path), lang)
}

#[test]
fn strip_removes_every_comment_and_keeps_strings_verbatim() {
    let old = stripped("old.rs");
    for comment_text in [
        "Crate docs",
        "Adds one",
        "Returns",
        "trailing note",
        "inline note",
    ] {
        assert!(
            !old.contains(comment_text),
            "stripped old.rs still contains comment text {comment_text:?}: strip must remove \
             every comment, doc comments included; stripped:\n{old}"
        );
    }
    assert!(
        old.contains("let url = \"see // the docs\";"),
        "stripped old.rs lost the string holding //: strip must keep strings verbatim; \
         stripped:\n{old}"
    );
    assert!(
        old.lines().all(|l| l == l.trim_end()),
        "stripped old.rs keeps trailing whitespace where a comment was removed:\n{old}"
    );
}

#[test]
fn a_comment_only_edit_strips_to_identical_code() {
    assert_eq!(
        stripped("old.rs"),
        stripped("comment_only.rs"),
        "old.rs and comment_only.rs differ only in comments, so their strips must be equal; a \
         difference in line count means emptied comment lines were kept"
    );
}

#[test]
fn a_one_token_code_edit_strips_to_different_code() {
    assert_ne!(
        stripped("old.rs"),
        stripped("code_changed.rs"),
        "code_changed.rs changes `x + 1` to `x + 2`; equal strips mean strip drops code"
    );
}

#[test]
fn an_edit_inside_a_string_holding_slashes_is_a_code_change() {
    assert_ne!(
        stripped("old.rs"),
        stripped("string_changed.rs"),
        "string_changed.rs edits text after // inside a string literal; equal strips mean strip \
         treats // inside strings as a comment (a regex strip)"
    );
}

#[test]
fn nix_comment_edits_are_equal_but_edits_inside_indented_strings_are_not() {
    assert_eq!(
        stripped("old.nix"),
        stripped("comment_only.nix"),
        "comment_only.nix edits only a Nix # comment; unequal strips mean Nix comments survive \
         strip"
    );
    assert_ne!(
        stripped("old.nix"),
        stripped("string_comment.nix"),
        "string_comment.nix edits a # line inside a '' string, which is string content; equal \
         strips mean strip removed it as a comment"
    );
}

// ---- CLI ----

fn run_cli(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| String::from(*a)).collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run(&args, &mut out, &mut err);
    let out = String::from_utf8(out).expect("stdout must be UTF-8");
    let err = String::from_utf8(err).expect("stderr must be UTF-8");
    (code, out, err)
}

#[test]
fn cli_clean_file_exits_zero_and_prints_no_findings() {
    let path = format!("{}/cli/clean.rs", relative_fixtures_dir());
    let (code, out, err) = run_cli(&["--files", &path]);
    assert_eq!(
        code, 0,
        "a clean file must exit 0 (1 = a finding was reported, 2 = usage or I/O error); \
         stdout:\n{out}\nstderr:\n{err}"
    );
    assert_eq!(
        out, "",
        "a clean run must print no findings on stdout; stderr:\n{err}"
    );
}

#[test]
fn cli_one_finding_exits_one_with_the_exact_finding_line() {
    let path = format!("{}/cli/three_lines.rs", relative_fixtures_dir());
    let (code, out, err) = run_cli(&["--files", &path]);
    assert_eq!(
        code, 1,
        "a file with one finding must exit 1 (0 = finding missed, 2 = usage or I/O error); \
         stdout:\n{out}\nstderr:\n{err}"
    );
    let want = format!(
        "{path}:3: [comment-lines] comment is 3 lines (max 2): cut it, shorten it, or move the \
         rest to notes/{path}.md under a heading and link it\n"
    );
    assert_eq!(
        out, want,
        "stdout must hold exactly the one finding, in `path:line: [rule] message` form; \
         summaries belong on stderr. stderr:\n{err}"
    );
}

/// `--files` runs `workflow-ref`, not only `--root`: over `cli/workflow_ref.rs` it reports an inner
/// doc comment and two plain comments, skips the string literal between them, and quotes each
/// match as the source spells it. The quoted text on line 5 is the leftmost match on that line.
#[test]
fn cli_files_mode_reports_workflow_references_in_their_source_case() {
    let path = format!("{}/cli/workflow_ref.rs", relative_fixtures_dir());
    let (code, out, err) = run_cli(&["--files", &path]);
    assert_eq!(
        code, 1,
        "a file with workflow references must exit 1 (0 = --files does not run workflow-ref, \
         2 = usage or I/O error); stdout:\n{out}\nstderr:\n{err}"
    );
    let want = [(1, "OQ7"), (3, "NOTE TO CODER"), (5, "Note to the coder")]
        .iter()
        .fold(String::new(), |mut want, (line, matched)| {
            writeln!(
                want,
                "{path}:{line}: [workflow-ref] workflow reference \"{matched}\": it cites a \
                 planning document that is not in the repo; state the reason in present tense or \
                 delete it"
            )
            .expect("writing to a String cannot fail");
            want
        });
    assert_eq!(
        out, want,
        "stdout must hold exactly the three workflow-ref findings. A missing line 1 means doc \
         comments are skipped; a line 4 finding means string literals are scanned; lowercase \
         quoted text means the match is reported from a lowercased copy instead of the source; \
         a bare \"the coder\" on line 5 means the leftmost, longer phrase is not matched first or \
         is missing from the pattern table; no output at all means --files skips the rule. \
         stderr:\n{err}"
    );
}

/// `--files` runs `code-count`: the planted count in `cli/code_count.rs` is reported once, quoted
/// as the source spells it, with the rule's whole message.
#[test]
fn cli_files_mode_reports_a_count_before_a_set_noun() {
    let path = format!("{}/cli/code_count.rs", relative_fixtures_dir());
    let (code, out, err) = run_cli(&["--files", &path]);
    assert_eq!(
        code, 1,
        "a file with a count before a set noun must exit 1 (0 = --files does not run code-count \
         or the pattern misses it, 2 = usage or I/O error); stdout:\n{out}\nstderr:\n{err}"
    );
    let want = format!(
        "{path}:1: [code-count] count \"three smokes\": it goes false when the next one is added; \
         name the members or drop the count\n"
    );
    assert_eq!(
        out, want,
        "stdout must hold exactly the one code-count finding. Other quoted text means the match \
         is cut at the wrong word or taken from a lowercased copy; a shorter message means the \
         advice to name the members was dropped; another rule's line means the fixture breaks \
         a limit. stderr:\n{err}"
    );
}

/// `--files` runs `history-word` and `registry-range`: over `cli/history_range.rs` it reports the
/// phrase on line 1, quoted in its source case, and the range on line 4, each with its whole message.
#[test]
fn cli_files_mode_reports_history_words_and_registry_ranges() {
    let path = format!("{}/cli/history_range.rs", relative_fixtures_dir());
    let (code, out, err) = run_cli(&["--files", &path]);
    assert_eq!(
        code, 1,
        "a file with a history phrase and a range must exit 1 (0 = --files runs neither rule, \
         2 = usage or I/O error); stdout:\n{out}\nstderr:\n{err}"
    );
    let want = format!(
        "{path}:1: [history-word] history word \"Pre-Change\": it tells how the code changed, \
         which git records; state what it does in present tense or delete it\n\
         {path}:4: [registry-range] {RANGE_ZERO_THIRTY}\n"
    );
    assert_eq!(
        out, want,
        "stdout must hold exactly the history-word finding on line 1 and the registry-range \
         finding on line 4. A missing line means --files does not run that rule; lowercase \
         quoted text means the phrase is quoted from a lowercased copy; a quoted range cut \
         short means the match does not run from the first span's opening backtick to the \
         second's closing one; a shorter message means its reason or its advice was dropped. \
         stderr:\n{err}"
    );
}

/// `--skip-doc-anchor` is the implementation gate's run and plain `--root` the documentation
/// gate's: root A's link to a heading that does not exist passes the first and fails the second.
/// Root B's link to a file that does not exist fails both, since the flag drops only doc-anchor.
#[test]
fn skip_doc_anchor_passes_a_missing_anchor_that_plain_root_fails() {
    let scratch = scratch_dir("skip-doc-anchor");
    let root_a = scratch.join("root-a");
    write_file(
        &root_a.join("src/a.rs"),
        "// See notes/target.md#absent\nfn a() {}\n",
    );
    write_file(&root_a.join("notes/target.md"), "# Target\n\n## Present\n");
    let root_b = scratch.join("root-b");
    write_file(
        &root_b.join("src/b.rs"),
        "// See notes/gone.md\nfn b() {}\n",
    );
    let a = root_a.to_string_lossy().into_owned();
    let b = root_b.to_string_lossy().into_owned();

    let (code, out, err) = run_cli(&["--root", &a, "--skip-doc-anchor"]);
    assert_eq!(
        (code, out.as_str()),
        (0, ""),
        "the implementation gate's run must pass a link whose anchor matches no heading: a \
         doc-anchor line means the flag filters nothing; exit 2 with usage on stderr means the \
         CLI does not accept the flag; any other finding means root A is not clean. \
         stderr:\n{err}"
    );

    let (code, out, err) = run_cli(&["--root", &a]);
    assert_eq!(
        (code, out.as_str()),
        (
            1,
            "src/a.rs:1: [doc-anchor] comment path notes/target.md has no heading with anchor \
             #absent\n"
        ),
        "the documentation gate's run, plain --root, must still report the missing anchor: \
         exit 0 means plain --root drops doc-anchor as well, so no gate checks anchors; the \
         line without `comment path` means doc-anchor's message reads as md-anchor's. \
         stderr:\n{err}"
    );

    let (code, out, err) = run_cli(&["--root", &b, "--skip-doc-anchor"]);
    assert_eq!(
        (code, out.as_str()),
        (1, "src/b.rs:1: [doc-ref] notes/gone.md does not exist\n"),
        "the flag must drop doc-anchor alone: exit 0 means it drops doc-ref too, so a path that \
         does not exist passes the implementation gate. stderr:\n{err}"
    );

    let _ = fs::remove_dir_all(&scratch);
}

#[test]
fn cli_findings_are_sorted_by_path_then_line() {
    let dir = relative_fixtures_dir();
    let later = format!("{dir}/cli/three_lines.rs");
    let earlier = format!("{dir}/cli/a_first.rs");
    let (code, out, err) = run_cli(&["--files", &later, &earlier]);
    assert_eq!(
        code, 1,
        "two files with findings must exit 1; stderr:\n{err}"
    );
    let prefixes: Vec<&str> = out
        .lines()
        .map(|l| l.split(" [").next().unwrap_or(""))
        .collect();
    let first = format!("{earlier}:1:");
    let second = format!("{later}:3:");
    assert_eq!(
        prefixes,
        vec![first.as_str(), second.as_str()],
        "findings must be sorted by path, not by argument order; stdout:\n{out}"
    );
}

#[test]
fn cli_nonexistent_file_exits_two() {
    let path = format!("{}/cli/does-not-exist.rs", relative_fixtures_dir());
    let (code, out, err) = run_cli(&["--files", &path]);
    assert_eq!(
        code, 2,
        "a missing input file is an I/O error and must exit 2 (0 = silently skipped, \
         1 = reported as a finding); stdout:\n{out}\nstderr:\n{err}"
    );
    assert!(
        !err.is_empty(),
        "an I/O error must explain itself on stderr"
    );
}

#[test]
fn cli_without_arguments_or_with_an_unknown_flag_exits_two() {
    let (code, out, err) = run_cli(&[]);
    assert_eq!(
        code, 2,
        "no arguments is a usage error and must exit 2; stdout:\n{out}\nstderr:\n{err}"
    );
    assert!(!err.is_empty(), "a usage error must print usage on stderr");

    let (code, out, err) = run_cli(&["--bogus"]);
    assert_eq!(
        code, 2,
        "an unknown flag is a usage error and must exit 2; stdout:\n{out}\nstderr:\n{err}"
    );
}

#[test]
fn cli_same_code_exits_zero_for_comment_edits_and_one_for_code_edits() {
    let old_path = same_code_path("old.rs");
    let old = old_path.to_string_lossy();
    let comment_only = same_code_path("comment_only.rs");
    let code_changed = same_code_path("code_changed.rs");

    let (code, out, err) = run_cli(&["same-code", &old, &comment_only.to_string_lossy()]);
    assert_eq!(
        code, 0,
        "same-code on a comment-only edit must exit 0; stdout:\n{out}\nstderr:\n{err}"
    );

    let (code, out, err) = run_cli(&["same-code", &old, &code_changed.to_string_lossy()]);
    assert_eq!(
        code, 1,
        "same-code on a code edit must exit 1 (0 = change missed, 2 = usage or I/O error); \
         stdout:\n{out}\nstderr:\n{err}"
    );
    assert!(
        out.contains("x + 2") || err.contains("x + 2"),
        "same-code must print the first differing line, which holds `x + 2`; \
         stdout:\n{out}\nstderr:\n{err}"
    );
}
