//! Reusable native GPUI `VideoPlayer` component backed by `core::video_player::VideoPlayerEngine`.
//!
//! Renders live streamed `RenderImage` BGRA frames (with poster thumbnail fallback),
//! click-to-toggle playback, centered pause-state play badge, and a sleek bottom glass
//! control bar (Play/Pause, timecode, Mute/Unmute).

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    div, img, px, AnyElement, ElementId, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, RenderOnce, StatefulInteractiveElement, Styled, StyledImage, Window,
};

use crate::core::video_player::VideoPlayerEngine;

use super::button::{Button, ButtonSize, ButtonVariant};
use super::glass::glass_border;
use super::icons::{CompressoIcon, CompressoIconName};
use super::image::{Image, ImageFit, ImageRadius};
use super::timeline_model::format_timecode;
use super::tokens::{rgb, rgba, ThemeTokens, WHITE1};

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
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let is_playing = self.engine.is_playing();
        let is_muted = self.engine.is_muted();
        let current_time = self.engine.current_time_secs();
        let duration = self.engine.duration_secs();
        let latest_frame = self.engine.latest_frame();
        let border = glass_border(tokens.dark);
        let white = rgb(WHITE1.0, WHITE1.1, WHITE1.2);

        let frame_surface: AnyElement = if let Some(frame) = latest_frame {
            img(frame.image)
                .w(px(self.width))
                .h(px(self.height))
                .object_fit(ObjectFit::Contain)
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

        let cb_surface = self.on_play_toggle.clone();
        let cb_btn = self.on_play_toggle.clone();
        let eng_mute = self.engine.clone();

        let bottom_bar = div()
            .absolute()
            .left(px(10.0))
            .right(px(10.0))
            .bottom(px(10.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(9.0))
            .bg(rgba(12, 12, 14, 0.72))
            .border_1()
            .border_color(rgba(255, 255, 255, 0.14))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Button::new(ElementId::NamedChild(
                            std::sync::Arc::new(self.id.clone()),
                            "vp-play".into(),
                        ))
                        .size(ButtonSize::Xs)
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .custom_text_color(white)
                        .icon(
                            if is_playing {
                                CompressoIconName::Pause
                            } else {
                                CompressoIconName::Play
                            },
                            13.0,
                        )
                        .on_click(move |_ev, w, cx| {
                            if let Some(ref cb) = cb_btn {
                                cb(!is_playing, w, cx);
                            }
                        }),
                    )
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(white)
                            .child(format!(
                                "{} / {}",
                                format_timecode(current_time, false),
                                format_timecode(duration, false)
                            )),
                    ),
            )
            .child(
                Button::new(ElementId::NamedChild(
                    std::sync::Arc::new(self.id.clone()),
                    "vp-mute".into(),
                ))
                .size(ButtonSize::Xs)
                .variant(ButtonVariant::Light)
                .icon_only()
                .custom_text_color(white)
                .icon(
                    if is_muted {
                        CompressoIconName::AudioMuted
                    } else {
                        CompressoIconName::Audio
                    },
                    13.0,
                )
                .on_click(move |_ev, _w, cx| {
                    eng_mute.set_muted(!is_muted);
                    cx.refresh_windows();
                }),
            );

        let mut root = div()
            .id(self.id)
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .rounded(px(12.0))
            .overflow_hidden()
            .bg(rgb(0, 0, 0))
            .border_1()
            .border_color(border)
            .cursor_pointer()
            .on_click(move |_ev, w, cx| {
                if let Some(ref cb) = cb_surface {
                    cb(!is_playing, w, cx);
                }
            })
            .child(frame_surface);

        // Subtle centered play indicator when paused
        if !is_playing {
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(46.0))
                            .h(px(46.0))
                            .rounded(px(999.0))
                            .bg(rgba(0, 0, 0, 0.55))
                            .border_1()
                            .border_color(rgba(255, 255, 255, 0.22))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                CompressoIcon::new(CompressoIconName::Play)
                                    .size(20.0)
                                    .color(white),
                            ),
                    ),
            );
        }

        root.child(bottom_bar)
    }
}
