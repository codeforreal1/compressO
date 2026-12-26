//! Editable numeric field with step buttons. Keep drafts local to the input
//! so an unrelated redraw cannot replace an empty field or a trailing dot.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::Sizable;
use gpui_kit::{
    div, px, AnyElement, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window,
};

use super::button::{Button, ButtonSize, ButtonVariant};
use crate::ui::glass::{glass_track, glass_track_hover};
use crate::ui::tokens::{rgb, ThemeTokens, ZINC_400, ZINC_600};

fn format_stepper_value(value: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, value);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

type OnChange = Rc<dyn Fn(f64, &mut Window, &mut gpui_kit::App)>;

#[derive(Clone)]
struct EditSettings {
    value: f64,
    min: f64,
    max: f64,
    decimals: usize,
    on_change: Option<OnChange>,
}

impl EditSettings {
    fn parse(&self, text: &str, commit: bool) -> Option<f64> {
        let text = text.trim();
        if !commit && text.ends_with('.') {
            return None;
        }
        let value = text.parse::<f64>().ok().filter(|v| v.is_finite())?;
        if !commit && !(self.min..=self.max).contains(&value) {
            return None;
        }
        let scale = 10_f64.powi(self.decimals as i32);
        Some(((value * scale).round() / scale).clamp(self.min, self.max))
    }
}

#[derive(IntoElement)]
pub struct StepperInput {
    id: ElementId,
    value: f64,
    min_value: f64,
    max_value: f64,
    step: f64,
    decimals: usize,
    label: Option<SharedString>,
    unit: Option<AnyElement>,
    disabled: bool,
    on_change: Option<OnChange>,
}

impl StepperInput {
    pub fn new(id: impl Into<ElementId>, value: f64) -> Self {
        Self {
            id: id.into(),
            value,
            min_value: 0.0,
            max_value: 100.0,
            step: 1.0,
            decimals: 1,
            label: None,
            unit: None,
            disabled: false,
            on_change: None,
        }
    }

    pub fn min_value(mut self, min: f64) -> Self {
        self.min_value = min;
        self
    }

    pub fn max_value(mut self, max: f64) -> Self {
        self.max_value = max;
        self
    }

    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    #[allow(dead_code)]
    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn unit(mut self, unit: impl IntoElement) -> Self {
        self.unit = Some(unit.into_any_element());
        self
    }

