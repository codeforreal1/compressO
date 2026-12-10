//! Component proof page (Milestone 4, bottom-up): Button variants, Checkbox,
//! Switch, Slider, Select-substitute (cycle Button — see progress.md for why
//! the real `SelectState` delegate was not risked blind), Dialog opener,
//! Tabs are the top-level screen tabs in main.rs, a virtualized list
//! (~1000 dummy rows via gpui `uniform_list`), Notification trigger.
//! This page also satisfies Milestone 2 (Label + primary Button + TextInput
//! + Switch + Progress all render here and on the Main screen).

use gpui_kit::assets::IconName;
use gpui_kit::component::accordion::Accordion;
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::Icon;
use gpui_kit::component::input::Editor;
use gpui_kit::component::link::Link;
use gpui_kit::component::text::TextView;
use gpui_kit::component::Sizable;
use gpui_kit::AnimationExt;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;

/// ScrollShadow spike box: 12 lines in a 96px viewport
/// (~24px/line measured from renders) -> max manual offset.
const SS_MAX_OFF: f32 = 192.0;
use gpui_kit::component::chart::{LineChart, PieChart};
use gpui_kit::component::input::NumberInput;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::time_field::TimeField;
use gpui_kit::component::calendar::Calendar;
use gpui_kit::component::chart::BarChart;
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::pagination::Pagination;
use gpui_kit::component::color_picker::ColorPicker;
use gpui_kit::component::combobox::Combobox;
use gpui_kit::component::date_picker::DatePicker;
use gpui_kit::component::stepper::{Stepper, StepperItem};
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::avatar::Avatar;
use gpui_kit::component::badge::Badge;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::label::Label;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::select::Select;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::{AppView, CHOICES};

/// Minimal Table delegate for the batch-3 proof (rows mirror the
/// dummy media list): columns Name/Size/Type, 4 static rows.
#[derive(Clone)]
pub struct BatchTableDelegate {
    rows: Vec<[&'static str; 3]>,
}

impl Default for BatchTableDelegate {
    fn default() -> Self {
        Self {
            rows: Self::rows(),
        }
    }
}

impl BatchTableDelegate {
    fn rows() -> Vec<[&'static str; 3]> {
        vec![
            ["clip.mp4", "42.0 MB", "video"],
            ["portrait.mp4", "18.5 MB", "video"],
            ["photo.jpg", "6.2 MB", "image"],
            ["song.mp3", "3.1 MB", "audio"],
        ]
    }
}

impl TableDelegate for BatchTableDelegate {
    fn columns_count(&self, _: &App) -> usize {
        3
    }
    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }
    fn column(&self, col_ix: usize, _: &App) -> Column {
        Column::new(
            ["name", "size", "type"][col_ix],
            ["Name", "Size", "Type"][col_ix],
        )
    }
    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div().child(
            self.rows
                .get(row_ix)
                .map(|r| r[col_ix])
                .unwrap_or_default()
                .to_string(),
        )
    }
}

