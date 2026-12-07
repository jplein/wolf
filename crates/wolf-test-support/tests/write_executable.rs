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

use std::fs::File;
use std::io::{Read, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Output};
use std::thread::JoinHandle;

use wolf_test_support::{unique_temp_dir, write_executable, FLUSH_TIMEOUT};

/// A script whose run prints [`RAN`].
const SCRIPT: &str = "#!/bin/sh\necho ran\n";

/// What a run of [`SCRIPT`] prints.
const RAN: &[u8] = b"ran\n";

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
