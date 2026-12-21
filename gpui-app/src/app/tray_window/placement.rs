use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

type Rect = Bounds<gpui_kit::Pixels>;

/// Prefer the panel's reserved work-area inset. Otherwise infer the edge
/// from the click, including displays whose origins are negative.
pub(super) fn place(
    screen: Rect,
    work: Rect,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    gap: f32,
) -> (Edge, f32, f32) {
    let (l, t, r, b) = (
        f32::from(work.left()),
        f32::from(work.top()),
        f32::from(work.right()),
        f32::from(work.bottom()),
    );
    let edge = [
        (Edge::Top, y - t, y - f32::from(screen.top())),
        (Edge::Bottom, b - y, f32::from(screen.bottom()) - y),
        (Edge::Left, x - l, x - f32::from(screen.left())),
        (Edge::Right, r - x, f32::from(screen.right()) - x),
    ]
    .into_iter()
    .min_by(|a, b| (a.1 >= 0.).cmp(&(b.1 >= 0.)).then(a.2.total_cmp(&b.2)))
    .unwrap()
    .0;
    // Without reserved space, allow for the other half of the panel.
    let (dx, dy) = match edge {
        Edge::Top => (x - w / 2., t + 2. * (y - t).max(0.) + gap),
        Edge::Bottom => (x - w / 2., b - 2. * (b - y).max(0.) - h - gap),
        Edge::Left => (l + 2. * (x - l).max(0.) + gap, y - h / 2.),
        Edge::Right => (r - 2. * (r - x).max(0.) - w - gap, y - h / 2.),
    };
    (
        edge,
        dx.clamp(l + gap, (r - w - gap).max(l + gap)),
        dy.clamp(t + gap, (b - h - gap).max(t + gap)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panels_on_each_edge_of_secondary_monitor() {
        let s = Bounds::new(point(px(-1200.), px(100.)), size(px(1200.), px(800.)));
        let at = |x, y| place(s, s, x, y, 300., 350., 8.);
        assert_eq!(at(-600., 116.), (Edge::Top, -750., 140.));
        assert_eq!(at(-600., 884.), (Edge::Bottom, -750., 510.));
        assert_eq!(at(-1184., 500.), (Edge::Left, -1160., 325.));
        assert_eq!(at(-16., 500.), (Edge::Right, -340., 325.));
        assert_eq!(at(-16., 870.), (Edge::Right, -340., 542.));
    }
    #[test]
    fn respect_reserved_taskbar_even_at_corner() {
        let s = Bounds::new(point(px(0.), px(0.)), size(px(1200.), px(800.)));
        let work = Bounds::new(point(px(48.), px(0.)), size(px(1152.), px(800.)));
        assert_eq!(
            place(s, work, 25., 797., 300., 350., 4.),
            (Edge::Left, 52., 446.)
        );
    }
}
