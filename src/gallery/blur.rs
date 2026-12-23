//! Compare the production backdrop with a solid surface over synchronized motion.
use super::ComponentGalleryView;
use crate::i18n::t;
use crate::ui::components::batch_progress::BatchProgress;
use crate::ui::tokens::ThemeTokens;
use crate::ui::{BackdropBlur, Button};
use gpui_kit::prelude::*;
use gpui_kit::{div, img, px, AnyElement, Context, FontWeight, ObjectFit, StyledImage, Window};
use std::{path::Path, time::Instant};

pub(super) const SUPPORTED: bool = cfg!(any(target_os = "macos", target_os = "windows"));

pub(super) struct Comparison {
    radius: u32,
    started: Option<Instant>,
    offset: f32,
}

impl Default for Comparison {
    fn default() -> Self {
        Self {
            radius: 48,
            started: Some(Instant::now()),
            offset: 0.,
        }
    }
}

impl Comparison {
    fn time(&self) -> f32 {
        self.offset + self.started.map_or(0., |s| s.elapsed().as_secs_f32())
    }

    pub(super) fn render(
        &self,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<ComponentGalleryView>,
    ) -> AnyElement {
        if self.started.is_some() {
            window.request_animation_frame();
        }
        let time = self.time();
        let mut controls = div().flex().justify_center().items_center().gap(px(8.));
        for radius in [12, 24, 48] {
            controls = controls.child(
                Button::new(("blur-radius", radius as usize))
                    .sm()
                    .flat()
                    .when(radius == self.radius, |button| button.primary())
                    .label(format!("{radius} px"))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.blur_preview.radius = radius;
                        cx.notify();
                    })),
            );
        }
        let controls = controls.child(
            Button::new("blur-motion")
                .sm()
                .label(t(if self.started.is_some() {
                    "player.pause"
                } else {
                    "player.play"
                }))
                .on_click(cx.listener(|view, _, _, cx| {
                    let state = &mut view.blur_preview;
                    state.offset = state.time();
                    state.started = state.started.is_none().then(Instant::now);
                    cx.notify();
                })),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .text_size(px(13.))
            .child(controls)
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .when(f32::from(window.viewport_size().width) < 900., |row| {
                        row.flex_col()
                    })
                    .child(Self::scene(0., time, tokens, window, cx))
                    .child(Self::scene(self.radius as f32, time, tokens, window, cx)),
            )
            .into_any_element()
    }

    fn scene(
        radius: f32,
        time: f32,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> impl IntoElement {
        let mut strip = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(-140. + (time * 0.58).sin() * 123.))
            .flex()
            .flex_col()
            .gap(px(12.));
        let images = [
            "assets/gallery/screenshot.png",
            "assets/branding/app-icon-light.png",
            "assets/gallery/image-1.png",
            "assets/branding/app-icon-dark.png",
            "assets/images/logo.png",
            "assets/gallery/image-2.png",
        ];
        for i in 0..4 {
            let mut row = div().flex().gap(px(12.)).h(px(186.)).flex_shrink_0();
            for j in 0..2 {
                let path =
                    Path::new(env!("CARGO_MANIFEST_DIR")).join(images[(2 * i + j) % images.len()]);
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .rounded(px(14.))
                        .overflow_hidden()
                        .bg(tokens.surface())
                        .border_1()
                        .border_color(tokens.border())
                        .child(
                            img(path.clone())
                                .w_full()
                                .h(px(145.))
                                .object_fit(ObjectFit::Cover),
                        )
                        .child(
                            div()
                                .px(px(12.))
                                .py(px(8.))
                                .child(path.file_name().unwrap().to_string_lossy().into_owned()),
                        ),
                );
            }
            strip = strip.child(row);
        }
        let result = BatchProgress {
            count: 6,
            completed: 6,
            input: 45_403_341,
            output: 28_626_125,
            progress: 1.,
            time: 2.,
            elapsed: 2.,
            paused: true,
            status: None,
        }
        .render(tokens, window, cx);
        let pill = BackdropBlur::background(
            div()
                .relative()
                .flex()
                .items_center()
                .w(px(296.))
                .h(px(92.))
                .rounded(px(26.))
                .shadow_md()
                .border_1()
                .border_color(tokens.border()),
            tokens.surface(),
            radius,
            26.,
        )
        .child(result);
        div()
            .flex_1()
            .min_w_0()
            .min_h(px(500.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .items_center()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(if radius > 0. {
                        "nativeUi.compressionProgress.blur"
                    } else {
                        "nativeUi.compressionProgress.solid"
                    })),
            )
            .child(
                div()
                    .w_full()
                    .relative()
                    .overflow_hidden()
                    .rounded(px(16.))
                    .h(px(460.))
                    .child(strip)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(pill),
                    ),
            )
    }
}
