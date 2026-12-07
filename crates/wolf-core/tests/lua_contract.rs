//! The two name lists of the `runtime/nvim/init.lua` contract agree with core's: every helper
//! core calls is a function in a live Neovim's `_G`, and every notification and request
//! `init.lua` sends has a decoder in core. `specs/init-lua-contract.md` is the contract.
//!
//! Neither list is typed here, so a new call or a new send cannot skip the test:
//!
//! - The helpers are [`wolf_core::LuaHelper::ALL`], core's registry of every helper it calls.
//!   Each name is looked up in `_G` once [`common::start_core_sized`] returns, after core's
//!   start has run every setup step, so the helpers a setup defines exist by then.
//! - The sends are read from `init.lua`'s source at [`common::init_lua_path`], the file core
//!   loads, rather than recorded as Neovim sends them, so a send only a rare path takes is
//!   checked too. Each name must decode through [`wolf_core::LuaNotification::from_name`] or
//!   [`wolf_core::LuaRequest::from_name`].
//!
//! The scan rests on `init.lua`'s convention, stated in `runtime/nvim/README.md`, that a send
//! names its notification or request as a string literal right after the channel, in either
//! `vim.rpcnotify(chan, "name", …)` or `pcall(vim.rpcnotify, chan, "name", …)`. A send of any
//! other shape is reported as unreadable rather than skipped, and so is a mention of either
//! word outside a whole-line `--` comment.

mod common;

use common::{init_lua_path, probe_values, start_core_sized, DEFAULT_COLS, DEFAULT_ROWS};
use wolf_core::{LuaHelper, LuaNotification, LuaRequest};

/// The Lua words whose occurrence in `init.lua` is a send to core.
const SEND_WORDS: [&str; 2] = ["rpcnotify", "rpcrequest"];

/// What follows a send word in `init.lua`, once read.
#[derive(Debug)]
enum Send {
    /// The send's notification or request name.
    Named(String),
    /// The text after the word fits no shape the scan reads.
    Unreadable,
}

/// One occurrence of a send word in `init.lua`.
#[derive(Debug)]
struct SendSite {
    /// The 1-based line of the word.
    line: usize,
    /// The word, one of [`SEND_WORDS`].
    word: &'static str,
    send: Send,
}

