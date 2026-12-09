//! The pane tree's widgets: the right-leaning chain of `gtk::Paned` core's published tree
//! renders as ([`crate::layout`]), the drawer's vertical paned, and the [`DividerGuard`] that
//! ties each divider to the published weights or to the published drawer share.
//!
//! ## Layout persistence
//!
//! A user's DIVIDER DRAG feeds the save half of [`super`]'s "Layout persistence".
//! [`install_paned_position`] sends the dragged position to core as a `PaneOp::Resize` of its
//! pair, and the drawer's divider sends `PaneOp::ResizeDrawer`. The drag reaches the saved
//! state through the published layout the gather encodes, and survives the next
//! re-allocation because every paned re-derives its position from what core published.
//!
//! Those divider closures capture the tab's core cell rather than a `Weak<PaneInner>`, and
//! that is deliberate. The core is all they need, and a `WolfCore` holds no widget, so the
//! ownership edges run `PaneInner` -> `container` -> paned -> closure -> core with none back
//! to `PaneInner` — there is no cycle to break and no upgrade that can fail mid-drag. Do not
//! "correct" it to a `Weak`.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use wolf_core::{LayoutNode, PaneOp, SplitOrientation, WolfCore};

use crate::drawer::DrawerShare;
use crate::geometry;
use crate::layout::{self, PaneId};
use crate::tab_view::CoreCell;

use super::PaneWidgets;

/// What the widget builders need besides the layout they are walking: the bound
/// panes to reuse a `DrawingArea` from, and the tab's core every divider closure
/// reads its fraction from and sends its drag to.
///
/// One value rather than two parameters, following the `GridTarget` precedent —
/// it keeps [`build_chain`] under clippy's argument-count threshold without an
/// `#[allow]`.
pub(super) struct BuildCtx<'a> {
    /// The per-pane widgets, keyed by [`PaneId`].
    pub(super) panes: &'a HashMap<PaneId, PaneWidgets>,
    /// The tab's core, shared into every divider closure.
    pub(super) core: &'a CoreCell,
}

/// Recursively builds the GTK widget for a published [`LayoutNode`], reusing each leaf's
/// `DrawingArea` by id. Returns `None` for a leaf whose pane is not (yet) bound. An
/// n-ary split is rendered as a RIGHT-LEANING chain of binary `gtk::Paned`s (see
/// [`build_chain`]).
///
/// `path` is this node's address in the tree — the root-to-here list of child
/// indices, `&[]` at the root — which is what lets each paned name the divider it
/// is, in the coordinates [`layout::divider_fraction`] and `PaneOp::Resize` speak.
pub(super) fn build_layout_widget(
    layout: &LayoutNode,
    ctx: &BuildCtx<'_>,
    path: &[usize],
) -> Option<gtk::Widget> {
    match layout {
        // The HOST, never the bare `area`: the web view is the host's overlay child,
        // so parenting the host is what carries a live preview through a rebuild.
        LayoutNode::Leaf(id) => ctx
            .panes
            .get(id)
            .map(|p| p.host.clone().upcast::<gtk::Widget>()),
        LayoutNode::Split {
            orientation,
            children,
            ..
        } => {
            // SplitOrientation::Vertical (side by side) -> a HORIZONTAL gtk::Paned
            // (children left/right); Horizontal (stacked) -> a VERTICAL paned.
            let gtk_orient = match orientation {
                SplitOrientation::Vertical => gtk::Orientation::Horizontal,
                SplitOrientation::Horizontal => gtk::Orientation::Vertical,
            };
            build_chain(gtk_orient, children, ctx, path, 0)
        }
    }
}

