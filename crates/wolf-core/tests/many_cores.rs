//! Integration test of what many cores leave behind: [`CORES`] cores, each edited, saved,
//! searched by content and by file name, and given a shell in a terminal, all live at once, then
//! shut down in a mixed order. The process's thread, descriptor and child-process counts, as the
//! operating system reports them, must return to a baseline read before the cores started.
//!
//! Drives a real, hermetic Neovim per core (via `WOLF_NVIM_BIN`, resolved by
//! `common::require_nvim_bin`) and the real pinned `rg` (via `WOLF_RG_BIN`, resolved by
//! `common::rg_bin_or_skip`). A missing `rg` fails the test rather than skipping it.
//!
//! ## Why this lives in its own binary
//!
//! The test counts every thread, descriptor and child process of the process. libtest runs a
//! binary's tests on parallel threads of one process, so a neighbour's core would add its own to
//! every count.
//!
//! ## Premises about the components
//!
//! - Children. Linux lists a process's children only by their own `/proc/<pid>/stat`, whose
//!   parent pid is the field after the state, which follows the last `)`; the scan lists an
//!   unreaped child, state `Z`, and a child spawned by a thread that has since exited.
//!   `/proc/self/task/*/children` does not exist on the Linux worker. macOS
//!   `proc_listchildpids` returns the number of pids it wrote, not bytes, and lists a child that
//!   has exited until it is reaped. So both platforms count a zombie, and a core that never reaps
//!   a child fails the children check.
//! - Threads. Linux lists them in `/proc/self/task`; macOS through `proc_pidinfo`'s
//!   `PROC_PIDLISTTHREADS` and `PROC_PIDTHREADINFO`, which `common::thread_names` reads.
//! - Descriptors. Linux lists them in `/proc/self/fd`, whose listing holds its own descriptor in
//!   every reading. macOS `proc_pidinfo(PROC_PIDLISTFDS)` returns the bytes written, one
//!   `proc_fdinfo` per descriptor, and counts no descriptor of its own.
//! - Each count above was measured following one thread, pipe or child up and down on each
//!   worker, through the same calls.
//! - Some resources live for the rest of the process once the first core creates them, such as
//!   tokio's process-wide signal pipe and the cached canonical home. So the baseline is read after
//!   a warm-up core has been started, driven the same way and shut down, and once the counts have
//!   stayed still for [`QUIET`].
//! - Some threads end only after `WolfCore::shutdown` returns, and nothing joins them:
//!   `wolf-fs-watch` and `notify`'s backend thread, which end on the file-search registry's drop;
//!   each session's writer, which ends when the session drops its sender; and `rg`'s stderr
//!   drain, which ends at EOF. So the final reading polls for up to [`SETTLE_TIMEOUT`].
//! - The tokio runtime joins its workers and blocking-pool threads when it is dropped at the end
//!   of `shutdown`. This rests on tokio's source, and the threads check measures it.
//! - The check is at most the baseline, never equal to it: a thread present at the baseline may
//!   end later, as an unnamed macOS thread can during a failing run's wait. A leak of one item
//!   per core adds [`CORES`] to a count, and each baseline thread that ends meanwhile takes one
//!   off; the baseline holds far fewer threads than [`CORES`], so a zero slack still catches it.

mod common;

use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use common::{
    active_window, ch, interactive_sh, key, open_session, poll_until, run_line, type_str,
    wait_for_text, wake_channel, FlushWaiter, POLL_INTERVAL,
};
use wolf_core::{FileSearch, InputEvent, Key, SearchOptions, TerminalTarget, WolfCore};

/// How many cores are live at once, besides the warm-up core.
const CORES: usize = 16;

/// The step of the shutdown order, `(i * SHUTDOWN_STRIDE) % CORES`, coprime with [`CORES`] so the
/// order visits every core once, in neither the start order nor its reverse.
const SHUTDOWN_STRIDE: usize = 7;

/// The word each core types into its startup buffer, saves, and then searches for.
const EDIT_TEXT: &str = "manycoresedit";

/// The name the startup buffer takes in its cwd, which a save writes to.
const STARTUP_FILE: &str = "Untitled.md";

/// The line each core's shell runs. Its output holds [`SHELL_MARKER`]; its echo does not.
const SHELL_LINE: &str = "printf 'many-%s\\n' cores";