fn is_lua_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The index of the first byte at or after `i` that is not ASCII whitespace.
fn skip_space(text: &[u8], mut i: usize) -> usize {
    while i < text.len() && text[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// Reads the name a send passes, from the text right after its word: `(` or `,`, a channel
/// that is a Lua name, `,`, then a string literal in double quotes. Whitespace, newlines
/// included, may come before each part.
fn read_send(text: &[u8], after_word: usize) -> Send {
    let mut i = skip_space(text, after_word);
    if !matches!(text.get(i), Some(b'(' | b',')) {
        return Send::Unreadable;
    }
    i = skip_space(text, i + 1);
    if !text
        .get(i)
        .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_')
    {
        return Send::Unreadable;
    }
    while text.get(i).is_some_and(|&b| is_lua_name_char(b)) {
        i += 1;
    }
    i = skip_space(text, i);
    if text.get(i) != Some(&b',') {
        return Send::Unreadable;
    }
    i = skip_space(text, i + 1);
    if text.get(i) != Some(&b'"') {
        return Send::Unreadable;
    }
    let name_start = i + 1;
    let Some(len) = text[name_start..].iter().position(|&b| b == b'"') else {
        return Send::Unreadable;
    };
    Send::Named(String::from_utf8_lossy(&text[name_start..name_start + len]).into_owned())
}

/// Every occurrence of a [`SEND_WORDS`] word in `source` as a whole word, outside a line whose
/// first non-blank characters are `--`, in source order.
fn scan_sends(source: &str) -> Vec<SendSite> {
    let text = source.as_bytes();
    let mut sites = Vec::new();
    for (start, _) in source.char_indices() {
        let Some(&word) = SEND_WORDS
            .iter()
            .find(|w| text[start..].starts_with(w.as_bytes()))
        else {
            continue;
        };
        let end = start + word.len();
        let bounded_before = start == 0 || !is_lua_name_char(text[start - 1]);
        let bounded_after = text.get(end).is_none_or(|&b| !is_lua_name_char(b));
        if !bounded_before || !bounded_after {
            continue;
        }
        let line_start = source[..start].rfind('\n').map_or(0, |n| n + 1);
        if source[line_start..start].trim_start().starts_with("--") {
            continue;
        }
        sites.push(SendSite {
            line: source[..start].matches('\n').count() + 1,
            word,
            send: read_send(text, end),
        });
    }
    sites
}

/// The text of `source`'s 1-based line `line`, trimmed, for a problem that quotes it.
fn line_text(source: &str, line: usize) -> &str {
    source.lines().nth(line - 1).unwrap_or_default().trim()
}

/// A Lua chunk that returns one line of `name=type` pairs, separated by spaces, giving the
/// type of `_G[name]` for each of `names`.
fn type_of_globals_chunk(names: &[&str]) -> String {
    let list: Vec<String> = names.iter().map(|n| format!("{n:?}")).collect();
    format!(
        "local out = {{}}\n\
         for _, name in ipairs({{ {} }}) do\n\
         \tout[#out + 1] = name .. \"=\" .. type(_G[name])\n\
         end\n\
         return table.concat(out, \" \")\n",
        list.join(", ")
    )
}

#[test]
fn init_lua_and_core_agree_on_every_name() {
    let mut problems: Vec<String> = Vec::new();

    let path = init_lua_path();
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read init.lua at {}: {e}", path.display()));
    let sites = scan_sends(&source);
    let notifies = sites.iter().filter(|s| s.word == "rpcnotify").count();
    assert!(
        notifies > 0,
        "the scan found no rpcnotify in {} ({} bytes), so the send half would check nothing: \
         either the file is not the init.lua core loads or its sends no longer use the word",
        path.display(),
        source.len()
    );
    for site in &sites {
        let name = match &site.send {
            Send::Named(name) => name,
            Send::Unreadable => {
                problems.push(format!(
                    "init.lua:{}: a {} send whose name this test cannot read (it expects \
                     `(` or `,`, a channel name, `,`, then a \"string\"): {}",
                    site.line,
                    site.word,
                    line_text(&source, site.line)
                ));
                continue;
            }
        };
        let (decoded, decoder) = if site.word == "rpcnotify" {
            (
                LuaNotification::from_name(name).is_some(),
                "LuaNotification::from_name",
            )
        } else {
            (
                LuaRequest::from_name(name).is_some(),
                "LuaRequest::from_name",
            )
        };
        if !decoded {
            let kind = if site.word == "rpcnotify" {
                "notification"
            } else {
                "request"
            };
            problems.push(format!(
                "init.lua:{}: {kind} {name:?} has no decoder: {decoder} returns None",
                site.line
            ));
        }
    }

    let (core, _waiter) = start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    let dir = tempfile::tempdir().expect("create a tempdir for the probe");
    let names: Vec<&str> = LuaHelper::ALL.iter().map(|h| h.name()).collect();
    let chunk = dir.path().join("types.lua");
    std::fs::write(&chunk, type_of_globals_chunk(&names)).expect("write the probe chunk");
    let expr = format!("luaeval(\"dofile('{}')\")", chunk.display());
    let answer = probe_values(&core, &[&expr], &dir.path().join("probe"))
        .pop()
        .expect("probe_values returns one value per expression");
    let types: Vec<(&str, &str)> = answer
        .split(' ')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    for name in &names {
        match types.iter().find(|(n, _)| n == name) {
            Some((_, "function")) => {}
            Some((_, ty)) => problems.push(format!(
                "helper {name} has type {ty} in the live Neovim's _G, not function"
            )),
            None => problems.push(format!(
                "helper {name} has no type in the probe's answer {answer:?}"
            )),
        }
    }
    core.shutdown().expect("shutdown should be Ok");

    assert!(
        problems.is_empty(),
        "init.lua and core disagree on {} name(s): each line is a helper core calls that is \
         not a function in _G, a send core does not decode, or a send this test cannot read \
         ({} sends scanned in {}, {} helpers probed):\n{}",
        problems.len(),
        sites.len(),
        path.display(),
        names.len(),
        problems.join("\n")
    );
}
