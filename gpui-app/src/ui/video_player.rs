//! Reusable native GPUI `VideoPlayer` component backed by `core::video_player::VideoPlayerEngine`.
//!
//! Renders live streamed `RenderImage` BGRA frames (with poster thumbnail fallback)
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
            on_play_toggle: None,
        }
    }

    pub fn poster(mut self, path: Option<PathBuf>) -> Self {
        self.poster_path = path;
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

impl RenderOnce for VideoPlayer {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let is_playing = self.engine.is_playing();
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

        let frame_surface: AnyElement = if let Some(frame) = latest_frame {
            // Rounded + overflow_hidden on the image element itself
            // (same pattern as ui::Image): parent-only rounding leaves
            // the texture's square corners mismatching the container
            // arc (and a container border makes it worse — its 1px
            // inset arc offsets from the image clip, showing a double
            // edge at the corners; hence no border on the container).
            img(frame.image)
                .w(px(self.width))
                .h(px(self.height))
                .object_fit(ObjectFit::Fill)
                .rounded(px(12.0))
                .overflow_hidden()
                .into_any_element()
        } else if let Some(poster) = self.poster_path {
            Image::file(poster)
                .w(self.width)
                .h(self.height)
                .object_fit(ImageFit::Contain)
                .radius(ImageRadius::Md)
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
            .rounded(px(12.0))
            .overflow_hidden()
            .cursor_pointer()
            .on_click(move |_ev, w, cx| {
                if let Some(ref cb) = cb_surface {
                    cb(!is_playing, w, cx);
                }
            })
            .child(frame_surface)
    }
}
