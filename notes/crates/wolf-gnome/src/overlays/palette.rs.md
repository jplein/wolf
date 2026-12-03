# `crates/wolf-gnome/src/overlays/palette.rs`

Last verified at commit `c4d76e113e348d7e5df0ef75b90c1a2c9ad8068e`.

## No hardcoded Deferred row

The Deferred class is covered in the classification table by the `undispatched_probe()` row, which resolves from the registry and so cannot go stale, and totally by `every_registered_command_is_classified_by_the_palette`. A hardcoded Deferred row adds no coverage and goes red the day someone ships the feature it names, which is a false alarm. `HideApplication` stays hardcoded because NoGnomeEquivalent means the command will never be implemented, so that row cannot go stale.
