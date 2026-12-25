//! Tests for `wolf_gnome::preview_ui`'s rule for a body core pushes while a preview's full load
//! is in flight: `LoadInFlight`, which records the load a view was handed until its
//! `LoadEvent::Finished`, and `pushed_body_update`, which hands the view no body meanwhile.
//!
//! Pure: no display, no Neovim and no compositor. The premises about WebKitGTK, that a body
//! patched in before the load commits lands in the outgoing document and that a navigation the
//! pane refuses before its load has started cancels that load with no event, are measured in
//! `notes/preview-typing-path.md#gnome`. Whether the view shows the held body once the load
//! finishes is the cage smoke's question, in `smoke_headless/preview_in_flight.rs`.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | LF1 | [`a_load_in_flight_is_pending_until_it_finishes`] | record |
//! | LF2 | [`a_refused_navigation_drops_a_load_that_has_not_started`] | record |
//! | LF3 | [`a_started_load_survives_a_refused_navigation`] | record |
//! | LF4 | [`a_load_issued_after_a_started_one_has_not_started`] | record |
//! | LF5 | [`a_refusal_with_no_load_pending_drops_nothing`] | record |
//! | PB1 | [`pushed_body_update_table`] | update |

use wolf_core::PreviewTheme;
use wolf_gnome::preview_ui::{pushed_body_update, DocumentUpdate, LoadInFlight, PreviewLoad};

/// The load of the body the view's document holds: source 7 at version 41.
const HELD: PreviewLoad = PreviewLoad {
    source_bufnr: 7,
    body_version: 41,
    theme: PreviewTheme::Traditional,
};

/// An edit of [`HELD`]'s source: the same buffer and theme at a newer version.
const EDITED: PreviewLoad = PreviewLoad {
    source_bufnr: 7,
    body_version: 42,
    theme: PreviewTheme::Traditional,
};

/// A theme change's full load of [`HELD`]'s body, handed to the view and not yet finished.
const THEME_LOAD: PreviewLoad = PreviewLoad {
    source_bufnr: 7,
    body_version: 41,
    theme: PreviewTheme::Modern,
};

/// Another source, buffer 23, as a reused preview pane switches to it.
const SWITCHED: PreviewLoad = PreviewLoad {
    source_bufnr: 23,
    body_version: 58,
    theme: PreviewTheme::Traditional,
};

/// The switch's own full load, of an older body of buffer 23, still in flight.
const SWITCH_LOAD: PreviewLoad = PreviewLoad {
    source_bufnr: 23,
    body_version: 57,
    theme: PreviewTheme::Traditional,
};

/// A record holding `load` as issued, and started when `started`.
fn in_flight(load: PreviewLoad, started: bool) -> LoadInFlight {
    let mut record = LoadInFlight::default();
    record.issue(load);
    if started {
        record.start();
    }
    record
}

#[test]
fn a_load_in_flight_is_pending_until_it_finishes() {
    let mut record = LoadInFlight::default();
    assert!(
        !record.is_pending(),
        "a default record must not be pending: pending, a view that was never handed a load \
         would take no pushed body at all"
    );
    record.issue(SWITCH_LOAD);
    assert!(
        record.is_pending(),
        "a record must be pending once a load is issued, or a body pushed during that load is \
         patched into the outgoing document"
    );
    assert_eq!(
        record.finish(),
        Some(SWITCH_LOAD),
        "`finish` must return the issued load, the body the view's document holds once it \
         finishes; another value records the wrong body as loaded"
    );
    assert!(
        !record.is_pending(),
        "the record must not be pending after `finish`: still pending, every later push is held \
         and the view never updates again"
    );
    assert_eq!(
        record.finish(),
        None,
        "a second `finish` must return nothing: a stray `Finished` with no load pending would \
         otherwise record a body the view's document does not hold"
    );
}

#[test]
fn a_refused_navigation_drops_a_load_that_has_not_started() {
    let mut record = in_flight(SWITCH_LOAD, false);
    assert!(
        record.refuse(),
        "a refusal before the load's `Started` must report that it dropped the load, which the \
         refused navigation cancelled with no event; `false` means nothing issues it again"
    );
    assert!(
        !record.is_pending(),
        "the dropped load must no longer be pending: still pending, the view waits for a \
         `Finished` that never comes and takes no body again"
    );
    assert_eq!(
        record.finish(),
        None,
        "after the drop, `finish` must return nothing, or a later `Finished` records the \
         cancelled load as the body the view holds"
    );
}