/// What [`SHELL_LINE`] prints.
const SHELL_MARKER: &str = "many-cores";

/// How long the baseline may take to go quiet, and the final counts to return to it.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(20);

/// How long the counts must stay unchanged before they are taken as the baseline.
const QUIET: Duration = Duration::from_secs(1);

/// Room in the macOS descriptor buffer, far above the descriptors of [`CORES`] cores. A reading
/// that fills it may have missed some, which the reader asserts against.
#[cfg(target_os = "macos")]
const DESCRIPTORS_MAX: usize = 16384;

/// Room in the macOS child buffer, far above the children of [`CORES`] cores. A reading that
/// fills it may have missed some, which the reader asserts against.
#[cfg(target_os = "macos")]
const CHILDREN_MAX: usize = 1024;

/// One live core and what it keeps open: its file search, whose watch stays live until the core
/// shuts down, and that search's wake receiver.
struct Tab {
    n: usize,
    core: WolfCore,
    waiter: FlushWaiter,
    files: FileSearch,
    files_waiter: FlushWaiter,
}

/// Starts core `n` in a fresh cwd and drives it: an edit, a save, a content search, a file
/// search, and a shell in a terminal, which is left running.
fn start_and_drive(n: usize) -> Tab {
    let cwd = common::fresh_cwd();
    let (core, waiter) = common::start_core_at(cwd.clone());

    poll_until(
        &waiter,
        &format!("core {n}'s startup buffer to be named {STARTUP_FILE}"),
        || core.read_snapshot().current_file.clone(),
        |file| file_name_is(file.as_deref(), STARTUP_FILE),
    );

    core.send_input(ch('i'));
    type_str(&core, EDIT_TEXT);
    core.send_input(key(Key::Esc));
    core.send_input(InputEvent::Save);
    let saved = cwd.join(STARTUP_FILE);
    poll_until(
        &waiter,
        &format!(
            "core {n}'s save to write {EDIT_TEXT:?} to {}",
            saved.display()
        ),
        || std::fs::read_to_string(&saved).unwrap_or_default(),
        |text| text.contains(EDIT_TEXT),
    );

    let (search_wake, search_waiter) = wake_channel();
    let search = core.start_search(
        SearchOptions {
            query: EDIT_TEXT.to_owned(),
            use_regex: false,
            case_sensitive: true,
            all_files: false,
        },
        search_wake,
    );
    let (matches, error) = poll_until(
        &search_waiter,
        &format!("core {n}'s content search to complete"),
        || {
            let view = search.read();
            view.complete.then(|| {
                let files: Vec<String> = view.matches.iter().map(|m| m.rel_path.clone()).collect();
                (files, view.error.clone())
            })
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the search was complete");
    drop(search);
    assert!(
        error.is_none() && matches.iter().any(|file| file == STARTUP_FILE),
        "core {n}'s content search for {EDIT_TEXT:?} must find the saved {STARTUP_FILE} with no \
         error, so that its rg ran and exited. An error means rg failed to run; no match means \
         the save or the search root is not the core's cwd. Matches in {matches:?}, error \
         {error:?}"
    );

    let (files_wake, files_waiter) = wake_channel();
    let files = core.start_file_search(files_wake);
    let displays = poll_until(
        &files_waiter,
        &format!("core {n}'s file search to complete"),
        || {
            let view = files.read();
            view.complete.then(|| {
                view.entries
                    .iter()
                    .map(|entry| entry.display.clone())
                    .collect::<Vec<_>>()
            })
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the file search was complete");
    assert!(
        displays.iter().any(|display| display == STARTUP_FILE),
        "core {n}'s file search must list the saved {STARTUP_FILE}; without it the search did not \
         walk the core's cwd, so its watch may be on another root. Listed: {displays:?}"
    );

    let win = active_window(&core, &waiter);
    let id = open_session(&core, TerminalTarget::Window(win), interactive_sh());
    run_line(&core, id, SHELL_LINE);
    wait_for_text(&core, &waiter, id, SHELL_MARKER);

    Tab {
        n,
        core,
        waiter,
        files,
        files_waiter,
    }
}

/// Whether `path`'s last component is `name`.
fn file_name_is(path: Option<&Path>, name: &str) -> bool {
    path.and_then(Path::file_name)
        .is_some_and(|file| file == name)
}

/// What one reading of the process found, one label per item.
#[derive(Clone, Debug)]
struct Reading {
    threads: Vec<String>,
    descriptors: Vec<String>,
    children: Vec<String>,
}

impl Reading {
    /// Reads the three lists from the operating system.
    fn take() -> Self {
        Self {
            threads: common::thread_names(),
            descriptors: descriptor_labels(),
            children: child_labels(),
        }
    }

    /// The thread, descriptor and child labels, in [`KINDS`]'s order.
    fn lists(&self) -> [&[String]; 3] {
        [&self.threads, &self.descriptors, &self.children]
    }

    /// The thread, descriptor and child counts, in [`KINDS`]'s order.
    fn counts(&self) -> [usize; 3] {
        self.lists().map(<[String]>::len)
    }
}

/// A label for each open descriptor of this process: the file it names, from `/proc/self/fd`.
#[cfg(target_os = "linux")]
fn descriptor_labels() -> Vec<String> {
    std::fs::read_dir("/proc/self/fd")
        .expect("failed to list /proc/self/fd")
        .filter_map(|entry| {
            let entry = entry.ok()?;
            // A descriptor that closed since the listing is skipped.
            let target = std::fs::read_link(entry.path()).ok()?;
            Some(format!(
                "{} {}",
                entry.file_name().to_string_lossy(),
                target.display()
            ))
        })
        .collect()
}

/// A label for each open descriptor of this process, through `proc_pidinfo(PROC_PIDLISTFDS)`:
/// the file `F_GETPATH` names, or the descriptor's kind when it names none.
#[cfg(target_os = "macos")]
fn descriptor_labels() -> Vec<String> {
    use std::ffi::{c_int, CStr};

    let pid = std::process::id()
        .try_into()
        .expect("the process id fits a c_int");
    // SAFETY: `proc_fdinfo` is plain data, for which all zero bytes are valid.
    let mut fds: Vec<libc::proc_fdinfo> = vec![unsafe { std::mem::zeroed() }; DESCRIPTORS_MAX];
    let capacity = c_int::try_from(std::mem::size_of_val(fds.as_slice()))
        .expect("the descriptor buffer's size fits a c_int");
    // SAFETY: `fds` is valid for `capacity` bytes, which the call writes at most.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            capacity,
        )
    };
    let written = usize::try_from(written).unwrap_or(0);
    assert!(
        written > 0,
        "proc_pidinfo(PROC_PIDLISTFDS) listed no descriptor of this process: {}",
        std::io::Error::last_os_error()
    );
    let count = written / std::mem::size_of::<libc::proc_fdinfo>();
    assert!(
        count < DESCRIPTORS_MAX,
        "proc_pidinfo(PROC_PIDLISTFDS) filled all {DESCRIPTORS_MAX} slots, so the reading may \
         have missed descriptors and no count from it means anything"
    );
    fds.truncate(count);

    let path_max = usize::try_from(libc::PATH_MAX).expect("PATH_MAX is positive");
    fds.iter()
        .map(|info| {
            let mut buf = vec![0u8; path_max];
            // SAFETY: `buf` holds `PATH_MAX` bytes, the room `F_GETPATH` requires.
            let rc = unsafe { libc::fcntl(info.proc_fd, libc::F_GETPATH, buf.as_mut_ptr()) };
            let path = CStr::from_bytes_until_nul(&buf)
                .ok()
                .map(|path| path.to_string_lossy().into_owned())
                .filter(|path| rc != -1 && !path.is_empty());
            let what = path.unwrap_or_else(|| fd_kind(info.proc_fdtype).to_owned());
            format!("{} {what}", info.proc_fd)
        })
        .collect()
}

/// The name of a `proc_fdinfo`'s `proc_fdtype`.
#[cfg(target_os = "macos")]
fn fd_kind(kind: u32) -> &'static str {
    let Ok(kind) = i32::try_from(kind) else {
        return "other";
    };
    match kind {
        libc::PROX_FDTYPE_ATALK => "atalk",
        libc::PROX_FDTYPE_VNODE => "vnode",
        libc::PROX_FDTYPE_SOCKET => "socket",
        libc::PROX_FDTYPE_PSHM => "pshm",
        libc::PROX_FDTYPE_PSEM => "psem",
        libc::PROX_FDTYPE_KQUEUE => "kqueue",
        libc::PROX_FDTYPE_PIPE => "pipe",
        libc::PROX_FDTYPE_FSEVENTS => "fsevents",
        _ => "other",
    }
}

/// A label, `<pid> <comm> <state>`, for each child of this process, zombies included, from a scan
/// of every `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
fn child_labels() -> Vec<String> {
    let me = std::process::id().to_string();
    std::fs::read_dir("/proc")
        .expect("failed to list /proc")
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            if !name.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            // A process that ended since the listing is skipped.
            let stat = std::fs::read_to_string(Path::new("/proc").join(&name).join("stat")).ok()?;
            let open = stat.find('(')?;
            let close = stat.rfind(')')?;
            let mut fields = stat[close + 1..].split_whitespace();
            let state = fields.next()?;
            let parent = fields.next()?;
            (parent == me).then(|| format!("{name} {} {state}", &stat[open + 1..close]))
        })
        .collect()
}

