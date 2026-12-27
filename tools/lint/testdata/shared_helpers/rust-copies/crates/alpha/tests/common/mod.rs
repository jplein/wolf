//! The shared harness of crate alpha.

pub fn char_key(c: char) -> u8 {
    c as u8
}

pub(crate) fn enter_key() -> u8 {
    13
}

pub type Pair<T> = (T, T);

pub struct Probe;

impl Probe {
    pub fn method(&self) {}
}

use wolf_test_support::poll_frame;

#[rustfmt::skip]
pub use wolf_test_support::{
    deescape, fresh_cwd,
    DEFAULT_COLS, ScratchDir,
};