/// Renders the `children` of one n-ary split as a RIGHT-LEANING chain of binary
/// `gtk::Paned`s: the first child is the `start` child of a paned whose `end` child
/// is the chain over the remaining children. Unbound leaves are skipped: a `None`
/// start collapses to the end chain and vice versa.
///
/// `path` addresses the SPLIT being rendered and `boundary` counts how many of its
/// children this recursion has already peeled off, so the paned built here IS the
/// divider `(path, boundary)` — the identity [`layout::divider_fraction`] and
/// `PaneOp::Resize` take. `children` is the split's suffix `[boundary..]`, and the
/// fraction that divider sits at is its head's share of that suffix
/// ([`layout::divider_fraction`]): each divider governs its head child against
/// everything the chain nests beneath it, not against the adjacent sibling. Equal
/// thirds therefore give an outer 1/3 divider over an inner 1/2 one.
///
/// No position is set here, and the split's weights are deliberately not a
/// parameter. A paned has no travel before its first allocation, so the only honest
/// position is the one [`install_paned_position`] derives from the published weights on
/// each `max-position` notify — the first of which arrives with that allocation.
fn build_chain(
    gtk_orient: gtk::Orientation,
    children: &[LayoutNode],
    ctx: &BuildCtx<'_>,
    path: &[usize],
    boundary: usize,
) -> Option<gtk::Widget> {
    if children.len() == 1 {
        return build_layout_widget(&children[0], ctx, &child_path(path, boundary));
    }

    let start = build_layout_widget(&children[0], ctx, &child_path(path, boundary));
    let end = build_chain(gtk_orient, &children[1..], ctx, path, boundary + 1);

    let (start, end) = match (start, end) {
        (Some(start), Some(end)) => (start, end),
        // One side is entirely unbound: collapse to whichever side has a widget.
        (start, end) => return start.or(end),
    };

    let paned = gtk::Paned::new(gtk_orient);
    paned.set_hexpand(true);
    paned.set_vexpand(true);
    paned.set_shrink_start_child(false);
    paned.set_shrink_end_child(false);
    paned.set_start_child(Some(&start));
    paned.set_end_child(Some(&end));
    // `gtk_orient`, not a read-back `paned.orientation()`: the axis is decided here, so passing it
    // down keeps one source of truth.
    install_paned_position(&paned, gtk_orient, ctx.core, path.to_vec(), boundary);
    Some(paned.upcast::<gtk::Widget>())
}

/// A paned's own extent along the axis its divider travels: `width()` for a
/// horizontal paned, `height()` for a vertical one.
///
/// This is what a divider fraction is a proportion OF (see
/// [`geometry::divider_position`]), and it is deliberately not `max_position`: that
/// excludes the handle and the end child's minimum, so scaling by it makes a fresh
/// equal-weight split come out lopsided by exactly that minimum.
fn paned_span(paned: &gtk::Paned, axis: gtk::Orientation) -> i32 {
    match axis {
        gtk::Orientation::Vertical => paned.height(),
        _ => paned.width(),
    }
}

/// The path of child `index` under the split addressed by `path`.
fn child_path(path: &[usize], index: usize) -> Vec<usize> {
    let mut out = Vec::with_capacity(path.len() + 1);
    out.extend_from_slice(path);
    out.push(index);
    out
}

/// The per-paned state the two divider closures share.
///
/// On a resize GTK rescales and clamps the position and queues `position`, then
/// `max-position`, in one notify freeze, and GLib dispatches a frozen queue in REVERSE.
/// So the `max-position` re-apply runs first and re-arms `last_max` and `last_span` at
/// the new values, and GTK's queued `position` notify then passes them. `last_position`
/// is what refuses it: without it a clamp is sent as a drag, and a grow after a
/// shrink that clamped no longer returns the share or weight the user left.
pub(super) struct DividerGuard {
    /// Set around this module's own `set_position` calls. `set_position` emits
    /// `notify::position` SYNCHRONOUSLY, so without it the re-apply would read its
    /// own write back as a user drag.
    applying: Cell<bool>,
    /// The `max-position` the last re-apply ran against. A `notify::position` whose
    /// maximum has moved since is one GTK produced while re-allocating, ahead of the
    /// re-apply. It does not refuse the clamp of a resize, whose notify GLib
    /// dispatches after the re-apply has re-armed it.
    last_max: Cell<i32>,
    /// The paned's SPAN at the last re-apply, alongside `last_max`. The span is what
    /// [`geometry::divider_position`] scales by, so a `notify::position` whose span
    /// has moved is one GTK produced mid-resize and would read back as a fraction of
    /// an extent the re-apply never used.
    last_span: Cell<i32>,
    /// The position the share or weight accounts for: the last re-apply's, or the last
    /// accepted drag's. A `notify::position` at it changes nothing a drag could have,
    /// and it is the one GTK's queued notify reports after the re-apply.
    last_position: Cell<i32>,
}

impl DividerGuard {
    /// A guard that has applied nothing yet, so no `notify::position` reads as a drag.
    fn new() -> Rc<Self> {
        Rc::new(Self {
            applying: Cell::new(false),
            last_max: Cell::new(0),
            last_span: Cell::new(0),
            last_position: Cell::new(0),
        })
    }

    /// Sets `position` as this module's own write, arming the staleness gate at the
    /// `max` and `span` it was derived against and at the position GTK then holds.
    fn apply(&self, p: &gtk::Paned, max: i32, span: i32, position: i32) {
        self.last_max.set(max);
        self.last_span.set(span);
        self.applying.set(true);
        p.set_position(position);
        self.applying.set(false);
        self.last_position.set(p.position());
    }

