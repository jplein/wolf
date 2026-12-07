//! Guard: the guard rule. Every function `mod ffi` declares, and every `extern "C"` function
//! `src/lib.rs` defines by hand, has a body that is one call of `wolf_ffi::guarded`.
//!
//! A panic that unwinds out of an `extern "C"` function aborts the process, and with it every tab,
//! so a bridged function whose body runs anything outside `guarded` is a crash waiting for its
//! first panic. This test reads `src/lib.rs` as text and lists every body that breaks the rule.
//!
//! The scan reads the layout rustfmt gives, which the format gate holds: a declaration is an
//! `        fn` line inside a `    extern "Rust" {` block of the column-0 `mod ffi {`, and that
//! block's `        type` line names the type its `self` methods belong to. A method is defined
//! as a `    pub fn` inside a column-0 `impl <Type> {`, a free function as a column-0 `pub fn`,
//! and a hand-written entry point is any `extern "C" fn <name>(` line outside `mod ffi`. A body
//! obeys the rule when its first line, at the `fn` line's indentation plus 4, starts with
//! `guarded(`, every line after it is indented deeper, and only its last may return to that
//! indentation, to close the call with `)` or `}`. Blank and `//` lines are skipped.
//!
//! The source is the `src/lib.rs` runfile Bazel names in `WOLF_TEST_BRIDGE_SRC`, else the file
//! beside `CARGO_MANIFEST_DIR`.

use std::path::PathBuf;

use wolf_test_support::resolve_test_runfile;

/// The variable Bazel names the `src/lib.rs` runfile in.
const BRIDGE_SRC_ENV: &str = "WOLF_TEST_BRIDGE_SRC";

/// The rule this test checks, as its failure message states it.
const RULE: &str = "the guard rule: every function `mod ffi` declares, and every `extern \"C\"` \
                    function `src/lib.rs` defines by hand, has a body that is one call of \
                    `guarded`";

/// The line that opens the bridge module.
const MOD_FFI: &str = "mod ffi {";

/// The line that opens a block of Rust items the bridge exports.
const EXTERN_RUST: &str = "    extern \"Rust\" {";

/// The text that starts a hand-written C entry point, followed by its name.
const EXTERN_C_FN: &str = "extern \"C\" fn ";

/// One bridged function: a declaration in `mod ffi`, or a hand-written `extern "C"` function.
struct Entry {
    /// The type whose method it is, or `None` for a free function.
    owner: Option<String>,
    name: String,
    /// The 0-based index of its `fn` line in `src/lib.rs`.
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

/// The `src/lib.rs` this build compiled.
fn lib_rs() -> PathBuf {
    resolve_test_runfile(BRIDGE_SRC_ENV)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"))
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

/// The declarations of `mod ffi`, whose lines are `lines[start..end]`, with every failure of
/// the declarations' own shape pushed onto `failures`.
fn declarations(
    lines: &[&str],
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
                "the `extern \"Rust\"` block at line {} declares {} types ({}), so its methods \
                 cannot be told apart",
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
                            "{name} (line {}): a method in an `extern \"Rust\"` block that \
                             declares no type",
                            line + 1
                        ));
                        continue;
                    }
                }
            } else {
                None
            };
            entries.push(Entry { owner, name, line });
        }
    }
    entries
}

/// The function definitions outside `mod ffi`, keyed by owner and name, and the hand-written
/// `extern "C"` functions, which are entry points of their own.
fn definitions(lines: &[&str], ffi_start: usize, ffi_end: usize) -> (Vec<Entry>, Vec<Entry>) {
    let mut defs = Vec::new();
    let mut extern_c = Vec::new();
    // The type of the column-0 `impl <Type> {` being read; `None` outside one, or inside any
    // other column-0 `impl`.
    let mut owner: Option<String> = None;
    for (i, line) in lines.iter().enumerate() {
        if (ffi_start..=ffi_end).contains(&i) {
            continue;
        }
        if let Some(name) = extern_c_name(line) {
            extern_c.push(Entry {
                owner: None,
                name: name.to_string(),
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
                    line: i,
                }),
                4 if owner.is_some() => defs.push(Entry {
                    owner: owner.clone(),
                    name: name.to_string(),
                    line: i,
                }),
                _ => {}
            }
        }
    }
    (defs, extern_c)
}

