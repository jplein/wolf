//! A real-Neovim test whose call sits in the other crate's BUILD file.

mod common;

#[test]
fn shared() {
    common::start();
}
