//! The methods of [`FfiOpenItem`], one resolved open request.

use std::cell::RefCell;

use crate::discriminants::open_kind;
use crate::{guarded, FfiOpenItem};
use wolf_core::{OpenRequest, OpenTarget, OpenWait};

impl FfiOpenItem {
    /// An activate request, as `""` resolves to.
    pub(crate) fn activate() -> Self {
        Self {
            target: OpenTarget::Activate,
            tab_id: None,
            wait: RefCell::new(None),
        }
    }

    pub(crate) fn of(request: &OpenRequest, wait: Option<OpenWait>) -> FfiOpenItem {
        FfiOpenItem {
            target: request.target(),
            tab_id: request.tab_id,
            wait: RefCell::new(wait),
        }
    }

    /// Whether the item still holds a wait, which
    /// [`WolfCoreHandle::wait_on`](crate::WolfCoreHandle::wait_on) takes.
    #[must_use]
    pub fn waits(&self) -> bool {
        guarded(None, false, || self.wait.borrow().is_some())
    }

    /// The target's `open_kind` discriminant.
    #[must_use]
    pub fn kind(&self) -> u8 {
        guarded(None, open_kind::ACTIVATE, || match self.target {
            OpenTarget::Activate => open_kind::ACTIVATE,
            OpenTarget::Directory(_) => open_kind::DIRECTORY,
            OpenTarget::File(_) => open_kind::FILE,
        })
    }

    /// The resolved path, `""` for an activate request.
    #[must_use]
    pub fn path(&self) -> String {
        guarded(None, String::new(), || match &self.target {
            OpenTarget::Activate => String::new(),
            OpenTarget::Directory(path) | OpenTarget::File(path) => {
                path.to_string_lossy().into_owned()
            }
        })
    }

    /// The request's tab ID in its lowercase form, `""` when it carried none.
    #[must_use]
    pub fn tab_id(&self) -> String {
        guarded(None, String::new(), || {
            self.tab_id.map(|id| id.to_string()).unwrap_or_default()
        })
    }
}
