//! CompressO StepperInput (`src/components/StepperInput/index.tsx`).
//!
//! Row with `−` icon button (reusing `Button`), centered editable numeric
//! value inside CompressO's `h=32px` `rounded-[8px]` `glass_track` shell
//! with optional right-aligned `unit` slot (plain text or `UnitSwitch`),
//! and `+` icon button. Typing a value parses and clamps it through the
//! same `on_change` path as the buttons (synced-cell pattern from the
//! Resolution W/H inputs).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{Input, InputState};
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
    on_change: Option<Rc<dyn Fn(f64, &mut Window, &mut gpui_kit::App)>>,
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

    pub fn on_change(
        mut self,
        f: impl Fn(f64, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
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

        // Editable value (Tauri StepperInput is a typeable number field):
        // keyed InputState + synced-cell pattern from the Resolution W/H
        // inputs — typed text commits (clamped) through on_change, while
        // external value changes (buttons/presets) push back into the
        // input while it isn't being edited.
        let input_state = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "text".into()),
            cx,
            |w, cx| InputState::new(w, cx).default_value(formatted.clone()),
        );
        let synced = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "synced".into()),
            cx,
            |_w, _cx| Rc::new(RefCell::new(formatted.clone())),
        );
        {
            let synced_cell = synced.read(cx).clone();
            let cur = input_state.read(cx).value().trim().to_string();
            if cur != *synced_cell.borrow() {
                let typed = cur.clone();
                *synced_cell.borrow_mut() = cur;
                if !self.disabled {
                    if let Ok(v) = typed.parse::<f64>() {
                        let clamped = v.clamp(min, max);
                        if (clamped - val).abs() > f64::EPSILON {
                            if let Some(cb) = self.on_change.clone() {
                                window.defer(cx, move |w, cx| cb(clamped, w, cx));
                            }
                        }
                    }
                }
            } else if cur != formatted {
                *synced_cell.borrow_mut() = formatted.clone();
                let text = formatted.clone();
                input_state.update(cx, |st, cx| {
                    st.set_value(text, window, cx);
                });
            }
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
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_center()
                    .child(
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
