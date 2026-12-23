//! CompressO AnimatedNumber (`src/components/AnimatedNumber/index.tsx`).
//!
//! Smoothly counts from the previous numeric value to the new value over `PANEL_MS` (340ms)
//! with `ease_out_cubic`, formatting each frame with the caller's formatter closure.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    div, px, AnimationExt, ElementId, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce,
    Styled, Window,
};

use crate::ui::motion::{anim, PANEL_MS};
use crate::ui::tokens::ThemeTokens;

#[derive(Clone)]
struct NumberAnimState {
    last_val: f64,
    from_val: f64,
    to_val: f64,
    gen: usize,
}

#[derive(IntoElement)]
pub struct AnimatedNumber {
    id: ElementId,
    value: f64,
    format: Rc<dyn Fn(f64) -> String>,
    font_size: f32,
    font_weight: FontWeight,
    color: Option<Hsla>,
}

impl AnimatedNumber {
    pub fn new(
        id: impl Into<ElementId>,
        value: f64,
        format: impl Fn(f64) -> String + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            value,
            format: Rc::new(format),
            font_size: 24.0,
            font_weight: FontWeight::BOLD,
            color: None,
        }
    }

    #[allow(dead_code)]
    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size;
        self
    }

    #[allow(dead_code)]
    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        self.font_weight = weight;
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl RenderOnce for AnimatedNumber {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let target = self.value;
        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "num-state".into());
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| NumberAnimState {
            last_val: target,
            from_val: target,
            to_val: target,
            gen: 0,
        });

        let (from_val, to_val, gen) = state.update(cx, |st, _cx| {
            if (st.last_val - target).abs() > 1e-6 {
                st.from_val = st.last_val;
                st.to_val = target;
                st.last_val = target;
                st.gen = st.gen.wrapping_add(1);
            }
            (st.from_val, st.to_val, st.gen)
        });

        let color = self.color.unwrap_or_else(|| tokens.primary());
        let fmt = self.format;

        let base = div()
            .font_family("Poppins")
            .text_size(px(self.font_size))
            .font_weight(self.font_weight)
            .text_color(color)
            .whitespace_nowrap();

        if gen > 0 {
            let anim_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), format!("num-{gen}").into());
            base.with_animation(anim_id, anim(PANEL_MS), move |el, delta| {
                let v = from_val + (to_val - from_val) * (delta as f64);
                el.child(fmt(v))
            })
            .into_any_element()
        } else {
            base.child(fmt(to_val)).into_any_element()
        }
    }
}
