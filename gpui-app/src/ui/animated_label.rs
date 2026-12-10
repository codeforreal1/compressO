//! CompressO AnimatedLabel (`src/components/AnimatedLabel/index.tsx`).
//!
//! Smoothly crossfades text over `NORMAL_MS` (260ms) `ease_out_cubic` whenever the label changes.

use std::sync::Arc;

use gpui_kit::{
    div, AnimationExt, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window,
};

use super::motion::{anim, NORMAL_MS};

#[derive(Clone)]
struct LabelAnimState {
    last_text: SharedString,
    gen: usize,
}

#[derive(IntoElement)]
pub struct AnimatedLabel {
    id: ElementId,
    text: SharedString,
}

impl AnimatedLabel {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
        }
    }
}

impl RenderOnce for AnimatedLabel {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let text = self.text;
        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "lbl-state".into());
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| LabelAnimState {
            last_text: text.clone(),
            gen: 0,
        });

        let gen = state.update(cx, |st, _cx| {
            if st.last_text != text {
                st.last_text = text.clone();
                st.gen = st.gen.wrapping_add(1);
            }
            st.gen
        });

        let base = div().whitespace_nowrap().child(text);
        if gen > 0 {
            let anim_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), format!("lbl-{gen}").into());
            base.with_animation(anim_id, anim(NORMAL_MS), |el, delta| el.opacity(delta))
                .into_any_element()
        } else {
            base.into_any_element()
        }
    }
}
