//! Headless tests of the lock that keeps a probe from removing a socket still being bound: a
//! probe that finds a socket refusing a connect while its directory's lock is held removes
//! nothing, and finds the socket live once it listens and the lock is released; and an
//! `OpenListener` binds only once its state dir's lock is released.
//!
//! The lock's contract is the bind lock of
//! `crates/wolf-core/src/session/README.md#the-server-process` and of
//! `crates/wolf-core/src/socket.rs`'s module doc, which refines the stale-socket rule of
//! `specs/sessions.md#the-registry`.
//!
//! Each case takes the lock itself, as a bind holds it from its probe until its socket listens:
//! an exclusive `flock` on the socket's directory ([`lock_dir`]).
//!
//! ## Relative socket paths
//!
//! Bazel's test `TMPDIR` leaves no room inside the macOS gate for an absolute socket path, so
//! the binary enters a short canonical temp dir once ([`base`]) and names each state dir relative
//! to it, as `open_channel.rs` does.
//!
//! ## Premises about the components
//!
//! - A stream socket bound and not yet listening refuses a connect with `ECONNREFUSED`, as a
//!   stale socket does, and takes one once it listens. The probe case asserts the refusal.
//! - An exclusive `flock` on a directory keeps every other open file of that directory, one of
//!   the same process included, from taking it until the file that holds it is closed.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use wolf_core::session::registry;
use wolf_core::{OpenListener, SessionId, WakeFn, OPEN_SOCKET_NAME};

/// How long a case holds the lock before it reads what a waiting probe or bind left: long enough
/// for either to remove or bind a socket, were it not waiting.
const LOCK_SETTLE: Duration = Duration::from_millis(500);

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// The canonical temp dir the binary runs in, made and entered once.
fn base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let kept = tempfile::Builder::new()
            .prefix("wolf-lock")
            .tempdir()
            .expect("failed to create the base temp dir")
            .keep();
        let dir = std::fs::canonicalize(&kept).expect("failed to canonicalize the base dir");
        std::env::set_current_dir(&dir).expect("failed to enter the base dir");
        dir
    })
}

/// A fresh state dir, relative to [`base`], that does not exist yet.
fn fresh_state() -> PathBuf {
    base();
    PathBuf::from(format!("s{}", COUNTER.fetch_add(1, Ordering::Relaxed)))
}

/// Opens `dir` and takes an exclusive `flock` on it, held until the file is dropped.
fn lock_dir(dir: &Path) -> File {
    let file = File::open(dir).unwrap_or_else(|e| panic!("failed to open {}: {e}", dir.display()));
    // SAFETY: the descriptor is the open file's, which outlives the call.
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
    assert!(
        rc == 0,
        "flock {} failed: {}",
        dir.display(),
        io::Error::last_os_error()
    );
    file
}

/// A stream socket of the Unix domain bound at `path`, which does not listen yet.
fn bound_unlistened(path: &Path) -> OwnedFd {
    // SAFETY: `socket` takes no pointer.
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
    assert!(
        fd >= 0,
        "socket(AF_UNIX) failed: {}",
        io::Error::last_os_error()
    );
    // SAFETY: `fd` is a descriptor this function just opened, owned nowhere else.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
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
    let rc = unsafe { libc::bind(fd.as_raw_fd(), std::ptr::addr_of!(addr).cast(), len) };
    assert!(
        rc == 0,
        "bind {} failed: {}",
        path.display(),
        io::Error::last_os_error()
    );
    fd
}

/// The inode of the file at `path`, or `None` when nothing is there.
fn inode(path: &Path) -> Option<u64> {
    std::fs::symlink_metadata(path).ok().map(|meta| meta.ino())
}

/// A probe that finds a socket refusing a connect while its directory's lock is held, as a bind
/// holds it before its socket listens, removes nothing, and finds the socket live once it listens
/// and the lock is released.
#[test]
fn a_probe_leaves_a_socket_whose_bind_holds_the_lock() {
    let state = fresh_state();
    let sessions = registry::sessions_dir(&state);
    std::fs::create_dir_all(&sessions).expect("failed to create the sessions dir");
    let session = SessionId::random();
    let socket = registry::socket_path(&state, session).expect("the socket path is short");
    let bound = bound_unlistened(&socket);
    match UnixStream::connect(&socket) {
        Err(e) if e.kind() == ErrorKind::ConnectionRefused => {}
        other => panic!(
            "premise: a connect to a socket bound and not yet listening must be refused, as a \
             stale socket's is; got {other:?}"
        ),
    }
    let bound_inode = inode(&socket);
    let held = lock_dir(&sessions);

    let probing = {
        let state = state.clone();
        thread::spawn(move || registry::running(&state, session))
    };
    thread::sleep(LOCK_SETTLE);
    assert_eq!(
        inode(&socket),
        bound_inode,
        "a probe must leave {} while its directory's lock is held, as a bind holds it until its \
         socket listens; it was removed within {LOCK_SETTLE:?}",
        socket.display()
    );

    // SAFETY: `bound` is an open socket's descriptor.
    let rc = unsafe { libc::listen(bound.as_raw_fd(), 1) };
    assert!(rc == 0, "listen failed: {}", io::Error::last_os_error());
    drop(held);
    let live = probing.join().expect("the probing thread panicked");
    assert!(
        live,
        "once the socket listens and the lock is released, the probe must connect again and find \
         it live; it took {} for stale",
        socket.display()
    );
    assert_eq!(
        inode(&socket),
        bound_inode,
        "the probe must leave the listening socket {}",
        socket.display()
    );
}

/// An `OpenListener` binds no socket while its state dir's lock is held, and binds once the lock
/// is released.
#[test]
fn a_bind_waits_for_its_directory_lock() {
    let state = fresh_state();
    std::fs::create_dir_all(&state).expect("failed to create the state dir");
    let socket = state.join(OPEN_SOCKET_NAME);
    let held = lock_dir(&state);

    let binding = {
        let state = state.clone();
        let wake: WakeFn = Arc::new(|| {});
        thread::spawn(move || OpenListener::bind(&state, wake))
    };
    thread::sleep(LOCK_SETTLE);
    assert_eq!(
        inode(&socket),
        None,
        "a bind must take its directory's lock before it binds; {} appeared while the lock was \
         held",
        socket.display()
    );

    drop(held);
    let listener = binding
        .join()
        .expect("the binding thread panicked")
        .unwrap_or_else(|e| panic!("once the lock is released, the bind must succeed; got {e:?}"));
    UnixStream::connect(&socket).unwrap_or_else(|e| {
        panic!(
            "the socket {} must take a connect once bound: {e}",
            socket.display()
        )
    });
    drop(listener);
}