/// A label, `<pid> <name>`, for each child of this process, zombies included, through
/// `proc_listchildpids`. `proc_name` names no zombie, so a zombie's label reads `<no name>`.
#[cfg(target_os = "macos")]
fn child_labels() -> Vec<String> {
    use std::ffi::c_int;

    let pid = std::process::id()
        .try_into()
        .expect("the process id fits a pid_t");
    let mut pids: Vec<libc::pid_t> = vec![0; CHILDREN_MAX];
    let capacity = c_int::try_from(std::mem::size_of_val(pids.as_slice()))
        .expect("the child buffer's size fits a c_int");
    // SAFETY: `pids` is valid for `capacity` bytes, which the call writes at most.
    let listed = unsafe { libc::proc_listchildpids(pid, pids.as_mut_ptr().cast(), capacity) };
    let count = usize::try_from(listed).unwrap_or_else(|_| {
        panic!(
            "proc_listchildpids failed: {}",
            std::io::Error::last_os_error()
        )
    });
    assert!(
        count < CHILDREN_MAX,
        "proc_listchildpids filled all {CHILDREN_MAX} slots, so the reading may have missed \
         children and no count from it means anything"
    );
    pids.truncate(count);

    pids.iter()
        .map(|&child| {
            let mut name = [0u8; 256];
            let room = u32::try_from(name.len()).expect("the name buffer's size fits a u32");
            // SAFETY: `name` is valid for `room` bytes, which the call writes at most.
            let len = unsafe { libc::proc_name(child, name.as_mut_ptr().cast(), room) };
            let len = usize::try_from(len).unwrap_or(0).min(name.len());
            if len == 0 {
                return format!("{child} <no name>");
            }
            format!("{child} {}", String::from_utf8_lossy(&name[..len]))
        })
        .collect()
}

