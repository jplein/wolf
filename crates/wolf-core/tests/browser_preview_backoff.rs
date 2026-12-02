//! Integration test of the browser preview server's accept loop under a full descriptor table,
//! over a real loopback TCP socket: while a connection waits that no accept can take, the loop
//! fails no more often than [`ACCEPT_BACKOFF`] allows, and once the table frees it serves again.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`).
//!
//! ## Why this lives in its own binary
//!
//! The test lowers the process-wide soft `RLIMIT_NOFILE` until no descriptor is free, and counts
//! the failed accepts through a process-global `tracing` subscriber. libtest runs a binary's
//! tests on parallel threads of one process, which would fail to open anything meanwhile and
//! log through the same subscriber.
//!
//! ## Premises about the components
//!
//! - A loopback `connect` completes in the kernel, with no new descriptor in the connecting
//!   process when its socket was made before the table filled. Its accept then fails with
//!   `EMFILE`.
//! - On Linux that failed accept leaves the connection queued, so the listener stays readable
//!   and an accept loop that retries at once fails hundreds of thousands of times a second; the
//!   queued connection is accepted once the table frees. macOS drops the connection after the
//!   first `EMFILE` instead, and later accepts find nothing, so only Linux can show a spin.
//! - The server logs `browser preview accept failed` once per failed accept, which the test's
//!   subscriber counts. It keeps no text, since a spinning loop logs without end.
//! - Nothing in the core opens a descriptor while the test holds the table full: the document is
//!   open and recorded, and the test sends no input.

mod common;

use std::ffi::c_int;
use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{http_request, own_host, path_from_url, port_from_url, wait_for_markdown_active};
use wolf_core::ACCEPT_BACKOFF;

/// How long the test holds the table full while a connection waits.
const EXHAUSTED_FOR: Duration = Duration::from_secs(1);

/// The text of the server's log line for a failed accept.
const FAILED_ACCEPT_LOG: &str = "browser preview accept failed";

/// The pinned document, whose token tells a served page from anything else.
const DOC: &str = "# Backoff\n\nbackoffpreviewtoken\n";
/// The token of [`DOC`].
const DOC_TOKEN: &str = "backoffpreviewtoken";

/// The failed accepts logged since the subscriber was installed.
static FAILED_ACCEPTS: AtomicUsize = AtomicUsize::new(0);

/// A log writer that counts the [`FAILED_ACCEPT_LOG`] lines it is given and keeps nothing.
struct FailedAcceptCounter;

impl Write for FailedAcceptCounter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let needle = FAILED_ACCEPT_LOG.as_bytes();
        let hits = buf.windows(needle.len()).filter(|w| *w == needle).count();
        FAILED_ACCEPTS.fetch_add(hits, Ordering::SeqCst);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Installs the process-global subscriber that feeds [`FAILED_ACCEPTS`].
fn count_failed_accepts() {
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(|| FailedAcceptCounter)
        .finish();
    tracing::subscriber::set_global_default(subscriber)
        .expect("failed to install the counting subscriber; another one was installed first");
}

/// The most failed accepts a loop that waits [`ACCEPT_BACKOFF`] after each can log while the
/// table stays full for [`EXHAUSTED_FOR`], with room for twice its pace.
fn failed_accepts_bound() -> usize {
    usize::try_from(2 * EXHAUSTED_FOR.as_nanos() / ACCEPT_BACKOFF.as_nanos())
        .expect("the bound fits a usize")
}

/// The process's `RLIMIT_NOFILE`.
fn descriptor_limit() -> libc::rlimit {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid `rlimit` for the call to write.
    let rc = unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) };
    assert_eq!(rc, 0, "getrlimit failed: {}", io::Error::last_os_error());
    limit
}

/// Sets the process's `RLIMIT_NOFILE`, panicking with `what` on failure.
fn set_descriptor_limit(limit: &libc::rlimit, what: &str) {
    // SAFETY: `limit` is a valid `rlimit` for the call to read.
    let rc = unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, limit) };
    assert_eq!(rc, 0, "{what} failed: {}", io::Error::last_os_error());
}

/// The process's descriptor table held full by a soft limit at its lowest free descriptor
/// number. Dropping it restores the limit it found.
struct FullTable {
    saved: libc::rlimit,
}

