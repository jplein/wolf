//! Tests of `write_executable`: the file it writes holds the contents, has mode `0o755` and
//! runs, and still runs when another thread forks while the helper reads the contents.
//!
//! The fork is made to land there, rather than hoped for: the contents' first read has a thread
//! spawn a child whose `pre_exec` hook blocks, so the child holds every descriptor this process
//! had open at the fork until the test releases it, after it has run the file. On Linux, a file
//! one of those descriptors writes cannot be executed: `ExecutableFileBusy`. macOS runs a script
//! held open for writing, so there the fork case shows only that the helper works under a fork.
//!
//! On Linux the fork case also measures its own premise on every run: a control script, held
//! open for writing by this process at the fork and closed before it runs, must be busy. A
//! control that runs means the held child does not hold this process's descriptors, and the
//! fork case then proves nothing about the helper.
//!
//! The tests of `link_executable` check that links to one built file, made by two processes,
//! share one copy that runs, and that a built file rewritten after a link gets a copy of its own.
//! The second process is this binary, re-executed on an `#[ignore]`d payload that does nothing
//! when [`LINK_DIR_ENV`] is unset.

use std::fs::File;
use std::io::{Read, Write as _};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output};
use std::thread::JoinHandle;

use wolf_test_support::{
    assert_child_passed, link_executable, run_child, unique_temp_dir, write_executable,
    FLUSH_TIMEOUT,
};

/// A script whose run prints [`RAN`].
const SCRIPT: &str = "#!/bin/sh\necho ran\n";

/// What a run of [`SCRIPT`] prints.
const RAN: &[u8] = b"ran\n";

/// A script of another length than [`SCRIPT`], whose run prints [`RAN_AGAIN`]: a rebuilt binary.
const SCRIPT_AGAIN: &str = "#!/bin/sh\necho ran again\n";

/// What a run of [`SCRIPT_AGAIN`] prints.
const RAN_AGAIN: &[u8] = b"ran again\n";

/// Names the directory whose `built` the [`link_payload`] child links at `theirs/script`.
const LINK_DIR_ENV: &str = "WOLF_TEST_LINK_DIR";

/// The ignored test [`links_from_two_processes_share_one_copy_that_runs`] re-executes.
const LINK_PAYLOAD: &str = "link_payload";

/// Whether `run` started the file and it printed [`RAN`] and exited 0.
fn ran(run: &std::io::Result<Output>) -> bool {
    matches!(run, Ok(out) if out.status.success() && out.stdout == RAN)
}

#[test]
fn the_written_file_holds_the_contents_with_mode_755_and_runs() {
    let path = unique_temp_dir("wolf-write-executable").join("script");
    write_executable(&path, SCRIPT.as_bytes());

    let written = std::fs::read_to_string(&path).expect("failed to read the written file");
    assert_eq!(
        written, SCRIPT,
        "the file must hold the contents passed in (left: the file, right: the contents)"
    );
    let mode = std::fs::metadata(&path)
        .expect("failed to stat the written file")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o755,
        "the file must have mode 755, so anyone can run it; it has {mode:o}"
    );
    let run = Command::new(&path).output();
    assert!(
        ran(&run),
        "the written script must run, print `ran` and exit 0; the run gave {run:?}"
    );
}

/// The child [`ForkOnFirstRead`] forked, blocked before its exec, and the thread waiting on it.
struct Held {
    /// This process's end of the socket the child reads its release from.
    ours: UnixStream,
    holder: JoinHandle<std::io::Result<ExitStatus>>,
    /// A copy of [`SCRIPT`] that this process held open for writing at the fork, and has closed.
    control: PathBuf,
}

impl Held {
    /// Lets the child exec and exit, and returns its status.
    fn release(self) -> ExitStatus {
        (&self.ours)
            .write_all(b"g")
            .expect("failed to release the holding child");
        self.holder
            .join()
            .expect("the holding thread panicked")
            .expect("the holding child failed before its exec; did it wait past FLUSH_TIMEOUT?")
    }
}

/// Contents whose first read forks a [`Held`] child before it returns any byte.
struct ForkOnFirstRead {
    contents: &'static [u8],
    held: Option<Held>,
}

impl Read for ForkOnFirstRead {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.held.is_none() {
            let control = unique_temp_dir("wolf-write-executable-control").join("script");
            let mut open = File::create(&control)?;
            open.write_all(SCRIPT.as_bytes())?;
            open.set_permissions(std::fs::Permissions::from_mode(0o755))?;

