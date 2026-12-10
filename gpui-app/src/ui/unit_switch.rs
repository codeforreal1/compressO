//! CompressO UnitSwitch (`src/components/UnitSwitch/index.tsx`).
//!
//! Clickable unit label (`["MB", "GB"]`) with smooth `180ms` vertical slide transition
//! inside an `overflow_hidden` `h(16px)` clip box.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    div, ease_out_quint, px, Animation, AnimationExt, ElementId, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::tokens::ThemeTokens;

#[derive(Clone)]
struct UnitAnimState {
    last_larger: bool,
    gen: usize,
}

#[derive(IntoElement)]
pub struct UnitSwitch {
    id: ElementId,
    units: [SharedString; 2],
    is_larger: bool,
    disabled: bool,
    on_toggle: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
}

impl UnitSwitch {
    pub fn new(
        id: impl Into<ElementId>,
        small: impl Into<SharedString>,
        large: impl Into<SharedString>,
        is_larger: bool,
    ) -> Self {
        Self {
            id: id.into(),
            units: [small.into(), large.into()],
            is_larger,
            disabled: false,
            on_toggle: None,
        }
    }

    #[allow(dead_code)]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_toggle(mut self, f: impl Fn(&mut Window, &mut gpui_kit::App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for UnitSwitch {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let is_larger = self.is_larger;
        let label = if is_larger {
            self.units[1].clone()
        } else {
            self.units[0].clone()
        };

        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "unit-state".into());
        let anim_state = window.use_keyed_state(state_id, cx, |_w, _cx| UnitAnimState {
            last_larger: is_larger,
            gen: 0,
        });

        let gen = anim_state.update(cx, |st, _cx| {
            if st.last_larger != is_larger {
                st.last_larger = is_larger;
                st.gen = st.gen.wrapping_add(1);
            }
            st.gen
        });

        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();

        let text_el = if gen > 0 {
            let anim_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), format!("unit-{gen}").into());
            let start_y: f32 = if is_larger { 10.0 } else { -10.0 };
            div()
                .text_size(px(12.0))
                .child(label)
                .with_animation(
                    anim_id,
                    Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                    move |el, delta| el.opacity(delta).mt(px(start_y * (1.0 - delta))),
                )
                .into_any_element()
        } else {
            div().text_size(px(12.0)).child(label).into_any_element()
        };

        let mut btn = div()
            .id(self.id)
            .h(px(16.0))
            .px(px(2.0))
            .rounded(px(4.0))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .font_family("Poppins")
            .text_color(muted)
            .cursor_default()
            .child(text_el);

        if !self.disabled {
            btn = btn.hover(move |s| s.text_color(fg));
            if let Some(cb) = self.on_toggle {
                btn = btn.on_click(move |_ev, w, cx| cb(w, cx));
            }
        }

        btn
    }
}
