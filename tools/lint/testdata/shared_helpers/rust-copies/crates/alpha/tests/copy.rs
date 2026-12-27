//! A real-Neovim test that redefines shared helpers.

mod common;

fn char_key(c: char) -> u8 {
    c as u8
}

mod inner {
    pub fn enter_key() -> u8 {
        13
    }
}

pub(crate) async fn fresh_cwd() {}

fn deescape<T>(t: T) -> T {
    t
}

type Pair<T> = (T, T);