/// Why the body of the function whose `fn` line is `lines[at]` breaks the rule, or `None` when
/// it is one call of `guarded`.
fn body_breaks_rule(lines: &[&str], at: usize) -> Option<String> {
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
    // A line back at the call's indentation ends the call when it opens with `)` or `}`; any
    // line after the one that ends it runs outside it.
    let outer = body
        .iter()
        .skip(1)
        .position(|&(_, line)| indent(line) <= call_indent);
    let outside = match outer.map(|n| n + 1) {
        None => return None,
        Some(n) => {
            let t = body[n].1.trim_start();
            let closer =
                indent(body[n].1) == call_indent && (t.starts_with(')') || t.starts_with('}'));
            match (closer, body.get(n + 1)) {
                (true, None) => return None,
                (true, Some(&after)) => after,
                (false, _) => body[n],
            }
        }
    };
    Some(format!(
        "line {}, `{}`, runs outside the call of `guarded`",
        outside.0 + 1,
        outside.1.trim()
    ))
}

#[test]
fn every_bridged_function_is_one_guarded_call() {
    let path = lib_rs();
    let source = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "failed to read {}: {e}. Under Bazel {BRIDGE_SRC_ENV} must name the src/lib.rs \
             runfile; under Cargo it is read beside CARGO_MANIFEST_DIR.",
            path.display()
        )
    });
    let lines: Vec<&str> = source.lines().collect();

    let ffi_start = lines.iter().position(|l| *l == MOD_FFI);
    let ffi_start = ffi_start.unwrap_or_else(|| {
        panic!(
            "{} has no column-0 `{MOD_FFI}` line, so no declaration could be read and the rule \
             was checked over nothing. The bridge module was renamed, moved or reformatted, and \
             this scan must follow it.",
            path.display()
        )
    });
    let ffi_end = (ffi_start + 1..lines.len())
        .find(|&k| lines[k] == "}")
        .unwrap_or_else(|| panic!("`{MOD_FFI}` at line {} never closes", ffi_start + 1));

    let mut failures = Vec::new();
    let declared = declarations(&lines, ffi_start + 1, ffi_end, &mut failures);
    let (defs, extern_c) = definitions(&lines, ffi_start, ffi_end);

    assert!(
        !declared.is_empty(),
        "no `        fn` declaration was found inside the `{EXTERN_RUST}` blocks of `mod ffi` \
         (lines {}..{}), so the rule was checked over nothing: the declarations' layout changed \
         and this scan must follow it.",
        ffi_start + 1,
        ffi_end + 1
    );
    assert!(
        !extern_c.is_empty(),
        "no `{EXTERN_C_FN}<name>(` line was found outside `mod ffi`, though the wake \
         registrations are hand-written `extern \"C\"` functions, so the hand-written entry \
         points were checked over nothing: their layout changed and this scan must follow it."
    );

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
                line: def.line,
            }),
            [] => failures.push(format!(
                "{} (declared at line {}): no definition was found",
                decl.label(),
                decl.line + 1
            )),
            several => failures.push(format!(
                "{} (declared at line {}): {} definitions were found, at lines {}",
                decl.label(),
                decl.line + 1,
                several.len(),
                several
                    .iter()
                    .map(|d| (d.line + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }
    checked.extend(extern_c);

    for entry in &checked {
        if let Some(reason) = body_breaks_rule(&lines, entry.line) {
            failures.push(format!(
                "{} (line {}): {reason}",
                entry.label(),
                entry.line + 1
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{} breaks {RULE}. Each entry below is a bridged function whose body runs something \
         outside `guarded`, so a panic there aborts every tab, or one this scan could not map \
         to a single definition:\n{}",
        path.display(),
        failures.join("\n")
    );
}