/// The names of the three counts, in the order [`Reading::lists`] gives them.
const KINDS: [&str; 3] = ["threads", "descriptors", "children"];

/// Reads every [`POLL_INTERVAL`] until the counts have stayed unchanged for [`QUIET`], and returns
/// that reading. Panics with the readings after [`SETTLE_TIMEOUT`].
fn quiet_reading() -> Reading {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    let mut last = Reading::take();
    let mut since = Instant::now();
    loop {
        std::thread::sleep(POLL_INTERVAL);
        let now = Reading::take();
        if now.counts() != last.counts() {
            since = Instant::now();
        } else if since.elapsed() >= QUIET {
            return now;
        }
        assert!(
            Instant::now() < deadline,
            "the process's counts {:?} of {KINDS:?} never stayed still for {QUIET:?} within \
             {SETTLE_TIMEOUT:?} after the warm-up core shut down, so there is no baseline to \
             compare with. Last reading: {now:?}",
            now.counts()
        );
        last = now;
    }
}

/// Reads every [`POLL_INTERVAL`] until each count is at most `baseline`'s, or until
/// [`SETTLE_TIMEOUT`], and returns the last reading either way.
fn settled_reading(baseline: &Reading) -> Reading {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        let now = Reading::take();
        let settled = now
            .counts()
            .iter()
            .zip(baseline.counts())
            .all(|(&count, base)| count <= base);
        if settled || Instant::now() >= deadline {
            return now;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// `labels`, sorted.
fn sorted(labels: &[String]) -> Vec<String> {
    let mut labels = labels.to_vec();
    labels.sort();
    labels
}

/// `(live - baseline) / CORES` to one decimal place.
fn per_core(live: usize, baseline: usize) -> String {
    let tenths = live.saturating_sub(baseline) * 10 / CORES;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Asserts that the `kind` count of `last` is at most `baseline`'s.
fn assert_returned(kind: &str, baseline: &[String], last: &[String]) {
    let excess = last.len().saturating_sub(baseline.len());
    assert!(
        last.len() <= baseline.len(),
        "{CORES} cores shut down and the process's {kind} did not return to the baseline within \
         {SETTLE_TIMEOUT:?}: {} now against {} at the baseline, an excess of {excess}. An excess \
         of {CORES} or a multiple of it, or a few below one, means each core left that many \
         behind on shutdown: an item present at the baseline can end during the wait and lower \
         the excess, as an unnamed macOS thread can. Any other excess is a residue that is not \
         per core, or one still ending. Baseline: {:?}; now: {:?}",
        last.len(),
        baseline.len(),
        sorted(baseline),
        sorted(last)
    );
}

/// [`CORES`] cores, each driven through an edit, a save, both searches and a shell, return the
/// process's threads, descriptors and children to the baseline once every one has shut down.
#[test]
fn many_cores_return_threads_descriptors_and_children_to_baseline() {
    let started = Instant::now();
    common::rg_bin_or_skip()
        .expect("many_cores drives the real pinned rg; WOLF_RG_BIN names no usable rg binary");

    let before = Reading::take();

    let warm = start_and_drive(0);
    warm.core
        .shutdown()
        .unwrap_or_else(|e| panic!("shutdown of the warm-up core should be Ok: {e:?}"));
    drop((warm.waiter, warm.files, warm.files_waiter));

    let baseline = quiet_reading();

    let mut tabs: Vec<Option<Tab>> = (1..=CORES).map(|n| Some(start_and_drive(n))).collect();

    let live = Reading::take();
    for (kind, (live_list, base)) in KINDS
        .iter()
        .zip(live.lists().into_iter().zip(baseline.counts()))
    {
        let live_count = live_list.len();
        assert!(
            live_count >= base + CORES,
            "with {CORES} cores live the process has {live_count} {kind} against {base} at the \
             baseline. Each live core holds at least one of each, its Neovim, its runtime's \
             workers and its pipes, so fewer than {} means the reader does not see this process's \
             {kind}, and a return to the baseline would prove nothing. Live: {:?}",
            base + CORES,
            sorted(live_list)
        );
    }

    let order: Vec<usize> = (0..CORES).map(|i| (i * SHUTDOWN_STRIDE) % CORES).collect();
    let mut visited = order.clone();
    visited.sort_unstable();
    assert_eq!(
        visited,
        (0..CORES).collect::<Vec<_>>(),
        "the shutdown order {order:?} must visit every core once; {SHUTDOWN_STRIDE} is not \
         coprime with {CORES}"
    );
    for index in order {
        let tab = tabs[index]
            .take()
            .expect("the order visits every core once");
        let n = tab.n;
        tab.core
            .shutdown()
            .unwrap_or_else(|e| panic!("shutdown of core {n} should be Ok: {e:?}"));
        drop((tab.files, tab.waiter, tab.files_waiter));
    }
    let shut = Instant::now();

    let last = settled_reading(&baseline);
    let settle = shut.elapsed();

    let costs: Vec<String> = KINDS
        .iter()
        .zip(live.counts().into_iter().zip(baseline.counts()))
        .map(|(kind, (live_count, base))| format!("{kind} {}", per_core(live_count, base)))
        .collect();
    // Straight to stderr, which libtest does not capture, so a passing run prints it too.
    let _ = writeln!(
        std::io::stderr(),
        "many_cores: {KINDS:?} before {:?}, baseline {:?}, live {:?}, final {:?}; per core {}; \
         settled in {settle:?}; ran {:?}",
        before.counts(),
        baseline.counts(),
        live.counts(),
        last.counts(),
        costs.join(", "),
        started.elapsed()
    );

    assert_returned("threads", &baseline.threads, &last.threads);
    assert_returned("descriptors", &baseline.descriptors, &last.descriptors);
    assert_returned("children", &baseline.children, &last.children);
}