    /// The span a `notify::position` was a user drag against, or `None` for this
    /// module's own write, a notify GTK produced mid-resize, or one at the position the
    /// share or weight already accounts for. An accepted drag's position is recorded
    /// before the caller writes it, so the caller writes nothing else first.
    ///
    /// The span joins `max` in the staleness gate because a position is read back as a
    /// proportion of it: a notify mid-resize would store a fraction of an extent the
    /// re-apply never used.
    fn drag_span(&self, p: &gtk::Paned, axis: gtk::Orientation) -> Option<i32> {
        if self.applying.get() {
            return None;
        }
        let position = p.position();
        if position == self.last_position.get() {
            return None;
        }
        let max = p.max_position();
        let span = paned_span(p, axis);
        if max <= 0 || max != self.last_max.get() || span != self.last_span.get() {
            return None;
        }
        self.last_position.set(position);
        Some(span)
    }
}

/// Ties one `gtk::Paned` to the divider `(path, boundary)` of core's published tree, in
/// both directions.
///
/// **Layout to widget.** On every `max-position` notify the divider's position is
/// re-derived from the published weights ([`layout::divider_fraction`]). Re-applying on
/// every notify rather than once is load-bearing: the nested multi-pass allocation reports
/// an intermediate maximum before settling, and a window or container resize changes it
/// again, so re-deriving each time is what converges and keeps every child a proportional,
/// non-collapsed size. Reading the LIVE layout each time (rather than a ratio captured when
/// the widget was built) is what makes a drag survive that re-apply, and what moves a
/// divider the user did not touch back to its weights after a drag of another.
///
/// **Widget to layout.** A `notify::position` that is not this module's own write,
/// whose `max-position` and SPAN have both held still, and whose position is not the
/// one the weights already account for, is a user drag. Its head's share of the suffix
/// becomes core's pair fraction ([`layout::pair_fraction`]) and goes to core as one
/// `PaneOp::Resize`, which moves the adjacent pair alone and keeps each side at its
/// smallest pane; the paned then takes the position core kept. The last test refuses the
/// clamp GTK queues on a resize (see [`DividerGuard`]), so a weight survives it. The span
/// is the quantity [`geometry::divider_position`] scales by, so it belongs in that staleness
/// gate beside the maximum rather than being trusted to move with it — a resize can change
/// one without the other.
///
/// Two rules here are not stylistic:
///
/// - The `applying` check comes BEFORE any core borrow. `set_position` emits
///   `notify::position` synchronously, so the re-apply re-enters this handler. Every borrow
///   is taken and dropped in its own statement, per the crate's borrow discipline.
/// - The drag rebuilds NOTHING — no [`super::PaneInner::rebuild_pane_area`], no
///   redraw, no snapshot request. A rebuild destroys every paned, including the one
///   holding the live gesture, and a layout whose weights alone changed rebuilds none.
fn install_paned_position(
    paned: &gtk::Paned,
    axis: gtk::Orientation,
    core: &CoreCell,
    path: Vec<usize>,
    boundary: usize,
) {
    let guard = DividerGuard::new();

    {
        let core = core.clone();
        let guard = guard.clone();
        let path = path.clone();
        paned.connect_notify_local(Some("max-position"), move |p, _| {
            let Some(fraction) = published_fraction(&core, &path, boundary) else {
                return;
            };
            reapply_divider(p, axis, &guard, fraction);
        });
    }

    {
        let core = core.clone();
        paned.connect_notify_local(Some("position"), move |p, _| {
            // Before any borrow: this notify can arrive synchronously from the re-apply's own
            // `set_position`, which `drag_span` refuses first.
            let Some(span) = guard.drag_span(p, axis) else {
                return;
            };
            let Some(head) = geometry::divider_span_fraction(p.position(), span) else {
                return;
            };
            send_resize(&core, &path, boundary, head);
            // Core keeps each side of the pair at its smallest pane, so the paned takes what it kept.
            if let Some(fraction) = published_fraction(&core, &path, boundary) {
                reapply_divider(p, axis, &guard, fraction);
            }
        });
    }
}

/// Where the paned `(path, boundary)` sits in core's published layout, as a fraction of its
/// span; `None` with no core, no tree, or no such divider.
fn published_fraction(core: &CoreCell, path: &[usize], boundary: usize) -> Option<f64> {
    // Its own statement: the borrow must be gone before any GTK call.
    let published = core.borrow().as_ref().map(WolfCore::pane_layout)?;
    layout::divider_fraction(published.root.as_ref()?, path, boundary)
}

