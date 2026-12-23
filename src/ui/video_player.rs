//! Reusable native GPUI `VideoPlayer` component backed by `core::video_player::VideoPlayerEngine`.
//!
//! Renders live streamed NV12 or BGRA frames (with poster thumbnail fallback)
//! and click-to-toggle playback. Deliberately has no on-player controls: play/pause
//! and mute/unmute live in the timeline toolbar (`ui::timeline`), not here.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    div, img, px, AnyElement, ElementId, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, RenderImage, RenderOnce, StatefulInteractiveElement, Styled, StyledImage,
    Window,
};

use crate::core::video_player::VideoPlayerEngine;

use super::icons::{CompressoIcon, CompressoIconName};
use super::image::{Image, ImageFit, ImageRadius};
use super::tokens::{rgb, ThemeTokens};

#[derive(IntoElement)]
pub struct VideoPlayer {
    id: ElementId,
    engine: VideoPlayerEngine,
    width: f32,
    height: f32,
    poster_path: Option<PathBuf>,
    rounded_corners: bool,
    on_play_toggle: Option<Rc<dyn Fn(bool, &mut Window, &mut gpui_kit::App)>>,
}

impl VideoPlayer {
    pub fn new(
        id: impl Into<ElementId>,
        engine: VideoPlayerEngine,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            id: id.into(),
            engine,
            width,
            height,
            poster_path: None,
            rounded_corners: true,
            on_play_toggle: None,
        }
    }

    pub fn poster(mut self, path: Option<PathBuf>) -> Self {
        self.poster_path = path;
        self
    }

    pub fn rounded_corners(mut self, rounded: bool) -> Self {
        self.rounded_corners = rounded;
        self
    }

    pub fn on_play_toggle(
        mut self,
        f: impl Fn(bool, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_play_toggle = Some(Rc::new(f));
        self
    }
}

/// NV12 path: render the latest CVPixelBuffer surface when the engine is
/// in NV12 mode (macOS only). Square corners in this mode (gpui-fast's
/// Surface element has no corner-radius support yet).
#[cfg(target_os = "macos")]
fn nv12_surface_element(
    engine: &VideoPlayerEngine,
    width: f32,
    height: f32,
) -> Option<AnyElement> {
    if !engine.nv12_enabled() {
        return None;
    }
    let frame = engine.latest_nv12_frame()?;
    Some(
        gpui_kit::surface(frame.buffer)
            .w(px(width))
            .h(px(height))
            .object_fit(ObjectFit::Fill)
            .into_any_element(),
    )
}

#[cfg(not(target_os = "macos"))]
fn nv12_surface_element(
    _engine: &VideoPlayerEngine,
    _width: f32,
    _height: f32,
) -> Option<AnyElement> {
    None
}

impl RenderOnce for VideoPlayer {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let is_playing = self.engine.is_playing();
        #[cfg(any(windows, target_os = "linux"))]
        self.engine.configure_renderer(window);
        let latest_frame = self.engine.latest_frame();

        // Drop previous frame's GPU texture from GPUI's atlas so VRAM never leaks during 1080p playback!
        let last_tex = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "vp-last-tex".into()),
            cx,
            |_w, _cx| Option::<(u64, std::sync::Arc<RenderImage>)>::None,
        );
        if let Some(ref frame) = latest_frame {
            let prev_to_drop = last_tex.update(cx, |slot, _| {
                if slot.as_ref().is_some_and(|(seq, _)| *seq == frame.seq) {
                    return None;
                }
                let old = slot.take().map(|(_, img)| img);
                *slot = Some((frame.seq, frame.image.clone()));
                old
            });
            if let Some(old_img) = prev_to_drop {
                // Only drop from GPUI's atlas when no other holder (e.g.
                // `img_edited_render` or `img_decoded.full_render`) still
                // references this RenderImage.
                if std::sync::Arc::strong_count(&old_img) == 1 {
                    let _ = window.drop_image(old_img);
                }
            }
        }

        let rounded = self.rounded_corners;
        let frame_surface: AnyElement =
            if let Some(el) = nv12_surface_element(&self.engine, self.width, self.height) {
                el
            } else if let Some(frame) = latest_frame {
            // Apply rounded corners ONLY on the `img` element itself (using
            // GPUI's native SDF rounded-rect shader) and never in edit modes
            // (Transform / Trim / Watermark) so crop & watermark edges stay
            // completely visible without double-masking corner artifacts.
            let mut el = img(frame.image)
                .w(px(self.width))
                .h(px(self.height))
                // Packed NV12 storage has a different aspect ratio. Keep
                // GPUI layout identical when switching to or from a seek still.
                .aspect_ratio(self.width.max(1.0) / self.height.max(1.0))
                .object_fit(ObjectFit::Fill);
            if rounded {
                el = el.rounded(px(12.0));
            }
            el.into_any_element()
        } else if let Some(poster) = self.poster_path {
            Image::file(poster)
                .w(self.width)
                .h(self.height)
                .object_fit(ImageFit::Contain)
                .radius(if rounded {
                    ImageRadius::Md
                } else {
                    ImageRadius::None
                })
                .into_any_element()
        } else {
            div()
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    CompressoIcon::new(CompressoIconName::Video)
                        .size(48.0)
                        .color(tokens.primary()),
                )
                .into_any_element()
        };

        // No overlay controls on the player surface: play/pause and
        // mute/unmute are timeline-toolbar controls (ui::timeline).
        // Clicking the surface itself still toggles playback (invisible).
        let cb_surface = self.on_play_toggle.clone();
        div()
            .id(self.id)
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .cursor_pointer()
            .on_click(move |_ev, w, cx| {
                if let Some(ref cb) = cb_surface {
                    cb(!is_playing, w, cx);
                }
            })
            .child(frame_surface)
    }
}
