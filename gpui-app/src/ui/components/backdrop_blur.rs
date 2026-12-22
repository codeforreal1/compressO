//! A full-width frosted surface. Children paint after the backdrop, so text stays sharp.
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Hsla, IntoElement, RenderOnce, Window};

const DEFAULT_RADIUS: f32 = 48.;

#[derive(IntoElement)]
pub struct BackdropBlur {
    surface: Hsla,
    radius: f32,
    content: AnyElement,
}

impl BackdropBlur {
    pub fn new(surface: Hsla, content: impl IntoElement) -> Self {
        Self {
            surface,
            radius: DEFAULT_RADIUS,
            content: content.into_any_element(),
        }
    }

    pub fn radius(mut self, pixels: f32) -> Self {
        self.radius = pixels;
        self
    }
}

impl RenderOnce for BackdropBlur {
    fn render(self, _window: &mut Window, _: &mut gpui_kit::App) -> impl IntoElement {
        let surface = self.surface;
        let root = div().relative().w_full().occlude();
        Self::background(root, surface, self.radius, 0.).child(self.content)
    }
}

/// Host override used by the gallery to compare frosted and solid overlays.
pub(crate) struct FrostedOverlays(pub bool);
impl gpui_kit::Global for FrostedOverlays {}

impl BackdropBlur {
    pub(crate) fn overlay_radius(cx: &gpui_kit::App, blur: Option<bool>) -> f32 {
        if cfg!(any(target_os = "macos", target_os = "windows"))
            && blur.unwrap_or_else(|| {
                cx.try_global::<FrostedOverlays>()
                    .is_none_or(|style| style.0)
            })
        {
            DEFAULT_RADIUS
        } else {
            0.
        }
    }

    /// Light dialogs sit over a dimmed scene. Soften that dimming under the
    /// card without changing the blur strength of menus or the batch footer.
    pub(crate) fn dialog_background(
        root: gpui_kit::Div,
        surface: Hsla,
        radius: f32,
        dark: bool,
    ) -> gpui_kit::Div {
        let corner = gpui_kit::px(15.);
        Self::background(root, surface, radius, 15.).when(!dark && radius > 0., |root| {
            root.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(corner)
                    .bg(crate::ui::tokens::rgba(255, 255, 255, 0.36)),
            )
        })
    }

    // Paint behind the existing children without changing flex layout or hit testing.
    pub(crate) fn background(
        root: gpui_kit::Div,
        surface: Hsla,
        radius: f32,
        corner: f32,
    ) -> gpui_kit::Div {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if radius > 0. && radius.is_finite() {
            root.child(
                gpui_kit::canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        let dark = crate::ui::tokens::ThemeTokens::from_cx(cx).dark;
                        // A native popup cannot sample the parent window. Its fill stays
                        // opaque unless the platform renderer installs the material.
                        if window.beyond_window_area().is_some() {
                            let fill = gpui_kit::fill(bounds, surface)
                                .corner_radii(gpui_kit::px(corner))
                                .border_color(Hsla {
                                    h: 0.875,
                                    s: if dark { 0.45 } else { 0.68 },
                                    l: corner * window.scale_factor() / 256.,
                                    a: 0.,
                                });
                            window.paint_quad(fill);
                            return;
                        }
                        let radius = (radius * window.scale_factor()).clamp(1., 128.);
                        // A zero-width transparent border carries the request through GPUI's
                        // existing quad stream. Keep the fill out of its opaque depth prepass.
                        // See vendor/backdrop.rs. Unmodified renderers see a solid surface.
                        // GPUI splits rounded quads into strips. Encode the corner in
                        // the tag so the shader rounds one continuous backdrop sample.
                        let half_side = f32::from(bounds.size.width.min(bounds.size.height)) * 0.5;
                        let corner =
                            (corner.min(half_side) * window.scale_factor()).clamp(0., 128.);
                        let marker = Hsla {
                            h: if dark { 0.84375 } else { 0.8125 },
                            s: 0.9375 + corner / 2048.,
                            l: radius / 256.,
                            a: 0.,
                        };
                        window.paint_quad(
                            gpui_kit::fill(bounds, surface.opacity(0.99999)).border_color(marker),
                        );
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
        } else {
            root.bg(surface)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            root.bg(surface)
        }
    }
}
