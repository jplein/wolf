//! A real-Neovim test declared by a one-line call.

mod common;

#[test]
fn live() {
    common::start();
}
