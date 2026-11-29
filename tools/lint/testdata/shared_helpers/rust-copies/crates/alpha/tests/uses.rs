//! A real-Neovim test that calls the shared helpers and defines only names of its own.

mod common;

// fn char_key( lives in common
#[test]
fn uses() {
    let _ = common::char_key('a');
}

fn local_key() {}

fn deescaped() {}

fn method() {}

fn poll_frame() {}
