//! Watermark settings section + preview drag overlay (Tauri 5.0
//! `WatermarkSection.tsx` parity, shared by the video and image
//! Others tabs).
//!
//! Dynamic-watermark movement editing on the preview (boundary
//! region drag, time-range lane) and the animated dynamic-path
//! preview are not ported yet: sliders/selects set every engine
//! field, and the static position is draggable on the preview in
//! edit mode. Time ranges/bounds can still arrive via JSON
//! contracts (queue path) and are honored by the engine.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::{
    canvas, div, px, AnyElement, Context, ElementId, Entity, FontWeight, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use gpui_kit::prelude::FluentBuilder;

use crate::i18n::t_or;
use crate::ui::tokens::{rgba, ThemeTokens};
use crate::ui::{
    Button, ButtonColor, ButtonSize, ButtonVariant, CompressoIcon, CompressoIconName, Divider,
    Image, ImageFit, Select, SelectOption, Slider, SliderMark, Switch, Tooltip,
};

use super::video_screen::{spawn_row_height_animator, RowAnimState};
use super::video_ui_config::WatermarkUi;
use super::CompressoApp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WatermarkTarget {
    Video,
    Image,
}

impl WatermarkTarget {
    pub(crate) fn key(self) -> &'static str {
        match self {
            WatermarkTarget::Video => "video",
            WatermarkTarget::Image => "image",
        }
    }

    pub(crate) fn from_media_kind(kind: crate::core::probe::MediaKind) -> Option<Self> {
        match kind {
            crate::core::probe::MediaKind::Video | crate::core::probe::MediaKind::Audio => {
                Some(WatermarkTarget::Video)
            }
            crate::core::probe::MediaKind::Image => Some(WatermarkTarget::Image),
        }
    }
}

const IMAGE_INPUT_EXTENSIONS: [&str; 13] = [
    "png", "jpg", "jpeg", "webp", "gif", "svg", "avif", "jxl", "heic", "heif", "bmp", "tiff",
    "tif",
];

impl CompressoApp {
    fn watermark_get(&self, target: WatermarkTarget) -> Option<&WatermarkUi> {
        match target {
            WatermarkTarget::Video => self.video_config.watermark.as_ref(),
            WatermarkTarget::Image => self.image_config.watermark.as_ref(),
        }
    }

    fn watermark_ensure(&mut self, target: WatermarkTarget) -> &mut WatermarkUi {
        match target {
            WatermarkTarget::Video => self
                .video_config
                .watermark
                .get_or_insert_with(WatermarkUi::default),
            WatermarkTarget::Image => {
                let wm = self
                    .image_config
                    .watermark
                    .get_or_insert_with(WatermarkUi::default);
                wm.is_dynamic = false;
                wm
            }
        }
    }

    pub(crate) fn watermark_enabled(&self, target: WatermarkTarget) -> bool {
        match target {
            WatermarkTarget::Video => self.video_config.enable_watermark,
            WatermarkTarget::Image => self.image_config.enable_watermark,
        }
    }

    fn set_watermark_enabled(&mut self, target: WatermarkTarget, v: bool, cx: &mut Context<Self>) {
        match target {
            WatermarkTarget::Video => {
                self.video_config.enable_watermark = v;
            }
            WatermarkTarget::Image => {
                self.image_config.enable_watermark = v;
            }
        }
        if v {
            self.watermark_ensure(target);
            self.set_watermark_edit_mode(target, true, cx);
        } else {
            self.watermark_edit_mode = false;
            self.watermark_drag = None;
            if target == WatermarkTarget::Video {
                if let Some(wm) = self.video_config.watermark.as_mut() {
                    wm.time_ranges = None;
                    wm.dynamic_bounds = None;
                }
            }
        }
        cx.notify();
    }

    fn set_watermark_edit_mode(
        &mut self,
        _target: WatermarkTarget,
        v: bool,
        cx: &mut Context<Self>,
    ) {
        self.watermark_edit_mode = v;
        if v {
            // Tauri: entering watermark edit exits the transform edit.
            self.transform_edit_mode = false;
            self.crop_drag = None;
        }
        cx.notify();
    }

