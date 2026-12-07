//! Spawning and supervising the captive, hermetic Neovim child process.
//!
//! Neovim is located *only* via `WOLF_NVIM_BIN` (exported by the flake devShell),
//! never PATH and never by scanning `/nix/store`. It is launched
//! `--embed --clean -u <init.lua> -i NONE` with `NVIM_APPNAME` and the
//! `XDG_*` dirs pinned under a private temp dir so it cannot read the user's
//! config/state. All RPC is generic/untyped to insulate us from nvim-rs's older
//! typed API.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use nvim_rs::compat::tokio::Compat;
use nvim_rs::{create::tokio::new_child_cmd, Neovim};
use rmpv::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{ChildStdin, Command};
use tokio::task::JoinHandle;

use crate::buffer_picker::BufInfo;
use crate::command::COMMAND_SPECS;
use crate::input::Nvim;
use crate::lua_helper::LuaHelper;
use crate::redraw::{RedrawHandler, WakeFn};
use crate::state::{create_private_dir, ensure_private_dir};

/// Application name pinned for the captive nvim, isolating its state dirs.
const NVIM_APPNAME: &str = "wolf";

/// How long to wait for the child to exit after `qa!` before force-killing.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// How long to wait for the `qa!` RPC itself before moving on (nvim exits rather
/// than replying, so this normally elapses or errors — both are fine).
const QUIT_GRACE: Duration = Duration::from_secs(2);

/// How long [`launch`] lets Neovim's attach and setup chain run, unless
/// `WOLF_START_TIMEOUT_MS` overrides it.
///
/// `init.lua` sources the user's `init_user.lua` last, and a hang there is no
/// error, so without a limit the UI thread blocks for good. The value is a
/// judgment, not a measurement: it only has to tell a hang from a slow start, so
/// it sits far above any start the gates run, and a hang costs the UI thread that
/// long per tab.
const START_TIMEOUT_DEFAULT: Duration = Duration::from_secs(20);

