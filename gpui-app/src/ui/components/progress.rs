//! CompressO Progress & CircularProgress (`src/components/Progress/index.tsx`).
//!
//! 1:1 visual port of HeroUI `Progress` and `CircularProgress`:
//! - `Progress`: linear pill bar (`Sm` 4px, `Md` 12px, `Lg` 16px), optional label + value label,
//!   determinate fill & smooth indeterminate sweep.
//! - `CircularProgress`: vector SVG-quality ring drawn via `PathBuilder::stroke`, sizes `Sm` (32px),
//!   `Md` (40px), `Lg` (48px), optional centered `value%` label, determinate & indeterminate modes.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use gpui_kit::{
    canvas, div, point, px, relative, Animation, AnimationExt, ElementId, FontWeight, Hsla,
    IntoElement, ParentElement, PathBuilder, RenderOnce, SharedString, Styled, Window,
};

use crate::ui::tokens::{rgba, ThemeTokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProgressSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl ProgressSize {
    fn height_px(self) -> f32 {
        match self {
            Self::Sm => 4.0,
            Self::Md => 12.0,
            Self::Lg => 16.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum ProgressColor {
    #[default]
    Primary,
    Success,
    Danger,
    Warning,
    Default,
}

impl ProgressColor {
    fn resolve(self, tokens: &ThemeTokens) -> Hsla {
        match self {
            Self::Primary => tokens.primary(),
            Self::Success => tokens.success(),
            Self::Danger => tokens.danger(),
            Self::Warning => tokens.warning(),
            Self::Default => tokens.muted_foreground(),
        }
    }
}

#[derive(IntoElement)]
pub struct Progress {
    id: ElementId,
    value: f32,
    size: ProgressSize,
    color: ProgressColor,
    label: Option<SharedString>,
    show_value_label: bool,
    indeterminate: bool,
    dark_override: Option<bool>,
}

impl Progress {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            value: 0.0,
            size: ProgressSize::Md,
            color: ProgressColor::Primary,
            label: None,
            show_value_label: false,
            indeterminate: false,
            dark_override: None,
        }
    }

    pub fn dark(mut self, dark: bool) -> Self {
        self.dark_override = Some(dark);
        self
    }

    pub fn value(mut self, value: f32) -> Self {
        self.value = value.clamp(0.0, 100.0);
        self
    }

    pub fn size(mut self, size: ProgressSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: ProgressColor) -> Self {
        self.color = color;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn show_value_label(mut self, show: bool) -> Self {
        self.show_value_label = show;
        self
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let mut tokens = ThemeTokens::from_cx(cx);
        if let Some(dark) = self.dark_override {
            tokens.dark = dark;
        }
        let h = self.size.height_px();
        let fill_color = self.color.resolve(&tokens);
        let track_color = if tokens.dark {
            rgba(63, 63, 70, 0.50)
        } else {
            rgba(212, 212, 216, 0.45)
        };

        let mut root = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .font_family("Poppins");

        if self.label.is_some() || self.show_value_label {
            let mut header = div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .text_size(px(14.0))
                .text_color(tokens.foreground());

            if let Some(lbl) = self.label {
                header = header.child(div().child(lbl));
            } else {
                header = header.child(div());
            }

            if self.show_value_label && !self.indeterminate {
                header = header.child(div().child(format!("{}%", self.value.round() as i32)));
            }

            root = root.child(header);
        }

        let track = div()
            .relative()
            .w_full()
            .h(px(h))
            .rounded_full()
            .bg(track_color)
            .overflow_hidden();

        let track = if self.indeterminate {
            let anim_id = self.id.clone();
            track.child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(relative(0.40))
                    .rounded_full()
                    .bg(fill_color)
                    .with_animation(
                        anim_id,
                        Animation::new(Duration::from_millis(1200)).repeat(),
                        |el, delta| {
                            // Sweep smoothly from -40% to 100%
                            let left_frac = -0.40 + delta * 1.40;
                            el.left(relative(left_frac))
                        },
                    ),
            )
        } else {
            let frac = (self.value / 100.0).clamp(0.0, 1.0);
            track.child(
                div()
                    .h_full()
                    .w(relative(frac))
                    .rounded_full()
                    .bg(fill_color),
            )
        };

        root.child(track)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CircularProgressSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl CircularProgressSize {
    fn diameter_px(self) -> f32 {
        match self {
            Self::Sm => 32.0,
            Self::Md => 40.0,
            Self::Lg => 48.0,
        }
    }

    fn font_px(self) -> f32 {
        match self {
            Self::Sm => 9.0,
            Self::Md => 10.0,
            Self::Lg => 11.0,
        }
    }
}

#[derive(IntoElement)]
pub struct CircularProgress {
    id: ElementId,
    value: f32,
    size: CircularProgressSize,
    color: ProgressColor,
    stroke_width: f32,
    show_value_label: bool,
    indeterminate: bool,
    on_dark: bool,
}

impl CircularProgress {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            value: 0.0,
            size: CircularProgressSize::Md,
            color: ProgressColor::Primary,
            stroke_width: 3.0,
            show_value_label: false,
            indeterminate: false,
            on_dark: false,
        }
    }

    /// Use crisp white value text and translucent white track (for rings over dark media scrims).
    pub fn on_dark(mut self, on_dark: bool) -> Self {
        self.on_dark = on_dark;
        self
    }

    pub fn value(mut self, value: f32) -> Self {
        self.value = value.clamp(0.0, 100.0);
        self
    }

    pub fn size(mut self, size: CircularProgressSize) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: ProgressColor) -> Self {
        self.color = color;
        self
    }

    pub fn stroke_width(mut self, width: f32) -> Self {
        self.stroke_width = width;
        self
    }

    pub fn show_value_label(mut self, show: bool) -> Self {
        self.show_value_label = show;
        self
    }

    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }
}

