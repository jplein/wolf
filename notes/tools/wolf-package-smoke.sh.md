# `tools/wolf-package-smoke.sh`

Last verified at commit `e2cf472000523cca4588fa2fe03fc04fba7b0acc`.

## Why this script exists

A green `cargo test` says nothing about `$out/bin/wolf-gnome` or the `wolf` package's `$out/bin/wolf`: the checkout binary and the store binary are different artifacts making different claims. The script builds each package and runs its ignored tests. The tests that assert about the store artifact need a built store path, which no ordinary `cargo test` can produce, so they are ignored. An ignored test is honest when every command that runs it establishes its precondition first, as this script and the Linux gate's package steps do.

The precondition is `WOLF_PACKAGE_OUT` for `wolf-gnome`, and `WOLF_PACKAGE_WOLF_OUT` for `wolf`: each the derivation's `$out` root and never the binary inside it. The suites derive the binary from it themselves, so the path and the binary cannot name different builds. Each resolved store path is printed before its tests run, because it is the subject of the evidence: a recorded run that does not name it is a run about an unknown artifact.

The script re-roots itself on the repository root, so it runs from anywhere. Its `nix develop` calls need that: the shellHook generates `FONTCONFIG_FILE` from `$PWD/crates/wolf-gnome/testdata/fonts.conf`, so a shell entered elsewhere has no template and none of the font pinning the smokes rest on.

Do not run it while another `cargo test` is in flight. Each run sizes its cage slots for the whole host, so two at once oversubscribe it and stretch the scenarios' fixed settles, which reads as scattered flakes rather than as the overload it is.