#[test]
fn a_started_load_survives_a_refused_navigation() {
    let mut record = in_flight(SWITCH_LOAD, true);
    assert!(
        !record.refuse(),
        "a refusal after the load's `Started` must keep the load and report no drop; `true` \
         reissues a load that is still running, and under a page whose navigation the pane \
         refuses, reissues it forever"
    );
    assert!(
        record.is_pending(),
        "the started load must stay pending after the refusal, or a body pushed before its \
         `Finished` is patched into the outgoing document"
    );
    assert_eq!(
        record.finish(),
        Some(SWITCH_LOAD),
        "the started load's `finish` must return it, since its `Finished` still arrives"
    );
}

#[test]
fn a_load_issued_after_a_started_one_has_not_started() {
    let mut record = in_flight(SWITCH_LOAD, true);
    assert_eq!(
        record.finish(),
        Some(SWITCH_LOAD),
        "premise: the first load finishes as issued"
    );
    record.issue(THEME_LOAD);
    assert!(
        record.refuse(),
        "a load issued after an earlier one started and finished must count as not started, so \
         a refusal before its own `Started` drops it; `false` means the earlier `Started` was \
         carried over, and the cancelled load is waited on forever"
    );
}

#[test]
fn a_refusal_with_no_load_pending_drops_nothing() {
    let mut record = LoadInFlight::default();
    assert!(
        !record.refuse(),
        "a refusal with no load pending must report no drop: `true` has the pane run a \
         catch-up for a load that never existed on every refused link"
    );
}

/// One row of [`pushed_body_update_table`].
struct Row {
    desc: &'static str,
    current: PreviewLoad,
    loaded: Option<PreviewLoad>,
    in_flight: LoadInFlight,
    fragment_pending: bool,
    want: Option<DocumentUpdate>,
}

#[test]
fn pushed_body_update_table() {
    let rows = [
        Row {
            desc: "row 1, an edit of the source the view holds with nothing in flight: an edit \
                   with no load in flight does not full-load",
            current: EDITED,
            loaded: Some(HELD),
            in_flight: LoadInFlight::default(),
            fragment_pending: false,
            want: Some(DocumentUpdate::InPlaceEligible),
        },
        Row {
            desc: "row 2, the same edit while an unstarted load is in flight: the body waits for \
                   that load's `Finished`",
            current: EDITED,
            loaded: Some(HELD),
            in_flight: in_flight(THEME_LOAD, false),
            fragment_pending: false,
            want: None,
        },
        Row {
            desc: "row 3, the same edit while a started load is in flight: the body still waits",
            current: EDITED,
            loaded: Some(HELD),
            in_flight: in_flight(THEME_LOAD, true),
            fragment_pending: false,
            want: None,
        },
        Row {
            desc: "row 4, a source switch with nothing in flight: a full load",
            current: SWITCHED,
            loaded: Some(HELD),
            in_flight: LoadInFlight::default(),
            fragment_pending: false,
            want: Some(DocumentUpdate::FullLoad),
        },
        Row {
            desc: "row 5, the same switch while its own load is in flight: no second load",
            current: SWITCHED,
            loaded: Some(HELD),
            in_flight: in_flight(SWITCH_LOAD, false),
            fragment_pending: false,
            want: None,
        },
        Row {
            desc: "row 6, an identical pair with nothing in flight: the view holds the body",
            current: HELD,
            loaded: Some(HELD),
            in_flight: LoadInFlight::default(),
            fragment_pending: false,
            want: None,
        },
        Row {
            desc: "row 7, a first load with nothing in flight: a full load",
            current: HELD,
            loaded: None,
            in_flight: LoadInFlight::default(),
            fragment_pending: false,
            want: Some(DocumentUpdate::FullLoad),
        },
    ];
    for row in rows {
        let got = pushed_body_update(row.current, row.loaded, row.in_flight, row.fragment_pending);
        assert_eq!(
            got, row.want,
            "{}: `pushed_body_update(current {:?}, loaded {:?}, in flight {:?}, fragment \
             pending {})` answered {got:?}, want {:?}. `Some` where `None` is wanted hands the \
             view a body it already holds or one a load in flight would lose; `None` where \
             `Some` is wanted leaves the view on an older body; `FullLoad` for an edit throws \
             the reader back to the top.",
            row.desc, row.current, row.loaded, row.in_flight, row.fragment_pending, row.want
        );
    }
}