/// Paints a smooth circular arc using `PathBuilder::stroke`.
pub(crate) fn paint_arc(
    window: &mut Window,
    center_x: f32,
    center_y: f32,
    radius: f32,
    start_rad: f32,
    sweep_rad: f32,
    stroke_w: f32,
    color: Hsla,
) {
    if sweep_rad.abs() < 0.001 || radius <= 0.5 {
        return;
    }
    let steps = ((sweep_rad.abs() / TAU) * 64.0).ceil().clamp(6.0, 72.0) as usize;
    let mut pb = PathBuilder::stroke(px(stroke_w));
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = start_rad + sweep_rad * t;
        let pt = point(
            px(center_x + radius * angle.cos()),
            px(center_y + radius * angle.sin()),
        );
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

impl RenderOnce for CircularProgress {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let side = self.size.diameter_px();
        let stroke_w = self.stroke_width;
        let fill_color = self.color.resolve(&tokens);
        let track_color = if self.on_dark {
            rgba(255, 255, 255, 0.24)
        } else if tokens.dark {
            rgba(63, 63, 70, 0.55)
        } else {
            rgba(212, 212, 216, 0.55)
        };
        let value_color = if self.on_dark {
            rgba(255, 255, 255, 0.96)
        } else {
            tokens.foreground()
        };
        let frac = (self.value / 100.0).clamp(0.0, 1.0);

        let mut root = div()
            .relative()
            .w(px(side))
            .h(px(side))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .font_family("Poppins");

        if self.indeterminate {
            let anim_id = self.id.clone();
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .with_animation(
                        anim_id,
                        Animation::new(Duration::from_millis(850)).repeat(),
                        move |el, delta| {
                            let start = -FRAC_PI_2 + delta * TAU;
                            el.child(
                                canvas(
                                    |_b, _w, _cx| {},
                                    move |bounds, (), window, _cx| {
                                        let cx_p = f32::from(bounds.origin.x)
                                            + f32::from(bounds.size.width) * 0.5;
                                        let cy_p = f32::from(bounds.origin.y)
                                            + f32::from(bounds.size.height) * 0.5;
                                        let r = (f32::from(bounds.size.width)
                                            .min(f32::from(bounds.size.height))
                                            * 0.5)
                                            - stroke_w * 0.5
                                            - 1.0;
                                        paint_arc(window, cx_p, cy_p, r, 0.0, TAU, stroke_w, track_color);
                                        paint_arc(
                                            window,
                                            cx_p,
                                            cy_p,
                                            r,
                                            start,
                                            TAU * 0.32,
                                            stroke_w,
                                            fill_color,
                                        );
                                    },
                                )
                                .size_full(),
                            )
                        },
                    ),
            );
        } else {
            root = root.child(
                canvas(
                    |_b, _w, _cx| {},
                    move |bounds, (), window, _cx| {
                        let cx_p =
                            f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                        let cy_p =
                            f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                        let r = (f32::from(bounds.size.width)
                            .min(f32::from(bounds.size.height))
                            * 0.5)
                            - stroke_w * 0.5
                            - 1.0;
                        paint_arc(window, cx_p, cy_p, r, 0.0, TAU, stroke_w, track_color);
                        if frac > 0.0 {
                            paint_arc(
                                window,
                                cx_p,
                                cy_p,
                                r,
                                -FRAC_PI_2,
                                frac * TAU,
                                stroke_w,
                                fill_color,
                            );
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        }

        if self.show_value_label && !self.indeterminate {
            root = root.child(
                div()
                    .text_size(px(self.size.font_px()))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(value_color)
                    .child(format!("{}%", self.value.round() as i32)),
            );
        }

        root
    }
}
