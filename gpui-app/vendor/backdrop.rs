//! Shared by the two patched renderer crates. Only zero-width transparent
//! borders with this exact tag are reserved by the BackdropBlur component.
//! The border lightness encodes the blur radius in physical pixels / 256.
pub(crate) fn requested(q: &gpui::Quad) -> bool {
    let c = q.border_color;
    c.a == 0.
        && (c.h == 0.8125 || c.h == 0.84375)
        && (0.9375..=1.).contains(&c.s)
        && c.l > 0.
        && c.l <= 0.5
        && q.border_widths == Default::default()
}

// Limit GPU work and scratch memory to the surface plus its filter footprint.
pub(crate) fn region(q: &gpui::Quad, width: u32, height: u32) -> Option<[u32; 4]> {
    let pad = (q.border_color.l * 256.).ceil();
    let bounds = q.bounds;
    let x = (bounds.origin.x.0 - pad).floor() as u32;
    let y = (bounds.origin.y.0 - pad).floor() as u32;
    let right = ((bounds.origin.x.0 + bounds.size.width.0 + pad).ceil() as u32).min(width);
    let bottom = ((bounds.origin.y.0 + bounds.size.height.0 + pad).ceil() as u32).min(height);
    (right > x && bottom > y).then(|| [x, y, right - x, bottom - y])
}

pub(crate) fn in_scene(scene: &gpui::Scene) -> bool {
    scene.quads.iter().any(requested)
        || scene
            .layers
            .frames
            .iter()
            .filter(|frame| frame.tile_size == 0)
            .any(|frame| frame.content.scene().is_some_and(in_scene))
}

/// An escape hatch for incompatible graphics drivers and a way to verify
/// the unbound-texture fallback without intentionally losing a device.
pub(crate) fn disabled() -> bool {
    std::env::var_os("COMPRESSO_DISABLE_BACKDROP_BLUR").is_some_and(|value| value == "1")
}

// Native popup surfaces start opaque. Keep the complete rounded quad
// (including GPUI's clipped strips) solid if native setup fails.
#[cfg(feature = "native-popup-blur")]
pub(crate) fn native(q: &gpui::Quad) -> bool {
    let tag = q.border_color;
    tag.a == 0.
        && tag.h == 0.875
        && (tag.s == 0.45 || tag.s == 0.68)
        && q.border_widths == Default::default()
}

#[cfg(feature = "native-popup-blur")]
pub(crate) fn tinted(scene: &gpui::Scene) -> Vec<gpui::Quad> {
    let mut quads = scene.quads.clone();
    for q in quads.iter_mut().filter(|q| native(q)) {
        q.background = q.background.opacity(q.border_color.s);
    }
    quads
}
