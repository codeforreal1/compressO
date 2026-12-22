//! Isolated gallery process. BumpyClock and gpui-kit use incompatible Window types.
#[path = "../src/i18n.rs"]
#[allow(dead_code)]
mod i18n;
use gpui::{prelude::*, *};
use i18n::t;
use std::{path::Path, time::Instant};

struct Comparison {
    dark: bool,
    radius: usize,
    started: Option<Instant>,
    offset: f32,
}

impl Comparison {
    fn time(&self) -> f32 {
        self.offset + self.started.map_or(0., |s| s.elapsed().as_secs_f32())
    }

    fn control(
        &self,
        id: &'static str,
        label: String,
        selected: bool,
        cx: &Context<Self>,
        action: impl Fn(&mut Self) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .cursor_pointer()
            .rounded(px(9.))
            .py(px(6.))
            .px(px(13.))
            .bg(if selected {
                rgba(0xff890022)
            } else {
                rgba(0x80808018)
            })
            .when(selected, |d| {
                d.text_color(rgb(if self.dark { 0xff9d27 } else { 0xb64c00 }))
            })
            .hover(|d| d.bg(rgba(0xff880033)))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                action(this);
                cx.notify();
            }))
    }

    fn scene(&self, blur: bool, time: f32) -> impl IntoElement {
        // Mirror the settled 296px batch island over the same moving thumbnails.
        let blur = blur && cfg!(any(target_os = "macos", target_os = "windows"));
        let fill = if self.dark { 0x19191b } else { 0xfafafa };
        let orange = rgb(if self.dark { 0xff9300 } else { 0xc34a00 });
        let mut strip = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(-140. + (time * 0.58).sin() * 123.))
            .flex()
            .flex_col()
            .gap(px(12.));
        let images = [
            "public/screenshot.png",
            "public/app-icon-light.png",
            "website/src/assets/blog/straighten.jpg",
            "public/app-icon-dark.png",
            "public/logo.png",
            "website/src/assets/hero-app.jpg",
        ];
        for i in 0..4 {
            let mut row = div().flex().gap(px(12.)).h(px(186.)).flex_shrink_0();
            for j in 0..2 {
                let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../..")
                    .join(images[(2 * i + j) % images.len()]);
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .rounded(px(14.))
                        .overflow_hidden()
                        .bg(rgb(fill))
                        .border_1()
                        .border_color(rgba(0x80808040))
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
        let pill = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .w(px(296.))
            .h(px(92.))
            .rounded(px(26.))
            .shadow_md()
            .border_1()
            .border_color(rgba(if self.dark { 0xffffff26 } else { 0x0000001f }))
            .when(blur, |d| d.backdrop_blur(px(self.radius as f32)))
            .bg(rgba((fill << 8) | if blur { 0xad } else { 0xff }))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(orange)
                    .child(i18n::t_fmt(
                        "queue.status.smaller",
                        "{{value}}% smaller",
                        &[("value", "37")],
                    )),
            )
            .child(
                div()
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .gap(px(0.8))
                    .children((0..96).map(|i| {
                        div().w(px(1.7)).h(px(12.)).bg(if i < 60 {
                            orange
                        } else {
                            rgba(if self.dark { 0xffffff44 } else { 0x00000044 })
                        })
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap(px(9.))
                    .font_weight(FontWeight::MEDIUM)
                    .child("43.3 MB")
                    .child("→")
                    .child(div().text_color(orange).child("27.3 MB")),
            );
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.))
            .items_center()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t(if blur {
                "nativeUi.compressionProgress.blur"
            } else {
                "nativeUi.compressionProgress.solid"
            })))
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

impl Render for Comparison {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.started.is_some() {
            window.request_animation_frame();
        }
        let time = self.time();
        let mut tools = div().flex().items_center().gap(px(6.)).child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(18.))
                .child(t("nativeUi.compressionProgress.title")),
        );
        for (id, r) in [("low", 12), ("medium", 24), ("high", 48)] {
            tools =
                tools.child(
                    self.control(id, format!("{r} px"), self.radius == r, cx, move |s| {
                        s.radius = r
                    }),
                );
        }
        tools = tools
            .child(
                self.control(
                    "play",
                    t(if self.started.is_some() {
                        "player.pause"
                    } else {
                        "player.play"
                    })
                    .into(),
                    false,
                    cx,
                    |s| {
                        s.offset = s.time();
                        s.started = if s.started.is_some() {
                            None
                        } else {
                            Some(Instant::now())
                        };
                    },
                ),
            )
            .child(
                self.control(
                    "theme",
                    t(if self.dark {
                        "theme.options.light"
                    } else {
                        "theme.options.dark"
                    })
                    .into(),
                    false,
                    cx,
                    |s| s.dark = !s.dark,
                ),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .p(px(26.))
            .gap(px(24.))
            .text_size(px(13.))
            .bg(rgb(if self.dark { 0x101012 } else { 0xf1f1f4 }))
            .text_color(rgb(if self.dark { 0xffffff } else { 0x19191b }))
            .font_family("Poppins")
            .items_center()
            .child(tools.w_full().max_w(px(1060.)))
            .child(
                div()
                    .w_full()
                    .max_w(px(1060.))
                    .flex()
                    .gap(px(24.))
                    .child(self.scene(false, time))
                    .child(self.scene(true, time)),
            )
    }
}

fn main() {
    i18n::set_language(&std::env::args().nth(1).unwrap_or_else(|| "en".into()));
    gpui_platform::application().run(|cx: &mut App| {
        cx.text_system()
            .add_fonts(vec![
                std::borrow::Cow::Borrowed(include_bytes!(
                    "../assets/fonts/poppins/Poppins-Regular.ttf"
                )),
                std::borrow::Cow::Borrowed(include_bytes!(
                    "../assets/fonts/poppins/Poppins-Medium.ttf"
                )),
                std::borrow::Cow::Borrowed(include_bytes!(
                    "../assets/fonts/poppins/Poppins-SemiBold.ttf"
                )),
            ])
            .unwrap();
        cx.on_window_closed(|cx| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(1024.), px(620.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(792.), px(606.))),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| Comparison {
                    dark: !std::env::args().any(|s| s == "light"),
                    radius: 48,
                    started: Some(Instant::now()),
                    offset: 0.,
                })
            },
        )
        .unwrap();
        cx.activate(true);
    });
}