    fn pick_watermark_image(&mut self, target: WatermarkTarget, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t_or("watermark.select", "Select watermark image.").into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match rx.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            // The native panel cannot filter by type (gpui-fast has
            // no file-type filter), so validate after picking.
            let ok = IMAGE_INPUT_EXTENSIONS.contains(&ext.as_str())
                && !(target == WatermarkTarget::Image && ext == "gif");
            let _ = this.update(cx, |app, cx| {
                if !ok {
                    crate::ui::toast::error(
                        cx,
                        t_or("watermark.selectFailed", "Could not select watermark image."),
                    );
                    return;
                }
                let path_str = path.to_string_lossy().to_string();
                app.watermark_ensure(target).image_path = Some(path_str.clone());
                app.set_watermark_edit_mode(target, true, cx);
                app.watermark_dims = None;
                app.watermark_dims_for = String::new();
                // Probe the watermark's dimensions for the preview overlay.
                let bg = cx.background_executor().clone();
                let path_bg = path.clone();
                cx.spawn(async move |this, cx| {
                    let dims = bg
                        .spawn(async move {
                            if ext == "svg" {
                                crate::sys::fs::get_svg_dimension(
                                    &path_bg.to_string_lossy(),
                                )
                                .ok()
                            } else {
                                crate::sys::fs::get_image_dimension(
                                    &path_bg.to_string_lossy(),
                                )
                                .ok()
                            }
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        let current = match target {
                            WatermarkTarget::Video => app
                                .video_config
                                .watermark
                                .as_ref()
                                .and_then(|w| w.image_path.clone()),
                            WatermarkTarget::Image => app
                                .image_config
                                .watermark
                                .as_ref()
                                .and_then(|w| w.image_path.clone()),
                        };
                        if current == Some(path_str.clone()) {
                            if let Some(d) = dims {
                                app.watermark_dims = Some(d);
                                app.watermark_dims_for = path_str;
                            }
                            cx.notify();
                        }
                    });
                })
                .detach();
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn watermark_drag_move(&mut self, pos: (f32, f32), cx: &mut Context<Self>) {
        let Some(grab) = self.watermark_drag else {
            return;
        };
        let Some(target) = self
            .media
            .first()
            .and_then(|m| WatermarkTarget::from_media_kind(m.kind))
        else {
            return;
        };
        let (bx, by, bw, bh) = self.watermark_box_cell.get();
        if bw < 10.0 || bh < 10.0 {
            return;
        }
        let fx = ((pos.0 - bx) / bw) as f64;
        let fy = ((pos.1 - by) / bh) as f64;
        let dims = self.watermark_dims;
        let cur_width = self
            .watermark_get(target)
            .map(|w| w.width)
            .unwrap_or(0.2);
        let h_frac = match dims {
            Some((iw, ih)) if iw > 0 && ih > 0 => {
                cur_width * (bw as f64) * (ih as f64 / iw as f64) / bh as f64
            }
            _ => cur_width * (bw as f64) * 0.5 / bh as f64,
        };
        let wm = self.watermark_ensure(target);
        wm.x = (fx - grab.0).clamp(0.0, (1.0 - wm.width).max(0.0));
        wm.y = (fy - grab.1).clamp(0.0, (1.0 - h_frac).max(0.0));
        cx.notify();
    }

    pub(crate) fn watermark_drag_end(&mut self, cx: &mut Context<Self>) {
        if self.watermark_drag.take().is_some() {
            cx.notify();
        }
    }

    /// Drag overlay for the preview while watermark edit mode is on.
    /// `box_w`/`box_h` are the preview box's pixel size (the caller
    /// wraps the preview in a relative container of exactly this size).
    pub(crate) fn watermark_overlay(
        &self,
        tokens: &ThemeTokens,
        box_w: f32,
        box_h: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.watermark_edit_mode {
            return None;
        }
        let target = self
            .media
            .first()
            .and_then(|m| WatermarkTarget::from_media_kind(m.kind))?;
        if !self.watermark_enabled(target) {
            return None;
        }
        let (x, y, width_frac, path) = match self.watermark_get(target) {
            Some(wm) => (
                wm.x.clamp(0.0, 1.0),
                wm.y.clamp(0.0, 1.0),
                wm.width.clamp(0.05, 1.0),
                wm.image_path.clone(),
            ),
            None => (0.05, 0.05, 0.2, None),
        };
        let wm_w = (box_w * width_frac as f32).max(1.0);
        let wm_h = match self.watermark_dims {
            Some((iw, ih)) if iw > 0 && ih > 0 => wm_w * (ih as f32 / iw as f32),
            _ => wm_w * 0.5,
        };
        let left = ((x as f32 * box_w).clamp(0.0, (box_w - wm_w).max(0.0)) as f32).max(0.0);
        let top = ((y as f32 * box_h).clamp(0.0, (box_h - wm_h).max(0.0)) as f32).max(0.0);
        let cell = self.watermark_box_cell.clone();
        let is_svg = path
            .as_deref()
            .and_then(|p| p.rsplit('.').next())
            .map(|e| e.eq_ignore_ascii_case("svg"))
            .unwrap_or(false);
        let mut img_box = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(wm_w))
            .h(px(wm_h))
            .rounded(px(4.0))
            .overflow_hidden();
        if let Some(ref p) = path {
            if !is_svg {
                img_box = img_box.child(
                    Image::file(PathBuf::from(p))
                        .w(wm_w)
                        .h(wm_h)
                        .object_fit(ImageFit::Contain),
                );
            } else {
                img_box = img_box
                    .bg(rgba(0, 0, 0, 0.35))
                    .border_1()
                    .border_color(rgba(255, 255, 255, 0.6));
            }
        } else {
            img_box = img_box
                .bg(rgba(0, 0, 0, 0.35))
                .border_1()
                .border_color(rgba(255, 255, 255, 0.6));
        }
        let _ = tokens;
        Some(
            div()
                .absolute()
                .inset_0()
                .cursor_grab()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                        cx.stop_propagation();
                        let Some(target) = this
                            .media
                            .first()
                            .and_then(|m| WatermarkTarget::from_media_kind(m.kind))
                        else {
                            return;
                        };
                        let (bx, by, bw, bh) = this.watermark_box_cell.get();
                        if bw < 10.0 || bh < 10.0 {
                            return;
                        }
                        let fx = ((f32::from(ev.position.x) - bx) / bw) as f64;
                        let fy = ((f32::from(ev.position.y) - by) / bh) as f64;
                        let (wx, wy) = this
                            .watermark_get(target)
                            .map(|w| (w.x, w.y))
                            .unwrap_or((0.05, 0.05));
                        this.watermark_drag =
                            Some(((fx - wx).max(0.0), (fy - wy).max(0.0)));
                        cx.notify();
                    }),
                )
                .child(img_box)
                .child(
                    canvas(
                        move |b, _w, _cx| {
                            cell.set((
                                f32::from(b.origin.x),
                                f32::from(b.origin.y),
                                f32::from(b.size.width),
                                f32::from(b.size.height),
                            ));
                            b
                        },
                        |_b, _p, _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn render_watermark_section(
        &self,
        target: WatermarkTarget,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
        extra_disabled: bool,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media
            || extra_disabled;
        let enabled = self.watermark_enabled(target);
        let editing = enabled && self.watermark_edit_mode;
        let wm = self.watermark_get(target);
        let file_name: Option<String> = wm.and_then(|w| {
            w.image_path.as_ref().map(|p| {
                p.rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(p.as_str())
                    .to_string()
            })
        });
        let width_percent = wm.map(|w| (w.width * 100.0).round() as i64).unwrap_or(20);
        let opacity = wm.map(|w| w.opacity.round() as i64).unwrap_or(100);
        let saturation = wm.map(|w| w.saturation.round() as i64).unwrap_or(100);
        let is_dynamic = target == WatermarkTarget::Video
            && wm.map(|w| w.is_dynamic).unwrap_or(false);
        let dynamic_mode = wm
            .map(|w| w.dynamic_mode.clone())
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "randomJump".to_string());
        let dynamic_interval = wm.map(|w| w.dynamic_interval).unwrap_or(3.0);
        let dynamic_speed = wm.map(|w| w.dynamic_speed).unwrap_or(1.0);
        let start_from_center = wm.map(|w| w.dynamic_start_from_center).unwrap_or(true);
        let has_custom_boundary = wm
            .and_then(|w| w.dynamic_bounds.as_ref())
            .is_some_and(|b| b.x > 0.0 || b.y > 0.0 || b.width < 1.0 || b.height < 1.0);

        let a_toggle = app.clone();
        let mut header_row = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                Switch::new(
                    match target {
                        WatermarkTarget::Video => "vid-wm-switch",
                        WatermarkTarget::Image => "img-wm-switch",
                    },
                )
                .checked(enabled)
                .disabled(inputs_disabled)
                .on_change(move |v, _w, cx| {
                    a_toggle.update(cx, |this, cx| {
                        this.set_watermark_enabled(target, v, cx);
                    });
                }),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(fg)
                    .flex_1()
                    .min_w(px(0.0))
                    .child(t_or("watermark.title", "Watermark")),
            );
        if enabled {
            let a_edit = app.clone();
            if editing {
                header_row = header_row.child(
                    Button::new(match target {
                        WatermarkTarget::Video => "vid-wm-save",
                        WatermarkTarget::Image => "img-wm-save",
                    })
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Flat)
                    .color(ButtonColor::Success)
                    .label(t_or("common.save", "Save"))
                    .disabled(inputs_disabled)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.set_watermark_edit_mode(target, false, cx);
                    })),
                );
            } else {
                header_row = header_row.child(
                    Button::new(match target {
                        WatermarkTarget::Video => "vid-wm-edit",
                        WatermarkTarget::Image => "img-wm-edit",
                    })
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Solid)
                    .color(ButtonColor::Default)
                    .start_content(
                        CompressoIcon::new(CompressoIconName::Pencil)
                            .size(16.0)
                            .color(fg),
                    )
                    .label(t_or("common.edit", "Edit"))
                    .disabled(inputs_disabled)
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        this.set_watermark_edit_mode(target, true, cx);
                    })),
                );
            }
            let _ = a_edit;
        }

        // Collapsible card body (shown only while enabled && editing),
        // using the shared row-height animator pattern.
        let anim_id = match target {
            WatermarkTarget::Video => "wm-sec-anim-video",
            WatermarkTarget::Image => "wm-sec-anim-image",
        };
        let state = window.use_keyed_state(
            ElementId::Name(anim_id.into()),
            cx,
            |_w, _cx| RowAnimState {
                was_enabled: editing,
                gen: 0,
                h: 0.0,
                natural: 0.0,
                animating: false,
            },
        );
        let st = *state.read(cx);
        let flipped = st.was_enabled != editing;
        let natural = if st.natural > 8.5 { st.natural } else { 0.0 };
        let cur_h = if st.animating {
            st.h
        } else if st.was_enabled {
            natural
        } else {
            0.0
        };
        if flipped {
            let gen = st.gen + 1;
            let can_animate = !(editing && natural <= 0.0);
            state.update(cx, |s, _cx| {
                s.was_enabled = editing;
                s.gen = gen;
                s.h = cur_h;
                s.animating = can_animate;
            });
            if can_animate {
                spawn_row_height_animator(
                    state.clone(),
                    gen,
                    cur_h,
                    if editing { natural } else { 0.0 },
                    cx,
                );
            }
        }
        let disp_h = if flipped {
            cur_h
        } else if st.animating {
            st.h
        } else if editing {
            natural
        } else {
            0.0
        };

        let (track_bg, track_border) = crate::ui::glass::glass_track(tokens.dark);
        let a_pick = app.clone();
        let a_clear = app.clone();
        let mut buttons_row = div().w_full().flex().flex_row().gap(px(8.0));
        match &file_name {
            None => {
                buttons_row = buttons_row.child(
                    Button::new("wm-choose-btn")
                        .size(ButtonSize::Sm)
                        .full_width()
                        .label(t_or("watermark.choose", "Choose"))
                        .end_content(
                            CompressoIcon::new(CompressoIconName::FileExplorer)
                                .size(14.0)
                                .color(fg),
                        )
                        .disabled(inputs_disabled)
                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                            this.pick_watermark_image(target, cx);
                        })),
                );
            }
            Some(_) => {
                buttons_row = buttons_row
                    .child(
                        div().flex_1().min_w(px(0.0)).child(
                            Button::new("wm-change-btn")
                                .size(ButtonSize::Sm)
                                .full_width()
                                .label(t_or("watermark.change", "Change"))
                                .end_content(
                                    CompressoIcon::new(CompressoIconName::FileExplorer)
                                        .size(14.0)
                                        .color(fg),
                                )
                                .disabled(inputs_disabled)
                                .on_click(cx.listener(move |this, _ev, _w, cx| {
                                    this.pick_watermark_image(target, cx);
                                })),
                        ),
                    )
                    .child(
                        div().flex_1().min_w(px(0.0)).child(
                            Button::new("wm-clear-btn")
                                .size(ButtonSize::Sm)
                                .variant(ButtonVariant::Solid)
                                .color(ButtonColor::Danger)
                                .full_width()
                                .label(t_or("queue.clear", "Clear"))
                                .disabled(inputs_disabled)
                                .on_click(move |_ev, _w, cx| {
                                    a_clear.update(cx, |this, cx| {
                                        match target {
                                            WatermarkTarget::Video => {
                                                if let Some(w) =
                                                    this.video_config.watermark.as_mut()
                                                {
                                                    w.image_path = None;
                                                }
                                            }
                                            WatermarkTarget::Image => {
                                                if let Some(w) =
                                                    this.image_config.watermark.as_mut()
                                                {
                                                    w.image_path = None;
                                                }
                                            }
                                        }
                                        this.watermark_dims = None;
                                        this.watermark_dims_for = String::new();
                                        cx.notify();
                                    });
                                }),
                        ),
                    );
            }
        }
        let _ = a_pick;

        let a_size = app.clone();
        let a_opacity = app.clone();
        let a_saturation = app.clone();
        let mut card = div()
            .w_full()
            .p(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(track_border)
            .bg(track_bg)
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .h(px(32.0))
                    .px(px(10.0))
                    .mb(px(12.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(track_border)
                    .bg(track_bg)
                    .flex()
                    .flex_row()
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(fg)
                    .child(
                        file_name
                            .clone()
                            .unwrap_or_else(|| {
                                t_or("watermark.noneSelected", "No watermark selected")
                                    .to_string()
                            }),
                    ),
            )
            .child(buttons_row)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(24.0))
                    .pt(px(4.0))
                    .pb(px(12.0))
                    .child(
                        Slider::new("wm-size-slider")
                            .label(t_or("watermark.size", "Size"))
                            .min(5.0)
                            .max(100.0)
                            .step(1.0)
                            .marks(vec![
                                SliderMark::new(5.0, "5%"),
                                SliderMark::new(50.0, "50%"),
                                SliderMark::new(100.0, "100%"),
                            ])
                            .value(width_percent as f64)
                            .disabled(inputs_disabled)
                            .value_text(format!("{width_percent}%"))
                            .on_change(move |v, _w, cx| {
                                a_size.update(cx, |this, cx| {
                                    let w = this.watermark_ensure(target);
                                    w.width = (v / 100.0).clamp(0.05, 1.0);
                                    w.x = w.x.min((1.0 - w.width).max(0.0));
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Slider::new("wm-opacity-slider")
                            .label(t_or("watermark.opacity", "Opacity"))
                            .min(0.0)
                            .max(100.0)
                            .step(1.0)
                            .marks(vec![
                                SliderMark::new(0.0, "0%"),
                                SliderMark::new(50.0, "50%"),
                                SliderMark::new(100.0, "100%"),
                            ])
                            .value(opacity as f64)
                            .disabled(inputs_disabled)
                            .value_text(format!("{opacity}%"))
                            .on_change(move |v, _w, cx| {
                                a_opacity.update(cx, |this, cx| {
                                    this.watermark_ensure(target).opacity =
                                        v.round().clamp(0.0, 100.0);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        Slider::new("wm-saturation-slider")
                            .label(t_or("watermark.saturation", "Saturation"))
                            .min(0.0)
                            .max(200.0)
                            .step(1.0)
                            .marks(vec![
                                SliderMark::new(0.0, t_or("watermark.bw", "B&W")),
                                SliderMark::new(100.0, "100%"),
                                SliderMark::new(200.0, "200%"),
                            ])
                            .value(saturation as f64)
                            .disabled(inputs_disabled)
                            .value_text(format!("{saturation}%"))
                            .on_change(move |v, _w, cx| {
                                a_saturation.update(cx, |this, cx| {
                                    this.watermark_ensure(target).saturation =
                                        v.round().clamp(0.0, 200.0);
                                    cx.notify();
                                });
                            }),
                    ),
            );

        if target == WatermarkTarget::Video {
            let a_dyn = app.clone();
            let a_dyn_mode = app.clone();
            let a_dyn_speed = app.clone();
            let a_dyn_interval = app.clone();
            let a_dyn_center = app.clone();
            let a_reroll = app.clone();
            let a_reset_bounds = app.clone();

            let mut dyn_body = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(20.0))
                .pt(px(12.0));
            if is_dynamic {
                let pattern_options: Vec<SelectOption> = [
                    ("randomJump", "Random Jump", "Jumps to a random position every few seconds"),
                    ("bounce", "Bounce", "Glides smoothly and bounces off video edges"),
                    ("cornerHop", "Corner Hop", "Rotates randomly across edge & corner safe zones"),
                    ("pulse", "Pulse", "Flashes briefly at random times and positions"),
                ]
                .iter()
                .map(|(v, name, desc)| {
                    let key = format!("watermark.patterns.{v}");
                    let dkey = format!("watermark.patternDescriptions.{v}");
                    SelectOption::new(
                        *v,
                        t_or(Box::leak(key.into_boxed_str()), name),
                    )
                    .description(t_or(Box::leak(dkey.into_boxed_str()), desc))
                })
                .collect();
                dyn_body = dyn_body.child(
                    Select::new("wm-dynamic-mode", pattern_options)
                        .label(t_or("watermark.dynamicPattern", "Pattern"))
                        .selected_value(dynamic_mode.clone())
                        .disabled(inputs_disabled)
                        .on_change(move |v, _w, cx| {
                            a_dyn_mode.update(cx, |this, cx| {
                                this.watermark_ensure(WatermarkTarget::Video)
                                    .dynamic_mode = v.to_string();
                                cx.notify();
                            });
                        }),
                );
                if dynamic_mode == "bounce" {
                    dyn_body = dyn_body.child(
                        Slider::new("wm-dynamic-speed")
                            .label(t_or("watermark.dynamicSpeed", "Speed"))
                            .min(0.2)
                            .max(3.0)
                            .step(0.1)
                            .marks(vec![
                                SliderMark::new(0.2, "0.2x"),
                                SliderMark::new(1.0, "1x"),
                                SliderMark::new(3.0, "3x"),
                            ])
                            .value(dynamic_speed)
                            .disabled(inputs_disabled)
                            .value_text(format!("{dynamic_speed:.1}x"))
                            .on_change(move |v, _w, cx| {
                                a_dyn_speed.update(cx, |this, cx| {
                                    this.watermark_ensure(WatermarkTarget::Video)
                                        .dynamic_speed = v.clamp(0.2, 3.0);
                                    cx.notify();
                                });
                            }),
                    );
                } else {
                    dyn_body = dyn_body.child(
                        Slider::new("wm-dynamic-interval")
                            .label(t_or("watermark.dynamicInterval", "Interval"))
                            .min(1.0)
                            .max(30.0)
                            .step(0.5)
                            .marks(vec![
                                SliderMark::new(1.0, "1s"),
                                SliderMark::new(15.0, "15s"),
                                SliderMark::new(30.0, "30s"),
                            ])
                            .value(dynamic_interval)
                            .disabled(inputs_disabled)
                            .value_text(format!(
                                "{}s",
                                if (dynamic_interval - dynamic_interval.round()).abs() < 0.001 {
                                    format!("{}", dynamic_interval.round() as i64)
                                } else {
                                    format!("{dynamic_interval}")
                                }
                            ))
                            .on_change(move |v, _w, cx| {
                                a_dyn_interval.update(cx, |this, cx| {
                                    this.watermark_ensure(WatermarkTarget::Video)
                                        .dynamic_interval = v.clamp(1.0, 30.0);
                                    cx.notify();
                                });
                            }),
                    );
                }
                dyn_body = dyn_body
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                Switch::new("wm-dynamic-center")
                                    .checked(start_from_center)
                                    .disabled(inputs_disabled)
                                    .on_change(move |v, _w, cx| {
                                        a_dyn_center.update(cx, |this, cx| {
                                            this.watermark_ensure(WatermarkTarget::Video)
                                                .dynamic_start_from_center = v;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child(t_or(
                                        "watermark.startFromCenter",
                                        "Start from center",
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(muted)
                            .child(t_or(
                                "watermark.dynamicBoundaryHint",
                                "Drag the preview border to set the active area.",
                            )),
                    )
                    .child(
                        Button::new("wm-reroll-btn")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .full_width()
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Redo)
                                    .size(14.0)
                                    .color(muted),
                            )
                            .label(t_or("watermark.reroll", "New random path"))
                            .disabled(inputs_disabled)
                            .on_click(move |_ev, _w, cx| {
                                a_reroll.update(cx, |this, cx| {
                                    let w = this
                                        .watermark_ensure(WatermarkTarget::Video);
                                    let prev = w.dynamic_seed;
                                    let nanos = SystemTime::now()
                                        .duration_since(UNIX_EPOCH)
                                        .map(|d| d.subsec_nanos() as f64)
                                        .unwrap_or(1.0);
                                    let mut next = (nanos % 10000.0).floor() + 1.0;
                                    if next == prev {
                                        next = (next % 10000.0) + 1.0;
                                    }
                                    w.dynamic_seed = next;
                                    cx.notify();
                                });
                            }),
                    );
                if has_custom_boundary {
                    dyn_body = dyn_body.child(
                        Button::new("wm-reset-boundary-btn")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Light)
                            .full_width()
                            .label(t_or("watermark.resetBoundary", "Reset boundary"))
                            .disabled(inputs_disabled)
                            .on_click(move |_ev, _w, cx| {
                                a_reset_bounds.update(cx, |this, cx| {
                                    this.watermark_ensure(WatermarkTarget::Video)
                                        .dynamic_bounds = None;
                                    cx.notify();
                                });
                            }),
                    );
                }
            }
            card = card
                .child(Divider::horizontal())
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .pt(px(4.0))
                        .child(
                            Switch::new("wm-dynamic-switch")
                                .size(crate::ui::SwitchSize::Xs)
                                .checked(is_dynamic)
                                .disabled(inputs_disabled)
                                .on_change(move |v, _w, cx| {
                                    a_dyn.update(cx, |this, cx| {
                                        let w = this
                                            .watermark_ensure(WatermarkTarget::Video);
                                        w.is_dynamic = v;
                                        if v && w.dynamic_mode.is_empty() {
                                            w.dynamic_mode = "randomJump".to_string();
                                        }
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(muted)
                                .child(t_or(
                                    "watermark.dynamicTitle",
                                    "Dynamic watermark",
                                )),
                        ),
                )
                .child(dyn_body);
        }

        // Animated body wrapper (always mounted, invisible-collapsed).
        let st_meas = state.clone();
        let app_meas = cx.entity();
        let mut body_div = div()
            .relative()
            .w_full()
            .child(card)
            .child(
                canvas(
                    move |b, _w, cx| {
                        let h = f32::from(b.size.height);
                        if h > 1.0 {
                            let changed = st_meas.update(cx, |st, _cx| {
                                if (st.natural - h).abs() > 0.5 {
                                    st.natural = h;
                                    true
                                } else {
                                    false
                                }
                            });
                            if changed {
                                app_meas.update(cx, |_app, cx| {
                                    cx.notify();
                                });
                            }
                        }
                        b
                    },
                    |_b, _p, _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            );
        if disp_h <= 0.0 {
            body_div = body_div.invisible();
        }
        let body_gap = if natural > 0.5 {
            8.0 * (disp_h.max(0.0) / natural).clamp(0.0, 1.0)
        } else {
            0.0
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(header_row)
            .child(
                div()
                    .relative()
                    .w_full()
                    .mt(px(body_gap))
                    .h(px(disp_h.max(0.0)))
                    .overflow_hidden()
                    .child(body_div),
            )
            .into_any_element()
    }
}
