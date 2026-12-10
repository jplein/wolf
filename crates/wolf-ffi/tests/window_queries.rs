//! Headless test of the window queries macOS answers through the bridge: windows built through
//! the `wolf_ffi_app_state_*` builder and committed to the process-wide app-state store, the
//! focused window set through `wolf_ffi_app_state_set_focused`, and the listener
//! `wolf_ffi_open_listen` binds made to answer `list-` and `get-` from that store by
//! `wolf_ffi_open_answer_windows`. Queries go through `wolf-core`'s real `OpenClient`.
//!
//! The windows hold core tabs only and no core posts one, so only the submitted windows can
//! answer, never the joined tree.
//!
//! One `#[test]`: it sets the process-global `WOLF_STATE_DIR` before the store opens, and the
//! store is a process-wide `OnceLock`, so a second test could race it or find it opened
//! elsewhere. No absolute socket path under Bazel's test `TMPDIR` fits 103 bytes inside the macOS
//! gate, so the test enters a canonical temp dir and names the listener's state dir relative to
//! it, as `open_requests.rs` does.

use std::path::Path;
use std::time::Duration;

use wolf_core::{OpenClient, OpenReply, TabId, WindowId, WindowQuery, WindowRow};
use wolf_ffi::{
    wolf_ffi_app_state_add_core_tab, wolf_ffi_app_state_add_window, wolf_ffi_app_state_begin,
    wolf_ffi_app_state_commit, wolf_ffi_app_state_set_focused, wolf_ffi_open_answer_windows,
    wolf_ffi_open_listen, wolf_ffi_open_stop,
};

/// How long a query waits for its reply before failing rather than hanging.
const WAIT: Duration = Duration::from_secs(10);

/// The one reply `query` is answered with.
fn query(state: &Path, query: &WindowQuery) -> OpenReply {
    let mut client = OpenClient::connect(state)
        .unwrap_or_else(|e| panic!("OpenClient::connect({}) failed: {e:?}", state.display()));
    client
        .set_read_timeout(Some(WAIT))
        .expect("set_read_timeout failed");
    client.send_query(query).expect("send_query failed");
    client
        .read_reply()
        .unwrap_or_else(|e| panic!("reading the reply to {query:?} failed: {e:?}"))
        .unwrap_or_else(|| {
            panic!("the listener closed the connection without a reply to {query:?}")
        })
}

/// Pushes a window of `tabs`, all core tabs, with `active_tab` selected.
fn add_window(id: WindowId, active_tab: u32, tabs: &[TabId]) {
    wolf_ffi_app_state_add_window(id.to_string(), false, 0.0, 0.0, 800.0, 600.0, active_tab);
    for tab in tabs {
        wolf_ffi_app_state_add_core_tab(tab.to_string());
    }
}

/// F5: the bridge answers `list-windows` and `get-tab` from the committed windows, with the
/// window last set focused, and `""` sets none.
#[test]
fn the_bridge_answers_list_and_get_with_the_focused_window() {
    let store_dir = tempfile::tempdir().expect("failed to create the state tempdir");
    std::env::set_var("WOLF_STATE_DIR", store_dir.path());
    let base = tempfile::Builder::new()
        .prefix("wolf-ffi-wq")
        .tempdir()
        .expect("failed to create the base temp dir");
    let base_path = std::fs::canonicalize(base.path()).expect("failed to canonicalize the base");
    std::env::set_current_dir(&base_path).expect("failed to enter the base dir");
    let state = Path::new("s");

    let (w1, w2) = (WindowId::random(), WindowId::random());
    let (t1, t2, t3) = (TabId::random(), TabId::random(), TabId::random());
    wolf_ffi_app_state_begin();
    add_window(w1, 1, &[t1, t2]);
    add_window(w2, 0, &[t3]);
    wolf_ffi_app_state_commit();
    wolf_ffi_app_state_set_focused(w2.to_string());

    let answer = wolf_ffi_open_listen(state.display().to_string());
    assert_eq!(
        answer, "",
        "premise: wolf_ffi_open_listen must bind in a short relative state dir; it answered an \
         error"
    );
    wolf_ffi_open_answer_windows();

    let listed = query(state, &WindowQuery::ListWindows);
    let tab = query(state, &WindowQuery::GetTab { tab: t2 });
    wolf_ffi_app_state_set_focused(String::new());
    let unfocused = query(state, &WindowQuery::ListWindows);
    wolf_ffi_open_stop();

    let row = |id: WindowId, frontmost: bool, focused: bool| WindowRow {
        id,
        frontmost,
        focused,
    };
    assert_eq!(
        listed,
        OpenReply::Windows {
            windows: vec![row(w1, true, false), row(w2, false, true)],
        },
        "list-windows must list W1 {w1} frontmost, then W2 {w2} focused, as committed and set \
         through the bridge; an Error with code NotImplemented means the listener was not given \
         the store"
    );
    assert_eq!(
        tab,
        OpenReply::Tab {
            id: t2,
            session: None,
            window: w1,
            active: true,
        },
        "get-tab T2 {t2} must answer its window W1 {w1}, no session, and active, since W1 \
         selects it"
    );
    assert_eq!(
        unfocused,
        OpenReply::Windows {
            windows: vec![row(w1, true, false), row(w2, false, false)],
        },
        "after wolf_ffi_app_state_set_focused(\"\") no window may be focused"
    );
}