/// Sends core the `PaneOp::Resize` that leaves the paned `(path, boundary)` at `head`, its
/// child's share of the suffix, converted to the pair fraction core takes.
fn send_resize(core: &CoreCell, path: &[usize], boundary: usize, head: f64) {
    let core_ref = core.borrow();
    let Some(core) = core_ref.as_ref() else {
        return;
    };
    let published = core.pane_layout();
    let Some(root) = published.root.as_ref() else {
        return;
    };
    let Some(fraction) = layout::pair_fraction(root, path, boundary, head) else {
        return;
    };
    core.pane_op(PaneOp::Resize {
        path: path.to_vec(),
        boundary,
        fraction,
    });
}

/// Sets the paned to `fraction` of its span against its current limits. A no-op before the
/// paned's first allocation, so it arms no staleness gate.
fn reapply_divider(p: &gtk::Paned, axis: gtk::Orientation, guard: &DividerGuard, fraction: f64) {
    let max = p.max_position();
    let span = paned_span(p, axis);
    if max <= 0 || span <= 0 {
        return;
    }
    let position = geometry::divider_position(p.min_position(), max, span, fraction);
    guard.apply(p, max, span, position);
}

/// The drawer's divider: a vertical `gtk::Paned` with `editor` (the tree's widget) as
/// its start child and `drawer` (the drawer's host) as its end child, its position tied
/// to the tab's published share by [`install_drawer_divider`].
///
/// Neither child shrinks below its request, which is what holds both at
/// [`super::PaneInner::make_pane_area`]'s pane floor: the drawer's limits are the tree
/// dividers' own, through GTK's `[min_position, max_position]`.
pub(super) fn build_drawer_paned(
    editor: &gtk::Widget,
    drawer: &gtk::Widget,
    core: &CoreCell,
) -> (gtk::Paned, Rc<DividerGuard>) {
    let paned = gtk::Paned::new(gtk::Orientation::Vertical);
    paned.set_hexpand(true);
    paned.set_vexpand(true);
    paned.set_shrink_start_child(false);
    paned.set_shrink_end_child(false);
    paned.set_start_child(Some(editor));
    paned.set_end_child(Some(drawer));
    let guard = install_drawer_divider(&paned, core);
    (paned, guard)
}

/// Ties the drawer's paned to the tab's published drawer share in both directions, under
/// the rules [`install_paned_position`] gives for a tree divider: the share takes the
/// weights' place, and a drag sends `PaneOp::ResizeDrawer` rather than a resize of a pair.
///
/// Every `max-position` notify re-derives the position from the published share, so a
/// resize keeps the drawer's share and a drag is never snapped back. A `notify::position`
/// that [`DividerGuard::drag_span`] calls a drag goes to core, and the paned then takes the
/// share core kept; it rebuilds nothing, as a tree divider's drag does not. `drag_span`
/// refuses the clamp GTK queues on a shrink, so a grow back returns the share the user
/// dragged to.
fn install_drawer_divider(paned: &gtk::Paned, core: &CoreCell) -> Rc<DividerGuard> {
    let guard = DividerGuard::new();
    {
        let guard = guard.clone();
        let core = core.clone();
        paned.connect_notify_local(Some("max-position"), move |p, _| {
            if let Some(share) = published_share(&core) {
                reapply_drawer_divider(p, &guard, share);
            }
        });
    }
    {
        let guard = guard.clone();
        let core = core.clone();
        paned.connect_notify_local(Some("position"), move |p, _| {
            let Some(span) = guard.drag_span(p, gtk::Orientation::Vertical) else {
                return;
            };
            let Some(mut share) = published_share(&core) else {
                return;
            };
            share.drag_to(p.position(), span);
            send_drawer_share(&core, share);
            if let Some(share) = published_share(&core) {
                reapply_drawer_divider(p, &guard, share);
            }
        });
    }
    guard
}

/// The drawer share core last published, or `None` with no core.
fn published_share(core: &CoreCell) -> Option<DrawerShare> {
    let share = core
        .borrow()
        .as_ref()
        .map(|c| c.pane_layout().drawer_share)?;
    Some(DrawerShare::restored(share))
}

/// Sends core `share` as the drawer's share (`PaneOp::ResizeDrawer`).
fn send_drawer_share(core: &CoreCell, share: DrawerShare) {
    if let Some(core) = core.borrow().as_ref() {
        core.pane_op(PaneOp::ResizeDrawer(share.get()));
    }
}

/// Sets the drawer's paned to `share`'s position against its current limits and span.
/// A no-op before the paned's first allocation, so it arms no staleness gate.
pub(super) fn reapply_drawer_divider(p: &gtk::Paned, guard: &DividerGuard, share: DrawerShare) {
    let max = p.max_position();
    let span = paned_span(p, gtk::Orientation::Vertical);
    if max <= 0 || span <= 0 {
        return;
    }
    guard.apply(p, max, span, share.position(p.min_position(), max, span));
}
