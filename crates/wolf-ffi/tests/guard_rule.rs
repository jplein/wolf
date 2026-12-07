//! Guard: the guard rule. Every function `mod ffi` declares, and every `extern "C"` function a
//! file under `src/` defines by hand, has a body that is one call of `wolf_ffi::guarded`, and each
//! `WolfCoreHandle` method passes it `Some(self)`, so that a panic kills that core.
//!
//! A panic that unwinds out of an `extern "C"` function aborts the process, and with it every tab,
//! so a bridged function whose body runs anything outside `guarded` is a crash waiting for its
//! first panic. This test reads every `.rs` file under `src/` as text, its subdirectories
//! included, so that a split of the crate cannot hide a body from it, and lists every body that
//! breaks the rule. The declarations come from the `mod ffi` of `src/lib.rs`, and a declaration
//! may be defined in any of the files.
//!
//! The scan reads the layout rustfmt gives, which the format gate holds: a declaration is an
//! `        fn` line inside a `    extern "Rust" {` block of the column-0 `mod ffi {`, and that
//! block's `        type` line names the type its `self` methods belong to. A method is defined
//! as a `    pub fn` inside a column-0 `impl <Type> {`, a free function as a column-0 `pub fn`,
//! and a hand-written entry point is any `extern "C" fn <name>(` line outside `mod ffi`.
//!
//! A body obeys the rule when its first line, at the `fn` line's indentation plus 4, starts with
//! `guarded(`, or with `guarded(Some(self),` in a `WolfCoreHandle` method. A one-line body closes
//! that parenthesis at the line's end or just before its `;`. A longer body leaves it open on its
//! first line, indents every later line deeper but the last, and ends with a line at the first
//! line's indentation that is exactly `)`, `})`, `);` or `});`. Blank and `//` lines are skipped,
//! and a parenthesis inside a `"…"` string or a `'…'` char literal is not counted; the `'` of a
//! lifetime or a label opens no char literal.
//!
//! The source directory is the parent of the `src/lib.rs` runfile Bazel names in
//! `WOLF_TEST_BRIDGE_SRC`, whose target's `data` globs every `.rs` file under `src/`, else `src/`
//! beside `CARGO_MANIFEST_DIR`.
//!
//! The fixture cases run the same scan over a scratch source directory, so that a file other
//! than `lib.rs`, and one in a subdirectory, are shown to be read, and that a call of `guarded`
//! that goes on past its closing parenthesis, on its first line or its last, breaks the rule, as
//! does a `WolfCoreHandle` method that passes it `None`. They also show that a parenthesis inside
//! a string or a char literal is not counted, that an escaped `'\"'` opens no string, and that a
//! parenthesis after a lifetime is counted.

use std::path::{Path, PathBuf};

use wolf_test_support::resolve_test_runfile;

/// The variable Bazel names the `src/lib.rs` runfile in; the scan reads its directory.
const BRIDGE_SRC_ENV: &str = "WOLF_TEST_BRIDGE_SRC";

/// The rule this test checks, as its failure message states it.
const RULE: &str = "the guard rule: every function `mod ffi` declares, and every `extern \"C\"` \
                    function a file under `src/` defines by hand, has a body that is one call of \
                    `guarded`, and each `WolfCoreHandle` method passes it `Some(self)`";

/// The file, relative to the source directory, whose `mod ffi` holds the declarations.
const LIB_RS: &str = "lib.rs";

/// The line that opens the bridge module.
const MOD_FFI: &str = "mod ffi {";

/// The line that opens a block of Rust items the bridge exports.
const EXTERN_RUST: &str = "    extern \"Rust\" {";

/// The text that starts a hand-written C entry point, followed by its name.
const EXTERN_C_FN: &str = "extern \"C\" fn ";

/// The last lines a call of `guarded` that spans several lines may end with.
const CLOSERS: [&str; 4] = [")", "})", ");", "});"];

/// The type whose methods pass themselves to `guarded`, so that a panic in one kills its core.
const CORE_HANDLE: &str = "WolfCoreHandle";

/// The text a body of a [`CORE_HANDLE`] method opens with.
const CORE_HANDLE_CALL: &str = "guarded(Some(self),";

