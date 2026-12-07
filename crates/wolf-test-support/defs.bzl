"""The `wolf_nvim_test` macro that declares a crate's real-Neovim integration test."""

load("@crates//:defs.bzl", "all_crate_deps")
load("@rules_rust//rust:defs.bzl", "rust_test")

# The tests a real-Neovim target runs at once. Bazel runs up to a test target per CPU at once,
# and libtest a test per CPU by default. See crates/wolf-test-support/README.md#test-threads
NVIM_TEST_THREADS = 4

def wolf_nvim_test(name, size = "small", data = [], env = {}, deps = [], **kwargs):
    """Declares `tests/<name>.rs` of the calling package as a `rust_test` against a real Neovim.

    The test is compiled with `tests/common/mod.rs`, tagged `no-sandbox`, and staged with the
    pinned nvim tree and `init.lua`, which `WOLF_NVIM_BIN`, `WOLF_TEST_NVIM_DIR` and
    `WOLF_TEST_INIT_LUA` name. `RUST_TEST_THREADS` caps the tests it runs at once at
    `NVIM_TEST_THREADS`. It links the package's own library, named for its crate,
    `wolf_test_support`, and the package's normal and dev crate deps.

    Args:
        name: the target name and the stem of the test file under `tests/`.
        size: the Bazel test size.
        data: further runfiles, each named by a `$(rootpath)` in `env`.
        env: further variables, added to those above; one of the same name replaces it.
        deps: further deps, such as a workspace crate the test names directly.
        **kwargs: passed to `rust_test`, such as `env_inherit`.
    """
    test_env = {
        "RUST_TEST_THREADS": str(NVIM_TEST_THREADS),
        # Ignored by the harness, which trusts only an absolute value; see
        # `resolve.rs::resolve_nvim_bin`.
        "WOLF_NVIM_BIN": "$(rootpath //bazel/nvim:nvim_tree)/nvim/bin/nvim",
        "WOLF_TEST_INIT_LUA": "$(rootpath //runtime/nvim:init.lua)",
        "WOLF_TEST_NVIM_DIR": "$(rootpath //bazel/nvim:nvim_tree)",
    }
    test_env.update(env)
    rust_test(
        name = name,
        srcs = ["tests/common/mod.rs", "tests/%s.rs" % name],
        crate_root = "tests/%s.rs" % name,
        # Spawning nvim fails under the macOS build sandbox; `no-sandbox`, unlike `local`, keeps
        # test-result caching.
        tags = ["no-sandbox"],
        size = size,
        edition = "2021",
        # init.lua is staged for the reason `resolve.rs::init_lua_path` gives.
        data = ["//bazel/nvim:nvim_tree", "//runtime/nvim:init.lua"] + data,
        env = test_env,
        # `normal = True` too, as Cargo gives an integration test: crate_universe leaves tempfile,
        # both a normal and a dev dep, out of the dev map.
        deps = [
            ":" + native.package_name().split("/")[-1].replace("-", "_"),
            "//crates/wolf-test-support:wolf_test_support",
        ] + deps + all_crate_deps(normal = True, normal_dev = True),
        **kwargs
    )
