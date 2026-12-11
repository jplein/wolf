//! Headless test of the open listener's accept loop under a full descriptor table, over a real
//! Unix-domain socket: while a connection waits that no accept can take, the loop fails no more
//! often than [`ACCEPT_BACKOFF`] allows, and once the table frees it takes requests again.
//!
//! ## Why this lives in its own binary
//!
//! The test lowers the process-wide soft `RLIMIT_NOFILE` until no descriptor is free, and counts
//! the failed accepts through a process-global `tracing` subscriber. libtest runs a binary's
//! tests on parallel threads of one process, which would fail to open anything meanwhile and
//! log through the same subscriber.
//!
//! ## Relative socket paths
//!
//! Bazel's test `TMPDIR` leaves no room inside the macOS gate for an absolute socket path, so
//! the test enters a short canonical temp dir and names its state dir relative to it, as
//! `open_channel.rs` does.
//!
//! ## Premises about the components
//!
//! - A `connect` to a listening socket completes in the kernel, with no new descriptor in the
//!   connecting process when its socket was made before the table filled. Its accept then fails
//!   with `EMFILE`.
//! - On Linux that failed accept leaves the connection queued, so the listener stays readable
//!   and an accept loop that retries at once fails hundreds of thousands of times a second; the
//!   queued connection is accepted once the table frees. macOS drops the connection after the
//!   first `EMFILE` instead, and later accepts find nothing, so only Linux can show a spin.
//! - The listener logs `open channel: accept failed` once per failed accept, which the test's
//!   subscriber counts. It keeps no text, since a spinning loop logs without end.

use std::ffi::c_int;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use wolf_core::{
    OpenClient, OpenListener, OpenReply, OpenRequest, SessionId, WakeFn, ACCEPT_BACKOFF,
};

/// How long the test holds the table full while a connection waits.
const EXHAUSTED_FOR: Duration = Duration::from_secs(1);

/// How long the test waits for the listener's reply once the table frees.
const REPLY_WAIT: Duration = Duration::from_secs(10);

/// The text of the listener's log line for a failed accept.
const FAILED_ACCEPT_LOG: &str = "open channel: accept failed";

/// The state dir the listener binds in, relative to the temp dir the test enters.
const STATE_DIR: &str = "s";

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

/// Makes and enters a short, canonical temp dir, kept for the process.
fn enter_short_dir() {
    let kept = tempfile::Builder::new()
        .prefix("wolf-backoff")
        .tempdir()
        .expect("failed to create the temp dir")
        .keep();
    let dir = std::fs::canonicalize(&kept).expect("failed to canonicalize the temp dir");
    std::env::set_current_dir(&dir).expect("failed to enter the temp dir");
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

/// An unconnected stream socket of the Unix domain.
fn unix_socket() -> c_int {
    // SAFETY: `socket` takes no pointer.
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
    assert!(
        fd >= 0,
        "socket(AF_UNIX) failed: {}",
        io::Error::last_os_error()
    );
    fd
}

/// Connects `fd` to the Unix-domain socket at `path`, returning `connect`'s result.
fn connect_unix(fd: c_int, path: &Path) -> c_int {
    // SAFETY: `sockaddr_un` is plain data, for which all zero bytes are valid.
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    addr.sun_family = libc::sa_family_t::try_from(libc::AF_UNIX).expect("AF_UNIX fits");
    let bytes = path.as_os_str().as_bytes();
    assert!(
        bytes.len() < addr.sun_path.len(),
        "socket path {} does not fit sun_path",
        path.display()
    );
    for (dst, &byte) in addr.sun_path.iter_mut().zip(bytes) {
        *dst = libc::c_char::from_ne_bytes([byte]);
    }
    let len = libc::socklen_t::try_from(std::mem::size_of::<libc::sockaddr_un>())
        .expect("sockaddr_un's size fits");
    // SAFETY: `addr` is a valid `sockaddr_un` of `len` bytes.
    unsafe { libc::connect(fd, std::ptr::addr_of!(addr).cast(), len) }
}

/// While the descriptor table is full and a connection waits, the open listener fails at most
/// as often as its backoff allows, and it takes a request once the table frees.
#[test]
fn a_full_descriptor_table_does_not_spin_the_open_listener() {
    count_failed_accepts();
    enter_short_dir();
    let wake: WakeFn = Arc::new(|| {});
    let listener = OpenListener::bind(Path::new(STATE_DIR), wake)
        .unwrap_or_else(|e| panic!("OpenListener::bind({STATE_DIR}) failed: {e:?}"));
    let client = unix_socket();

    let full = FullTable::fill(client);
    let connected = connect_unix(client, listener.socket_path());
    let connect_error = io::Error::last_os_error();
    std::thread::sleep(EXHAUSTED_FOR);
    let failed = FAILED_ACCEPTS.load(Ordering::SeqCst);
    drop(full);

    assert_eq!(
        connected, 0,
        "connecting to the listener with the table full must succeed, since the client socket \
         already exists; it failed ({connect_error}), so no accept met a full table"
    );
    let bound = failed_accepts_bound();
    assert!(
        failed >= 1,
        "the listener must log at least one failed accept while the table is full and a \
         connection waits; none means no accept ran, or it did not fail, so the bound below \
         proves nothing"
    );
    assert!(
        failed <= bound,
        "the listener logged {failed} failed accepts in {EXHAUSTED_FOR:?} with the table full, \
         more than the {bound} that waiting {ACCEPT_BACKOFF:?} after each allows; it retries a \
         failed accept without waiting, and spins while the connection stays queued"
    );

    // SAFETY: `client` is the socket made above, which nothing else holds.
    unsafe { libc::close(client) };
    let request = OpenRequest {
        path: None,
        wait: false,
        session_id: Some(SessionId::random()),
        ..OpenRequest::default()
    };
    let mut open_client = OpenClient::connect(Path::new(STATE_DIR)).unwrap_or_else(|e| {
        panic!(
            "connecting to the listener after the table freed failed ({e:?}): the accept loop \
             stopped at a failed accept instead of waiting and accepting again"
        )
    });
    open_client
        .set_read_timeout(Some(REPLY_WAIT))
        .expect("set_read_timeout failed");
    open_client.send(&request).expect("send failed");
    let reply = open_client.read_reply();
    assert!(
        matches!(reply, Ok(Some(OpenReply::Taken))),
        "the listener must answer a request sent after the table freed with Taken; got \
         {reply:?}. A timeout or a closed connection means the accept loop no longer serves"
    );
    assert_eq!(
        listener.drain_requests(),
        vec![request],
        "the request answered Taken must be queued, and nothing else: the connection made \
         while the table was full carried no request"
    );
}
