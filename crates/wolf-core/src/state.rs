//! The platform state directory and the directories Wolf keeps under it.
//!
//! [`state_dir`] resolves the per-platform application-state directory (macOS
//! `~/Library/Application Support/Wolf`, Linux `~/.local/state/wolf`), which holds
//! `wolf.sqlite` ([`crate::db`]). The other resolvers name the per-project swap
//! directories, the global spell and backup directories and the user override and
//! parser directories under it, and [`seed_runtime_user_dir`] seeds the override
//! directory once. [`migrate_legacy_swap_dir`] moves a project's swap directory from its
//! legacy name.

use std::fs::{DirBuilder, Permissions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

/// The mode of every directory Wolf creates under [`state_dir`]: its owner's alone.
pub(crate) const PRIVATE_DIR_MODE: u32 = 0o700;

/// Creates `dir` and any missing parents with [`PRIVATE_DIR_MODE`]. A directory that already
/// exists keeps its mode.
pub(crate) fn create_private_dir(dir: &Path) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(PRIVATE_DIR_MODE)
        .create(dir)
}

/// Creates `path` like [`create_private_dir`], then narrows it to [`PRIVATE_DIR_MODE`] when it
/// grants its group or others anything.
///
/// A failed narrowing is logged, not returned, so a directory Wolf cannot chmod never stops
/// Neovim from starting. Only a failure to create the directory or to read its mode is an error.
pub(crate) fn ensure_private_dir(path: &Path) -> io::Result<()> {
    create_private_dir(path)?;
    let mode = std::fs::metadata(path)?.permissions().mode();
    if mode & 0o077 != 0 {
        if let Err(e) = std::fs::set_permissions(path, Permissions::from_mode(PRIVATE_DIR_MODE)) {
            tracing::warn!("wolf-core: could not make {} private: {e}", path.display());
        }
    }
    Ok(())
}

/// Makes [`state_dir`] and its swap root private, creating them when absent, as
/// [`crate::api::WolfCore::start`] does before it opens any store.
///
/// The directories Wolf creates per project and per spawn are made private where they are
/// created. A failure is logged and never stops a start.
pub(crate) fn keep_state_private() {
    let Some(state) = state_dir() else {
        return;
    };
    keep_private(&state);
    keep_private(&state.join("swap"));
}

/// [`ensure_private_dir`], with its error logged.
fn keep_private(dir: &Path) {
    if let Err(e) = ensure_private_dir(dir) {
        tracing::warn!(
            "wolf-core: could not create private state dir {}: {e}",
            dir.display()
        );
    }
}

