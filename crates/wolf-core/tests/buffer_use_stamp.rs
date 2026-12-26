//! Integration tests of the buffer picker's order against a real, hermetic Neovim: each buffer
//! takes a use stamp by `specs/init-lua-contract.md#the-use-stamp`, and `rank_buffers` orders
//! `list_buffers()` by it, greatest first.
//!
//! The cases cover three switches through `switch_buffer` with no pause between them, each
//! leaving the buffer switched to at row 0 and the one before it at row 1; `:badd` and
//! `bufload()`, which leave the order as it was; a move to another window and a bind into a
//! window that is not current; and that bind while Neovim is in Insert mode, which ranks the
//! bound buffer ahead of the current one until Normal mode stamps the current buffer again.
//!
//! ## Premises about the components
//!
//! - `list_buffers()` is a request rather than queued input, so a case reads it only once the
//!   snapshot shows what the input before it did: a window's buffer, or Neovim's mode.
//! - A probe typed through the input pump runs behind the input queued before it, so a value
//!   read through it after a typed line sees Neovim's state after that line.

mod common;

use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use common::{
    ch, edit_in, ex_command, focus_pane_now, key, pane_window, poll_until, probe_values,
    split_by_op, start_panes, FlushWaiter,
};
use wolf_core::{rank_buffers, Key, SplitOrientation, WolfCore};

/// A `max` that truncates no case's rows.
const ROWS_MAX: usize = 100;

/// The files the cases open.
const P: &str = "p.txt";
const Q: &str = "q.txt";
const R: &str = "r.txt";

/// Writes [`P`], [`Q`] and [`R`] into `cwd`, each holding its own name.
fn write_files(cwd: &Path) {
    for name in [P, Q, R] {
        fs::write(cwd.join(name), format!("{name}\n")).expect("premise: write a case's file");
    }
}

/// The number of the listed buffer named `name`.
fn bufnr_of(core: &WolfCore, name: &str) -> i64 {
    core.list_buffers()
        .into_iter()
        .find(|b| Path::new(&b.name).file_name() == Some(OsStr::new(name)))
        .unwrap_or_else(|| panic!("premise: Neovim lists no buffer named {name}"))
        .bufnr
}

/// The display of each empty-query row `rank_buffers` gives over `list_buffers()`, in order.
fn ranked_names(core: &WolfCore, cwd: &Path) -> Vec<String> {
    rank_buffers(&core.list_buffers(), Some(cwd), "", ROWS_MAX)
        .into_iter()
        .map(|row| row.display)
        .collect()
}

/// Rows 0 and 1 of `rows`, or fewer when it holds fewer.
fn top_two(rows: &[String]) -> Vec<&str> {
    rows.iter().take(2).map(String::as_str).collect()
}

/// Polls until the snapshot shows window `win` holding buffer `bufnr`.
fn wait_for_window_buffer(core: &WolfCore, waiter: &FlushWaiter, win: i64, bufnr: i64) {
    poll_until(
        waiter,
        &format!("window {win} to show buffer {bufnr} in the snapshot"),
        || core.read_snapshot().win_buffers.get(&win).map(|b| b.bufnr),
        |shown| *shown == Some(bufnr),
    );
}

/// Polls until the snapshot's cursor mode is named `name`, such as `insert`.
fn wait_for_cursor_mode(core: &WolfCore, waiter: &FlushWaiter, name: &str) {
    poll_until(
        waiter,
        &format!("Neovim's cursor mode to be {name}"),
        || {
            let snap = core.read_snapshot();
            snap.mode_infos
                .get(snap.cursor.mode_idx)
                .map(|mode| mode.name.clone())
        },
        |mode| mode.as_deref() == Some(name),
    );
}

#[test]
fn each_switch_ranks_the_current_buffer_first_and_the_one_before_second() {
    let (core, waiter, cwd, layout) = start_panes();
    write_files(&cwd);
    let first = layout.active.expect("premise: a first pane is active");
    let win = pane_window(&layout, first);
    edit_in(&core, &waiter, win, P);
    edit_in(&core, &waiter, win, Q);
    let (p, q) = (bufnr_of(&core, P), bufnr_of(&core, Q));

    for (to, now, before) in [(p, P, Q), (q, Q, P), (p, P, Q)] {
        core.switch_buffer(win, to);
        wait_for_window_buffer(&core, &waiter, win, to);
        let rows = ranked_names(&core, &cwd);
        assert_eq!(
            top_two(&rows),
            [now, before],
            "after switching window {win} to {now} from {before} with no pause, rows 0 and 1 \
             must be {now} and {before}: both front-ends open the picker on row 1, so a bare \
             Enter must go back to {before}. Rows were {rows:?}"
        );
    }
}