/// One bridged function: a declaration in `mod ffi`, or a hand-written `extern "C"` function.
struct Entry {
    /// The type whose method it is, or `None` for a free function.
    owner: Option<String>,
    name: String,
    /// The index of the file it is in, among the files the scan read.
    file: usize,
    /// The 0-based index of its `fn` line in that file.
    line: usize,
}

impl Entry {
    /// `<Type>::<name>`, or `<name>` for a free function.
    fn label(&self) -> String {
        match &self.owner {
            Some(owner) => format!("{owner}::{}", self.name),
            None => self.name.clone(),
        }
    }
}

/// What [`scan`] found under one source directory.
struct Scan {
    /// The number of functions `mod ffi` declares.
    declared: usize,
    /// The number of hand-written `extern "C"` functions.
    extern_c: usize,
    /// The 1-based lines of `lib.rs` that open and close `mod ffi`.
    ffi_lines: (usize, usize),
    /// Every break of the rule, and every entry the scan could not map to one definition.
    failures: Vec<String>,
}

/// The `src/` directory this build compiled.
fn src_dir() -> PathBuf {
    resolve_test_runfile(BRIDGE_SRC_ENV)
        .and_then(|lib| lib.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"))
}

/// Every `.rs` file under `dir`, in its subdirectories too, sorted by path. Bazel's runfiles are
/// symlinks, so an entry is a directory when the path it names is one.
fn rust_sources(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let entries = std::fs::read_dir(&next)
            .unwrap_or_else(|e| panic!("failed to list {}: {e}", next.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|e| panic!("failed to read an entry of {}: {e}", next.display()))
                .path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// `<file> line <n>`, the 1-based place of `line` in the file `names[file]` names.
fn place(names: &[String], file: usize, line: usize) -> String {
    format!("{} line {}", names[file], line + 1)
}

/// The number of leading spaces of `line`.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// The identifier at the start of `text`.
fn ident(text: &str) -> &str {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    &text[..end]
}

/// The name a function definition at `line` defines, when `line` past its indentation is `fn`,
/// `pub fn` or `pub(crate) fn` followed by a name and then `(` or `<`.
fn defined_name(line: &str) -> Option<&str> {
    let text = line.trim_start_matches(' ');
    let rest = ["pub fn ", "pub(crate) fn ", "fn "]
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))?;
    let name = ident(rest);
    let after = &rest[name.len()..];
    (!name.is_empty() && (after.starts_with('(') || after.starts_with('<'))).then_some(name)
}

/// The name of the hand-written `extern "C"` function `line` defines, if it defines one: the
/// `type WakeCallback = extern "C" fn(u64);` alias names none.
fn extern_c_name(line: &str) -> Option<&str> {
    if line.trim_start().starts_with("//") {
        return None;
    }
    let rest = &line[line.find(EXTERN_C_FN)? + EXTERN_C_FN.len()..];
    let name = ident(rest);
    (!name.is_empty() && rest[name.len()..].starts_with('(')).then_some(name)
}

/// The byte offset in `text` of the `)` that closes its first `(`, or `None` when `text` leaves
/// that parenthesis open. A parenthesis inside a `"…"` string or a `'…'` char literal is not
/// counted.
fn closing_paren(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut literal_end = 0;
    for (at, c) in text.char_indices() {
        if at < literal_end {
            continue;
        }
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
        } else {
            match c {
                '"' => in_string = true,
                '\'' => literal_end = at + char_literal_len(&text[at..]),
                '(' => depth += 1,
                ')' if depth == 1 => return Some(at),
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    None
}

/// The byte length of the char literal `text` opens with, as `'('` or `'\''` does, or 0 when its
/// leading `'` opens none, as a lifetime's or a label's does.
fn char_literal_len(text: &str) -> usize {
    let mut chars = text.chars().skip(1);
    match chars.next() {
        Some('\\') => text
            .get(3..)
            .and_then(|rest| rest.find('\''))
            .map_or(0, |end| end + 4),
        Some(c) if chars.next() == Some('\'') => c.len_utf8() + 2,
        _ => 0,
    }
}

/// The declarations of `mod ffi`, whose lines are `lines[start..end]` of `lib.rs`, the scanned
/// file at index `file`, with every failure of the declarations' own shape pushed onto
/// `failures`.
fn declarations(
    lines: &[&str],
    file: usize,
    start: usize,
    end: usize,
    failures: &mut Vec<String>,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut i = start;
    while i < end {
        if lines[i] != EXTERN_RUST {
            i += 1;
            continue;
        }
        let block = i + 1;
        let mut types = Vec::new();
        // Each declared fn: its name, its line, and whether its first parameter is a `self`.
        let mut fns = Vec::new();
        i += 1;
        while i < end && lines[i] != "    }" {
            let line = lines[i];
            if let Some(ty) = line
                .strip_prefix("        type ")
                .and_then(|t| t.strip_suffix(';'))
            {
                types.push(ty.to_string());
            } else if let Some(rest) = line.strip_prefix("        fn ") {
                let decl_line = i;
                let mut text = rest.to_string();
                while !lines[i].trim_end().ends_with(';') && i + 1 < end {
                    i += 1;
                    text.push_str(lines[i].trim());
                }
                let name = ident(&text).to_string();
                let first = text
                    .split_once('(')
                    .map(|(_, params)| params.split([',', ')']).next().unwrap_or("").trim())
                    .unwrap_or("");
                let method = matches!(first, "self" | "&self" | "&mut self");
                fns.push((name, decl_line, method));
            }
            i += 1;
        }
        if types.len() > 1 {
            failures.push(format!(
                "the `extern \"Rust\"` block at {LIB_RS} line {} declares {} types ({}), so its \
                 methods cannot be told apart",
                block,
                types.len(),
                types.join(", ")
            ));
            continue;
        }
        for (name, line, method) in fns {
            let owner = if method {
                match types.first() {
                    Some(ty) => Some(ty.clone()),
                    None => {
                        failures.push(format!(
                            "{name} ({LIB_RS} line {}): a method in an `extern \"Rust\"` block \
                             that declares no type",
                            line + 1
                        ));
                        continue;
                    }
                }
            } else {
                None
            };
            entries.push(Entry {
                owner,
                name,
                file,
                line,
            });
        }
    }
    entries
}

/// The function definitions of the scanned file at index `file`, whose lines are `lines`, keyed
/// by owner and name, and its hand-written `extern "C"` functions, which are entry points of
/// their own. The lines in `skip`, `mod ffi`'s in `lib.rs`, are passed over.
fn definitions(
    lines: &[&str],
    file: usize,
    skip: std::ops::Range<usize>,
) -> (Vec<Entry>, Vec<Entry>) {
    let mut defs = Vec::new();
    let mut extern_c = Vec::new();
    // The type of the column-0 `impl <Type> {` being read; `None` outside one, or inside any
    // other column-0 `impl`.
    let mut owner: Option<String> = None;
    for (i, line) in lines.iter().enumerate() {
        if skip.contains(&i) {
            continue;
        }
        if let Some(name) = extern_c_name(line) {
            extern_c.push(Entry {
                owner: None,
                name: name.to_string(),
                file,
                line: i,
            });
        }
        if *line == "}" {
            owner = None;
        } else if line.starts_with("impl") {
            owner = line
                .strip_prefix("impl ")
                .and_then(|rest| rest.strip_suffix(" {"))
                .filter(|ty| !ty.is_empty() && ident(ty) == *ty)
                .map(str::to_string);
        } else if let Some(name) = defined_name(line) {
            match indent(line) {
                0 => defs.push(Entry {
                    owner: None,
                    name: name.to_string(),
                    file,
                    line: i,
                }),
                4 if owner.is_some() => defs.push(Entry {
                    owner: owner.clone(),
                    name: name.to_string(),
                    file,
                    line: i,
                }),
                _ => {}
            }
        }
    }
    (defs, extern_c)
}

/// Why the body of the function whose `fn` line is `lines[at]` breaks the rule, or `None` when
/// it is one call of `guarded`. `owner` is the type whose method it is, if any: a method of
/// [`CORE_HANDLE`] opens with [`CORE_HANDLE_CALL`].
fn body_breaks_rule(lines: &[&str], at: usize, owner: Option<&str>) -> Option<String> {
    let fn_indent = indent(lines[at]);
    let mut open = at;
    loop {
        let Some(line) = lines.get(open).map(|l| l.trim_end()) else {
            return Some("no line opens its body".to_string());
        };
        if line.ends_with("{}") {
            return Some("its body is empty".to_string());
        }
        if line.ends_with('{') {
            break;
        }
        open += 1;
    }
    let close_line = format!("{}}}", " ".repeat(fn_indent));
    let Some(close) = (open + 1..lines.len()).find(|&k| lines[k] == close_line) else {
        return Some("no line closes its body".to_string());
    };
    let body: Vec<(usize, &str)> = (open + 1..close)
        .map(|k| (k, lines[k]))
        .filter(|(_, l)| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with("//")
        })
        .collect();
    let call_indent = fn_indent + 4;
    let Some(&(first_at, first)) = body.first() else {
        return Some("its body is empty".to_string());
    };
    if indent(first) != call_indent || !first.trim_start().starts_with("guarded(") {
        return Some(format!(
            "its body opens with line {}, `{}`, not a call of `guarded`",
            first_at + 1,
            first.trim()
        ));
    }
    let call = first.trim();
    if owner == Some(CORE_HANDLE) && !call.starts_with(CORE_HANDLE_CALL) {
        return Some(format!(
            "its body opens with line {}, `{call}`, which does not pass `Some(self)` to \
             `guarded`, so a panic would leave its core running",
            first_at + 1
        ));
    }
    let closed = closing_paren(call);
    let rest = &body[1..];
    if rest.is_empty() {
        // One line: the call closes at the line's end, or just before its `;`.
        return match closed.map(|end| &call[end + 1..]) {
            Some("" | ";") => None,
            _ => Some(format!(
                "line {}, `{call}`, does not end where its call of `guarded` closes",
                first_at + 1
            )),
        };
    }
    if closed.is_some() {
        return Some(format!(
            "line {}, `{call}`, closes its call of `guarded` and the body goes on",
            first_at + 1
        ));
    }
    // The first line back at the call's indentation ends the call, and it must be exactly one of
    // `CLOSERS`; any line after it runs outside the call.
    let Some(end) = rest
        .iter()
        .position(|&(_, line)| indent(line) <= call_indent)
    else {
        return Some("its call of `guarded` never returns to its indentation".to_string());
    };
    let (end_at, end_line) = rest[end];
    if indent(end_line) != call_indent || !CLOSERS.contains(&end_line.trim()) {
        return Some(format!(
            "line {}, `{}`, ends its call of `guarded` with more than `)`, `}})`, `);` or `}});`",
            end_at + 1,
            end_line.trim()
        ));
    }
    rest.get(end + 1).map(|&(after_at, after)| {
        format!(
            "line {}, `{}`, runs outside the call of `guarded`",
            after_at + 1,
            after.trim()
        )
    })
}

/// Reads every `.rs` file under `src`, takes the declarations from the `mod ffi` of its
/// `lib.rs`, and checks the rule over every definition and hand-written entry point.
fn scan(src: &Path) -> Scan {
    let paths = rust_sources(src);
    let names: Vec<String> = paths
        .iter()
        .map(|path| path.strip_prefix(src).unwrap_or(path).display().to_string())
        .collect();
    let sources: Vec<String> = paths
        .iter()
        .map(|path| {
            std::fs::read_to_string(path)
                .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
        })
        .collect();
    let files: Vec<Vec<&str>> = sources.iter().map(|s| s.lines().collect()).collect();

    let lib = names.iter().position(|n| n == LIB_RS).unwrap_or_else(|| {
        panic!(
            "{} holds no {LIB_RS} among its .rs files ({}), so no declaration could be read. \
             Under Bazel {BRIDGE_SRC_ENV} must name the src/lib.rs runfile, whose directory is \
             read; under Cargo src/ is read beside CARGO_MANIFEST_DIR.",
            src.display(),
            names.join(", ")
        )
    });
    let lines = &files[lib];

    let ffi_start = lines.iter().position(|l| *l == MOD_FFI);
    let ffi_start = ffi_start.unwrap_or_else(|| {
        panic!(
            "{} has no column-0 `{MOD_FFI}` line, so no declaration could be read and the rule \
             was checked over nothing. The bridge module was renamed, moved or reformatted, and \
             this scan must follow it.",
            paths[lib].display()
        )
    });
    let ffi_end = (ffi_start + 1..lines.len())
        .find(|&k| lines[k] == "}")
        .unwrap_or_else(|| panic!("`{MOD_FFI}` at line {} never closes", ffi_start + 1));

    let mut failures = Vec::new();
    let declared = declarations(lines, lib, ffi_start + 1, ffi_end, &mut failures);
    let mut defs = Vec::new();
    let mut extern_c = Vec::new();
    for (file, lines) in files.iter().enumerate() {
        let skip = if file == lib {
            ffi_start..ffi_end + 1
        } else {
            0..0
        };
        let (file_defs, file_extern_c) = definitions(lines, file, skip);
        defs.extend(file_defs);
        extern_c.extend(file_extern_c);
    }
    let extern_c_count = extern_c.len();

    let mut checked = Vec::new();
    for decl in &declared {
        let found: Vec<&Entry> = defs
            .iter()
            .filter(|d| d.owner == decl.owner && d.name == decl.name)
            .collect();
        match found.as_slice() {
            [def] => checked.push(Entry {
                owner: decl.owner.clone(),
                name: decl.name.clone(),
                file: def.file,
                line: def.line,
            }),
            [] => failures.push(format!(
                "{} (declared at {}): no definition was found",
                decl.label(),
                place(&names, decl.file, decl.line)
            )),
            several => failures.push(format!(
                "{} (declared at {}): {} definitions were found, at {}",
                decl.label(),
                place(&names, decl.file, decl.line),
                several.len(),
                several
                    .iter()
                    .map(|d| place(&names, d.file, d.line))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }
    checked.extend(extern_c);

    for entry in &checked {
        if let Some(reason) =
            body_breaks_rule(&files[entry.file], entry.line, entry.owner.as_deref())
        {
            failures.push(format!(
                "{} ({}): {reason}",
                entry.label(),
                place(&names, entry.file, entry.line)
            ));
        }
    }

    Scan {
        declared: declared.len(),
        extern_c: extern_c_count,
        ffi_lines: (ffi_start + 1, ffi_end + 1),
        failures,
    }
}

#[test]
fn every_bridged_function_is_one_guarded_call() {
    let src = src_dir();
    let found = scan(&src);

    assert!(
        found.declared > 0,
        "no `        fn` declaration was found inside the `{EXTERN_RUST}` blocks of `mod ffi` \
         ({LIB_RS} lines {}..{}), so the rule was checked over nothing: the declarations' layout \
         changed and this scan must follow it.",
        found.ffi_lines.0,
        found.ffi_lines.1
    );
    assert!(
        found.extern_c > 0,
        "no `{EXTERN_C_FN}<name>(` line was found outside `mod ffi`, though the wake \
         registrations are hand-written `extern \"C\"` functions, so the hand-written entry \
         points were checked over nothing: their layout changed and this scan must follow it."
    );
    assert!(
        found.failures.is_empty(),
        "{} breaks {RULE}. Each entry below is a bridged function whose body runs something \
         outside `guarded`, so a panic there aborts every tab, or one this scan could not map \
         to a single definition:\n{}",
        src.display(),
        found.failures.join("\n")
    );
}

/// The `mod ffi` of a fixture `lib.rs`, in the layout the scan reads: one free function,
/// `wolf_ffi_probe`.
const FIXTURE_FFI: &str = "mod ffi {
    extern \"Rust\" {
        fn wolf_ffi_probe() -> u32;
    }
}
";

/// A scratch source directory holding `files`, each a path relative to it and its text.
fn fixture(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("failed to create the fixture's source directory");
    for (name, text) in files {
        let path = dir.path().join(name);
        let parent = path
            .parent()
            .expect("a fixture file has a parent directory");
        std::fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", parent.display()));
        std::fs::write(&path, text)
            .unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
    }
    dir
}

/// A declared function whose one definition, unguarded, is in a file other than `lib.rs` breaks
/// the rule, and the failure names that file. A "no definition was found" failure, which names
/// `lib.rs` alone, means `second.rs` was not read; no failure means its body passed as guarded.
#[test]
fn an_unguarded_function_in_another_file_breaks_the_rule() {
    let dir = fixture(&[
        (LIB_RS, FIXTURE_FFI),
        (
            "second.rs",
            "pub fn wolf_ffi_probe() -> u32 {\n    let answer = 1;\n    answer\n}\n",
        ),
    ]);
    let found = scan(dir.path());

    assert_eq!(
        found.failures.len(),
        1,
        "the fixture declares `wolf_ffi_probe` and defines it once, unguarded, in second.rs, so \
         the scan should report one failure; it reported {}:\n{}",
        found.failures.len(),
        found.failures.join("\n")
    );
    let failure = &found.failures[0];
    assert!(
        failure.contains("wolf_ffi_probe"),
        "the one failure should name `wolf_ffi_probe`, the fixture's one function; it is: \
         {failure}"
    );
    assert!(
        failure.contains("second.rs"),
        "the one failure should name second.rs, where the fixture defines `wolf_ffi_probe`; it \
         is: {failure}"
    );
    assert!(
        failure.contains("not a call of `guarded`"),
        "the one failure should say the body is not a call of `guarded`, since second.rs's body \
         opens with `let answer = 1;`; it is: {failure}"
    );
}

/// A declared function whose one definition, guarded, is in a file other than `lib.rs` keeps
/// the rule. A "no definition was found" failure means `second.rs` was not read.
#[test]
fn a_guarded_function_in_another_file_keeps_the_rule() {
    let dir = fixture(&[
        (LIB_RS, FIXTURE_FFI),
        (
            "second.rs",
            "pub fn wolf_ffi_probe() -> u32 {\n    guarded(None, 0, || 1)\n}\n",
        ),
    ]);
    let found = scan(dir.path());

    assert_eq!(
        found.declared, 1,
        "the fixture's `mod ffi` declares one function, `wolf_ffi_probe`; the scan read {}",
        found.declared
    );
    assert!(
        found.failures.is_empty(),
        "the fixture defines `wolf_ffi_probe` once, in second.rs, as one call of `guarded`, so \
         the scan should report no failure; it reported {}:\n{}",
        found.failures.len(),
        found.failures.join("\n")
    );
}

/// A hand-written `extern "C"` function in a subdirectory of the source directory is an entry
/// point the rule checks. No failure means the subdirectory was not read.
#[test]
fn an_unguarded_entry_point_in_a_subdirectory_breaks_the_rule() {
    let lib =
        format!("{FIXTURE_FFI}pub fn wolf_ffi_probe() -> u32 {{\n    guarded(None, 0, || 1)\n}}\n");
    let dir = fixture(&[
        (LIB_RS, &lib),
        (
            "nested/deep.rs",
            "#[no_mangle]\npub extern \"C\" fn wolf_ffi_set_probe_wake(token: u64) {\n    \
             let _ = token;\n}\n",
        ),
    ]);
    let found = scan(dir.path());

    assert_eq!(
        found.failures.len(),
        1,
        "the fixture's lib.rs is guarded, and nested/deep.rs defines one unguarded `extern \"C\"` \
         function, so the scan should report one failure; it reported {}:\n{}",
        found.failures.len(),
        found.failures.join("\n")
    );
    let failure = &found.failures[0];
    assert!(
        failure.contains("deep.rs"),
        "the one failure should name nested/deep.rs, where the fixture defines \
         `wolf_ffi_set_probe_wake`; it is: {failure}"
    );
    assert!(
        failure.contains("not a call of `guarded`"),
        "the one failure should say the body is not a call of `guarded`, since deep.rs's body \
         opens with `let _ = token;`; it is: {failure}"
    );
}

/// The one failure the scan reports over a fixture whose `second.rs`, `body`, defines the
/// declared `wolf_ffi_probe` once, as a call of `guarded` in the shape `shape` describes, which
/// goes on past the call's closing parenthesis. No failure means that shape passed as one call.
fn probe_failure(body: &str, shape: &str) -> String {
    let dir = fixture(&[(LIB_RS, FIXTURE_FFI), ("second.rs", body)]);
    let found = scan(dir.path());

    assert_eq!(
        found.failures.len(),
        1,
        "the fixture defines `wolf_ffi_probe` once, in second.rs, as {shape}, so the scan should \
         report one failure; it reported {}, where 0 means the shape passed as one call of \
         `guarded`:\n{}",
        found.failures.len(),
        found.failures.join("\n")
    );
    let failure = found.failures[0].clone();
    assert!(
        failure.contains("wolf_ffi_probe"),
        "the one failure should name `wolf_ffi_probe`, the fixture's one function; it is: \
         {failure}"
    );
    assert!(
        failure.contains("second.rs"),
        "the one failure should name second.rs, where the fixture defines `wolf_ffi_probe`; it \
         is: {failure}"
    );
    failure
}

/// A one-line call of `guarded` that goes on past its closing parenthesis, as
/// `guarded(…).len()` does, breaks the rule: the `.len()` runs outside the catch. No failure
/// means the scan read only how the line starts.
#[test]
fn a_one_line_call_that_goes_on_breaks_the_rule() {
    let failure = probe_failure(
        "pub fn wolf_ffi_probe() -> u32 {\n    guarded(None, Vec::new(), || vec![1]).len()\n}\n",
        "a one-line call of `guarded` followed by `.len()`",
    );

    assert!(
        failure.contains("does not end where its call of `guarded` closes"),
        "the one failure should say the line goes on past its call of `guarded`, since \
         second.rs's body is `guarded(…).len()`; it is: {failure}"
    );
}

/// A multi-line call of `guarded` whose last line goes on past its closing parenthesis, as
/// `}).len()` does, breaks the rule. No failure means any line that opens with `)` or `}` passed
/// as the call's end.
#[test]
fn a_last_line_that_goes_on_breaks_the_rule() {
    let failure = probe_failure(
        "pub fn wolf_ffi_probe() -> u32 {\n    guarded(None, Vec::new(), || {\n        vec![1]\n    \
         }).len()\n}\n",
        "a multi-line call of `guarded` whose last line is `}).len()`",
    );

    assert!(
        failure.contains("ends its call of `guarded` with more than"),
        "the one failure should say the call's last line holds more than its closer, since \
         second.rs's last line is `}}).len()`; it is: {failure}"
    );
}

/// A multi-line body whose call of `guarded` already closed on its first line, as
/// `guarded(…).map_or(0, |v| {` … `})` does, breaks the rule: the closure runs outside the
/// catch. No failure means a `})` last line passed though the call closed before it.
#[test]
fn a_call_closed_on_its_first_line_breaks_the_rule() {
    let failure = probe_failure(
        "pub fn wolf_ffi_probe() -> u32 {\n    guarded(None, None, || Some(1)).map_or(0, |v| {\n        \
         v + 1\n    })\n}\n",
        "a call of `guarded` closed on its first line and followed by a multi-line `.map_or`",
    );

    assert!(
        failure.contains("closes its call of `guarded` and the body goes on"),
        "the one failure should say the call closed on its first line before the body ended, \
         since second.rs's first line is `guarded(None, None, || Some(1)).map_or(0, |v| {{`; it \
         is: {failure}"
    );
}

/// Asserts that the scan reports no failure over a fixture whose `second.rs`, `body`, defines
/// the declared `wolf_ffi_probe` once, as one call of `guarded` in the shape `shape` describes.
fn probe_keeps_rule(body: &str, shape: &str) {
    let dir = fixture(&[(LIB_RS, FIXTURE_FFI), ("second.rs", body)]);
    let found = scan(dir.path());

    assert_eq!(
        found.declared, 1,
        "the fixture's `mod ffi` declares one function, `wolf_ffi_probe`; the scan read {}",
        found.declared
    );
    assert!(
        found.failures.is_empty(),
        "the fixture defines `wolf_ffi_probe` once, in second.rs, as {shape}, which is one call \
         of `guarded`, so the scan should report no failure; it reported {}:\n{}",
        found.failures.len(),
        found.failures.join("\n")
    );
}

/// A one-line call of `guarded` whose first line holds a `)` inside a `"…"` string keeps the
/// rule, since the call closes at the line's end. A "does not end where its call of `guarded`
/// closes" failure means the string's `)` was counted as the call's.
#[test]
fn a_string_paren_on_the_first_line_keeps_the_rule() {
    probe_keeps_rule(
        "pub fn wolf_ffi_probe() -> u32 {\n    guarded(None, 0, || \")\".len() as u32)\n}\n",
        "a one-line call of `guarded` whose first line holds `\")\"`",
    );
}

/// A call of `guarded` that closes on its first line, past a `(` inside a `'…'` char literal,
/// and goes on into a multi-line `.map_or` breaks the rule. No failure means the char literal's
/// `(` was counted and held the call open to the `})` last line.
#[test]
fn a_closed_call_with_a_char_literal_paren_breaks_the_rule() {
    let failure = probe_failure(
        "pub fn wolf_ffi_probe() -> u32 {\n    \
         guarded(None, None, || Some('(')).map_or(0, |v| {\n        u32::from(v)\n    })\n}\n",
        "a call of `guarded` that holds `'('`, closes on its first line and goes on into a \
         multi-line `.map_or`",
    );

    assert!(
        failure.contains("closes its call of `guarded` and the body goes on"),
        "the one failure should say the call closed on its first line before the body ended, \
         since second.rs's first line is `guarded(None, None, || Some('(')).map_or(0, |v| {{`; \
         it is: {failure}"
    );
}

/// A one-line call of `guarded` whose first line holds a lifetime keeps the rule, since the
/// lifetime's `'` opens no char literal and the parentheses after it are counted. A "does not
/// end where its call of `guarded` closes" failure means the `'` was read as opening one.
#[test]
fn a_lifetime_on_the_first_line_keeps_the_rule() {
    probe_keeps_rule(
        "pub fn wolf_ffi_probe() -> u32 {\n    \
         guarded(None, 0, || size_of::<&'static str>() as u32)\n}\n",
        "a one-line call of `guarded` whose first line holds `&'static str`",
    );
}

/// A one-line call of `guarded` whose first line holds the escaped char literal `'\"'` keeps the
/// rule, since the literal ends at its closing `'` and opens no string. A "does not end where its
/// call of `guarded` closes" failure means its `"` was read as opening a string.
#[test]
fn an_escaped_char_literal_on_the_first_line_keeps_the_rule() {
    probe_keeps_rule(
        "pub fn wolf_ffi_probe() -> u32 {\n    guarded(None, 0, || u32::from('\\\"'))\n}\n",
        "a one-line call of `guarded` whose first line holds `'\\\"'`",
    );
}

/// The `mod ffi` of a fixture `lib.rs`, in the layout the scan reads: [`CORE_HANDLE`] and one
/// method of it, `wolf_ffi_probe`.
const FIXTURE_CORE_HANDLE_FFI: &str = "mod ffi {
    extern \"Rust\" {
        type WolfCoreHandle;
        fn wolf_ffi_probe(&self) -> u32;
    }
}
";

/// A [`CORE_HANDLE`] method whose body, in a file other than `lib.rs`, is one call of `guarded`
/// that passes `None` breaks the rule, since a panic in it would leave its core running. No
/// failure means the scan checked the call's shape alone; a "no definition was found" failure
/// means the method was not tied to its `impl` block.
#[test]
fn a_core_handle_method_passing_none_breaks_the_rule() {
    let dir = fixture(&[
        (LIB_RS, FIXTURE_CORE_HANDLE_FFI),
        (
            "core_handle.rs",
            "impl WolfCoreHandle {\n    pub fn wolf_ffi_probe(&self) -> u32 {\n        \
             guarded(None, 0, || 1)\n    }\n}\n",
        ),
    ]);
    let found = scan(dir.path());

    assert_eq!(
        found.failures.len(),
        1,
        "the fixture declares `WolfCoreHandle::wolf_ffi_probe` and defines it once, in \
         core_handle.rs, as `guarded(None, 0, || 1)`, so the scan should report one failure; it \
         reported {}:\n{}",
        found.failures.len(),
        found.failures.join("\n")
    );
    let failure = &found.failures[0];
    assert!(
        failure.contains("WolfCoreHandle::wolf_ffi_probe"),
        "the one failure should name `WolfCoreHandle::wolf_ffi_probe`, the fixture's one method; \
         it is: {failure}"
    );
    assert!(
        failure.contains("core_handle.rs"),
        "the one failure should name core_handle.rs, where the fixture defines the method; it \
         is: {failure}"
    );
    assert!(
        failure.contains("does not pass `Some(self)`"),
        "the one failure should say the body does not pass `Some(self)` to `guarded`, since \
         core_handle.rs's body is `guarded(None, 0, || 1)`; it is: {failure}"
    );
}
