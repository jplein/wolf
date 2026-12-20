# wolf-test-support/src

The harness's modules. The crate-level view, who consumes it and how, is in [`../README.md`](../README.md).

## Conventions

- The modules are private, and `lib.rs` re-exports every public item flat at the crate root, so a consumer's `pub use wolf_test_support::{…}` names no module.
- The rules a test follows are in the docs of the items they govern: `config_in`, the state-dir funnel every `CoreConfig` goes through; `nvim_bin_or_skip`, which a test that starts a core without one calls first, and what a skipping test returns; `FlushWaiter::wait_for_initial_flush`, the wait after `WolfCore::start`; `FlushWaiter::wait_for_flush`, whose `send` closure sends the input it waits for; and `pin_default_shell`.
- The rules for what a test runs are in the docs of `write_executable`, through which a test writes it; `link_executable`, through which a test links a built binary to the one copy every test process shares; and `clone_executable`, through which a test on macOS clones a built binary whose metadata it reads.
- A state-isolation guard re-executes its own binary under a scratch `HOME`, through `reexec.rs`, because `HOME` and `WOLF_STATE_DIR` cannot be rewritten inside a running test binary: `setenv` races other threads, and the harness publishes once per binary.