            let (ours, theirs) = UnixStream::pair()?;
            ours.set_read_timeout(Some(FLUSH_TIMEOUT))?;
            theirs.set_read_timeout(Some(FLUSH_TIMEOUT))?;
            let holder = std::thread::spawn(move || {
                let mut cmd = Command::new("/bin/sh");
                cmd.args(["-c", ":"]);
                // SAFETY: the hook only writes to and reads from a socket, which are
                // async-signal-safe, and allocates nothing.
                unsafe {
                    cmd.pre_exec(move || {
                        (&theirs).write_all(b"f")?;
                        (&theirs).read_exact(&mut [0u8])
                    });
                }
                cmd.status()
            });
            (&ours).read_exact(&mut [0u8])?;
            drop(open);
            self.held = Some(Held {
                ours,
                holder,
                control,
            });
        }
        self.contents.read(buf)
    }
}

#[test]
fn a_fork_while_the_contents_are_read_leaves_the_file_runnable() {
    let path = unique_temp_dir("wolf-write-executable").join("script");
    let mut contents = ForkOnFirstRead {
        contents: SCRIPT.as_bytes(),
        held: None,
    };
    write_executable(&path, &mut contents);
    let run = Command::new(&path).output();

    let held = contents
        .held
        .take()
        .expect("write_executable never read the contents");
    let control = Command::new(&held.control).output();
    let status = held.release();
    assert!(
        status.success(),
        "premise: the holding child must exec `sh -c :` once released; it exited {status}"
    );
    if cfg!(target_os = "linux") {
        assert!(
            matches!(&control, Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy),
            "premise: on Linux, a script this process held open for writing at the fork must be \
             busy while the child is held; its run gave {control:?}"
        );
    }
    assert!(
        ran(&run),
        "a fork while write_executable read the contents must leave the file runnable, printing \
         `ran` and exiting 0; the run gave {run:?}"
    );
}

/// The device and inode of the file at `path`.
fn file_id(path: &Path) -> (u64, u64) {
    let meta = std::fs::metadata(path)
        .unwrap_or_else(|e| panic!("failed to stat {}: {e}", path.display()));
    (meta.dev(), meta.ino())
}

#[test]
fn links_from_two_processes_share_one_copy_that_runs() {
    let dir = unique_temp_dir("wolf-link-executable");
    let built = dir.join("built");
    write_executable(&built, SCRIPT.as_bytes());
    let ours = dir.join("ours").join("script");
    link_executable(&ours, &built);

    let out = run_child(LINK_PAYLOAD, &dir, Some((LINK_DIR_ENV, &dir)));
    assert_child_passed(LINK_PAYLOAD, &out);
    let theirs = dir.join("theirs").join("script");

    assert_eq!(
        file_id(&ours),
        file_id(&theirs),
        "links to one built file made by two processes must share one copy, so that a run \
         writes its bytes once (left: this process's link, right: the child's)"
    );
    for link in [&ours, &theirs] {
        let run = Command::new(link).output();
        assert!(
            ran(&run),
            "the link {} must run the built script, print `ran` and exit 0; the run gave {run:?}",
            link.display()
        );
    }
}

/// The child half of [`links_from_two_processes_share_one_copy_that_runs`]: links the `built` of
/// the directory [`LINK_DIR_ENV`] names at its `theirs/script`. Nothing to do when it is unset.
#[test]
#[ignore = "re-executed by links_from_two_processes_share_one_copy_that_runs in a child process"]
fn link_payload() {
    let Some(dir) = std::env::var_os(LINK_DIR_ENV).map(PathBuf::from) else {
        return;
    };
    link_executable(&dir.join("theirs").join("script"), &dir.join("built"));
}

#[test]
fn a_built_file_rewritten_after_a_link_gets_a_copy_of_its_own() {
    let dir = unique_temp_dir("wolf-link-executable");
    let built = dir.join("built");
    write_executable(&built, SCRIPT.as_bytes());
    let before = dir.join("before").join("script");
    link_executable(&before, &built);

    write_executable(&built, SCRIPT_AGAIN.as_bytes());
    let after = dir.join("after").join("script");
    link_executable(&after, &built);

    let run = Command::new(&after).output();
    assert!(
        matches!(&run, Ok(out) if out.status.success() && out.stdout == RAN_AGAIN),
        "a link made after `built` was rewritten must run the rewritten script and print \
         `ran again`; `ran` means it shares the copy made before the rewrite. The run gave {run:?}"
    );
    let run = Command::new(&before).output();
    assert!(
        ran(&run),
        "a link made before `built` was rewritten must still run the script as it was and print \
         `ran`; `ran again` means the link names `built` itself, not a copy. The run gave {run:?}"
    );
}