/// Errors from spawning or driving the captive Neovim.
#[derive(Debug, thiserror::Error)]
pub enum NvimError {
    /// `WOLF_NVIM_BIN` was unset or empty.
    #[error(
        "WOLF_NVIM_BIN is not set; the pinned nvim binary must be provided by the flake devShell"
    )]
    BinNotSet,
    /// Failed to create the isolated state directories.
    #[error("failed to set up isolated nvim state dir: {0}")]
    StateDir(#[source] std::io::Error),
    /// Failed to spawn the child process / establish the RPC channel.
    #[error("failed to spawn nvim child process: {0}")]
    Spawn(#[source] std::io::Error),
    /// A generic RPC call failed.
    #[error("nvim RPC call failed: {0}")]
    Rpc(String),
    /// Attaching as a UI failed.
    #[error("nvim_ui_attach failed: {0}")]
    Attach(String),
    /// Neovim did not finish its attach and setup chain within
    /// [`NvimConfig::start_timeout`]; [`launch`] killed and reaped it before returning this.
    #[error("nvim did not finish starting within {0:?}")]
    StartTimeout(Duration),
    /// A synchronous interactive RPC exceeded the configured timeout budget.
    #[error("nvim RPC '{0}' timed out after {1:?}")]
    Timeout(&'static str, Duration),
    /// A synchronous interactive RPC was not sent, since Neovim waits on the user. Only
    /// [`crate::api`]'s blocking queries return it: from the probe before the call, or when the
    /// input pump finds Neovim waiting ahead of the query's turn.
    #[error("nvim RPC '{0}' not sent: Neovim waits on the user")]
    WaitingOnUser(&'static str),
}

/// The durable, Wolf-owned directories resolved from `state_dir()` that
/// [`NvimConfig::from_env`] folds into the config (grouped so `from_env` stays
/// under clippy's `too_many_arguments`). Every field is `Option`: `None` means
/// `state_dir()` was unresolvable — swap, spell and backup then fall back to
/// ephemeral dirs under the private state root, and the user dirs are skipped entirely.
#[derive(Clone, Debug, Default)]
pub struct DurableDirs {
    /// The per-project swap dir ([`crate::state::swap_dir_for`]).
    pub swap_dir: Option<PathBuf>,
    /// The global spell dir ([`crate::state::spell_dir`]).
    pub spell_dir: Option<PathBuf>,
    /// The global backup dir ([`crate::state::backup_dir`]).
    pub backup_dir: Option<PathBuf>,
    /// The user override dir ([`crate::state::runtime_user_dir`]).
    pub runtime_user_dir: Option<PathBuf>,
    /// The user parser dir ([`crate::state::parsers_user_dir`]).
    pub parsers_user_dir: Option<PathBuf>,
}

/// Configuration for launching the captive Neovim.
#[derive(Clone, Debug)]
pub struct NvimConfig {
    /// Absolute path to the pinned nvim binary (from `WOLF_NVIM_BIN`).
    pub nvim_bin: PathBuf,
    /// Path to the in-repo `runtime/nvim/init.lua`.
    pub init_lua: PathBuf,
    /// `NVIM_APPNAME` value.
    pub appname: String,
    /// Root for the isolated `XDG_*` dirs (a private temp dir).
    pub state_root: PathBuf,
    /// The DURABLE, Wolf-owned, per-project swap directory (`'directory'` inside
    /// nvim, via the `WOLF_SWAP_DIR` env var). Resolved like
    /// [`crate::state::swap_dir_for`] so it is STABLE across respawns of the same
    /// project (letting a fresh nvim recover a dead nvim's swap), distinct from the
    /// ephemeral `state_root` (which still hosts the hermetic XDG isolation).
    pub swap_dir: PathBuf,
    /// The DURABLE, GLOBAL spell directory (`'spellfile'` parent inside nvim,
    /// via the `WOLF_SPELL_DIR` env var). Resolved like
    /// [`crate::state::spell_dir`]; already fallback-applied like
    /// [`swap_dir`](Self::swap_dir), so it is always a concrete path.
    pub spell_dir: PathBuf,
    /// The DURABLE, GLOBAL backup directory (`'backupdir'` inside nvim, via the
    /// `WOLF_BACKUP_DIR` env var). Resolved like [`crate::state::backup_dir`];
    /// already fallback-applied like [`swap_dir`](Self::swap_dir).
    pub backup_dir: PathBuf,
    /// The user override dir ([`crate::state::runtime_user_dir`], exported as
    /// `WOLF_RUNTIME_USER_DIR`). `None` = skip: no creation, no export,
    /// init.lua no-ops.
    pub runtime_user_dir: Option<PathBuf>,
    /// The user parser dir ([`crate::state::parsers_user_dir`], exported as
    /// `WOLF_PARSERS_USER_DIR`). `None` = skip: no creation, no export,
    /// init.lua no-ops.
    pub parsers_user_dir: Option<PathBuf>,
    /// Working directory the captive nvim is launched in (so its `getcwd()`
    /// starts here rather than inheriting the host process's cwd).
    pub cwd: PathBuf,
    /// Initial UI column count.
    pub initial_cols: u16,
    /// Initial UI row count.
    pub initial_rows: u16,
    /// How long [`launch`] lets the attach and setup chain run: `WOLF_START_TIMEOUT_MS`
    /// when it is a positive integer, else [`START_TIMEOUT_DEFAULT`].
    pub start_timeout: Duration,
    // Kept alive so the temp dir is not deleted while nvim runs.
    _state_guard: std::sync::Arc<tempfile::TempDir>,
}

impl NvimConfig {
    /// Builds a config from the environment: reads `WOLF_NVIM_BIN` and creates a
    /// private temp dir to host the isolated `XDG_*` state. `cwd` is the working
    /// directory the captive nvim will be launched in (see [`spawn`]).
    ///
    /// `dirs` carries the DURABLE, Wolf-owned directories (see [`DurableDirs`]).
    /// A `None` swap, spell or backup dir (an unresolvable `state_dir()`) falls back
    /// to an EPHEMERAL `state_root/swap` / `state_root/spell` / `state_root/backup`
    /// under the private temp dir (documented — recovery and `zg` still work within
    /// one session, nothing survives a process exit, and nothing panics). A `None`
    /// user dir stays `None`: [`spawn`] then skips its creation and export, and
    /// init.lua no-ops.
    pub fn from_env(
        init_lua: PathBuf,
        cwd: PathBuf,
        dirs: DurableDirs,
        cols: u16,
        rows: u16,
    ) -> Result<Self, NvimError> {
        let bin = std::env::var("WOLF_NVIM_BIN")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .ok_or(NvimError::BinNotSet)?;

        let temp = tempfile::Builder::new()
            .prefix("wolf-nvim-state-")
            .tempdir()
            .map_err(NvimError::StateDir)?;
        let state_root = temp.path().to_path_buf();
        let swap_dir = dirs.swap_dir.unwrap_or_else(|| state_root.join("swap"));
        let spell_dir = dirs.spell_dir.unwrap_or_else(|| state_root.join("spell"));
        let backup_dir = dirs.backup_dir.unwrap_or_else(|| state_root.join("backup"));
        // An invalid, unset or zero value falls back to the default, as `WOLF_RPC_TIMEOUT_MS` does.
        let start_timeout = std::env::var("WOLF_START_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|&ms| ms > 0)
            .map(Duration::from_millis)
            .unwrap_or(START_TIMEOUT_DEFAULT);

        Ok(Self {
            nvim_bin: PathBuf::from(bin),
            init_lua,
            appname: NVIM_APPNAME.to_string(),
            state_root,
            swap_dir,
            spell_dir,
            backup_dir,
            runtime_user_dir: dirs.runtime_user_dir,
            parsers_user_dir: dirs.parsers_user_dir,
            cwd,
            initial_cols: cols,
            initial_rows: rows,
            start_timeout,
            _state_guard: std::sync::Arc::new(temp),
        })
    }
}

/// A live captive Neovim: the RPC handle plus the child and its supervisor.
///
/// The io-loop join handle is MOVED into the [`supervisor`](NvimProcess::supervisor)
/// task (which reports `Dead` on an unexpected stdout EOF); it is no longer a
/// field here. `shutting_down` is set BEFORE any intentional exit
/// ([`shutdown`](NvimProcess::shutdown) / [`kill_in_place`](NvimProcess::kill_in_place))
/// so the supervisor treats that EOF as intentional and does NOT fire a crash
/// report.
pub struct NvimProcess {
    nvim: Neovim<Compat<ChildStdin>>,
    child: tokio::process::Child,
    /// Set to `true` before an INTENTIONAL exit (clean `qa!` or a force-kill), so
    /// the supervisor distinguishes an intentional teardown from a crash and
    /// stays silent (does not mark `Dead`).
    shutting_down: Arc<AtomicBool>,
    /// The supervisor task: owns the moved io-loop handle, awaits it, and (unless
    /// `shutting_down`) marks the shared liveness `Dead` and fires the wake on an
    /// unexpected death.
    supervisor: JoinHandle<()>,
}

impl NvimProcess {
    /// Returns a clone of the RPC handle for issuing generic calls.
    #[must_use]
    pub fn handle(&self) -> Neovim<Compat<ChildStdin>> {
        self.nvim.clone()
    }

    /// Attaches as an `ext_linegrid` + `ext_multigrid` + `ext_popupmenu` +
    /// `ext_messages` UI at `cols * rows`.
    ///
    /// `ext_multigrid` makes Neovim emit per-window grids (one grid per editor
    /// window, plus the outer grid 1) and the window-layout events
    /// (`win_pos`/`win_viewport`/`win_close`/`grid_destroy`).
    ///
    /// `ext_popupmenu` routes the completion popup off the grid into
    /// `popupmenu_show`/`popupmenu_select`/`popupmenu_hide`. `ext_messages`
    /// routes messages off the grid into `msg_show`/`msg_clear`/
    /// `msg_history_show`; it IMPLICITLY enables `ext_cmdline` (the native command
    /// line, `cmdline_show`/`cmdline_pos`/`cmdline_hide`) and forces `cmdheight=0`
    /// — so the outer grid 1 empties (no grid-painted cmdline strip) and the
    /// front-ends paint the command line / messages natively from
    /// [`Snapshot::cmdline`](crate::render::Snapshot::cmdline) /
    /// [`Snapshot::toast`](crate::render::Snapshot::toast).
    pub async fn ui_attach(&self, cols: u16, rows: u16) -> Result<(), NvimError> {
        let opts = vec![
            (Value::from("ext_linegrid"), Value::from(true)),
            (Value::from("ext_multigrid"), Value::from(true)),
            (Value::from("ext_popupmenu"), Value::from(true)),
            (Value::from("ext_messages"), Value::from(true)),
            (Value::from("rgb"), Value::from(true)),
        ];
        let _ = self
            .nvim
            .call(
                "nvim_ui_attach",
                vec![Value::from(cols), Value::from(rows), Value::Map(opts)],
            )
            .await
            .map_err(|e| NvimError::Attach(e.to_string()))?
            .map_err(|e| NvimError::Attach(format!("{e:?}")))?;
        Ok(())
    }

    /// Requests a UI resize via `nvim_ui_try_resize`. The authoritative grid size
    /// is whatever the resulting `grid_resize` carries.
    pub async fn try_resize(&self, cols: u16, rows: u16) -> Result<(), NvimError> {
        let _ = self
            .nvim
            .call(
                "nvim_ui_try_resize",
                vec![Value::from(cols), Value::from(rows)],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Requests a per-grid resize via `nvim_ui_try_resize_grid(grid, cols, rows)`.
    ///
    /// Used for the multigrid path (resizing a single window grid); the
    /// authoritative size is whatever the resulting `grid_resize` carries.
    pub async fn try_resize_grid(&self, grid: u64, cols: u16, rows: u16) -> Result<(), NvimError> {
        let _ = self
            .nvim
            .call(
                "nvim_ui_try_resize_grid",
                vec![Value::from(grid), Value::from(cols), Value::from(rows)],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Returns the captive nvim's current working directory via `getcwd()`.
    ///
    /// Calls `nvim_call_function("getcwd", [])` with NO arguments, so it honors
    /// the window/tab-local cwd of the current window (`:cd`/`:lcd`/`:tcd`). The
    /// result is extracted via [`Value::as_str`]; if it is missing or empty after
    /// trimming, returns [`NvimError::Rpc`] so the caller can fall back to a
    /// configured directory rather than rooting at an unusable path.
    pub fn current_dir(
        &self,
    ) -> impl std::future::Future<Output = Result<PathBuf, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_call_function",
                    vec![Value::from("getcwd"), Value::Array(vec![])],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            match value.as_str() {
                Some(s) if !s.trim().is_empty() => Ok(PathBuf::from(s)),
                _ => Err(NvimError::Rpc(format!(
                    "getcwd returned no usable path: {value:?}"
                ))),
            }
        }
    }

    /// Returns the captive nvim's global `ignorecase` option via
    /// `nvim_get_option_value("ignorecase", {})`.
    ///
    /// Read ONCE when the sidebar search panel is first shown, to seed the
    /// "case sensitive" toggle's initial state (the toggle is inverted:
    /// `case_sensitive = !ignorecase`). The value is extracted via
    /// [`Value::as_bool`], defaulting to `false` when the result is missing or
    /// not a boolean. Modeled on [`current_dir`](Self::current_dir).
    pub fn ignorecase(
        &self,
    ) -> impl std::future::Future<Output = Result<bool, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_get_option_value",
                    vec![Value::from("ignorecase"), Value::Map(vec![])],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
            Ok(value.as_bool().unwrap_or(false))
        }
    }

    /// Returns the absolute filesystem path of buffer `bufnr` via
    /// `nvim_buf_get_name`, or the EMPTY string for an unnamed (never-saved)
    /// buffer.
    ///
    /// Calls `nvim_buf_get_name([bufnr])` and reads the result via
    /// [`Value::as_str`]; nvim returns `""` for a buffer with no associated file.
    /// The browser-preview command ([`crate::api::WolfCore::open_in_browser`]) uses
    /// this to root the loopback static-site server at the pinned file's location.
    /// An RPC error is propagated as [`NvimError::Rpc`].
    pub fn buffer_path(
        &self,
        bufnr: i64,
    ) -> impl std::future::Future<Output = Result<String, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call("nvim_buf_get_name", vec![Value::from(bufnr)])
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_str().unwrap_or_default().to_string())
        }
    }

    /// Queries the captive nvim for its listed buffers, newest-used first-agnostic.
    ///
    /// Calls `nvim_call_function("getbufinfo", [ {buflisted=1} ])` — the single
    /// argument is an array holding ONE map `{"buflisted": 1}`, so only
    /// `buflisted` buffers are returned (regardless of whether they are loaded,
    /// e.g. a `:badd` buffer appears with `lastused` possibly 0). The result is an
    /// array of maps; each is decoded into a [`BufInfo`] by reading `bufnr` (i64),
    /// `name` (str), `lastused` (i64), and `changed` (i64 → `modified = changed !=
    /// 0`). Malformed entries (missing `bufnr`) are skipped defensively. The caller
    /// MRU-orders + ranks these via [`crate::buffer_picker::rank_buffers`].
    pub fn list_buffers(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<BufInfo>, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let opts = Value::Map(vec![(Value::from("buflisted"), Value::from(1))]);
            let value = nvim
                .call(
                    "nvim_call_function",
                    vec![Value::from("getbufinfo"), Value::Array(vec![opts])],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            let Some(entries) = value.as_array() else {
                return Err(NvimError::Rpc(format!(
                    "getbufinfo did not return an array: {value:?}"
                )));
            };

            let mut buffers = Vec::with_capacity(entries.len());
            for entry in entries {
                let Value::Map(fields) = entry else { continue };
                let mut bufnr: Option<i64> = None;
                let mut name = String::new();
                let mut lastused: i64 = 0;
                let mut changed: i64 = 0;
                for (k, v) in fields {
                    let Some(key) = k.as_str() else { continue };
                    match key {
                        "bufnr" => bufnr = v.as_i64(),
                        "name" => {
                            if let Some(s) = v.as_str() {
                                name = s.to_string();
                            }
                        }
                        "lastused" => {
                            if let Some(n) = v.as_i64() {
                                lastused = n;
                            }
                        }
                        "changed" => {
                            if let Some(n) = v.as_i64() {
                                changed = n;
                            }
                        }
                        _ => {}
                    }
                }
                let Some(bufnr) = bufnr else { continue };
                buffers.push(BufInfo {
                    bufnr,
                    name,
                    lastused,
                    modified: changed != 0,
                });
            }
            Ok(buffers)
        }
    }

    /// Renders the Markdown SOURCE buffer `source_bufnr` to a themed HTML preview
    /// document.
    ///
    /// Blocks on `nvim_buf_get_lines(source_bufnr, 0, -1, false)` to read the whole
    /// buffer, joins the lines with `\n`, and renders via
    /// [`crate::markdown::render_html_with_highlights`] with the fixed
    /// [`crate::markdown::PreviewTheme::Default`]. Fenced/indented code blocks
    /// are treesitter-highlighted through the captive Neovim (see
    /// [`render_source_html`] and [`highlight_code_blocks`]); any block that cannot
    /// be highlighted falls back to plain `<pre><code>`. An RPC error (e.g. an
    /// unloaded/closed buffer) is propagated as [`NvimError::Rpc`]; the caller
    /// ([`crate::api::WolfCore::render_preview`]) maps that to an empty string.
    ///
    /// Returns a `Send + 'static` future (owns a cloned RPC handle) so the
    /// timeout chokepoint ([`crate::api::WolfCore::block_on_rpc`]) can spawn it and
    /// detach on timeout without holding a borrow of `self`.
    ///
    /// HEAD-IS-INVARIANT (relied on by the macOS front-end). Because the theme is
    /// fixed at [`crate::markdown::PreviewTheme::Default`] and the width mode at
    /// [`crate::markdown::WidthMode::Full`], and everything else
    /// [`crate::markdown::render_html`] assembles into `<head>` is a compile-time
    /// constant, the `<style>` block this returns is BYTE-IDENTICAL on every call —
    /// including across a dark/light appearance flip, which is a
    /// `prefers-color-scheme` media query inside that constant CSS rather than a
    /// different render. Only the BODY changes between calls (the inline
    /// `style="color:#…"` highlight spans and the `.wolf-src` markers). The macOS
    /// preview exploits this to swap ONLY the body into the live web view while the
    /// user types, instead of re-loading a document whose head inlines ~965 KiB of
    /// base64 `@font-face` data. It guards the premise by comparing head lengths and
    /// degrading to a full load when they differ, so adding a theme/width parameter
    /// here is safe — but it costs that optimization, so revisit the front-end too.
    pub fn render_preview(
        &self,
        source_bufnr: i64,
    ) -> impl std::future::Future<Output = Result<String, NvimError>> + Send + 'static {
        // The in-app render is full width; `crate::markdown::WidthMode`'s doc says who caps it.
        let nvim = self.nvim.clone();
        async move { render_source_html(&nvim, source_bufnr, crate::markdown::WidthMode::Full).await }
    }

    /// Returns the number of the buffer currently being edited when it is a
    /// Markdown file, else `0`, and pins that buffer for the browser preview.
    ///
    /// Runs one static, mode-agnostic Lua snippet over `nvim_exec_lua` (no string
    /// interpolation), `_G.wolf_pin_browser_preview`, which records the pin and sends the
    /// buffer's `wolf_markdown_dirty` at once, so the loopback server's `tick` route reads the
    /// current tick before the first edit. The browser-preview command
    /// ([`crate::api::WolfCore::open_in_browser`]) uses this to PIN the source
    /// buffer the loopback server re-renders, gating on markdown the same way the
    /// in-app preview does. An RPC error is propagated as [`NvimError::Rpc`].
    pub fn pin_browser_preview(
        &self,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::PinBrowserPreview.call_returning_without_args()),
                        Value::Array(vec![]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Returns window `win`'s cursor as `(line, col, top_line)`, or `None` when
    /// Neovim knows no such window.
    ///
    /// `line` and `top_line` are 1-based and `col` is a 0-based byte column, as
    /// `nvim_win_get_cursor` and `line("w0", win)` report them. One static Lua
    /// snippet runs over `nvim_exec_lua` with `win` as its vararg, never
    /// interpolated. A reply that is not three non-negative integers within `u32`
    /// is `None`. An RPC error is propagated as [`NvimError::Rpc`].
    pub fn window_cursor(
        &self,
        win: i64,
    ) -> impl std::future::Future<Output = Result<Option<(u32, u32, u32)>, NvimError>> + Send + 'static
    {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(
                            "local w = ... \
                             if not vim.api.nvim_win_is_valid(w) then return nil end \
                             local c = vim.api.nvim_win_get_cursor(w) \
                             return { c[1], c[2], vim.fn.line('w0', w) }",
                        ),
                        Value::Array(vec![Value::from(win)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(decode_window_cursor(&value))
        }
    }

    /// Previews the active source buffer in place (the active pane becomes the
    /// preview pane) and returns the preview scratch buffer's number (`0` when the
    /// active buffer is not Markdown).
    ///
    /// Runs the `_G.wolf_open_preview` helper (defined in `runtime/nvim/init.lua`)
    /// over `nvim_exec_lua` — see [`crate::api::WolfCore::open_preview`]. The helper
    /// no-ops (returns `0`) unless `&filetype == "markdown"`, else creates-or-reuses
    /// the per-source scratch buffer, binds it into the current window
    /// (`nvim_win_set_buf(0, previewbuf)`), and returns its bufnr, decoded via
    /// [`Value::as_i64`].
    pub fn open_preview(
        &self,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::OpenPreview.call_returning_without_args()),
                        Value::Array(vec![]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Runs Close Tab's check, the `_G.wolf_close_tab` helper (defined in
    /// `runtime/nvim/init.lua`), over `nvim_exec_lua` — see
    /// [`crate::api::WolfCore::request_close_tab`]. Yields `true` once the helper has
    /// notified `close_tab`, and `false` when it refused with E37 or E162. A
    /// non-boolean result is an [`NvimError::Rpc`].
    pub fn close_tab(
        &self,
    ) -> impl std::future::Future<Output = Result<bool, NvimError>> + Send + 'static {
        self.bool_helper(LuaHelper::CloseTab)
    }

    /// Runs Close Window's and Quit's silent ask, the `_G.wolf_has_unsaved` helper
    /// (defined in `runtime/nvim/init.lua`) — see
    /// [`crate::api::WolfCore::request_unsaved`]. Yields whether the tab holds a modified
    /// buffer, echoing nothing. A non-boolean result is an [`NvimError::Rpc`].
    pub fn has_unsaved(
        &self,
    ) -> impl std::future::Future<Output = Result<bool, NvimError>> + Send + 'static {
        self.bool_helper(LuaHelper::HasUnsaved)
    }

    /// Runs the `_G.wolf_refuse_unsaved` helper (defined in `runtime/nvim/init.lua`) —
    /// see [`crate::api::WolfCore::show_unsaved`]. Yields `true` once it has echoed E37
    /// or E162, and `false` when nothing is unsaved. A non-boolean result is an
    /// [`NvimError::Rpc`].
    pub fn refuse_unsaved(
        &self,
    ) -> impl std::future::Future<Output = Result<bool, NvimError>> + Send + 'static {
        self.bool_helper(LuaHelper::RefuseUnsaved)
    }

    /// Whether Neovim waits on the user, from `nvim_get_mode`: `blocking`, as after `<C-w>` or a
    /// count, or a prompt mode, `r`, `rm` or `r?`, as at `:write`'s overwrite question. Answered
    /// at once even then; an RPC error is propagated as [`NvimError::Rpc`].
    pub fn waits_on_user(
        &self,
    ) -> impl std::future::Future<Output = Result<bool, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call("nvim_get_mode", Vec::new())
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
            Ok(decode_waits_on_user(&value))
        }
    }

    /// Runs `helper` over `nvim_exec_lua` and reads its boolean answer.
    fn bool_helper(
        &self,
        helper: LuaHelper,
    ) -> impl std::future::Future<Output = Result<bool, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(helper.call_returning_without_args()),
                        Value::Array(vec![]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            value
                .as_bool()
                .ok_or_else(|| NvimError::Rpc(format!("{} returned {value}", helper.name())))
        }
    }

    /// Navigates from the active PREVIEW pane back to its source file in place (the
    /// active pane becomes an edit pane) and returns the source buffer's number
    /// (`0` when the active buffer is not a preview).
    ///
    /// Runs the `_G.wolf_edit_source` helper (defined in `runtime/nvim/init.lua`)
    /// over `nvim_exec_lua` — see [`crate::api::WolfCore::edit_source`]. The helper
    /// no-ops (returns `0`) unless the active buffer carries
    /// `b:wolf_preview_source`, else binds its source buffer into the current
    /// window and returns that source bufnr, decoded via [`Value::as_i64`].
    pub fn edit_source(
        &self,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::EditSource.call_returning_without_args()),
                        Value::Array(vec![]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Repoints the preview window `win` at the Markdown file at absolute `path`,
    /// replacing that pane's current preview with a preview of the linked file, and
    /// returns the linked file's SOURCE bufnr.
    ///
    /// Runs the `_G.wolf_preview_file` helper (defined in `runtime/nvim/init.lua`)
    /// over `nvim_exec_lua`, passing `win` and `path` as Lua varargs (never
    /// interpolated). The helper `bufadd`+`bufload`s `path`, gates it through
    /// `vim.filetype.match` (setting `filetype=markdown` when it matches), creates or
    /// reuses that source's preview scratch buffer via `_G.wolf_ensure_preview_buf`,
    /// binds it into `win` (falling back to the current window when `win` is
    /// missing/zero/invalid), and re-emits the previews / current-file snapshots.
    ///
    /// Returns the linked file's source bufnr (`> 0`) on success; `0` when `path` is
    /// empty, unreadable, or not Markdown (decoded via [`Value::as_i64`]). `path` is
    /// ABSOLUTE — the helper does NO relative resolution. RPC failure maps to
    /// [`NvimError::Rpc`]; the caller
    /// ([`crate::api::WolfCore::preview_file`]) maps that to `0`.
    pub fn preview_file(
        &self,
        win: i64,
        path: &str,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        let path = path.to_string();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::PreviewFile.call_returning()),
                        Value::Array(vec![Value::from(win), Value::from(path)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Previews the already-open buffer `bufnr` in window `win` (`0` = current),
    /// replacing that pane's buffer with the source's preview scratch, and returns
    /// the source bufnr.
    ///
    /// Runs the `_G.wolf_preview_buffer` helper (defined in
    /// `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing `win` and `bufnr` as
    /// Lua varargs (never interpolated). The helper validates `bufnr`, gates it
    /// through `vim.filetype.match` (setting `filetype=markdown` when it matches),
    /// creates or reuses that source's preview scratch buffer via
    /// `_G.wolf_ensure_preview_buf`, binds it into `win` (falling back to the
    /// current window when `win` is missing/zero/invalid), and re-emits the
    /// previews / current-file snapshots.
    ///
    /// Returns the source bufnr (`> 0`) on success; `0` when `bufnr` is invalid,
    /// unnamed, or not Markdown (decoded via [`Value::as_i64`]). RPC failure maps
    /// to [`NvimError::Rpc`]; the caller
    /// ([`crate::api::WolfCore::preview_buffer`]) maps that to `0`.
    pub fn preview_buffer(
        &self,
        win: i64,
        bufnr: i64,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::PreviewBuffer.call_returning()),
                        Value::Array(vec![Value::from(win), Value::from(bufnr)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Previews the active pane's Markdown file in ANOTHER pane — binding the
    /// preview scratch into `target_win` when it is usable, else splitting a new
    /// pane to the right — and returns the SOURCE bufnr.
    ///
    /// Runs the `_G.wolf_preview_in_other` helper (defined in
    /// `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing `target_win` as a
    /// Lua vararg (never interpolated) — see
    /// [`crate::api::WolfCore::preview_in_other`]. The helper gates FIRST
    /// (returns `0` unless the active buffer is Markdown, before any split),
    /// binds the scratch into the target or the new split window, and keeps
    /// focus in the source-editing pane. Returns the source bufnr (`> 0`) on
    /// success, decoded via [`Value::as_i64`]; RPC failure maps to
    /// [`NvimError::Rpc`].
    pub fn preview_in_other(
        &self,
        target_win: i64,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::PreviewInOther.call_returning()),
                        Value::Array(vec![Value::from(target_win)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Edits the active preview pane's SOURCE file in ANOTHER pane — binding the
    /// source into `target_win` when it is usable, else splitting (the scratch
    /// keeps the new right window, the source lands in the original) — and
    /// returns the bufnr bound into that pane.
    ///
    /// Runs the `_G.wolf_edit_in_other` helper (defined in
    /// `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing `target_win` as a
    /// Lua vararg (never interpolated) — see
    /// [`crate::api::WolfCore::edit_in_other`]. The helper gates FIRST (returns
    /// `0` unless the active buffer is a preview scratch, before any split) and
    /// FOCUSES the pane now editing the source. Returns
    /// `nvim_win_get_buf` of the bound window (`> 0`) on success, decoded via
    /// [`Value::as_i64`]; RPC failure maps to [`NvimError::Rpc`].
    pub fn edit_in_other(
        &self,
        target_win: i64,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::EditInOther.call_returning()),
                        Value::Array(vec![Value::from(target_win)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Splits the whole tab vertically with `path` in a new window on the left, current, and
    /// returns that window's handle; see [`crate::api::WolfCore::open_split_left`].
    ///
    /// Runs the `_G.wolf_open_split_left` helper (defined in `runtime/nvim/init.lua`) over
    /// `nvim_exec_lua`, passing `path` as a Lua vararg (never interpolated). RPC failure maps
    /// to [`NvimError::Rpc`].
    pub fn open_split_left(
        &self,
        path: &str,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        let path = path.to_string();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::OpenSplitLeft.call_returning()),
                        Value::Array(vec![Value::from(path)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Binds the buffer for absolute `path` into window `win` (loading it if
    /// needed) and restores that pane's saved view, for a per-pane navigation-history
    /// move to an [`Edit`](crate::nav_history::NavTarget::Edit) target.
    ///
    /// Runs the `_G.wolf_history_open` helper (defined in `runtime/nvim/init.lua`)
    /// over `nvim_exec_lua`, passing `win` and `path` as Lua varargs (never
    /// interpolated). The helper is WINDOW-SCOPED (`nvim_win_set_buf` via
    /// `_G.wolf_switch_buffer`), never `:edit` — no disk re-read, no
    /// `current_file`/file-MRU churn. It rebinds the EXISTING buffer for `path`
    /// (matched by name, or by a symlink-resolved name — `path` is canonicalized
    /// core-side while nvim may hold the unresolved name — falling back to
    /// `vim.fn.bufadd`), so navigating back to an unsaved `Untitled N.md` rebinds
    /// that same modified buffer.
    ///
    /// Returns the bound bufnr (`> 0`) on success, `0` for an empty path or an
    /// invalid window. RPC failure maps to [`NvimError::Rpc`]; the caller
    /// ([`crate::api::WolfCore::history_back`] and siblings) maps that to `0`, which
    /// becomes a cursor REVERT.
    pub fn history_open(
        &self,
        win: i64,
        path: &str,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        let path = path.to_string();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::HistoryOpen.call_returning()),
                        Value::Array(vec![Value::from(win), Value::from(path)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Binds buffer `bufnr` into window `win` and restores that pane's saved view,
    /// for a per-pane navigation-history move to an
    /// [`Untitled`](crate::nav_history::NavTarget::Untitled) target.
    ///
    /// Runs the `_G.wolf_history_set_buf` helper (defined in
    /// `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing `win` and `bufnr` as
    /// Lua varargs. Window-scoped like [`history_open`](Self::history_open).
    ///
    /// Returns `bufnr` on success, or `0` when either handle is invalid — most
    /// commonly a buffer `:bwipeout`ed since it was recorded — or when the bind
    /// itself THREW (the cmdwin is open, the window is `'winfixbuf'`, the outgoing
    /// buffer cannot be abandoned); the caller turns either into a cursor REVERT.
    /// RPC failure maps to [`NvimError::Rpc`].
    pub fn history_set_buf(
        &self,
        win: i64,
        bufnr: i64,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::HistorySetBuf.call_returning()),
                        Value::Array(vec![Value::from(win), Value::from(bufnr)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_i64().unwrap_or_default())
        }
    }

    /// Installs the preview tracking + dirty-signal + cursor-signal autocmds inside
    /// the captive nvim.
    ///
    /// Mirrors [`setup_buffer_tracking`](Self::setup_buffer_tracking): looks up this
    /// RPC channel's id via `nvim_get_api_info`, then calls the
    /// `_G.wolf_setup_preview` helper (defined in `runtime/nvim/init.lua`) over
    /// `nvim_exec_lua`, passing the channel id as a Lua vararg. The helper registers
    /// the `WolfPreview` augroup: a `WinEnter`/`BufWinEnter`/`WinNew`/`WinClosed`/
    /// `BufWinLeave` window-scan that `rpcnotify`s `wolf_preview` with
    /// `[preview_win, source_bufnr, source_abs_path, source_full_width]` tuples
    /// (emitting once immediately), plus `TextChanged`/`TextChangedI`/`BufWritePost`
    /// autocmds that `rpcnotify` `wolf_markdown_dirty` with `[source_bufnr, changedtick]`,
    /// plus `CursorMoved`/`CursorMovedI`/`BufEnter`/`BufWinEnter` autocmds that
    /// `rpcnotify` `wolf_markdown_cursor` with the three FLAT scalars
    /// `[source_bufnr, line, char_col]` — a 1-based LINE and a 0-based
    /// CHARACTER column (NOT a byte column), which core UPSERTS into
    /// [`crate::render::Snapshot::markdown_cursors`].
    ///
    /// Both Markdown notifications are gated on the buffer being PREVIEWED: a window on
    /// any tabpage shows its preview scratch, as a sweep of the windows at that event
    /// finds, or it is the browser preview's pinned buffer. Nothing else reads them,
    /// and each costs core a write lock and a wake. When the window scan finds a
    /// preview of a source that the scan before it did not, it sends that source's
    /// dirty tick, and its cursor read from a normal window showing it, before its own
    /// `wolf_preview`, so the preview starts current. `_G.wolf_emit_markdown_dirty` and
    /// `_G.wolf_emit_markdown_cursor` send ungated, for a buffer a preview is about to
    /// show: `_G.wolf_open_preview` sends the cursor before binding a preview scratch
    /// into a window, so a freshly opened preview has an anchor immediately.
    ///
    /// The cursor emit is guarded on the window showing the buffer (the current one by
    /// default; `line('.', win)` and `charcol('.', win)` read that window's cursor), on
    /// that window being a NORMAL window (`win_gettype(win) == ""`, which rejects nvim's
    /// synthetic AUTOCMD window — see below), on `filetype == "markdown"`, and — unlike
    /// the dirty emit, which excludes preview scratches only incidentally via their
    /// empty filetype — on an EXPLICIT `b:wolf_preview_source == nil`, so only
    /// SOURCE buffers ever become keys. The scan reads the cursor from a window other
    /// than the current one because it runs inside `nvim_win_set_buf`, with the
    /// scratch's window current.
    ///
    /// The two buffer-entry events are load-bearing for FRESHNESS: a switch to a
    /// previewed buffer that keeps the window's cursor coordinates fires `BufEnter` and
    /// no `CursorMoved`, which would leave the preview on the old buffer's position.
    ///
    /// The `win_gettype()` guard exists because a `bufload` of a previewed, unloaded
    /// source — `_G.wolf_preview_file` uses `vim.fn.bufload()` to load a linked
    /// SOURCE file in the background — fires both entry events inside nvim's AUTOCMD
    /// window, where the buffer IS current but the cursor is a fabricated line 1
    /// belonging to no user window. Without the guard a background-loaded source would
    /// report a bogus `(1, 0)` instead of the `line == 0` "cursor unknown" sentinel the
    /// front-end relies on to leave a freshly bound preview's scroll position alone.
    pub async fn setup_preview(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupPreview.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Creates a new nvim TABPAGE (optionally rooted at `cwd` via `:tcd`) and
    /// returns its stable HANDLE.
    ///
    /// Calls the `_G.wolf_create_tabpage` helper (defined in
    /// `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing `cwd` as a Lua
    /// vararg (never interpolated). The helper runs `tabnew`, `:tcd` when `cwd`
    /// is non-empty, and returns `nvim_get_current_tabpage()`. The handle is
    /// decoded via [`crate::redraw::ext_handle`] (a plain integer, or defensively
    /// a msgpack-`Ext`-wrapped integer).
    pub fn create_tabpage(
        &self,
        cwd: &str,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        let cwd = cwd.to_string();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::CreateTabpage.call_returning()),
                        Value::Array(vec![Value::from(cwd)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            crate::redraw::ext_handle(&value).ok_or_else(|| {
                NvimError::Rpc(format!("wolf_create_tabpage returned no handle: {value:?}"))
            })
        }
    }

    /// Realizes a saved pane-split tree (`spec_json`) in the current tabpage's
    /// single starting window and returns the resulting window handles in DFS/leaf
    /// order.
    ///
    /// Calls the `_G.wolf_rebuild_layout` helper (defined in
    /// `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing `spec_json` as a Lua
    /// vararg (never interpolated) that the helper `vim.json.decode`s. The helper
    /// creates the splits with `:split`/`:vsplit`, `:edit`s each non-empty leaf
    /// path, applies an edit leaf's `cursor` and `top_line` with the line clamped
    /// to the buffer, and returns the window handles in DFS order. Each handle is decoded
    /// via [`crate::redraw::ext_handle`].
    pub fn rebuild_layout(
        &self,
        spec_json: &str,
    ) -> impl std::future::Future<Output = Result<Vec<i64>, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        let spec_json = spec_json.to_string();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![
                        Value::from(LuaHelper::RebuildLayout.call_returning()),
                        Value::Array(vec![Value::from(spec_json)]),
                    ],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            let entries = value.as_array().ok_or_else(|| {
                NvimError::Rpc(format!("wolf_rebuild_layout returned non-array: {value:?}"))
            })?;
            entries
                .iter()
                .map(|v| {
                    crate::redraw::ext_handle(v).ok_or_else(|| {
                        NvimError::Rpc(format!("wolf_rebuild_layout handle undecodable: {v:?}"))
                    })
                })
                .collect()
        }
    }

    /// Returns the current tabpage's stable HANDLE via `nvim_get_current_tabpage`.
    ///
    /// The authoritative bind-time value; decoded via
    /// [`crate::redraw::ext_handle`].
    pub fn current_tabpage(
        &self,
    ) -> impl std::future::Future<Output = Result<i64, NvimError>> + Send + 'static {
        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call("nvim_get_current_tabpage", vec![])
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            crate::redraw::ext_handle(&value).ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_current_tabpage returned no handle: {value:?}"
                ))
            })
        }
    }

    /// Makes tabpage `handle` current via `nvim_set_current_tabpage`.
    pub async fn set_current_tabpage(&self, handle: i64) -> Result<(), NvimError> {
        let _ = self
            .nvim
            .call("nvim_set_current_tabpage", vec![Value::from(handle)])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Closes tabpage `handle` via the `_G.wolf_close_tabpage` helper.
    ///
    /// The helper resolves the STABLE handle to its tabpage NUMBER and runs
    /// `<n>tabclose` inside a `pcall` (a last-tabpage `E784` is swallowed).
    pub async fn close_tabpage(&self, handle: i64) -> Result<(), NvimError> {
        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::CloseTabpage.call()),
                    Value::Array(vec![Value::from(handle)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the tabpage tracking + nav/creation lockout inside the captive
    /// nvim.
    ///
    /// Mirrors [`setup_dir_tracking`](Self::setup_dir_tracking): looks up this RPC
    /// channel's id via `nvim_get_api_info`, then calls the `_G.wolf_setup_tabs`
    /// helper (defined in `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing
    /// the channel id as a Lua vararg. The helper registers `TabEnter` /
    /// `TabNewEntered` autocmds that `rpcnotify` `wolf_tabpage` with
    /// `nvim_get_current_tabpage()` (emitting once immediately), a second
    /// `DirChanged`/`TabNewEntered`/`TabClosed` autocmd that `rpcnotify`s
    /// `wolf_tab_cwds` with every tabpage's `[handle, getcwd(-1, n)]` (also
    /// emitting once immediately), locks out the nvim-internal tabpage
    /// navigation/creation chords + typed `:tab*` Ex-commands, and defines the
    /// `wolf_create_tabpage` / `wolf_close_tabpage` helpers.
    pub async fn setup_tabs(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupTabs.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the Tier-1 open-file mirror autocmds inside the captive nvim.
    ///
    /// Mirrors [`setup_tabs`](Self::setup_tabs): looks up this RPC channel's id via
    /// `nvim_get_api_info`, then calls the `_G.wolf_setup_open_files` helper
    /// (defined in `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing the
    /// channel id as a Lua vararg. The helper registers the `WolfOpenFiles` augroup
    /// (`BufEnter`/`BufWinEnter`/`BufWritePost`/`BufFilePost`/`BufDelete`/`WinEnter`/
    /// `TabEnter`/`TabNewEntered`/`TabClosed`) that `rpcnotify`s `wolf_open_files`
    /// with a per-tabpage `[tp_handle, active_path, files[]]` list (emitting once
    /// immediately). Core mirrors this Rust-side so the open-file set survives nvim
    /// death, and the front-end reopens it on restart.
    pub async fn setup_open_files(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupOpenFiles.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the filesystem-change autocmds inside the captive nvim.
    ///
    /// Mirrors [`setup_open_files`](Self::setup_open_files): looks up this RPC
    /// channel's id via `nvim_get_api_info`, then calls the
    /// `_G.wolf_setup_fs_events` helper (defined in `runtime/nvim/init.lua`) over
    /// `nvim_exec_lua`, passing the channel id as a Lua vararg. The helper
    /// registers the `WolfFsEvents` augroup (`BufWritePost`/`BufFilePost`/
    /// `BufDelete`, file buffers only) that `rpcnotify`s `wolf_fs_changed` with
    /// `[event_name, abs_path]`, which the redraw handler routes into the
    /// [`crate::files::SearchRegistry`] rescan of every live file-search session.
    pub async fn setup_fs_events(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupFsEvents.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the per-pane view-tracking autocmds inside the captive nvim.
    ///
    /// Unlike the other `setup_*` helpers, this passes NO channel id: the
    /// `_G.wolf_setup_view_tracking` helper (defined in `runtime/nvim/init.lua`)
    /// emits no `rpcnotify` — it only maintains an in-nvim `(winid, bufnr) ->
    /// winsaveview()` cache (via `BufLeave`/`WinLeave`/`WinClosed` autocmds) and
    /// defines the `_G.wolf_switch_buffer` helper that reads it. So this calls
    /// `_G.wolf_setup_view_tracking` over `nvim_exec_lua` with no arguments.
    pub async fn setup_view_tracking(&self) -> Result<(), NvimError> {
        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupViewTracking.call_without_args()),
                    Value::Array(vec![]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the terminal placeholder tracking inside the captive nvim.
    ///
    /// Calls `_G.wolf_setup_terminals` (defined in `runtime/nvim/init.lua`) with this
    /// channel's id. Its `BufWipeout` autocmd `rpcnotify`s `wolf_terminal_wiped` with the id
    /// of a wiped placeholder buffer, which hangs that session up; a quitting Neovim sends
    /// none.
    pub async fn setup_terminals(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupTerminals.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Yanks the current visual-mode selection and returns its text.
    ///
    /// Runs ONE mode-guarded static Lua snippet via `nvim_exec_lua` (no string
    /// interpolation, so no injection hazard). The snippet returns `nil` unless
    /// the current mode is one of visual (`v`), visual-line (`V`), or
    /// visual-block (`<C-v>` = `"\22"`); otherwise it performs a synchronous
    /// yank (`nvim_feedkeys('y', 'nx', false)` — `x` drains typeahead so the
    /// yank completes before the call returns) and returns the unnamed register
    /// (`getreg('"')`), matching vim's visual-`y` semantics.
    ///
    /// The mode guard prevents a `y` operator-pending hang if this is invoked
    /// outside visual mode. `as_str` → `Some`, `Nil`/absent → `None`.
    pub fn yank_visual_selection(
        &self,
    ) -> impl std::future::Future<Output = Result<Option<String>, NvimError>> + Send + 'static {
        const YANK_LUA: &str = "\
            local mode = vim.api.nvim_get_mode().mode\n\
            if mode ~= 'v' and mode ~= 'V' and mode ~= '\\22' then\n\
                return vim.NIL\n\
            end\n\
            vim.api.nvim_feedkeys('y', 'nx', false)\n\
            return vim.fn.getreg('\"')";

        let nvim = self.nvim.clone();
        async move {
            let value = nvim
                .call(
                    "nvim_exec_lua",
                    vec![Value::from(YANK_LUA), Value::Array(vec![])],
                )
                .await
                .map_err(|e| NvimError::Rpc(e.to_string()))?
                .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

            Ok(value.as_str().map(ToString::to_string))
        }
    }

    /// Installs the current-file tracking autocmd inside the captive nvim.
    ///
    /// Looks up this RPC channel's id via `nvim_get_api_info` (which returns
    /// `[channel_id, metadata]`), then calls the `_G.wolf_setup_current_file_tracking`
    /// helper (defined in `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing
    /// the channel id as a Lua vararg (`...`) rather than interpolating it into
    /// the code string, so there is no injection/formatting hazard. The helper
    /// registers a `BufEnter`/`BufWinEnter`/`BufFilePost`/`FileType` autocmd that
    /// `rpcnotify`s `wolf_current_file` with four args — the active buffer's
    /// absolute path (`expand('%:p')`), its filetype (`vim.bo.filetype`, which
    /// drives [`crate::render::Snapshot::is_markdown_active`]), whether it is a
    /// preview scratch, and its full-width flag — and emits once immediately. An emit
    /// whose four arguments equal the last ones sent sends nothing, so one `:edit`,
    /// which fires several of those events, sends one notification.
    /// `FileType` is in the event set so the filetype tracks the active buffer
    /// even when detection lands after the buffer switch. A preview
    /// scratch buffer (carrying `b:wolf_preview_source`) is SKIPPED: it emits an
    /// EMPTY path and EMPTY filetype, so core never sees the `Preview: <name>`
    /// scratch name as a real current file and never reports markdown-active for
    /// the (non-markdown) preview pane.
    pub async fn setup_current_file_tracking(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupCurrentFileTracking.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the per-window buffer tracking autocmds inside the captive nvim.
    ///
    /// Mirrors [`setup_current_file_tracking`](Self::setup_current_file_tracking):
    /// looks up this RPC channel's id via `nvim_get_api_info`, then calls the
    /// `_G.wolf_setup_buffer_tracking` helper (defined in `runtime/nvim/init.lua`)
    /// over `nvim_exec_lua`, passing the channel id as a Lua vararg. The helper
    /// registers `BufEnter`/`BufWinEnter`/`BufFilePost`/`WinEnter`/`WinNew`/
    /// `WinClosed` autocmds that `rpcnotify` `wolf_buffers` with a list of
    /// `[win, nvim_buf_get_name(buf)]` pairs for ALL windows, and emits once
    /// immediately.
    pub async fn setup_buffer_tracking(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupBufferTracking.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the per-window full-width tracking autocmds inside the captive nvim.
    ///
    /// Mirrors [`setup_buffer_tracking`](Self::setup_buffer_tracking): looks up this
    /// RPC channel's id via `nvim_get_api_info`, then calls the
    /// `_G.wolf_setup_full_width` helper (defined in `runtime/nvim/init.lua`) over
    /// `nvim_exec_lua`, passing the channel id as a Lua vararg. The helper registers
    /// `BufEnter`/`BufWinEnter`/`WinEnter`/`WinNew`/`WinClosed` autocmds that
    /// `rpcnotify` `wolf_full_width` with a list of
    /// `[win, vim.b[buf].wolf_full_width == true]` pairs for ALL windows, and emits
    /// once immediately.
    pub async fn setup_full_width(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupFullWidth.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the split-panes layout overrides inside the captive nvim.
    ///
    /// Mirrors [`setup_current_file_tracking`](Self::setup_current_file_tracking):
    /// looks up this RPC channel's id via `nvim_get_api_info`, then calls the
    /// `_G.wolf_setup_layout` helper (defined in `runtime/nvim/init.lua`) over
    /// `nvim_exec_lua`, passing the channel id as a Lua vararg. The helper rebinds
    /// the window split/close/focus chords and the `:split`/`:vsplit`/`:close`
    /// Ex-commands to `rpcnotify` `wolf_layout` payloads, and registers a
    /// `WinEnter` autocmd that `rpcnotify`s `wolf_active_win` (emitting once
    /// immediately).
    pub async fn setup_layout(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupLayout.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the directory-tracking autocmd inside the captive nvim.
    ///
    /// Mirrors [`setup_current_file_tracking`](Self::setup_current_file_tracking):
    /// looks up this RPC channel's id via `nvim_get_api_info`, then calls the
    /// `_G.wolf_setup_dir_tracking` helper (defined in `runtime/nvim/init.lua`)
    /// over `nvim_exec_lua`, passing the channel id as a Lua vararg. The helper
    /// registers a `DirChanged` autocmd (covering `:cd`/`:lcd`/`:tcd`) that
    /// `rpcnotify`s `wolf_cwd` with `getcwd()`, and emits once immediately so the
    /// startup cwd is reflected without a directory change.
    pub async fn setup_dir_tracking(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupDirTracking.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Installs the theme-tracking autocmd inside the captive nvim.
    ///
    /// Mirrors [`setup_dir_tracking`](Self::setup_dir_tracking): looks up this
    /// RPC channel's id via `nvim_get_api_info`, then calls the
    /// `_G.wolf_setup_theme_tracking` helper (defined in
    /// `runtime/nvim/init.lua`) over `nvim_exec_lua`, passing the channel id as
    /// a Lua vararg. The helper registers a `ColorScheme` autocmd (covering
    /// `:colorscheme` and `:set background=...`) that `rpcnotify`s `wolf_theme`
    /// with the effective `WolfCursor` / `WolfTitlebar` colors, and emits once
    /// immediately so the startup colorscheme is reflected without a change.
    pub async fn setup_theme_tracking(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupThemeTracking.call()),
                    Value::Array(vec![Value::from(chan)]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Registers the Wolf command faces inside the captive nvim.
    ///
    /// Mirrors [`setup_theme_tracking`](Self::setup_theme_tracking): looks up this
    /// RPC channel's id via `nvim_get_api_info`, then calls the
    /// `_G.wolf_setup_commands` helper (defined in `runtime/nvim/init.lua`) over
    /// `nvim_exec_lua`, passing the channel id AND the command list as Lua varargs
    /// (never interpolated into the code string). The command list is built from
    /// [`COMMAND_SPECS`] as an array of `[id, ex_command]` string pairs — the
    /// single source of truth for both faces. The helper seeds `package.loaded['wolf']`
    /// and, per pair, registers a `require('wolf').<id>()` Lua function and a
    /// `:<ex_command>` user command, each `rpcnotify`ing `wolf_command '<id>'`.
    pub async fn setup_commands(&self) -> Result<(), NvimError> {
        let info = self
            .nvim
            .call("nvim_get_api_info", vec![])
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

        let chan = info
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                NvimError::Rpc(format!(
                    "nvim_get_api_info returned no channel id: {info:?}"
                ))
            })?;

        let commands = Value::Array(
            COMMAND_SPECS
                .iter()
                .map(|spec| Value::Array(vec![Value::from(spec.id), Value::from(spec.ex_command)]))
                .collect(),
        );

        let _ = self
            .nvim
            .call(
                "nvim_exec_lua",
                vec![
                    Value::from(LuaHelper::SetupCommands.call()),
                    Value::Array(vec![Value::from(chan), commands]),
                ],
            )
            .await
            .map_err(|e| NvimError::Rpc(e.to_string()))?
            .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
        Ok(())
    }

    /// Shuts down: asks nvim to quit, awaits the io loop (bounded), then ensures the child is
    /// reaped.
    ///
    /// Neovim quits with `qa!`, which discards every unsaved buffer and deletes its swap file.
    /// Only a force-kill, as [`kill_in_place`](Self::kill_in_place) does, leaves the swap files
    /// that recover unsaved edits.
    ///
    /// A front-end may hold a snapshot read guard across this call; that is safe because a
    /// snapshot writer waits for a reader asleep on the runtime's timer (see
    /// [`crate::render::SharedSnapshot::write_async`]), so it never pins a worker thread.
    pub async fn shutdown(mut self) -> Result<(), NvimError> {
        // Flag the exit as intentional FIRST, so the supervisor treats the coming
        // stdout EOF as a clean teardown and does NOT report a crash.
        self.shutting_down.store(true, Ordering::SeqCst);

        // Ask nvim to quit. nvim exits rather than replying, so bound the call and
        // ignore the result (a timeout/error just means it is already exiting).
        let _ = tokio::time::timeout(
            QUIT_GRACE,
            self.nvim.call("nvim_command", vec![Value::from("qa!")]),
        )
        .await;

        // Give the child a bounded chance to exit, then force-kill it, so a wedged nvim that
        // never processed `qa!` cannot hang shutdown.
        match tokio::time::timeout(SHUTDOWN_TIMEOUT, self.child.wait()).await {
            Ok(_status) => {}
            Err(_elapsed) => {
                let _ = self.child.start_kill();
                let _ = tokio::time::timeout(SHUTDOWN_TIMEOUT, self.child.wait()).await;
            }
        }
        // The supervisor owns the io-loop handle; abort it (it is either already
        // resolved or will never resolve now that the child is gone).
        self.supervisor.abort();
        Ok(())
    }

    /// Force-kills the captive nvim in place, for the stall restart and for a failed
    /// [`launch`], leaving `self` reaped but no longer usable.
    ///
    /// Sets `shutting_down` FIRST (so the old supervisor stays silent and does not
    /// fire a stale `Dead` after the restart), force-kills the child, reaps it with
    /// a bounded `child.wait()`, then waits (bounded) for the supervisor before
    /// aborting it. Works for a crashed OR wedged nvim (no `qa!` round-trip that a
    /// wedged nvim would never answer).
    ///
    /// The supervisor resolves when the old io loop ends, and that loop's end drops
    /// its handler loop, so once this returns no notification of the killed process
    /// can land on the shared state the restart is about to reset. The wait is
    /// skipped when the supervisor has already finished: a failed respawn leaves the
    /// same process here, and polling a completed `JoinHandle` again panics.
    pub async fn kill_in_place(&mut self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        let _ = self.child.start_kill();
        let _ = tokio::time::timeout(SHUTDOWN_TIMEOUT, self.child.wait()).await;
        if !self.supervisor.is_finished() {
            let _ = tokio::time::timeout(SHUTDOWN_TIMEOUT, &mut self.supervisor).await;
        }
        self.supervisor.abort();
    }

    /// Attaches at `cfg`'s initial size and runs every setup step, in order: what
    /// [`launch`] bounds.
    async fn set_up(&self, cfg: &NvimConfig) -> Result<(), NvimError> {
        self.ui_attach(cfg.initial_cols, cfg.initial_rows).await?;
        self.setup_current_file_tracking().await?;
        self.setup_buffer_tracking().await?;
        self.setup_full_width().await?;
        self.setup_layout().await?;
        self.setup_dir_tracking().await?;
        self.setup_theme_tracking().await?;
        self.setup_commands().await?;
        self.setup_tabs().await?;
        self.setup_open_files().await?;
        self.setup_fs_events().await?;
        self.setup_view_tracking().await?;
        self.setup_preview().await?;
        self.setup_terminals().await
    }
}

/// Runs `init.lua` helper `helper` with `args` and returns its integer result, over a bare
/// handle so the terminal registry's tasks can call the pump's current Neovim.
async fn exec_lua_int(nvim: Nvim, helper: LuaHelper, args: Vec<Value>) -> Result<i64, NvimError> {
    let value = nvim
        .call(
            "nvim_exec_lua",
            vec![Value::from(helper.call_returning()), Value::Array(args)],
        )
        .await
        .map_err(|e| NvimError::Rpc(e.to_string()))?
        .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
    Ok(crate::redraw::ext_handle(&value).unwrap_or(0))
}

/// Shows terminal session `id` in window `win` (`0` for the current window), splitting it
/// first when `split` is `"h"` or `"v"`, through `wolf_terminal_bind`. Returns the window
/// the placeholder went into, `0` on failure; the binding is in the snapshot on return.
pub(crate) async fn terminal_bind(
    nvim: Nvim,
    id: u64,
    win: i64,
    split: &'static str,
) -> Result<i64, NvimError> {
    exec_lua_int(
        nvim,
        LuaHelper::TerminalBind,
        vec![Value::from(id), Value::from(win), Value::from(split)],
    )
    .await
}

/// Closes every window showing terminal session `id`, emptying a tabpage's last window
/// instead, through `wolf_terminal_exited`. Returns how many windows it closed or emptied.
pub(crate) async fn terminal_exited(nvim: Nvim, id: u64) -> Result<i64, NvimError> {
    exec_lua_int(nvim, LuaHelper::TerminalExited, vec![Value::from(id)]).await
}

/// Closes window `win` unless it is its tabpage's last, through `wolf_terminal_close`.
pub(crate) async fn terminal_close(nvim: Nvim, win: i64) -> Result<(), NvimError> {
    exec_lua_int(nvim, LuaHelper::TerminalClose, vec![Value::from(win)]).await?;
    Ok(())
}

/// The tabpage of window `win` (`0` for the current window).
pub(crate) async fn win_tabpage(nvim: Nvim, win: i64) -> Result<i64, NvimError> {
    let value = nvim
        .call("nvim_win_get_tabpage", vec![Value::from(win)])
        .await
        .map_err(|e| NvimError::Rpc(e.to_string()))?
        .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;
    crate::redraw::ext_handle(&value).ok_or_else(|| {
        NvimError::Rpc(format!(
            "nvim_win_get_tabpage returned no handle: {value:?}"
        ))
    })
}

/// Renders the Markdown SOURCE buffer `source_bufnr` to a themed HTML preview
/// document over the RPC handle `nvim`.
///
/// Blocks on `nvim_buf_get_lines(source_bufnr, 0, -1, false)` to read the whole
/// buffer, joins the lines with `\n`, enumerates its code blocks
/// ([`crate::markdown::code_blocks`]), asks the captive Neovim to
/// treesitter-highlight them ([`highlight_code_blocks`]), and renders via
/// [`crate::markdown::render_html_with_highlights`] with the fixed
/// [`crate::markdown::PreviewTheme::Default`] and the given `width_mode`
/// (in-app callers pass [`crate::markdown::WidthMode::Full`] and let the front-end
/// cap the content inside the page; the browser preview passes
/// [`crate::markdown::WidthMode::Capped`]).
/// The highlight pass degrades gracefully and PER FENCE: any block Neovim cannot
/// highlight (no language on the fence, or no parser AND `highlights` query for it
/// on the runtimepath) renders as plain `<pre><code>`. This is NOT a per-platform
/// switch — `wolf_highlight_code_blocks` sits at MODULE level in
/// `runtime/nvim/init.lua`, deliberately outside the vendored-tree gate, so it runs
/// wherever the captive Neovim runs. Which fences highlight is decided by the
/// RUNTIMEPATH, and the runtimepath is decided by that gate: it resolves a vendored
/// queries tree and a vendored parsers tree from a sibling directory first and an
/// environment variable second, and both the macOS `.app` (Bazel-staged siblings)
/// and the Linux devShell (`WOLF_NVIM_TREESITTER_DIR` / `WOLF_PARSERS_DIR` from
/// `flake.nix`) satisfy it, so a `go` fence highlights on both. The seven parsers
/// the pinned Neovim ships with `highlights` queries (`c`, `lua`, `markdown`,
/// `markdown_inline`, `query`, `vim`, `vimdoc`) are the FALLBACK set — what a host
/// that satisfies neither route is left with. An RPC error (e.g. an unloaded/closed
/// buffer) reading the buffer is propagated as [`NvimError::Rpc`].
///
/// Extracted from [`NvimProcess::render_preview`] so the loopback browser-preview
/// server ([`crate::browser_preview`]) can re-render off a bare RPC handle
/// ([`NvimProcess::handle`]) without borrowing the whole [`NvimProcess`].
pub(crate) async fn render_source_html(
    nvim: &Neovim<Compat<ChildStdin>>,
    source_bufnr: i64,
    width_mode: crate::markdown::WidthMode,
) -> Result<String, NvimError> {
    let value = nvim
        .call(
            "nvim_buf_get_lines",
            vec![
                Value::from(source_bufnr),
                Value::from(0),
                Value::from(-1),
                Value::from(false),
            ],
        )
        .await
        .map_err(|e| NvimError::Rpc(e.to_string()))?
        .map_err(|e| NvimError::Rpc(format!("{e:?}")))?;

    let Some(lines) = value.as_array() else {
        return Err(NvimError::Rpc(format!(
            "nvim_buf_get_lines did not return an array: {value:?}"
        )));
    };
    let source = lines
        .iter()
        .map(|l| l.as_str().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");

    // Any failure (RPC error, or no parser and `highlights` query for that language) degrades
    // that block to `None`, the plain render; the gate is per language, not per platform.
    let blocks = crate::markdown::code_blocks(&source);
    let highlights = if blocks.is_empty() {
        Vec::new()
    } else {
        highlight_code_blocks(nvim, &blocks).await
    };

    Ok(crate::markdown::render_html_with_highlights(
        &source,
        crate::markdown::PreviewTheme::Default,
        width_mode,
        &highlights,
    ))
}

/// Asks the captive Neovim to treesitter-highlight a BATCH of code blocks in one
/// RPC round-trip, returning per-block highlight data aligned to `blocks` by index.
///
/// Calls the module-level Lua helper `wolf_highlight_code_blocks(blocks)` (see
/// `runtime/nvim/init.lua`) with an array of `[text, lang]` pairs. The reply is an
/// array whose i-th entry is either `false`/nil (not highlightable — the fence
/// carries no language, or that language has no parser AND `highlights` query on
/// the runtimepath) or an array of 7-element span tuples
/// `[row, start_col, end_col, fg, bold, italic, underline]`.
///
/// The helper is defined at MODULE level, outside `init.lua`'s vendored-tree gate,
/// so this call is live on every platform and the `false` decision is taken per
/// LANGUAGE. On Linux/cargo the seven parsers the pinned Neovim ships (`c`, `lua`,
/// `markdown`, `markdown_inline`, `query`, `vim`, `vimdoc`) highlight; anything
/// else, `go` included, comes back `false`.
///
/// This is TOTAL graceful fallback: any RPC error, a non-array reply, or a
/// length mismatch yields `vec![None; blocks.len()]` (every block plain), and any
/// individual malformed entry decodes to `None`. It never panics and never
/// unwraps on the decode path.
async fn highlight_code_blocks(
    nvim: &Neovim<Compat<ChildStdin>>,
    blocks: &[crate::markdown::CodeBlockInfo],
) -> Vec<Option<crate::markdown::BlockHighlight>> {
    let fallback = || vec![None; blocks.len()];

    let lua_blocks: Vec<Value> = blocks
        .iter()
        .map(|b| {
            Value::Array(vec![
                Value::from(b.text.clone()),
                Value::from(b.lang.as_deref().unwrap_or("")),
            ])
        })
        .collect();

    let reply = nvim
        .call(
            "nvim_exec_lua",
            vec![
                Value::from(LuaHelper::HighlightCodeBlocks.call_returning()),
                Value::Array(vec![Value::Array(lua_blocks)]),
            ],
        )
        .await;

    let Ok(Ok(value)) = reply else {
        return fallback();
    };
    let Some(results) = value.as_array() else {
        return fallback();
    };
    if results.len() != blocks.len() {
        return fallback();
    }

    results.iter().map(decode_block_highlight).collect()
}

/// Decodes one per-block reply entry from `wolf_highlight_code_blocks` into an
/// `Option<BlockHighlight>`.
///
/// `Boolean(false)`/`Nil` → `None` (not highlightable). An array of 7-element span
/// tuples decodes each into a [`crate::markdown::HighlightSpan`]; a `fg` of `< 0`
/// means "no foreground" (`color: None`). Anything else (wrong shape) → `None`.
fn decode_block_highlight(entry: &Value) -> Option<crate::markdown::BlockHighlight> {
    let spans_val = entry.as_array()?;
    let mut spans = Vec::with_capacity(spans_val.len());
    for span in spans_val {
        let fields = span.as_array()?;
        if fields.len() < 7 {
            return None;
        }
        let row = fields.first().and_then(Value::as_i64)? as u32;
        let start_col = fields.get(1).and_then(Value::as_i64)? as u32;
        let end_col = fields.get(2).and_then(Value::as_i64)? as u32;
        let fg = fields.get(3).and_then(Value::as_i64)?;
        let bold = value_is_true(fields.get(4));
        let italic = value_is_true(fields.get(5));
        let underline = value_is_true(fields.get(6));
        let color = if fg < 0 { None } else { Some(fg as u32) };
        spans.push(crate::markdown::HighlightSpan {
            row,
            start_col,
            end_col,
            style: crate::markdown::HighlightStyle {
                color,
                bold,
                italic,
                underline,
            },
        });
    }
    Some(crate::markdown::BlockHighlight { spans })
}

/// Decodes [`NvimProcess::window_cursor`]'s reply, `{ line, col, top_line }`, or
/// `None` for `nil` or any other shape.
fn decode_window_cursor(value: &Value) -> Option<(u32, u32, u32)> {
    let field = |i: usize| -> Option<u32> {
        let n = value.as_array()?.get(i)?.as_u64()?;
        u32::try_from(n).ok()
    };
    match value.as_array()?.len() {
        3 => Some((field(0)?, field(1)?, field(2)?)),
        _ => None,
    }
}

/// Reads whether Neovim waits on the user from `nvim_get_mode`'s `{ mode, blocking }`; a missing
/// field reads as not waiting. [`NvimProcess::waits_on_user`] and the input pump's probe both
/// read their answer through it, so a query and a held key agree on when Neovim waits.
pub(crate) fn decode_waits_on_user(value: &Value) -> bool {
    let field = |key: &str| {
        value
            .as_map()?
            .iter()
            .find(|(k, _)| k.as_str() == Some(key))
            .map(|(_, v)| v)
    };
    let blocking = field("blocking").and_then(Value::as_bool).unwrap_or(false);
    let prompt = field("mode")
        .and_then(Value::as_str)
        .is_some_and(|mode| mode.starts_with('r'));
    blocking || prompt
}

/// Interprets an optional msgpack [`Value`] as a boolean flag, tolerating either a
/// real `Boolean` or an integer (`0` = false, non-zero = true). Missing/other → false.
fn value_is_true(value: Option<&Value>) -> bool {
    match value {
        Some(v) => v
            .as_bool()
            .unwrap_or_else(|| v.as_i64().is_some_and(|n| n != 0)),
        None => false,
    }
}

/// Spawns Neovim with [`spawn`], then runs its attach and setup chain within
/// [`NvimConfig::start_timeout`]. Returns the ready process.
///
/// When a step fails or the time runs out, the process is killed and reaped with
/// [`NvimProcess::kill_in_place`] before the error returns, [`NvimError::StartTimeout`]
/// for the time limit. So it neither keeps running nor lets its supervisor mark a
/// later Neovim of the same liveness `Dead`.
///
/// The spawn sits outside the limit: nvim-rs's `new_child_cmd` only spawns the
/// child and starts its io loop, never waiting on Neovim, and keeping it outside
/// leaves the timeout path holding a process to kill.
pub async fn launch(
    cfg: &NvimConfig,
    handler: RedrawHandler,
    liveness: Arc<AtomicU8>,
    wake: WakeFn,
) -> Result<NvimProcess, NvimError> {
    let mut proc = spawn(cfg, handler, liveness, wake).await?;
    let ready = tokio::time::timeout(cfg.start_timeout, proc.set_up(cfg)).await;
    let failed = match ready {
        Ok(Ok(())) => return Ok(proc),
        Ok(Err(e)) => e,
        Err(_elapsed) => NvimError::StartTimeout(cfg.start_timeout),
    };
    proc.kill_in_place().await;
    Err(failed)
}

/// Spawns the captive Neovim with the given redraw handler.
///
/// Launches `--embed --clean -u <init.lua> -i NONE` (no `-n` — see the NOTE in
/// the body: `-n` would disable the swap files crash recovery rests on), pinning
/// `NVIM_APPNAME`
/// and the `XDG_*` dirs under `cfg.state_root`, exporting `WOLF_SWAP_DIR`
/// (`cfg.swap_dir`, the durable per-project swap dir init.lua points `'directory'`
/// at), `WOLF_SPELL_DIR` (`cfg.spell_dir`, the durable spell dir init.lua points
/// `'spellfile'` into), `WOLF_BACKUP_DIR` (`cfg.backup_dir`, the durable dir
/// init.lua points `'backupdir'` at), and — when `Some` — `WOLF_RUNTIME_USER_DIR`
/// (`cfg.runtime_user_dir`, the user override dir init.lua sources last) and
/// `WOLF_PARSERS_USER_DIR` (`cfg.parsers_user_dir`, the durable `:TSInstall`
/// target). Sets the child's working directory to `cfg.cwd` (so its `getcwd()`
/// starts there rather than inheriting the host process's cwd).
///
/// The io-loop handle is MOVED into a supervisor task that awaits it and — unless
/// the exit was intentional (`shutting_down`) — marks `liveness` `Dead`, fires
/// `wake` and ends the handler's waits with `1`, so a crashed nvim signals the front-end
/// instead of freezing silently.
/// stderr is captured and drained to the log (rather than `/dev/null`). The child
/// has `kill_on_drop` set, so dropping the process kills it. Returns the live
/// process; the caller then `ui_attach`es, as [`launch`] does.
pub async fn spawn(
    cfg: &NvimConfig,
    handler: RedrawHandler,
    liveness: Arc<AtomicU8>,
    wake: WakeFn,
) -> Result<NvimProcess, NvimError> {
    let config_home = cfg.state_root.join("config");
    let data_home = cfg.state_root.join("data");
    let state_home = cfg.state_root.join("state");
    let cache_home = cfg.state_root.join("cache");
    for d in [&config_home, &data_home, &state_home, &cache_home] {
        std::fs::create_dir_all(d).map_err(NvimError::StateDir)?;
    }
    // Fatal on failure: a missing `'directory'` makes nvim silently fall back to its default
    // swap location, degrading crash recovery with no visible error.
    ensure_private_dir(&cfg.swap_dir).map_err(NvimError::StateDir)?;
    // Fatal too: nvim never creates the parent of an explicitly set 'spellfile', so a missing
    // one makes `zg` fail with E484 and silently drop the word.
    ensure_private_dir(&cfg.spell_dir).map_err(NvimError::StateDir)?;
    // Fatal too: nvim makes a missing 'backupdir' on the first save, but one it cannot make fails
    // every save with E303.
    ensure_private_dir(&cfg.backup_dir).map_err(NvimError::StateDir)?;
    // Fatal too: init.lua gates all of nvim-treesitter on an fs_stat of this `:TSInstall` dir,
    // so it must exist before launch.
    if let Some(d) = &cfg.parsers_user_dir {
        create_private_dir(d).map_err(NvimError::StateDir)?;
    }

    // No `-n`: it zeroes `'updatecount'` and disables the swap files crash recovery relies on.
    // See notes/crates-wolf-core-src-decisions.md#how-core-embeds-neovim
    let mut cmd = Command::new(&cfg.nvim_bin);
    cmd.arg("--embed")
        .arg("--clean")
        .arg("-u")
        .arg(&cfg.init_lua)
        .arg("-i")
        .arg("NONE")
        .env("NVIM_APPNAME", &cfg.appname)
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_DATA_HOME", &data_home)
        .env("XDG_STATE_HOME", &state_home)
        .env("XDG_CACHE_HOME", &cache_home)
        .env("WOLF_SWAP_DIR", &cfg.swap_dir)
        .env("WOLF_SPELL_DIR", &cfg.spell_dir)
        .env("WOLF_BACKUP_DIR", &cfg.backup_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(d) = &cfg.runtime_user_dir {
        cmd.env("WOLF_RUNTIME_USER_DIR", d);
    }
    if let Some(d) = &cfg.parsers_user_dir {
        cmd.env("WOLF_PARSERS_USER_DIR", d);
    }
    cmd.current_dir(&cfg.cwd);
    // Neovim dies with its dropped `Child`, as when a `WolfCore` is dropped without a shutdown.
    cmd.kill_on_drop(true);

    let waits = handler.waits();
    let (nvim, io_handle, mut child) = new_child_cmd(&mut cmd, handler)
        .await
        .map_err(NvimError::Spawn)?;

    // Drain nvim's stderr to the log to EOF, so a full pipe buffer never deadlocks
    // the child and any startup/runtime diagnostics are visible.
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                tracing::warn!(target: "nvim_stderr", "{line}");
            }
        });
    }

    // The supervisor resolves on stdout EOF, clean or crash, and marks `Dead` unless
    // `shutting_down` is set.
    let shutting_down = Arc::new(AtomicBool::new(false));
    let sup_shutting = shutting_down.clone();
    let supervisor = tokio::spawn(async move {
        let result = io_handle.await;
        if sup_shutting.load(Ordering::SeqCst) {
            // Intentional teardown: the shutdown/kill path owns the outcome.
            return;
        }
        match result {
            Ok(Ok(())) => {
                tracing::warn!(target: "nvim_supervisor", "captive nvim exited unexpectedly");
            }
            Ok(Err(e)) => {
                tracing::warn!(target: "nvim_supervisor", "captive nvim io loop error: {e}");
            }
            Err(e) => {
                tracing::warn!(target: "nvim_supervisor", "captive nvim supervisor join error: {e}");
            }
        }
        // After `Dead`, so a `wait_on` racing the crash sees it. The crashed nvim's buffers are
        // gone, and the user may never restart it.
        crate::liveness::mark_dead(&liveness, &wake);
        waits.end_all();
    });

    Ok(NvimProcess {
        nvim,
        child,
        shutting_down,
        supervisor,
    })
}
