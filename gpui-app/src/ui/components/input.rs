//! CompressO `TextInput` and `NumberInput` components — 1:1 GPUI port of
//! `src/components/TextInput/index.tsx` and `src/components/NumberInput/index.tsx`.
//!
//! Uses `gpui_kit::component::input::Input` with `.appearance(false)` inside
//! CompressO's exact `glassTrack` / `glassTrackHover` wrapper (`h=32px`,
//! `rounded-[8px]`, `px=12px`), giving full native OS text editing (cursor,
//! selection, copy/paste, IME) with 1:1 visual parity.

use std::rc::Rc;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, AnyElement, App, ElementId, Entity, Focusable, FontWeight, IntoElement, RenderOnce,
    SharedString, Window,
};

use crate::ui::glass::{glass_track, glass_track_hover};
use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::tokens::{rgba, ThemeTokens, ZINC_100};

// ---------------------------------------------------------------------------
// TextInput
// ---------------------------------------------------------------------------

#[derive(IntoElement)]
pub struct TextInput {
    id: ElementId,
    state: Entity<InputState>,
    label: Option<SharedString>,
    start_content: Option<AnyElement>,
    end_content: Option<AnyElement>,
    padding_x: f32,
    clearable: bool,
    disabled: bool,
    error_message: Option<SharedString>,
    description: Option<SharedString>,
}

#[allow(dead_code)]
impl TextInput {
    pub fn new(id: impl Into<ElementId>, state: Entity<InputState>) -> Self {
        Self {
            id: id.into(),
            state,
            label: None,
            start_content: None,
            end_content: None,
            padding_x: 10.,
            clearable: false,
            disabled: false,
            error_message: None,
            description: None,
        }
    }

    pub fn padding_x(mut self, padding: f32) -> Self {
        self.padding_x = padding;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn start_content(mut self, el: impl IntoElement) -> Self {
        self.start_content = Some(el.into_any_element());
        self
    }

    pub fn end_content(mut self, el: impl IntoElement) -> Self {
        self.end_content = Some(el.into_any_element());
        self
    }

    pub fn clearable(mut self, clearable: bool) -> Self {
        self.clearable = clearable;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn error_message(mut self, msg: impl Into<SharedString>) -> Self {
        self.error_message = Some(msg.into());
        self
    }

    pub fn description(mut self, desc: impl Into<SharedString>) -> Self {
        self.description = Some(desc.into());
        self
    }
}

impl RenderOnce for TextInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let is_invalid = self.error_message.is_some();
        let is_focused = self.state.read(cx).focus_handle(cx).is_focused(window);
        let has_value = !self.state.read(cx).value().is_empty();

        let (base_bg, base_border) = glass_track(tokens.dark);
        let hover_bg = glass_track_hover(tokens.dark);
        let focus_bg = if tokens.dark {
            rgba(255, 255, 255, 0.05)
        } else {
            gpui_kit::Hsla::from(crate::ui::tokens::rgb(ZINC_100.0, ZINC_100.1, ZINC_100.2))
        };

        let wrapper_bg = if is_invalid {
            tokens.danger_alpha(if tokens.dark { 0.20 } else { 0.14 })
        } else if is_focused {
            focus_bg
        } else {
            base_bg
        };
        let wrapper_border = if is_invalid {
            tokens.danger_alpha(0.35)
        } else {
            base_border
        };

        let has_start = self.start_content.is_some();
        let mut field = div()
            .id(self.id.clone())
            .w_full()
            .h(px(32.0))
            .px(px(self.padding_x))
            .rounded(px(8.0))
            .border_1()
            .border_color(wrapper_border)
            .bg(wrapper_bg)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(if has_start { 3.0 } else { 6.0 }))
            .font_family("Poppins")
            .text_size(px(12.0))
            .text_color(tokens.foreground());

        if !self.disabled && !is_focused {
            field = field.hover(move |s| s.bg(hover_bg));
        }
        if self.disabled {
            field = field.opacity(0.50);
        }

        if let Some(start) = self.start_content {
            field = field.child(div().flex_shrink_0().flex().items_center().child(start));
        }

        let inner_input = Input::new(&self.state)
            .small()
            .appearance(false)
            .bordered(false)
            .disabled(self.disabled);

        field = field.child(div().flex_1().min_w(px(0.0)).child(inner_input));

