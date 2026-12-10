//! Where `wolf internal-server` finds its runtime (`specs/sessions.md#finding-the-runtime`):
//! Neovim, `rg`, the captive `init.lua`, the treesitter trees and the terminfo entry, each from its
//! variable when that is set and not empty, else from beside the binary's resolved path.
//!
//! Each value taken from beside the binary is set in the process's environment, for core and
//! Neovim to read, and recorded in the launch record, so that no terminal's shell inherits it.
//! The resolution runs before any thread exists, since it changes the environment.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The variable naming Neovim.
const NVIM_BIN: &str = "WOLF_NVIM_BIN";
/// The variable naming `rg`.
const RG_BIN: &str = "WOLF_RG_BIN";
/// The variable naming the captive `init.lua`.
const INIT_LUA: &str = "WOLF_INIT_LUA";
/// The variable naming the terminfo directory, core's `TERMINFO_DIR_ENV`.
const TERMINFO_DIR: &str = wolf_core::TERMINFO_DIR_ENV;

/// The launch record: the variables a launcher set, separated by `:`, which a terminal's shell
/// does not inherit (`specs/terminal-panes.md#terminal-sessions`).
const LAUNCH_ENV: &str = "WOLF_LAUNCH_ENV";
/// The prefix of the variable keeping a recorded variable's value from before the launcher.
const LAUNCH_PRIOR_PREFIX: &str = "WOLF_LAUNCH_PRIOR_";
/// The variable marking a session server's Neovim, whose `:q` on the tab's last pane detaches
/// unasked and whose `:qa` family ends the session (`specs/sessions.md#the-server-process`).
const SESSION_SERVER: &str = "WOLF_SESSION_SERVER";

/// Each runtime variable and its path relative to the directory of the binary's resolved path:
/// a macOS bundle's `Contents/Resources/bin/wolf`.
#[cfg(target_os = "macos")]
const BESIDE: &[(&str, &str)] = &[
    (NVIM_BIN, "../nvim/bin/nvim"),
    (RG_BIN, "../rg/rg"),
    (INIT_LUA, "../init.lua"),
    (TERMINFO_DIR, "../terminfo"),
];

/// Each runtime variable and its path relative to the directory of the binary's resolved path:
/// a Linux package's `bin/wolf`.
#[cfg(not(target_os = "macos"))]
const BESIDE: &[(&str, &str)] = &[
    (NVIM_BIN, "../libexec/wolf/nvim"),
    (RG_BIN, "../libexec/wolf/rg"),
    (INIT_LUA, "../share/wolf/nvim/init.lua"),
    (TERMINFO_DIR, "../share/wolf/terminfo"),
    ("WOLF_NVIM_TREESITTER_DIR", "../share/wolf/nvim-treesitter"),
    ("WOLF_PARSERS_DIR", "../share/wolf/parsers"),
];

/// What core's configuration takes of the runtime; the rest it reads from the environment.
pub struct Runtime {
    /// The captive `init.lua`.
    pub init_lua: PathBuf,
    /// The terminfo directory, when there is one.
    pub terminfo_dir: Option<PathBuf>,
}

/// Resolves every entry of the table for the binary at `exe`, its canonical path, and returns
/// what core's configuration takes.
///
/// # Errors
///
/// When neither Neovim nor `init.lua` is found: the server cannot start without them. A missing
/// `rg`, terminfo entry or treesitter tree only degrades the session.
pub fn resolve(exe: &Path) -> Result<Runtime, String> {
    let bin_dir = exe.parent().unwrap_or_else(|| Path::new("/"));
    let mut init_lua = None;
    let mut terminfo_dir = None;
    let mut nvim = None;
    for (var, relative) in BESIDE {
        let found = resolve_one(var, relative, bin_dir);
        match *var {
            NVIM_BIN => nvim = found,
            INIT_LUA => init_lua = found,
            TERMINFO_DIR => terminfo_dir = found,
            _ => {}
        }
    }
    if nvim.is_none() {
        return Err(missing(NVIM_BIN, bin_dir));
    }
    let init_lua = init_lua.ok_or_else(|| missing(INIT_LUA, bin_dir))?;
    Ok(Runtime {
        init_lua,
        terminfo_dir,
    })
}

/// The message for `var`, unset or empty, whose default beside the binary in `bin_dir` is missing.
fn missing(var: &str, bin_dir: &Path) -> String {
    let relative = BESIDE
        .iter()
        .find(|(name, _)| *name == var)
        .map_or("", |(_, relative)| relative);
    format!(
        "{var} is unset or empty, and {} does not exist",
        bin_dir.join(relative).display()
    )
}

/// `var`'s value when it is set and not empty, used as given; else `relative` to `bin_dir` when
/// that exists, which is set as `var` and recorded in the launch record; else `None`.
fn resolve_one(var: &str, relative: &str, bin_dir: &Path) -> Option<PathBuf> {
    if let Some(value) = std::env::var_os(var).filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(value));
    }
    let candidate = bin_dir.join(relative);
    let beside = candidate.exists().then_some(candidate)?;
    record_launch_default(var);
    std::env::set_var(var, &beside);
    Some(beside)
}

/// Sets [`SESSION_SERVER`] to `1`, for this server's Neovim to read, and names it in the launch
/// record, so no terminal's shell inherits it. An environment marker rather than a core option,
/// since a session server inside an application must keep `:q`'s unsaved check. Runs before any
/// thread exists, as [`resolve`] does.
pub fn mark_session_server() {
    record_launch_default(SESSION_SERVER);
    std::env::set_var(SESSION_SERVER, "1");
}

/// Names `var` in the launch record, keeping the value it held, an empty one, as its prior, so
/// a terminal's shell gets back what this process was started with.
fn record_launch_default(var: &str) {
    if let Some(prior) = std::env::var_os(var) {
        std::env::set_var(format!("{LAUNCH_PRIOR_PREFIX}{var}"), prior);
    }
    let record = match std::env::var_os(LAUNCH_ENV).filter(|record| !record.is_empty()) {
        Some(mut record) => {
            record.push(":");
            record.push(var);
            record
        }
        None => OsString::from(var),
    };
    std::env::set_var(LAUNCH_ENV, record);
}
