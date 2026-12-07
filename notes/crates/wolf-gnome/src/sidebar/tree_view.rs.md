# `crates/wolf-gnome/src/sidebar/tree_view.rs`

Last verified at commit `c4d76e113e348d7e5df0ef75b90c1a2c9ad8068e`.

## Unbinding the current-file label

GTK does not order bind and unbind across recycled widgets. Collapsing a directory shifts rows up, so the same file is bound onto the surviving list item before the surplus one is unbound, and both carry that file's rel_path.

A blind `remove(&rel_path)` would delete the live registration the bind just made, leaving that row bold with no way to clear it — two bold rows until the next version advance. `gtk::Label`'s `PartialEq` is a glib pointer comparison, so comparing the mapped label against this widget is the only question that distinguishes them.

Under rule R1 the lookup borrow lives in its own statement and the removal takes a fresh one, so neither is held across a widget call.
