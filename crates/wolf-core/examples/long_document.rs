//! Prints the long document [`generate`] writes, of the line count its one argument gives or of
//! [`DEFAULT_LINES`], for a command that loads it in a web view, as `tools/page-cost.sh` does:
//!
//! ```text
//! # Linux, in the flake devShell
//! cargo run --locked -p wolf-core --example long_document -- 300
//! # macOS
//! bazel run //crates/wolf-core:long_document -- 300
//! ```
//!
//! It exits `2` when the argument is no line count, and `1` when stdout takes no more.

use std::io::Write;

use wolf_core::markdown::long_document::{generate, DEFAULT_LINES};

fn main() {
    let lines = match std::env::args().nth(1) {
        None => DEFAULT_LINES,
        Some(arg) => arg.parse().unwrap_or_else(|_| {
            eprintln!("long_document: {arg:?} is not a line count");
            std::process::exit(2);
        }),
    };
    let mut out = std::io::stdout().lock();
    if out
        .write_all(generate(lines).as_bytes())
        .and_then(|()| out.flush())
        .is_err()
    {
        std::process::exit(1);
    }
}