    #[allow(dead_code)]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(mut self, f: impl Fn(f64, &mut Window, &mut gpui_kit::App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for StepperInput {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let (track_bg, track_border) = glass_track(tokens.dark);
        let track_hover = glass_track_hover(tokens.dark);
        let label_color = if tokens.dark {
            rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2)
        } else {
            rgb(ZINC_600.0, ZINC_600.1, ZINC_600.2)
        };

        let val = self.value;
        let min = self.min_value;
        let max = self.max_value;
        let step = self.step;
        let formatted = format_stepper_value(val, self.decimals);

        let input_state = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "text".into()),
            cx,
            |w, cx| InputState::new(w, cx).default_value(formatted.clone()),
        );
        let settings = EditSettings {
            value: val,
            min,
            max,
            decimals: self.decimals,
            on_change: self.on_change.clone().filter(|_| !self.disabled),
        };
        // Subscribe once, but use the latest bounds, units and callback.
        let editor = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "editor".into()),
            cx,
            |window, cx| {
                let current = Rc::new(RefCell::new(settings.clone()));
                let latest = current.clone();
                let subscription = window.subscribe(
                    &input_state,
                    cx,
                    move |input, event: &InputEvent, window, cx| {
                        let commit = match event {
                            InputEvent::Change => false,
                            InputEvent::Blur | InputEvent::PressEnter { .. } => true,
                            _ => return,
                        };
                        let edit = latest.borrow().clone();
                        let Some(change) = &edit.on_change else {
                            return;
                        };
                        let text = input.read(cx).value();
                        let next = edit.parse(&text, commit).unwrap_or(edit.value);
                        if commit {
                            let normalized = format_stepper_value(next, edit.decimals);
                            if text.as_ref() != normalized {
                                input.update(cx, |state, cx| {
                                    state.set_value(normalized, window, cx)
                                });
                            }
                        }
                        if (next - edit.value).abs() > f64::EPSILON {
                            latest.borrow_mut().value = next;
                            change(next, window, cx);
                        }
                    },
                );
                (current, subscription)
            },
        );
        let previous = editor.read(cx).0.replace(settings);
        // Button, preset or unit changes are external. Echoes of our own
        // edits must leave selection, undo history and the caret untouched.
        if previous.value != val
            || previous.decimals != self.decimals
            || previous.on_change.is_some() != (self.on_change.is_some() && !self.disabled)
        {
            input_state.update(cx, |state, cx| state.set_value(formatted, window, cx));
        }

        let dec_id = ElementId::NamedChild(Arc::new(self.id.clone()), "dec".into());
        let mut dec_btn = Button::new(dec_id)
            .icon_only()
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Flat)
            .label("−")
            .disabled(self.disabled || val <= min);

        if let Some(ref cb) = self.on_change {
            let cb_dec = cb.clone();
            dec_btn = dec_btn.on_click(move |_ev, w, cx| {
                let next = (val - step).clamp(min, max);
                if (next - val).abs() > f64::EPSILON {
                    cb_dec(next, w, cx);
                }
            });
        }

        let inc_id = ElementId::NamedChild(Arc::new(self.id.clone()), "inc".into());
        let mut inc_btn = Button::new(inc_id)
            .icon_only()
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Flat)
            .label("+")
            .disabled(self.disabled || val >= max);

        if let Some(ref cb) = self.on_change {
            let cb_inc = cb.clone();
            inc_btn = inc_btn.on_click(move |_ev, w, cx| {
                let next = (val + step).clamp(min, max);
                if (next - val).abs() > f64::EPSILON {
                    cb_inc(next, w, cx);
                }
            });
        }

        let mut field = div()
            .relative()
            .flex_1()
            .h(px(32.0))
            .px(px(10.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(track_border)
            .bg(track_bg)
            .flex()
            .items_center()
            .justify_center()
            .font_family("Poppins")
            .text_size(px(13.0))
            .font_weight(FontWeight::NORMAL)
            .text_color(tokens.foreground())
            .child(
                div().flex_1().min_w(px(0.0)).text_center().child(
                    Input::new(&input_state)
                        .small()
                        .appearance(false)
                        .bordered(false)
                        .text_align(gpui_kit::TextAlign::Center)
                        .disabled(self.disabled),
                ),
            );

        if let Some(unit_el) = self.unit {
            field = field.child(
                div()
                    .absolute()
                    .right(px(8.0))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(unit_el),
            );
        }

        if self.disabled {
            field = field.opacity(0.50);
        } else {
            field = field.hover(move |s| s.bg(track_hover));
        }

        let mut root = div().w_full().flex().flex_col().font_family("Poppins");

        if let Some(lbl) = self.label {
            root = root.child(
                div()
                    .mb(px(6.0))
                    .text_size(px(12.0))
                    .text_color(label_color)
                    .child(lbl),
            );
        }

        root.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(dec_btn)
                .child(field)
                .child(inc_btn),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepper_keeps_partial_input_until_commit() {
        let edit = EditSettings {
            value: 1.0,
            min: 0.1,
            max: 10000.0,
            decimals: 1,
            on_change: None,
        };
        for text in ["", ".", "0", "0.", "1.", "NaN", "inf", "1.2.3"] {
            assert_eq!(edit.parse(text, false), None);
        }
        for text in [".5", "0.5", "1.5", "12.5"] {
            assert_eq!(edit.parse(text, false), edit.parse(text, true));
            assert_eq!(edit.parse(text, true), text.parse().ok());
        }
        assert_eq!(edit.parse("", true), None);
        assert_eq!(edit.parse("1.", true), Some(1.0));
        assert_eq!(edit.parse("0", true), Some(0.1));
        assert_eq!(edit.parse("10001", true), Some(10000.0));
        assert_eq!(format_stepper_value(0.0005, 4), "0.0005");
    }
}
