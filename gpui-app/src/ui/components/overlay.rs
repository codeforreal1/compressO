//! Choose the popup surface after layout, before GPUI defers the anchored draw.
use gpui_kit::{
    anchored, deferred, px, Anchor, App, Bounds, Deferred, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Point, Size, Window,
};

use gpui_kit::{Context, EntityId, Global, WindowId};
use std::{
    cell::Cell,
    collections::HashMap,
    rc::{Rc, Weak},
};

/// A window owns one transient popup at a time. Weak references let unmounted
/// triggers disappear without keeping their views or window alive.
#[derive(Default)]
struct ActivePopups(HashMap<WindowId, ActivePopup>);
impl Global for ActivePopups {}

struct ActivePopup {
    visible: Weak<Cell<bool>>,
    owner: EntityId,
    tooltip: bool,
}

#[derive(Clone, Default)]
pub(super) struct PopupState(Rc<Cell<bool>>);

impl PopupState {
    pub(super) fn is_open(&self) -> bool {
        self.0.get()
    }

    pub(super) fn close(&self) {
        self.0.set(false);
    }

    pub(super) fn toggle<T: 'static>(&self, window: &Window, cx: &mut Context<T>) {
        if self.is_open() {
            self.close();
        } else {
            self.open(window, cx, false);
        }
    }

    pub(super) fn open<T: 'static>(&self, window: &Window, cx: &mut Context<T>, tooltip: bool) {
        let id = window.window_handle().window_id();
        let owner = cx.entity_id();
        let active = &mut cx.default_global::<ActivePopups>().0;
        active.retain(|_, popup| popup.visible.strong_count() > 0);
        // Hovering another trigger must never displace an interactive menu.
        if tooltip
            && active
                .get(&id)
                .is_some_and(|p| !p.tooltip && p.visible.upgrade().is_some_and(|v| v.get()))
        {
            return;
        }
        dismiss(window, cx);
        self.0.set(true);
        cx.default_global::<ActivePopups>().0.insert(
            id,
            ActivePopup {
                visible: Rc::downgrade(&self.0),
                owner,
                tooltip,
            },
        );
    }
}

pub(super) fn dismiss(window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    if let Some(popup) = cx.default_global::<ActivePopups>().0.remove(&id) {
        if popup.visible.upgrade().is_some_and(|v| v.replace(false)) {
            cx.notify(popup.owner);
        }
    }
}

pub(super) enum Placement {
    At(Point<Pixels>, Anchor),
    // Attach to the trigger so GPUI can flip to the other side at a screen edge.
    Beside(Bounds<Pixels>, Anchor),
}

impl Placement {
    fn resolve(self) -> (gpui_kit::Anchored, Point<Pixels>, Anchor) {
        match self {
            Self::At(position, anchor) => (anchored().position(position), position, anchor),
            Self::Beside(trigger, side) => {
                let target = trigger.inset(px(-8.));
                (anchored().attach(target, side), target.corner(side), side.opposite())
            }
        }
    }
}

pub(super) fn overlay(
    visibility: PopupState,
    placement: Placement,
    radius: f32,
    priority: usize,
    child: impl IntoElement,
) -> impl IntoElement {
    let (panel, position, anchor) = placement.resolve();
    let layer = deferred(
        panel
            .anchor(anchor)
            .snap_to_window_with_margin(px(8.))
            .child(child),
    )
    .with_priority(priority);
    Popup {
        visibility,
        layer: Some(layer),
        position,
        anchor,
        frosted: radius > 0.,
    }
}

struct Popup {
    visibility: PopupState,
    layer: Option<Deferred>,
    position: Point<Pixels>,
    anchor: Anchor,
    frosted: bool,
}

fn fits(bounds: Bounds<Pixels>, viewport: Size<Pixels>) -> bool {
    let margin = px(8.);
    bounds.left() >= margin
        && bounds.top() >= margin
        && bounds.right() <= viewport.width - margin
        && bounds.bottom() <= viewport.height - margin
}

impl Element for Popup {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.layer
            .as_mut()
            .unwrap()
            .request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // A modal may have opened after the trigger rendered in this frame.
        if !self.visibility.is_open() {
            return;
        }
        let mut layer = self.layer.take().unwrap();
        let desired = Bounds::from_anchor_and_size(self.anchor, self.position, bounds.size);
        // Keep every Linux backend in-window, including composited X11 and XWayland.
        // Native popups have no parent framebuffer, so prefer in-window blur when it fits.
        if cfg!(any(target_os = "macos", target_os = "windows"))
            && crate::ui_scale::popup_zoom() == 1.0
            && (!self.frosted || !fits(desired, window.viewport_size()))
        {
            layer = layer.beyond_window();
        }
        layer.prepaint(id, inspector, bounds, state, window, cx);
    }

    // Deferred::prepaint transferred the child to GPUI's deferred draw queue.
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, size};

    #[test]
    fn tooltip_can_extend_past_each_window_edge() {
        let viewport = size(px(480.), px(360.));
        let pill = size(px(256.), px(72.));
        for (side, x, y) in [
            (Anchor::TopCenter, 430., 200.), // Audio settings info icon
            (Anchor::BottomCenter, 10., 200.),
            (Anchor::LeftCenter, 30., 160.),
            (Anchor::RightCenter, 420., 160.),
        ] {
            let trigger = Bounds::new(point(px(x), px(y)), size(px(18.), px(18.)));
            let (_, position, anchor) = Placement::Beside(trigger, side).resolve();
            let desired = Bounds::from_anchor_and_size(anchor, position, pill);
            assert!(!fits(desired, viewport));
            assert!(!desired.intersects(&trigger));
        }
    }

    #[test]
    fn popup_uses_measured_size_and_anchor_to_check_window_edges() {
        let viewport = size(px(480.), px(360.));
        let panel = size(px(290.), px(260.));
        let fits_at = |anchor, x, y| {
            fits(
                Bounds::from_anchor_and_size(anchor, point(px(x), px(y)), panel),
                viewport,
            )
        };
        assert!(fits_at(Anchor::TopLeft, 182., 92.));
        assert!(!fits_at(Anchor::TopLeft, 183., 92.));
        assert!(!fits_at(Anchor::TopLeft, 130., 275.));
        assert!(fits_at(Anchor::BottomLeft, 130., 275.));
        assert!(!fits_at(Anchor::BottomLeft, 130., 267.));
        assert!(!fits_at(Anchor::TopLeft, -1., 50.));
    }
}