/// Resolves the per-platform application-state directory that holds
/// `wolf.sqlite`.
///
/// The `WOLF_STATE_DIR` environment variable overrides everything (a
/// test/determinism hook); otherwise it is macOS
/// `~/Library/Application Support/Wolf` (via [`dirs::data_dir`]) or Linux
/// `~/.local/state/wolf` (via [`dirs::state_dir`], falling back to
/// [`dirs::data_dir`]). Returns `None` only when the platform dir cannot be
/// resolved (no override and no home directory).
#[must_use]
pub fn state_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("WOLF_STATE_DIR") {
        return Some(PathBuf::from(dir));
    }
    #[cfg(target_os = "macos")]
    {
        dirs::data_dir().map(|d| d.join("Wolf"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        dirs::state_dir()
            .or_else(dirs::data_dir)
            .map(|d| d.join("wolf"))
    }
}

/// Resolves the durable, Wolf-owned, per-project swap directory for `cwd`.
///
/// Returns `state_dir()/swap/<stable-hex-hash-of-cwd>` — a STABLE, DETERMINISTIC
/// path derived from the (assumed already-canonical) project `cwd`, so the SAME
/// project reuses the SAME swap dir across respawns AND across separate Wolf
/// processes (letting a fresh nvim find a dead nvim's swap), while DISTINCT
/// projects get distinct dirs. [`swap_dir_name`] names it.
///
/// `None` only when [`state_dir`] cannot be resolved (no `WOLF_STATE_DIR`
/// override and no home directory); [`crate::api::WolfCore::start`] then falls
/// back to an ephemeral swap dir under the nvim state root (documented, no panic).
#[must_use]
pub fn swap_dir_for(cwd: &Path) -> Option<PathBuf> {
    state_dir().map(|d| d.join("swap").join(swap_dir_name(cwd)))
}

/// FNV-1a 64's offset basis, from its published definition.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
/// FNV-1a 64's prime, from its published definition.
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Names `cwd`'s swap directory: FNV-1a 64 over the bytes of `cwd` as given, as 16 lowercase
/// hex digits.
///
/// FNV-1a is fixed by its published definition, so every toolchain gives a project the same
/// name, where `DefaultHasher`'s algorithm is unspecified. A collision between two projects only
/// shares a directory: `'directory'` ends in `//`, so each swap file is named by its file's full
/// path.
#[must_use]
pub fn swap_dir_name(cwd: &Path) -> String {
    let mut hash = FNV_OFFSET_BASIS;
    for &byte in cwd.as_os_str().as_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

/// The legacy name of `cwd`'s swap directory, which existing installs carry: what
/// `DefaultHasher::new()` fed by `Path`'s `Hash` impl computes on rustc 1.85.0 and 1.99.1,
/// SipHash-1-3 with zero keys over that impl's byte stream.
///
/// Reimplemented rather than called, so a toolchain that changes either one still finds those
/// directories. [`migrate_legacy_swap_dir`] reads it.
#[must_use]
pub fn legacy_swap_dir_name(cwd: &Path) -> String {
    // Path::hash's stream: each component's bytes, then a word mixing their lengths.
    let mut stream = Vec::new();
    let mut chunk_bits = 0_u64;
    for component in cwd.components() {
        if component == Component::RootDir {
            continue;
        }
        let bytes = component.as_os_str().as_bytes();
        chunk_bits = chunk_bits.wrapping_add(bytes.len() as u64).rotate_right(2);
        stream.extend_from_slice(bytes);
    }
    stream.extend_from_slice(&chunk_bits.to_le_bytes());
    format!("{:016x}", siphash13_zero_keys(&stream))
}

/// SipHash-1-3 with both keys zero, which is what `DefaultHasher::new()` computes.
fn siphash13_zero_keys(bytes: &[u8]) -> u64 {
    let mut v = [
        0x736f_6d65_7073_6575_u64,
        0x646f_7261_6e64_6f6d,
        0x6c79_6765_6e65_7261,
        0x7465_6462_7974_6573,
    ];
    let mut block = 0_u64;
    for (i, &byte) in bytes.iter().enumerate() {
        block |= u64::from(byte) << (8 * (i % 8));
        if i % 8 == 7 {
            sip_compress(&mut v, block);
            block = 0;
        }
    }
    // The final block's top byte is the message length mod 256.
    sip_compress(&mut v, block | ((bytes.len() as u64) << 56));
    v[2] ^= 0xff;
    for _ in 0..3 {
        sip_round(&mut v);
    }
    v[0] ^ v[1] ^ v[2] ^ v[3]
}

/// Absorbs one little-endian 8-byte block `m` with a single SipRound.
fn sip_compress(v: &mut [u64; 4], m: u64) {
    v[3] ^= m;
    sip_round(v);
    v[0] ^= m;
}

/// One SipRound over the state words `v0..v3`.
fn sip_round(v: &mut [u64; 4]) {
    v[0] = v[0].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(13);
    v[1] ^= v[0];
    v[0] = v[0].rotate_left(32);
    v[2] = v[2].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(16);
    v[3] ^= v[2];
    v[0] = v[0].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(21);
    v[3] ^= v[0];
    v[2] = v[2].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(17);
    v[1] ^= v[2];
    v[2] = v[2].rotate_left(32);
}

/// Moves `cwd`'s swap directory under `state_dir()/swap` from its [`legacy_swap_dir_name`] to
/// its [`swap_dir_name`], so the swap files an install already holds stay recoverable.
///
/// Does nothing without a legacy directory or a resolvable [`state_dir`]. A target that already
/// exists, or a rename that fails, is logged as a warning and leaves both directories in place:
/// nothing is deleted. Call it before anything creates [`swap_dir_for`]'s directory, as
/// [`crate::api::WolfCore::start`] does.
pub fn migrate_legacy_swap_dir(cwd: &Path) {
    let Some(swap_root) = state_dir().map(|d| d.join("swap")) else {
        return;
    };
    let legacy = swap_root.join(legacy_swap_dir_name(cwd));
    if !legacy.is_dir() {
        return;
    }
    let target = swap_root.join(swap_dir_name(cwd));
    // rename(2) replaces an empty directory, so an existing target is refused before it.
    if target.exists() {
        tracing::warn!(
            "wolf-core: kept legacy swap dir {}, since {} already exists",
            legacy.display(),
            target.display()
        );
        return;
    }
    if let Err(e) = std::fs::rename(&legacy, &target) {
        tracing::warn!(
            "wolf-core: could not move legacy swap dir {} to {}: {e}",
            legacy.display(),
            target.display()
        );
    }
}

/// Resolves the durable, GLOBAL spell directory: `state_dir()/spell`.
///
/// Deliberately NOT per-project (unlike [`swap_dir_for`]): a word the user
/// teaches Wolf via `zg` belongs to the language, not to the open folder, so
/// every project shares one dictionary. init.lua points `'spellfile'` at
/// `<dir>/en.utf-8.add` via the `WOLF_SPELL_DIR` env var.
///
/// `None` only when [`state_dir`] cannot be resolved (no `WOLF_STATE_DIR`
/// override and no home directory); [`crate::nvim::NvimConfig::from_env`] then
/// falls back to an ephemeral `state_root/spell` (documented — `zg` still
/// works, the words just die with the process).
#[must_use]
pub fn spell_dir() -> Option<PathBuf> {
    state_dir().map(|d| d.join("spell"))
}

/// Resolves the durable, GLOBAL backup directory: `state_dir()/backup`.
///
/// init.lua points `'backupdir'` here through the `WOLF_BACKUP_DIR` env var, so a save
/// copies the file here before overwriting it in place, and a write that fails partway
/// leaves the copy behind. Global, unlike [`swap_dir_for`]: the trailing `//` names
/// each copy by its file's full path.
///
/// `None` only when [`state_dir`] cannot be resolved; [`crate::nvim::NvimConfig::from_env`]
/// then falls back to an ephemeral `state_root/backup`.
#[must_use]
pub fn backup_dir() -> Option<PathBuf> {
    state_dir().map(|d| d.join("backup"))
}

/// Resolves the user override directory: `state_dir()/runtime_user`.
///
/// Seeded once by [`seed_runtime_user_dir`]; init.lua sources
/// `<dir>/init_user.lua` LAST (via the `WOLF_RUNTIME_USER_DIR` env var), so a
/// setting in it overrides one init.lua makes as it loads. It does not override
/// the mappings and commands the `wolf_setup_*` steps install once core has
/// attached, or the options init.lua's autocommands set per buffer. `None` only
/// when [`state_dir`] cannot be resolved; the feature is then skipped entirely.
#[must_use]
pub fn runtime_user_dir() -> Option<PathBuf> {
    state_dir().map(|d| d.join("runtime_user"))
}

/// Resolves the durable user parser directory: `state_dir()/parsers_user`.
///
/// The `:TSInstall` target (`install_dir`) of the vendored nvim-treesitter,
/// handed to init.lua via the `WOLF_PARSERS_USER_DIR` env var; user-installed
/// parsers there shadow the bundled ones. `None` only when [`state_dir`]
/// cannot be resolved; the feature is then skipped entirely.
#[must_use]
pub fn parsers_user_dir() -> Option<PathBuf> {
    state_dir().map(|d| d.join("parsers_user"))
}

/// The file name init.lua sources from the runtime_user dir, and the name
/// [`seed_runtime_user_dir`] seeds.
pub const INIT_USER_FILE_NAME: &str = "init_user.lua";

/// The comment-only template [`seed_runtime_user_dir`] writes: sourcing it can
/// break nothing, and it tells the user what the file is for.
const INIT_USER_TEMPLATE: &str = "\
-- This file is yours. Wolf seeds it once and never overwrites it after the
-- directory has anything in it.
--
-- Wolf runs this file as the last step of its init.lua.
-- A setting here overrides one that init.lua makes as it loads.
-- Two kinds of Wolf setting come later and win: the keys and commands Wolf
-- sets up once Neovim has started, such as <C-w>v, and the options its
-- autocommands set per buffer, such as 'spell'.
--
-- Errors in this file are reported as warnings (see :messages); they never
-- stop Wolf from starting.
";

/// Seeds `dir` with the `init_user.lua` template — ONCE.
///
/// This is the sole exception to "Wolf never writes into the user's state-dir
/// subtrees", and it fires only while the directory is provably untouched:
///
/// - `dir` missing: create it and its parents with mode `0700`, write the
///   template, `Ok(true)`.
/// - `dir` exists with ZERO entries: write the template, `Ok(true)`.
/// - `dir` non-empty: touch NOTHING — even when `init_user.lua` itself is
///   absent (the user may have deleted the template on purpose; a non-empty
///   dir is theirs) — `Ok(false)`.
pub fn seed_runtime_user_dir(dir: &Path) -> std::io::Result<bool> {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Ok(false);
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            create_private_dir(dir)?;
        }
        Err(e) => return Err(e),
    }
    std::fs::write(dir.join(INIT_USER_FILE_NAME), INIT_USER_TEMPLATE)?;
    Ok(true)
}