impl FullTable {
    /// Fills the table, using `open_fd`, an open descriptor, to find the lowest free number.
    fn fill(open_fd: c_int) -> FullTable {
        let saved = descriptor_limit();
        // SAFETY: duplicating an open descriptor has no effect beyond the new descriptor.
        let lowest_free = unsafe { libc::fcntl(open_fd, libc::F_DUPFD, 0) };
        assert!(
            lowest_free >= 0,
            "duplicating a descriptor failed before the table was full: {}",
            io::Error::last_os_error()
        );
        // SAFETY: `lowest_free` is the duplicate just made, which nothing else holds.
        unsafe { libc::close(lowest_free) };
        let full = libc::rlimit {
            rlim_cur: libc::rlim_t::try_from(lowest_free).expect("a descriptor is not negative"),
            rlim_max: saved.rlim_max,
        };
        set_descriptor_limit(&full, "lowering the soft RLIMIT_NOFILE to fill the table");
        let table = FullTable { saved };

        // SAFETY: as above; a duplicate made despite the limit is closed at once.
        let extra = unsafe { libc::fcntl(open_fd, libc::F_DUPFD, 0) };
        let error = io::Error::last_os_error();
        if extra >= 0 {
            // SAFETY: `extra` is the duplicate just made, which nothing else holds.
            unsafe { libc::close(extra) };
        }
        assert!(
            extra < 0 && error.raw_os_error() == Some(libc::EMFILE),
            "with the soft limit at the lowest free descriptor ({lowest_free}) a new descriptor \
             must fail with EMFILE; got {extra} ({error}), so the table is not full and an \
             accept would not fail"
        );
        table
    }
}

impl Drop for FullTable {
    fn drop(&mut self) {
        // SAFETY: `saved` is the valid `rlimit` read before the table was filled.
        unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &self.saved) };
    }
}

/// An unconnected IPv4 stream socket.
fn tcp_socket() -> c_int {
    // SAFETY: `socket` takes no pointer.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) };
    assert!(
        fd >= 0,
        "socket(AF_INET) failed: {}",
        io::Error::last_os_error()
    );
    fd
}

/// Connects `fd` to `127.0.0.1:<port>`, returning `connect`'s result.
fn connect_loopback(fd: c_int, port: u16) -> c_int {
    // SAFETY: `sockaddr_in` is plain data, for which all zero bytes are valid.
    let mut addr: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    addr.sin_family = libc::sa_family_t::try_from(libc::AF_INET).expect("AF_INET fits");
    addr.sin_port = port.to_be();
    addr.sin_addr.s_addr = u32::from(Ipv4Addr::LOCALHOST).to_be();
    let len = libc::socklen_t::try_from(std::mem::size_of::<libc::sockaddr_in>())
        .expect("sockaddr_in's size fits");
    // SAFETY: `addr` is a valid `sockaddr_in` of `len` bytes.
    unsafe { libc::connect(fd, std::ptr::addr_of!(addr).cast(), len) }
}

/// Asserts that a GET of `url` serves the pinned document; `when` names the step and `refused`
/// what a refused connection means there.
fn assert_preview_served(url: &str, when: &str, refused: &str) {
    let port = port_from_url(url);
    let response = http_request(port, &path_from_url(url), Some(&own_host(port)))
        .unwrap_or_else(|| panic!("GET {url} {when} was refused: {refused}"));
    assert!(
        response.status == 200 && response.text().contains(DOC_TOKEN),
        "GET {url} {when} must serve the pinned document holding {DOC_TOKEN:?}; got {}",
        response.summary()
    );
}

/// While the descriptor table is full and a connection waits, the preview server fails at most
/// as often as its backoff allows, and it serves once the table frees.
#[test]
fn a_full_descriptor_table_does_not_spin_the_preview_server() {
    count_failed_accepts();
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    wait_for_markdown_active(&core, &waiter);
    let url = core.open_in_browser();
    let port = port_from_url(&url);
    assert_preview_served(
        &url,
        "before the table filled",
        "the server never listened, so nothing below exercises it",
    );
    let client = tcp_socket();

    let full = FullTable::fill(client);
    let connected = connect_loopback(client, port);
    let connect_error = io::Error::last_os_error();
    std::thread::sleep(EXHAUSTED_FOR);
    let failed = FAILED_ACCEPTS.load(Ordering::SeqCst);
    drop(full);

    assert_eq!(
        connected, 0,
        "connecting to 127.0.0.1:{port} with the table full must succeed, since the client \
         socket already exists; it failed ({connect_error}), so no accept met a full table"
    );
    let bound = failed_accepts_bound();
    assert!(
        failed >= 1,
        "the server must log at least one failed accept while the table is full and a \
         connection waits; none means no accept ran, or it did not fail, so the bound below \
         proves nothing"
    );
    assert!(
        failed <= bound,
        "the server logged {failed} failed accepts in {EXHAUSTED_FOR:?} with the table full, \
         more than the {bound} that waiting {ACCEPT_BACKOFF:?} after each allows; it retries a \
         failed accept without waiting, and spins while the connection stays queued"
    );

    // SAFETY: `client` is the socket made above, which nothing else holds.
    unsafe { libc::close(client) };
    assert_preview_served(
        &url,
        "after the table freed",
        "the accept loop stopped at a failed accept and dropped its listener, instead of \
         waiting and accepting again",
    );

    core.shutdown().expect("shutdown should be Ok");
}