pub fn proof_page(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    // Real Select is the source of truth; sync the legacy index.
    let selected_choice = view.choice_select.read(cx).selected_value().cloned();
    if let Some(v) = &selected_choice {
        if let Some(p) = CHOICES.iter().position(|e| *e == v) {
            view.choice_idx = p;
        }
    }

    // Dynamic ScrollShadow (v16 attempt 3): read offset from our own
    // ScrollHandle (gpui-component's Scrollable wrapper does not expose
    // its handle; GPUI scroll events route to the deepest tracked
    // scroll container, so on_scroll listeners on plain divs never
    // fired — the page scrollable consumed wheel events instead).
    let ss_off = (-f32::from(view.ss_handle.offset().y)).clamp(0.0, SS_MAX_OFF);
    let ss_top_a = (ss_off / 24.0).clamp(0.0, 1.0) * 0.55;
    let ss_bot_a = ((SS_MAX_OFF - ss_off) / 24.0).clamp(0.0, 1.0) * 0.55;

    let page = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(Label::new("Batch8 v18: Layout (header/main/footer classifier) / DashedBorder (dash 6/5, radius variants) / AudioWaveform (zoom+pan)"))
        .child(
            // Layout equivalent (original: Layout/index.tsx classifies
            // children by component type into header/main/footer slots
            // inside a full-height flex-col overflow-y-auto section,
            // guarded by LayoutContext validity). Here: explicit slots.
            div().flex().flex_col().w(px(480.0)).border_1()
                .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                .rounded(px(8.0)).overflow_hidden()
                .child(
                    div().flex().flex_row().items_center().justify_between().px(px(10.0)).py(px(6.0))
                        .bg(gpui_kit::hsla(0.0, 0.0, 0.2, 1.0))
                        .child(Label::new("Layout.Header — compressO"))
                        .child(
                            Button::new("layout-collapse").label(if view.layout_collapsed { "Expand" } else { "Collapse" })
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    this.layout_collapsed = !this.layout_collapsed;
                                    cx.notify();
                                })),
                        ),
                )
                .when(!view.layout_collapsed, |d| {
                    d.child(
                        div().px(px(10.0)).py(px(8.0))
                            .child(Label::new("Layout main slot — media list (scrolls in the real section)")),
                    )
                })
                .child(
                    div().px(px(10.0)).py(px(6.0))
                        .bg(gpui_kit::hsla(0.0, 0.0, 0.16, 1.0))
                        .child(Label::new("Layout.Footer — status bar")),
                ),
        )
        .child(
            div().flex().flex_row().gap_3().items_start()
                .child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new("DashedBorder r=6 dash 6/5:"))
                        .child(dashed_border_box(220.0, 64.0, 6.0, view)),
                )
                .child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new("DashedBorder r=16 active:"))
                        .child(dashed_border_box(220.0, 64.0, 16.0, view)),
                )
                .child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new("DashedBorder r=0 flow hover:"))
                        .child(dashed_border_box(220.0, 64.0, 0.0, view)),
                ),
        )
        .child(
            div().flex().flex_row().items_center().gap_2()
                .child(
                    Button::new("dashed-active-btn").label("isActive").on_click(cx.listener(|this, _e, _w, cx| {
                        this.dashed_active = !this.dashed_active;
                        cx.notify();
                    })),
                )
                .child(
                    Button::new("dashed-flow-btn").label("flow (hover) ").on_click(cx.listener(|this, _e, _w, cx| {
                        this.dashed_flow = !this.dashed_flow;
                        cx.notify();
                    })),
                )
                .child(Label::new(format!(
                    "active={} flow={} (gradient: bright top -> fade bottom)",
                    view.dashed_active, view.dashed_flow
                ))),
        )
        .child(
            div().flex().flex_col().gap_1()
                .child(Label::new(format!(
                    "AudioWaveform (drag to pan, buttons zoom): zoom {:.1}x offset {:.0}px",
                    view.wv_zoom, view.wv_off
                )))
                .child(waveform_viewer(view, cx))
                .child(
                    div().flex().flex_row().gap_2()
                        .child(Button::new("wv-out").label("Zoom −").on_click(cx.listener(|this, _e, _w, cx| {
                            this.wv_zoom = (this.wv_zoom / 1.5).clamp(1.0, 8.0);
                            this.wv_off = this.wv_off.clamp(0.0, (this.wv_zoom - 1.0) * 480.0);
                            cx.notify();
                        })))
                        .child(Button::new("wv-in").label("Zoom +").on_click(cx.listener(|this, _e, _w, cx| {
                            this.wv_zoom = (this.wv_zoom * 1.5).clamp(1.0, 8.0);
                            cx.notify();
                        })))
                        .child(Button::new("wv-reset").label("Reset").on_click(cx.listener(|this, _e, _w, cx| {
                            this.wv_zoom = 1.0;
                            this.wv_off = 0.0;
                            cx.notify();
                        }))),
                ),
        )
        .child(Label::new("Batch7 v14: SlidingPanels (custom horizontal slide, animated)"))
        .child(
            div().flex().flex_col().gap_2()
                .child(
                    div().flex().flex_row().items_center().gap_2()
                        .child(Button::new("sliding-preview-btn").label("Preview").on_click(cx.listener(|this, _e, _w, cx| {
                            this.sliding_from = this.sliding_idx as f32 * 480.0;
                            this.sliding_idx = 0;
                            this.sliding_seq = this.sliding_seq.wrapping_add(1);
                            cx.notify();
                        })))
                        .child(Button::new("sliding-settings-btn").label("Settings").on_click(cx.listener(|this, _e, _w, cx| {
                            this.sliding_from = this.sliding_idx as f32 * 480.0;
                            this.sliding_idx = 1;
                            this.sliding_seq = this.sliding_seq.wrapping_add(1);
                            cx.notify();
                        })))
                        .child(Label::new(format!(
                            "active panel: {} (350ms slide via with_animation)",
                            if view.sliding_idx == 0 { "Preview" } else { "Settings" }
                        ))),
                )
                .child(
                    div().w(px(480.0)).h(px(150.0)).border_1()
                        .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                        .rounded(px(8.0)).overflow_hidden()
                        .child(
                            div().flex().flex_row().h_full()
                                .with_animation(
                                    ("sliding", view.sliding_seq),
                                    gpui_kit::Animation::new(std::time::Duration::from_millis(350)),
                                    {
                                        let from = view.sliding_from;
                                        let to = view.sliding_idx as f32 * 480.0;
                                        move |el, delta| el.ml(px(-(from + (to - from) * delta)))
                                    },
                                )
                                .child(
                                    div().w(px(480.0)).h_full().flex().flex_col().gap_1().p(px(10.0))
                                        .bg(gpui_kit::hsla(0.58, 0.4, 0.25, 1.0))
                                        .child(Label::new("Panel A — Preview"))
                                        .child(img(std::path::PathBuf::from("/tmp/opencode/vf/frame0.png")).w(px(180.0)))
                                        .child(Label::new("clip.mp4 — 42.0 MB -> 18.5 MB, 1920x1080 @24fps")),
                                )
                                .child(
                                    div().w(px(480.0)).h_full().flex().flex_col().gap_1().p(px(10.0))
                                        .bg(gpui_kit::hsla(0.08, 0.5, 0.3, 1.0))
                                        .child(Label::new("Panel B — Output settings"))
                                        .child(Label::new("Extension: MP4 (H.264)"))
                                        .child(Label::new("Quality: High"))
                                        .child(Label::new("Save location: ~/Videos")),
                                ),
                        ),
                ),
        )
        .child(Label::new("Batch5 v12: TimeField / TextArea / NumberInput(StepperInput) / LineChart / PieChart / AppMenuBar"))
        .child(view.app_menu_bar.clone())
        .child(
            div().flex().flex_row().items_start().gap_3()
                .child(TimeField::new(&view.time_state))
                .child(
                    div().w(px(220.0)).h(px(70.0))
                        .child(Textarea::new(&view.textarea_state)),
                )
                .child(NumberInput::new(&view.number_state).stepper(true).w(px(150.0))),
        )
        .child(
            div().flex().flex_row().gap_4().items_start()
                .child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new("LineChart (dummy trend)"))
                        .child(
                            div().w(px(340.0)).h(px(150.0))
                                .child(
                                    LineChart::new([
                                        ("00", 42.0),
                                        ("05", 30.0),
                                        ("10", 38.0),
                                        ("15", 12.0),
                                        ("20", 24.0),
                                    ])
                                    .x(|d| d.0)
                                    .y(|d| d.1),
                                ),
                        ),
                )
                .child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new("PieChart (dummy mix)"))
                        .child(
                            div().w(px(200.0)).h(px(150.0))
                                .child(
                                    PieChart::new([("video", 42.0), ("image", 6.0), ("audio", 3.0)])
                                        .value(|d| d.1 as f32)
                                        .label(|d| gpui_kit::SharedString::from(d.0)),
                                ),
                        ),
                ),
        )
        .child(Label::new(format!(
            "CompareSlider + ImageViewer (drag divider / drag image): compare {:.0}%",
            view.compare_x * 100.0
        )))
        .child(
            div().flex().flex_row().gap_4().items_start()
                .child(
                    div()
                        .id("compare-box")
                        .relative()
                        .w(px(320.0))
                        .h(px(180.0))
                        .border_1()
                        .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                        .overflow_hidden()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                                this.compare_x = ((f32::from(ev.position.x) - 24.0) / 320.0).clamp(0.0, 1.0);
                                cx.notify();
                            }),
                        )
                        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _w, cx| {
                            if ev.pressed_button.is_some() {
                                this.compare_x = ((f32::from(ev.position.x) - 24.0) / 320.0).clamp(0.0, 1.0);
                                cx.notify();
                            }
                        }))
                        .child(img(std::path::PathBuf::from("/tmp/opencode/vf/frame0.png")).absolute().left(px(0.0)).top(px(0.0)).w(px(320.0)).h(px(180.0)))
                        .child(
                            div().absolute().left(px(0.0)).top(px(0.0)).h_full().overflow_hidden()
                                .w(px(320.0 * view.compare_x))
                                .child(img(std::path::PathBuf::from("/tmp/opencode/vf/frame1.png")).absolute().left(px(0.0)).top(px(0.0)).w(px(320.0)).h(px(180.0))),
                        )
                        .child(
                            div().absolute().left(px(320.0 * view.compare_x - 1.0)).top(px(0.0)).w(px(2.0)).h_full()
                                .bg(gpui_kit::hsla(0.0, 0.0, 1.0, 1.0)),
                        ),
                )
                .child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new(format!(
                            "ImageViewer zoom {:.0}px pan ({:.0},{:.0})",
                            view.iv_zoom_w, view.iv_x, view.iv_y
                        )))
                        .child(
                            div()
                                .id("iv-box")
                                .relative()
                                .w(px(320.0))
                                .h(px(180.0))
                                .border_1()
                                .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                                .overflow_hidden()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, ev: &MouseDownEvent, _w, _cx| {
                                        this.iv_last = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                                    }),
                                )
                                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                                    if ev.pressed_button.is_some() {
                                        if let Some((lx, ly)) = this.iv_last {
                                            let x = f32::from(ev.position.x);
                                            let y = f32::from(ev.position.y);
                                            let zh = this.iv_zoom_w * 9.0 / 16.0;
                                            this.iv_x = (this.iv_x + (x - lx)).clamp(320.0 - this.iv_zoom_w, 0.0);
                                            this.iv_y = (this.iv_y + (y - ly)).clamp(180.0 - zh, 0.0);
                                            this.iv_last = Some((x, y));
                                            cx.notify();
                                        }
                                    }
                                }))
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(|this, _ev, _w, _cx| {
                                        this.iv_last = None;
                                    }),
                                )
                                .child(
                                    img(std::path::PathBuf::from("/tmp/opencode/media-test/dummy-image.png"))
                                        .w(px(view.iv_zoom_w))
                                        .h(px(view.iv_zoom_w * 9.0 / 16.0))
                                        .ml(px(view.iv_x))
                                        .mt(px(view.iv_y)),
                                ),
                        )
                        .child(
                            div().flex().flex_row().gap_2()
                                .child(Button::new("iv-zoom-out").label("Zoom -").on_click(cx.listener(|this, _e, _w, cx| {
                                    this.iv_zoom_w = (this.iv_zoom_w - 80.0).clamp(320.0, 960.0);
                                    cx.notify();
                                })))
                                .child(Button::new("iv-zoom-in").label("Zoom +").on_click(cx.listener(|this, _e, _w, cx| {
                                    this.iv_zoom_w = (this.iv_zoom_w + 80.0).clamp(320.0, 960.0);
                                    cx.notify();
                                })))
                                .child(Button::new("iv-reset").label("Reset").on_click(cx.listener(|this, _e, _w, cx| {
                                    this.iv_zoom_w = 320.0;
                                    this.iv_x = 0.0;
                                    this.iv_y = 0.0;
                                    cx.notify();
                                }))),
                        ),
                ),
        )
        .child(Label::new("Markdown (TextView) + Code (Editor read-only):"))
        .child(
            div().w(px(560.0))
                .child(TextView::markdown(
                    "batch-md",
                    "# Heading\n\nSome **bold** text and a list:\n\n- one\n- two\n\n```\nfn main() {}\n```",
                )),
        )
        .child(
            div().w(px(560.0)).h(px(110.0))
                .child(Editor::new(&view.editor_state).readonly(true).h(px(110.0))),
        )
        .child(Label::new("Batch6A v13: Icon / ThemeSwitcher / GlidingToggle(sub) / AnimatedNumber / AnimatedLabel / InfoTooltip / UnitSwitch(sub) / ShortcutHint"))
        .child(
            div().flex().flex_row().items_center().gap_3()
                .child(Icon::new(IconName::Star).with_size(gpui_kit::component::Size::Small))
                .child(Icon::new(IconName::Heart).with_size(gpui_kit::component::Size::Medium))
                .child(Icon::new(IconName::Folder).with_size(gpui_kit::component::Size::Large))
                .child(Icon::new(IconName::Settings))
                .child(
                    Button::new("theme-toggle")
                        .label(format!(
                            "Theme: {} — tap to toggle",
                            if gpui_kit::component::Theme::global(cx).mode.is_dark() { "Dark" } else { "Light" }
                        ))
                        .on_click(cx.listener(|_this, _e, _w, cx| {
                            let dark = gpui_kit::component::Theme::global(cx).mode.is_dark();
                            gpui_kit::component::Theme::update(cx, |t| {
                                t.mode = if dark {
                                    gpui_kit::component::ThemeMode::Light
                                } else {
                                    gpui_kit::component::ThemeMode::Dark
                                };
                            });
                            // Mode reload replaces colors: re-apply palette.
                            crate::theme::apply_colors(cx, !dark);
                            cx.notify();
                        })),
                ),
        )
        .child(
            div().flex().flex_row().items_center().gap_2()
                .child(Label::new("GlidingToggle (animated thumb):"))
                .child(
                    div().relative().w(px(160.0)).h(px(28.0)).border_1()
                        .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                        .rounded(px(14.0)).overflow_hidden()
                        .child(
                            div().absolute().top(px(0.0)).left(px(0.0)).w(px(80.0)).h_full()
                                .rounded(px(12.0))
                                .bg(gpui_kit::hsla(0.075, 1.0, 0.52, 1.0))
                                .with_animation(
                                    ("glide", view.glide_seq),
                                    gpui_kit::Animation::new(std::time::Duration::from_millis(250)),
                                    {
                                        let from = view.glide_from;
                                        let to = if view.glide_on { 80.0 } else { 0.0 };
                                        move |el, delta| el.ml(px(from + (to - from) * delta))
                                    },
                                ),
                        )
                        .child(
                            div().flex().flex_row().h_full()
                                .child(
                                    div().w(px(80.0)).h_full().flex().items_center().justify_center()
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                                            this.glide_from = if this.glide_on { 80.0 } else { 0.0 };
                                            this.glide_on = false;
                                            this.glide_seq = this.glide_seq.wrapping_add(1);
                                            cx.notify();
                                        }))
                                        .child(Label::new("Left")),
                                )
                                .child(
                                    div().w(px(80.0)).h_full().flex().items_center().justify_center()
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                                            this.glide_from = if this.glide_on { 80.0 } else { 0.0 };
                                            this.glide_on = true;
                                            this.glide_seq = this.glide_seq.wrapping_add(1);
                                            cx.notify();
                                        }))
                                        .child(Label::new("Right")),
                                ),
                        ),
                )
                .child(Label::new(if view.glide_on { "segment: Right" } else { "segment: Left" })),
        )
        .child(
            div().flex().flex_row().items_center().gap_2()
                .child(Button::new("anim-dec").label("-").on_click(cx.listener(|this, _e, _w, cx| {
                    this.anim_from = this.anim_count as f32;
                    this.anim_count -= 1;
                    this.anim_tween_seq = this.anim_tween_seq.wrapping_add(1);
                    cx.notify();
                })))
                .child(
                    div().min_w(px(28.0))
                        .with_animation(
                            ("anim-num", view.anim_tween_seq),
                            gpui_kit::Animation::new(std::time::Duration::from_millis(450)),
                            {
                                let from = view.anim_from;
                                let to = view.anim_count as f32;
                                move |el, delta| {
                                    el.child(Label::new(format!(
                                        "{}",
                                        (from + (to - from) * delta).round() as i32
                                    )))
                                }
                            },
                        ),
                )
                .child(Button::new("anim-inc").label("+").on_click(cx.listener(|this, _e, _w, cx| {
                    this.anim_from = this.anim_count as f32;
                    this.anim_count += 1;
                    this.anim_tween_seq = this.anim_tween_seq.wrapping_add(1);
                    cx.notify();
                })))
                .child(Label::new("AnimatedNumber (tweens on change)"))
                .child(
                    div().flex().flex_row().items_center().gap_2()
                        .child(
                            div().w(px(120.0)).h(px(24.0)).overflow_hidden()
                                .child(
                                    div().flex().flex_col()
                                        .with_animation(
                                            ("animlabel", view.al_seq),
                                            gpui_kit::Animation::new(std::time::Duration::from_millis(350)),
                                            {
                                                let from = view.al_from;
                                                let to = view.anim_label_idx as f32 * 24.0;
                                                move |el, delta| el.mt(px(-(from + (to - from) * delta)))
                                            },
                                        )
                                        .children(
                                            ["Ready", "Compressing", "Done", "Saved"]
                                                .iter()
                                                .map(|t| {
                                                    div().h(px(24.0)).flex().items_center()
                                                        .child(Label::new(*t))
                                                        .into_any_element()
                                                }),
                                        ),
                                ),
                        )
                        .child(Button::new("animlabel-next").label("Next").on_click(cx.listener(|this, _e, _w, cx| {
                            this.al_from = this.anim_label_idx as f32 * 24.0;
                            this.anim_label_idx = (this.anim_label_idx + 1) % 4;
                            this.al_seq = this.al_seq.wrapping_add(1);
                            cx.notify();
                        })))
                        .child(Label::new("AnimatedLabel (slides on change)")),
                ),
        )
        .child(
            div().flex().flex_row().items_center().gap_2()
                .child(
                    Button::new("info-tip-btn")
                        .icon(IconName::Info)
                        .tooltip("InfoTooltip: conversions run on the bundled ffmpeg (spike)"),
                )
                .child(Label::new("InfoTooltip (hover the i)"))
                .child(
                    div().relative().w(px(160.0)).h(px(28.0)).border_1()
                        .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                        .rounded(px(14.0)).overflow_hidden()
                        .child(
                            div().absolute().top(px(0.0)).left(px(0.0)).w(px(80.0)).h_full()
                                .rounded(px(12.0))
                                .bg(gpui_kit::hsla(0.075, 1.0, 0.52, 1.0))
                                .with_animation(
                                    ("unit", view.unit_seq),
                                    gpui_kit::Animation::new(std::time::Duration::from_millis(250)),
                                    {
                                        let from = view.unit_from;
                                        let to = if view.unit_mb { 0.0 } else { 80.0 };
                                        move |el, delta| el.ml(px(from + (to - from) * delta))
                                    },
                                ),
                        )
                        .child(
                            div().flex().flex_row().h_full()
                                .child(
                                    div().w(px(80.0)).h_full().flex().items_center().justify_center()
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                                            this.unit_from = if this.unit_mb { 0.0 } else { 80.0 };
                                            this.unit_mb = true;
                                            this.unit_seq = this.unit_seq.wrapping_add(1);
                                            cx.notify();
                                        }))
                                        .child(Label::new("MB")),
                                )
                                .child(
                                    div().w(px(80.0)).h_full().flex().items_center().justify_center()
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                                            this.unit_from = if this.unit_mb { 0.0 } else { 80.0 };
                                            this.unit_mb = false;
                                            this.unit_seq = this.unit_seq.wrapping_add(1);
                                            cx.notify();
                                        }))
                                        .child(Label::new("KB")),
                                ),
                        ),
                )
                .child(Label::new(format!(
                    "UnitSwitch (animated): {}B",
                    if view.unit_mb { "M" } else { "K" }
                )))
                .child(Label::new("Compress:"))
                .child(Kbd::label("Ctrl+Enter"))
                .child(Label::new("ShortcutHint")),
        )
        .child(Label::new("Batch6B v13: Sheet / ScrollShadow(sub) / Title / SettingLink / Link / Code(sub) / ErrorBoundary / ToggleSection / ImpactPop"))
        .child(
            div().flex().flex_row().items_center().gap_2()
                .child(
                    Button::new("open-sheet").label("Open sheet").on_click(cx.listener(|_this, _e, window, cx| {
                        window.open_sheet(cx, |sheet, _w, _cx| {
                            sheet.title("Sheet (drawer)").child(Label::new("Sheet content: drawer over the window (spike)."))
                        });
                    })),
                )
                .child(
                    Link::new("batch-link")
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.screen = crate::Screen::Queue;
                            cx.notify();
                        }))
                        .child(Label::new("Open Queue (Link)")),
                )
                .child(
                    Button::new("setting-link").label("Open Settings (SettingLink)").on_click(cx.listener(|this, _e, _w, cx| {
                        this.screen = crate::Screen::Settings;
                        cx.notify();
                    })),
                ),
        )
        .child(
            div().flex().flex_row().items_start().gap_3()
                .child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new("Title: Output settings"))
                        .child(Label::new("ScrollShadow (dynamic fades):"))
                        .child(
                            // v16 dynamic attempt 3: own ScrollHandle +
                            // track_scroll (the mechanism gpui-component's
                            // Scrollable uses internally). Gradient alphas
                            // derive from ss_handle.offset() read in render.
                            div().relative().w(px(220.0)).h(px(96.0)).border_1()
                                .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                                .rounded(px(6.0)).overflow_hidden()
                                .child(
                                    div().id("ss-scroll-area").track_scroll(&view.ss_handle).overflow_y_scroll().occlude().h_full()
                                        .child(
                                            div().flex().flex_col().gap_1().p(px(6.0))
                                                .children((0..12).map(|i| Label::new(format!("scroll line {i}")))),
                                        ),
                                )
                                .child(div().absolute().top(px(0.0)).left(px(0.0)).w_full().h(px(18.0)).bg(gpui_kit::linear_gradient(
                                    180.0,
                                    gpui_kit::linear_color_stop(gpui_kit::hsla(0.0, 0.0, 0.0, ss_top_a), 0.0),
                                    gpui_kit::linear_color_stop(gpui_kit::hsla(0.0, 0.0, 0.0, 0.0), 1.0),
                                )))
                                .child(div().absolute().bottom(px(0.0)).left(px(0.0)).w_full().h(px(18.0)).bg(gpui_kit::linear_gradient(
                                    0.0,
                                    gpui_kit::linear_color_stop(gpui_kit::hsla(0.0, 0.0, 0.0, ss_bot_a), 0.0),
                                    gpui_kit::linear_color_stop(gpui_kit::hsla(0.0, 0.0, 0.0, 0.0), 1.0),
                                ))),
                        ),
                )
                .child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new("Code (inline chip + copy):"))
                        .child(
                            div().flex().flex_row().items_center().gap_1()
                                .bg(gpui_kit::hsla(0.0, 0.0, 0.12, 1.0)).rounded(px(4.0)).px(px(6.0)).py(px(2.0))
                                .child(Label::new("let x = 42;").font_family("monospace"))
                                .child(
                                    Button::new("code-copy")
                                        .icon(if view.code_copied { IconName::Check } else { IconName::Copy })
                                        .on_click(cx.listener(|this, _e, _w, cx| {
                                            cx.write_to_clipboard(
                                                gpui_kit::ClipboardItem::new_string("let x = 42;".to_string()),
                                            );
                                            this.code_copied = true;
                                            cx.notify();
                                        })),
                                )
                                .child(Label::new(if view.code_copied { "copied" } else { "" })),
                        ),
                ),
        )
        .child(
            div().flex().flex_row().items_center().gap_2()
                .child(if view.boundary_tripped {
                    div().flex().flex_row().items_center().gap_2()
                        .child(Label::new("ErrorBoundary: caught — Something went wrong (simulated; no kit boundary facility — v15 search)"))
                        .child(Button::new("boundary-retry").label("Retry").on_click(cx.listener(|this, _e, _w, cx| {
                            this.boundary_tripped = false;
                            cx.notify();
                        })))
                        .into_any_element()
                } else {
                    div().flex().flex_row().items_center().gap_2()
                        .child(Label::new("Content OK"))
                        .child(Button::new("boundary-trip").label("Simulate error").on_click(cx.listener(|this, _e, _w, cx| {
                            this.boundary_tripped = true;
                            cx.notify();
                        })))
                        .into_any_element()
                })
                .child(
                    Button::new("toggle-section-btn")
                        .label(if view.toggle_open { "Toggle section (open)" } else { "Toggle section (closed)" })
                        .on_click(cx.listener(|this, _e, _w, cx| {
                        this.toggle_open = !this.toggle_open;
                        cx.notify();
                    })),
                )
                .child(
                    // v14 fix: root cause was .child() — gpui-base
                    // Collapsible renders Child::Element unconditionally
                    // and only filters Child::Content (.content()) by
                    // `open` (collapsible.rs render). Use .content().
                    Collapsible::new()
                        .open(view.toggle_open)
                        .content(Label::new("ToggleSection content")),
                )
                .child(
                    div().flex().flex_row().items_center().gap_1()
                        .child(
                            div().bg(gpui_kit::hsla(0.0, 0.0, 0.16, 1.0)).rounded(px(12.0)).px(px(8.0)).py(px(2.0))
                                .with_animation(
                                    ("pop", view.pop_count),
                                    gpui_kit::Animation::new(std::time::Duration::from_millis(350)),
                                    |el, delta| {
                                        // No element-scale API on Div in gpui-fast
                                        // (geometry types only) — pop via text-size
                                        // swell + upward bob + opacity settle.
                                        let pop = (delta * std::f32::consts::PI).sin();
                                        el.opacity(0.5 + 0.5 * delta)
                                            .text_size(px(14.0 + 6.0 * pop))
                                            .mt(px(-3.0 * pop))
                                    },
                                )
                                .child(Label::new(format!("ImpactPop x{}", view.pop_count))),
                        )
                        .child(Button::new("pop-btn").label("Pop!").on_click(cx.listener(|this, _e, _w, cx| {
                            this.pop_count = this.pop_count.wrapping_add(1);
                            cx.notify();
                        }))),
                ),
        )
        .child(Label::new("Batch3 v10: Table / AutoComplete(Combobox) / DatePicker / ColorPicker / Stepper"))
        .child(
            div().w(px(560.0)).h(px(170.0)).flex_none()
                .child(DataTable::new(&view.table_state)),
        )
        .child(
            div().flex().flex_row().items_center().gap_3()
                .child(Label::new("AutoComplete (Combobox):"))
                .child(Combobox::new(&view.combo_state).w(px(220.0)))
                .child(Label::new("Date:"))
                .child(DatePicker::new(&view.date_state)),
        )
        .child(
            div().flex().flex_row().items_center().gap_3()
                .child(ColorPicker::new(&view.color_state))
                .child(
                    Stepper::new("batch-stepper")
                        .selected_index(view.stepper_idx)
                        .items([
                            StepperItem::new().child(Label::new("Import")),
                            StepperItem::new().child(Label::new("Compress")),
                            StepperItem::new().child(Label::new("Done")),
                        ])
                        .on_click(cx.listener(|this, ix: &usize, _w, cx| {
                            this.stepper_idx = *ix;
                            cx.notify();
                        })),
                ),
        )
        .child(Label::new("Batch4 v11: Menu / ContextMenu / Pagination / Calendar / Chart"))
        .child(
            div().flex().flex_row().items_center().gap_3()
                .child(
                    Button::new("batch-menu-btn").label("Menu").dropdown_menu(|menu, _w, _cx| {
                        menu.item(PopupMenuItem::new("Compress").on_click(|_, _, _| {}))
                            .item(PopupMenuItem::new("Open settings").on_click(|_, _, _| {}))
                            .item(PopupMenuItem::new("Quit spike").on_click(|_, _, _| {}))
                    }),
                )
                .child(
                    div()
                        .id("batch-ctx-target")
                        .px(px(10.0))
                        .py(px(6.0))
                        .border_1()
                        .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
                        .rounded(px(6.0))
                        .child(Label::new("Right-click me (context menu)"))
                        .context_menu(|menu, _w, _cx| {
                            menu.item(PopupMenuItem::new("Inspect media").on_click(|_, _, _| {}))
                                .item(PopupMenuItem::new("Remove").on_click(|_, _, _| {}))
                        }),
                )
                .child(
                    Pagination::new("batch-pagination")
                        .current_page(view.pagination_page)
                        .total_pages(9)
                        .on_click(cx.listener(|this, page: &usize, _w, cx| {
                            this.pagination_page = *page;
                            cx.notify();
                        })),
                ),
        )
        .child(
            div().flex().flex_row().gap_4().items_start()
                .child(Calendar::new(&view.calendar_state).w(px(250.0)))
                .child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new("BarChart (dummy sizes, MB)"))
                        .child(
                            div().w(px(340.0)).h(px(170.0))
                                .child(
                                    BarChart::new([
                                        ("clip", 42.0),
                                        ("portrait", 18.5),
                                        ("photo", 6.2),
                                        ("song", 3.1),
                                    ])
                                    .band(|d| d.0)
                                    .value(|d| d.1),
                                ),
                        ),
                ),
        )
        .child(Label::new("Button variants"))
        .child(
            div().flex().flex_row().gap_2()
                .child(Button::new("btn-primary").primary().label("Primary"))
                .child(Button::new("btn-secondary").secondary().label("Secondary"))
                .child(Button::new("btn-danger").danger().label("Danger"))
                .child(Button::new("btn-warning").warning().label("Warning"))
                .child(Button::new("btn-success").success().label("Success"))
                .child(Button::new("btn-info").info().label("Info"))
                .child(Button::new("btn-ghost").ghost().label("Ghost"))
                .child(Button::new("btn-link").link().label("Link"))
                .child(Button::new("btn-text").text().label("Text")),
        )
        .child(Label::new("Hello window row (Milestone 2): Label + Input + Switch + Progress"))
        .child(Input::new(&view.text_input))
        .child(
            div().flex().flex_row().items_center().gap_2()
                .child(Switch::new("proof-switch").checked(view.switch_on).on_click(
                    cx.listener(|this, checked: &bool, _w, cx| {
                        this.switch_on = *checked;
                        cx.notify();
                    }),
                ))
                .child(Label::new(if view.switch_on { "on" } else { "off" })),
        )
        .child(Progress::new("proof-progress").value(view.progress))
        .child(
            div().flex().flex_row().gap_2()
                .child(Button::new("proof-dec").label("-25%").on_click(cx.listener(|this, _e, _w, cx| {
                    this.progress = (this.progress - 25.0).max(0.0);
                    cx.notify();
                })))
                .child(Button::new("proof-inc").label("+25%").on_click(cx.listener(|this, _e, _w, cx| {
                    this.progress = (this.progress + 25.0).min(100.0);
                    cx.notify();
                }))),
        )
        .child(
            div().flex().flex_row().items_center().gap_2()
                .child(Checkbox::new("proof-check").checked(view.check_on).on_change(
                    cx.listener(|this, checked: &bool, _w, cx| {
                        this.check_on = *checked;
                        cx.notify();
                    }),
                ))
                .child(Label::new("Checkbox")),
        )
        .child(Label::new("Slider"))
        .child(Slider::new(&view.slider))
        .child(
            div().flex().flex_row().items_center().gap_2()
                .child(Label::new("Select (real gpui-component Select — click to open)"))
                .child(Select::new(&view.choice_select).w(px(220.0))),
        )
        .child(
            div().flex().flex_row().gap_2()
                .child(
                    Button::new("proof-dialog").label("Open dialog").on_click(cx.listener(|_this, _e, window, cx| {
                        window.open_dialog(cx, |dialog, _w, _cx| {
                            dialog
                                .title("Spike dialog")
                                .content(|content, _w, _cx| {
                                    content.child(Label::new("Dialog content (dummy). OK/Cancel are gpui-component defaults."))
                                })
                        });
                    })),
                )
                .child(
                    Button::new("proof-notify").label("Push notification").on_click(cx.listener(|_this, _e, window, cx| {
                        window.push_notification(
                            Notification::success("Spike notification: dummy adapter only, no backend call."),
                            cx,
                        );
                    })),
                ),
        )
        .child(Label::new("Batch2 v9: Skeleton / Separator / Kbd / Tag / Popover / Tooltip"))
        .child(
            div().flex().flex_col().gap_2().w(px(420.0))
                .child(Skeleton::new().w(px(300.0)).h(px(14.0)))
                .child(Skeleton::new().secondary().w(px(220.0)).h(px(14.0)))
                .child(Separator::horizontal())
                .child(
                    div().flex().flex_row().items_center().gap_2()
                        .child(Kbd::label("Ctrl+K"))
                        .child(Tag::primary().child(Label::new("video")))
                        .child(Tag::success().child(Label::new("compressed")))
                        .child(Tag::warning().child(Label::new("larger"))),
                )
                .child(
                    div().flex().flex_row().items_center().gap_2()
                        .child(
                            Popover::new("batch-popover")
                                .anchor(Anchor::BottomLeft)
                                .trigger(Button::new("batch-pop-btn").label("Open popover"))
                                .content(|_, _, _| Label::new("Popover content (dummy)")),
                        )
                        .child(
                            Button::new("batch-tooltip-btn")
                                .label("Hover for tooltip")
                                .tooltip("Tooltip: bridge write ops wired (v9 item 2)"),
                        ),
                ),
        )
        .child(Label::new("Batch v8: Badge / Avatar / Spinner / Radio / Accordion"))
        .child(
            div().flex().flex_row().items_center().gap_4()
                .child(
                    Badge::new().count(12).child(
                        Button::new("batch-badge-btn").label("Inbox"),
                    ),
                )
                .child(Badge::new().dot().child(Avatar::new().name("Niraj Sharma")))
                .child(Spinner::new())
                .child(Label::new("spinner (animated)")),
        )
        .child(
            div().flex().flex_row().items_center().gap_3()
                .child(
                    Radio::new("batch-radio-0").label("mp4").checked(view.radio_idx == 0).on_click(
                        cx.listener(|this, checked: &bool, _w, cx| {
                            if *checked { this.radio_idx = 0; }
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    Radio::new("batch-radio-1").label("webm").checked(view.radio_idx == 1).on_click(
                        cx.listener(|this, checked: &bool, _w, cx| {
                            if *checked { this.radio_idx = 1; }
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    Radio::new("batch-radio-2").label("gif").checked(view.radio_idx == 2).on_click(
                        cx.listener(|this, checked: &bool, _w, cx| {
                            if *checked { this.radio_idx = 2; }
                            cx.notify();
                        }),
                    ),
                ),
        )
        .child(
            Accordion::new("batch-accordion")
                .item(|item| {
                    item.title("Output settings (accordion)")
                        .open(true)
                        .child(Label::new("Accordion content: bordered card, first item open."))
                })
                .item(|item| {
                    item.title("Advanced (closed)")
                        .child(Label::new("Second item content (click title to open)."))
                }),
        )
        .child(Label::new("Virtualized list — 1000 dummy rows (gpui uniform_list)"))
        .child(
            div()
                .flex_none()
                .overflow_hidden()
                .border_1()
                .border_color(gpui_kit::hsla(0.0, 0.0, 0.25, 1.0))
                // D1 fix: height goes on the uniform_list itself (gpui-fast
                // uniform_list tests: uniform_list(...).h(px(..))); height
                // only on the parent left it measuring 0 -> no rows.
                .child(uniform_list("proof-rows", 1000, |range, _w, _cx| {
                    range
                        .map(|i| {
                            div()
                                .h(px(28.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .px(px(8.0))
                                .child(Label::new(format!("Row {i} — dummy media item")))
                                .into_any_element()
                        })
                        .collect()
                }).h(px(260.0))),
        );

    // Scrollable wrapper (v13): the page column overflows the window;
    // without this, lower sections (Markdown/Editor/Batch6B) are
    // clipped off-screen and TextView stays in its Loading state.
    div()
        .h(px(620.0))
        .overflow_y_scrollbar()
        .child(page)
        .into_any_element()
}

/// Dashed-border outline (v19 full canvas path): original is an
/// SVG rect (strokeWidth 1, strokeDasharray "6 5", rx=radius-1,
/// inset 1px) with a vertical linear gradient (bright top ->
/// fading bottom; inactive stops .85->.45, active primary at
/// full opacity) and a hover flow animation (stroke-dashoffset
/// -22 over 2.5s linear infinite). GPUI canvas has paint_quad
/// only (no stroke API), so dashes are quads walked along the
/// rounded-rect perimeter; corner dashes are small squares.
/// Flow: an Arc<AtomicF32> phase cell shared between the
/// repeat-animation animator and the canvas paint closure.
fn dashed_border_box(w: f32, h: f32, radius: f32, view: &AppView) -> AnyElement {
    let active = view.dashed_active;
    let flow = view.dashed_flow;
    let phase = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let paint_phase = phase.clone();
    let canvas_el = canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| {
            let bw = f32::from(bounds.size.width);
            let bh = f32::from(bounds.size.height);
            let r = (radius - 1.0).max(0.0);
            let (x0, y0, x1, y1) = (0.5f32, 0.5f32, bw - 0.5, bh - 0.5);
            let top_a = if active { 1.0 } else { 0.55 };
            let bot_a = if active { 1.0 } else { 0.18 };
            let sx = (x1 - x0 - 2.0 * r).max(0.0);
            let sy = (y1 - y0 - 2.0 * r).max(0.0);
            let arc = std::f32::consts::FRAC_PI_2 * r;
            let total = 2.0 * (sx + sy) + 4.0 * arc;
            let off = f32::from_bits(paint_phase.load(std::sync::atomic::Ordering::Relaxed));
            let mut s = -off;
            while s < total {
                let mid = s + 3.0;
                if mid >= 0.0 {
                    let m = mid % total;
                    let (pxx, pyy, horiz) = if m < sx {
                        (x0 + r + m, y0, true)
                    } else if m < sx + arc {
                        let a = -std::f32::consts::FRAC_PI_2 + (m - sx) / r;
                        (x1 - r + r * a.cos(), y0 + r + r * a.sin(), false)
                    } else if m < sx + arc + sy {
                        (x1, y0 + r + (m - sx - arc), false)
                    } else if m < sx + 2.0 * arc + sy {
                        let a = (m - sx - arc - sy) / r;
                        (x1 - r + r * a.cos(), y1 - r + r * a.sin(), false)
                    } else if m < 2.0 * sx + 2.0 * arc + sy {
                        (x1 - r - (m - (sx + 2.0 * arc + sy)), y1, true)
                    } else if m < 2.0 * sx + 3.0 * arc + sy {
                        let a = std::f32::consts::FRAC_PI_2 + (m - (2.0 * sx + 2.0 * arc + sy)) / r;
                        (x0 + r + r * a.cos(), y1 - r + r * a.sin(), false)
                    } else if m < 2.0 * sx + 3.0 * arc + 2.0 * sy {
                        (x0, y1 - r - (m - (2.0 * sx + 3.0 * arc + sy)), false)
                    } else {
                        let a = std::f32::consts::PI + (m - (2.0 * sx + 3.0 * arc + 2.0 * sy)) / r;
                        (x0 + r + r * a.cos(), y0 + r + r * a.sin(), false)
                    };
                    let t = ((pyy - y0) / (y1 - y0).max(1.0)).clamp(0.0, 1.0);
                    let alpha = top_a + (bot_a - top_a) * t;
                    let color = if active {
                        gpui_kit::hsla(0.075, 1.0, 0.52, alpha)
                    } else {
                        gpui_kit::hsla(0.0, 0.0, 0.9, alpha)
                    };
                    let (qx, qy, qw, qh) = if horiz && (pyy - y0).abs() < 0.6 || (pyy - y1).abs() < 0.6 && horiz {
                        (pxx - 3.0, pyy - 0.5, 6.0, 1.0)
                    } else if (pxx - x0).abs() < 0.6 || (pxx - x1).abs() < 0.6 {
                        (pxx - 0.5, pyy - 3.0, 1.0, 6.0)
                    } else {
                        (pxx - 1.0, pyy - 1.0, 2.0, 2.0)
                    };
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(bounds.origin.x + px(qx), bounds.origin.y + px(qy)),
                            size: size(px(qw), px(qh)),
                        },
                        color,
                    ));
                }
                s += 11.0;
            }
        },
    )
    .w_full()
    .h_full();
    let wrapper = div()
        .absolute()
        .top(px(1.0))
        .left(px(1.0))
        .right(px(1.0))
        .bottom(px(1.0))
        .child(canvas_el);
    let wrapper: AnyElement = if flow {
        let anim_phase = phase.clone();
        wrapper
            .with_animation(
                "dashflow-anim",
                gpui_kit::Animation::new(std::time::Duration::from_millis(2500)).repeat(),
                move |el, delta| {
                    anim_phase.store((delta * 22.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
                    el
                },
            )
            .into_any_element()
    } else {
        wrapper.into_any_element()
    };
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .border_1()
        .border_color(gpui_kit::hsla(0.0, 0.0, 0.25, 1.0))
        .rounded(px(radius))
        .child(wrapper)
        .into_any_element()
}

/// Waveform viewer with zoom + horizontal pan (v18): the real
/// timeline decode bars re-windowed by zoom/offset; drag pans,
/// buttons zoom/reset. Bars beyond the window are skipped.
fn waveform_viewer(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    // Reuse the timeline's real-waveform bars (256 samples over 100s).
    let bars = crate::timeline::waveform_bars(view, 256);
    let vw: f32 = 480.0;
    let vh: f32 = 80.0;
    let total_w = vw * view.wv_zoom;
    let off = view.wv_off.clamp(0.0, (total_w - vw).max(0.0));
    let x0 = off / total_w * 100.0;
    let x1 = (off + vw) / total_w * 100.0;
    let mut paint_bars = div()
        .absolute()
        .left(px(-off))
        .top(px(0.0))
        .flex()
        .flex_row()
        .items_end()
        .h_full();
    let _ = (x0, x1);
    for (_i, amp) in bars.iter().enumerate() {
        let bh = (*amp * vh).clamp(2.0, vh);
        paint_bars = paint_bars.child(
            div()
                .w(px(2.0))
                .h(px(bh))
                .mx(px(0.5))
                .bg(gpui_kit::hsla(0.75, 0.9, 0.65, 1.0)),
        );
    }
    div()
        .id("wv-box")
        .relative()
        .w(px(vw))
        .h(px(vh))
        .border_1()
        .border_color(gpui_kit::hsla(0.0, 0.0, 0.3, 1.0))
        .rounded(px(6.0))
        .overflow_hidden()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, _w, _cx| {
                this.wv_last = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _w, cx| {
            if ev.pressed_button.is_some() {
                if let Some((lx, _ly)) = this.wv_last {
                    let x = f32::from(ev.position.x);
                    let max_off = (vw * this.wv_zoom - vw).max(0.0);
                    this.wv_off = (this.wv_off - (x - lx)).clamp(0.0, max_off);
                    this.wv_last = Some((x, f32::from(ev.position.y)));
                    cx.notify();
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _ev, _w, _cx| {
                this.wv_last = None;
            }),
        )
        .child(paint_bars)
        .into_any_element()
}