#[test]
fn badd_and_bufload_leave_the_order_as_it_was() {
    let (core, waiter, cwd, layout) = start_panes();
    write_files(&cwd);
    let first = layout.active.expect("premise: a first pane is active");
    let win = pane_window(&layout, first);
    edit_in(&core, &waiter, win, P);
    edit_in(&core, &waiter, win, Q);
    let probe_dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = probe_dir.path().join("probe.out");
    let mut expected = ranked_names(&core, &cwd);
    expected.push(R.to_owned());

    ex_command(&core, &format!("badd {R}"));
    let listed = probe_values(&core, &[&format!("buflisted('{R}')")], &probe);
    assert_eq!(listed, ["1"], "premise: `:badd {R}` must list {R}");
    let rows = ranked_names(&core, &cwd);
    assert_eq!(
        rows, expected,
        "`:badd {R}` must list it after every stamped buffer and move none of them: a buffer \
         that has no stamp ranks last"
    );

    ex_command(&core, &format!("call bufload(bufnr('{R}'))"));
    let loaded = probe_values(&core, &[&format!("bufloaded('{R}')")], &probe);
    assert_eq!(loaded, ["1"], "premise: `bufload()` must load {R}");
    let rows = ranked_names(&core, &cwd);
    assert_eq!(
        rows, expected,
        "`bufload()` must leave the order as `:badd` left it: it loads {R} in Neovim's autocmd \
         window, which takes no stamp"
    );
}

#[test]
fn a_move_ranks_its_buffer_first_and_a_bind_elsewhere_second() {
    let (core, waiter, cwd, layout) = start_panes();
    write_files(&cwd);
    let first = layout.active.expect("premise: a first pane is active");
    let w1 = pane_window(&layout, first);
    edit_in(&core, &waiter, w1, R);
    edit_in(&core, &waiter, w1, Q);
    let (second, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let w2 = pane_window(&layout, second);
    edit_in(&core, &waiter, w2, P);

    focus_pane_now(&core, &waiter, first);
    let rows = ranked_names(&core, &cwd);
    assert_eq!(
        top_two(&rows),
        [Q, P],
        "a move from window {w2}, showing {P}, to window {w1}, showing {Q}, must rank {Q} first \
         and {P} second. Rows were {rows:?}"
    );

    let r = bufnr_of(&core, R);
    core.switch_buffer(w2, r);
    wait_for_window_buffer(&core, &waiter, w2, r);
    let rows = ranked_names(&core, &cwd);
    assert_eq!(
        top_two(&rows),
        [Q, R],
        "binding {R} into window {w2}, which is not current, must rank the current {Q} first and \
         {R} second, ahead of {P}, which that window showed. Rows were {rows:?}"
    );
}

#[test]
fn in_insert_mode_a_bind_elsewhere_ranks_first_until_normal_mode() {
    let (core, waiter, cwd, layout) = start_panes();
    write_files(&cwd);
    let first = layout.active.expect("premise: a first pane is active");
    let w1 = pane_window(&layout, first);
    edit_in(&core, &waiter, w1, R);
    edit_in(&core, &waiter, w1, Q);
    let (second, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let w2 = pane_window(&layout, second);
    edit_in(&core, &waiter, w2, P);
    let r = bufnr_of(&core, R);

    core.send_input(ch('i'));
    wait_for_cursor_mode(&core, &waiter, "insert");
    core.switch_buffer(w1, r);
    wait_for_window_buffer(&core, &waiter, w1, r);
    let rows = ranked_names(&core, &cwd);
    assert_eq!(
        top_two(&rows),
        [R, P],
        "binding {R} into window {w1} while window {w2}, showing {P}, is in Insert mode must rank \
         {R} first and {P} second: Insert mode stamps no current buffer. Rows were {rows:?}"
    );

    core.send_input(key(Key::Esc));
    wait_for_cursor_mode(&core, &waiter, "normal");
    let rows = ranked_names(&core, &cwd);
    assert_eq!(
        top_two(&rows),
        [P, R],
        "leaving Insert mode in window {w2} must rank its {P} first again and {R} second. Rows \
         were {rows:?}"
    );
}