        if self.clearable && has_value && !self.disabled {
            let clear_state = self.state.clone();
            let clear_bg = if tokens.dark {
                crate::ui::tokens::rgba(255, 255, 255, 0.22)
            } else {
                crate::ui::tokens::rgba(0, 0, 0, 0.25)
            };
            let clear_fg = if tokens.dark {
                crate::ui::tokens::rgb(0, 0, 0)
            } else {
                crate::ui::tokens::rgb(255, 255, 255)
            };
            field = field.child(
                div()
                    .id(ElementId::NamedChild(
                        std::sync::Arc::new(self.id.clone()),
                        "clear".into(),
                    ))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(16.0))
                    .h(px(16.0))
                    .rounded(px(9999.0))
                    .bg(clear_bg)
                    .hover(|s| s.opacity(0.80))
                    .cursor_default()
                    .on_click(move |_ev, window, cx| {
                        clear_state.update(cx, |st, cx| {
                            st.set_value("", window, cx);
                        });
                    })
                    .child(
                        CompressoIcon::new(CompressoIconName::Cross)
                            .size(12.0)
                            .color(clear_fg),
                    ),
            );
        }

        if let Some(end) = self.end_content {
            field = field.child(div().flex_shrink_0().flex().items_center().child(end));
        }

        let mut root = div().w_full().flex().flex_col();

        if let Some(label) = self.label {
            root = root.child(
                div()
                    .mb(px(6.0))
                    .font_family("Poppins")
                    .font_weight(FontWeight::NORMAL)
                    .text_size(px(12.0))
                    .text_color(if is_invalid {
                        tokens.danger_flat_text()
                    } else {
                        tokens.foreground()
                    })
                    .child(label),
            );
        }

        root = root.child(field);

        if let Some(err) = self.error_message {
            root = root.child(
                div()
                    .mt(px(4.0))
                    .font_family("Poppins")
                    .text_size(px(11.0))
                    .text_color(tokens.danger_flat_text())
                    .child(err),
            );
        } else if let Some(desc) = self.description {
            root = root.child(
                div()
                    .mt(px(4.0))
                    .font_family("Poppins")
                    .text_size(px(11.0))
                    .text_color(tokens.muted_foreground())
                    .child(desc),
            );
        }

        root
    }
}

// ---------------------------------------------------------------------------
// NumberInput
// ---------------------------------------------------------------------------

type NumberStepHandler = Rc<dyn Fn(f64, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct NumberInput {
    id: ElementId,
    state: Entity<InputState>,
    label: Option<SharedString>,
    unit: Option<SharedString>,
    min: Option<f64>,
    max: Option<f64>,
    step: f64,
    disabled: bool,
    error_message: Option<SharedString>,
    show_steppers: bool,
    on_step: Option<NumberStepHandler>,
}

#[allow(dead_code)]
impl NumberInput {
    pub fn new(id: impl Into<ElementId>, state: Entity<InputState>) -> Self {
        Self {
            id: id.into(),
            state,
            label: None,
            unit: None,
            min: None,
            max: None,
            step: 1.0,
            disabled: false,
            error_message: None,
            show_steppers: true,
            on_step: None,
        }
    }

    /// Show the integrated ▲▼ stepper chevrons (default true; the
    /// resolution Width/Height inputs hide them — values are typed).
    pub fn steppers(mut self, show: bool) -> Self {
        self.show_steppers = show;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    pub fn min(mut self, min: f64) -> Self {
        self.min = Some(min);
        self
    }

    pub fn max(mut self, max: f64) -> Self {
        self.max = Some(max);
        self
    }

    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn error_message(mut self, msg: impl Into<SharedString>) -> Self {
        self.error_message = Some(msg.into());
        self
    }

    pub fn on_step(
        mut self,
        handler: impl Fn(f64, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_step = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for NumberInput {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let step = self.step;
        let min = self.min;
        let max = self.max;
        let disabled = self.disabled;

        let step_apply = move |dir: f64, state: &Entity<InputState>, on_step: &Option<NumberStepHandler>, window: &mut Window, cx: &mut App| {
            let cur = state.read(cx).value().trim().parse::<f64>().unwrap_or(0.0);
            let mut next = cur + dir * step;
            if let Some(lo) = min {
                next = next.max(lo);
            }
            if let Some(hi) = max {
                next = next.min(hi);
            }
            let text = if (next - next.round()).abs() < 1e-6 {
                format!("{}", next.round() as i64)
            } else {
                format!("{next:.2}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
            };
            state.update(cx, |st, cx| {
                st.set_value(text, window, cx);
            });
            if let Some(cb) = on_step {
                cb(next, window, cx);
            }
        };

        let arrow_color = tokens.muted_foreground();
        let arrow_hover = tokens.foreground();
        let st_inc = self.state.clone();
        let st_dec = self.state.clone();
        let cb_inc = self.on_step.clone();
        let cb_dec = self.on_step.clone();

        let mut inc_btn = div()
            .id(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "inc".into(),
            ))
            .h(px(12.0))
            .w(px(16.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(8.0))
            .text_color(arrow_color)
            .cursor_default()
            .child("▲");

        let mut dec_btn = div()
            .id(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "dec".into(),
            ))
            .h(px(12.0))
            .w(px(16.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(8.0))
            .text_color(arrow_color)
            .cursor_default()
            .child("▼");

        if !disabled {
            inc_btn = inc_btn
                .hover(move |s| s.text_color(arrow_hover))
                .on_click(move |_ev, w, cx| step_apply(1.0, &st_inc, &cb_inc, w, cx));
            dec_btn = dec_btn
                .hover(move |s| s.text_color(arrow_hover))
                .on_click(move |_ev, w, cx| step_apply(-1.0, &st_dec, &cb_dec, w, cx));
        }

        let mut end_row = div().flex().flex_row().items_center().gap(px(4.0));
        if let Some(unit) = self.unit {
            end_row = end_row.child(
                div()
                    .text_size(px(11.0))
                    .text_color(tokens.muted_foreground())
                    .child(unit),
            );
        }
        if self.show_steppers {
            end_row = end_row.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(inc_btn)
                    .child(dec_btn),
            );
        }

        let mut input = TextInput::new(self.id, self.state)
            .disabled(disabled)
            .end_content(end_row);
        if let Some(lbl) = self.label {
            input = input.label(lbl);
        }
        if let Some(err) = self.error_message {
            input = input.error_message(err);
        }
        input
    }
}
