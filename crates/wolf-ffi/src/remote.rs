//! The methods of a broker's answer, [`FfiRemoteAnswer`], and of a recent folder,
//! [`FfiRecentFolder`].

use wolf_core::session::remote::RemoteError;

use crate::{guarded, FfiRecentFolder, FfiRemoteAnswer};

impl FfiRemoteAnswer {
    /// The answer of a call that failed with `e`: reached when the broker answered `failed`,
    /// with what `ssh` or the broker said.
    pub(crate) fn of_error(e: &RemoteError) -> Self {
        Self {
            reached: matches!(e, RemoteError::Failed(_)),
            error: e.to_string(),
            ..Self::default()
        }
    }

    /// The answer `result` gives, its error logged as `what`.
    pub(crate) fn of_result(what: &str, result: Result<Self, RemoteError>) -> Self {
        result.unwrap_or_else(|e| {
            tracing::warn!("wolf-ffi: {what} failed: {e}");
            Self::of_error(&e)
        })
    }

    /// The neutral answer of a call that panicked.
    pub(crate) fn panicked() -> Self {
        Self {
            error: "the call panicked".to_owned(),
            ..Self::default()
        }
    }

    /// The directory, canonical on the machine: the folder opened, or the session
    /// [`wolf_ffi_remote_running`](crate::wolf_ffi_remote_running) found listed; `""` for neither.
    #[must_use]
    pub fn dir(&self) -> String {
        guarded(None, String::new(), || self.dir.clone())
    }

    /// The session, `""` when none was opened or started.
    #[must_use]
    pub fn session(&self) -> String {
        guarded(None, String::new(), || {
            self.session.map(|id| id.to_string()).unwrap_or_default()
        })
    }

    /// Whether the session is new, so it restored nothing.
    #[must_use]
    pub fn fresh(&self) -> bool {
        guarded(None, false, || self.fresh)
    }

    /// Whether the machine's broker answered, a `failed` answer included: `false` when `ssh` or
    /// the channel failed.
    #[must_use]
    pub fn reached(&self) -> bool {
        guarded(None, false, || self.reached)
    }

    /// Whether a server runs the session asked about.
    #[must_use]
    pub fn running(&self) -> bool {
        guarded(None, false, || self.running)
    }

    /// Why the call failed, as `ssh` or the broker said; `""` on success.
    #[must_use]
    pub fn error(&self) -> String {
        guarded(None, String::new(), || self.error.clone())
    }
}

impl FfiRecentFolder {
    /// The folder's machine, by the name given to `ssh`; `""` for this machine.
    #[must_use]
    pub fn machine(&self) -> String {
        guarded(None, String::new(), || {
            self.folder.machine.clone().unwrap_or_default()
        })
    }

    /// The folder's path on its machine.
    #[must_use]
    pub fn path(&self) -> String {
        guarded(None, String::new(), || self.folder.path.clone())
    }
}
