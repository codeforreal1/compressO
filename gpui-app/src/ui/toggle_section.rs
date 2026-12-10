//! CompressO ToggleSection & SlidingPanels
//! (`src/components/ToggleSection/index.tsx`, `src/components/SlidingPanels/index.tsx`).
//!
//! - `SlidingPanels`: horizontal slide + fade transition (`220ms` `ease_out_quint`) between
//!   indexed panels, sliding in from the right when advancing and from the left when returning.
//! - `ToggleSection`: subtle `rounded-[12px]` container (`border-zinc-200 bg-zinc-50/60` light /
//!   `border-white/[0.06] bg-white/[0.02]` dark) with a centered `GlidingToggle` on top and
//!   `SlidingPanels` below.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    div, ease_out_quint, px, Animation, AnimationExt, AnyElement, ElementId, IntoElement,
    ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::gliding_toggle::{GlidingToggle, GlidingToggleOption};
use super::tokens::{rgb, rgba, ThemeTokens, ZINC_200};

#[derive(Clone)]
struct SlideAnimState {
    last_index: usize,
    dir: f32,
    gen: usize,
}

#[derive(IntoElement)]
pub struct SlidingPanels {
    id: ElementId,
    index: usize,
    panels: Vec<AnyElement>,
}

impl SlidingPanels {
    pub fn new(id: impl Into<ElementId>, index: usize, panels: Vec<AnyElement>) -> Self {
        Self { id: id.into(), index, panels }
    }
}

impl RenderOnce for SlidingPanels {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let count = self.panels.len();
        if count == 0 {
            return div().into_any_element();
        }
        let idx = self.index.min(count - 1);

        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "slide-state".into());
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| SlideAnimState {
            last_index: idx,
            dir: 1.0,
            gen: 0,
        });

        let (dir, gen) = state.update(cx, |st, _cx| {
            if st.last_index != idx {
                st.dir = if idx > st.last_index { 1.0 } else { -1.0 };
                st.last_index = idx;
                st.gen = st.gen.wrapping_add(1);
            }
            (st.dir, st.gen)
        });

        let active_panel = self.panels.into_iter().nth(idx).unwrap();
        let wrapper = div().w_full().overflow_hidden();

        if gen > 0 {
            let anim_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), format!("panel-{gen}").into());
            wrapper
                .child(
                    div()
                        .w_full()
                        .child(active_panel)
                        .with_animation(
                            anim_id,
                            Animation::new(Duration::from_millis(220))
                                .with_easing(ease_out_quint()),
                            move |el, delta| {
                                let x_off = dir * 24.0 * (1.0 - delta);
                                el.opacity(delta).ml(px(x_off))
                            },
                        ),
                )
                .into_any_element()
        } else {
            wrapper.child(active_panel).into_any_element()
        }
    }
}

pub struct ToggleSectionOption {
    pub value: SharedString,
    pub label: SharedString,
    pub content: AnyElement,
}

impl ToggleSectionOption {
    pub fn new(
        value: impl Into<SharedString>,
        label: impl Into<SharedString>,
        content: impl IntoElement,
    ) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            content: content.into_any_element(),
        }
    }
}

#[derive(IntoElement)]
pub struct ToggleSection {
    id: ElementId,
    options: [ToggleSectionOption; 2],
    value: SharedString,
    disabled: bool,
    on_change: Option<Rc<dyn Fn(SharedString, &mut Window, &mut gpui_kit::App)>>,
}

impl ToggleSection {
    pub fn new(
        id: impl Into<ElementId>,
        options: [ToggleSectionOption; 2],
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            options,
            value: value.into(),
            disabled: false,
            on_change: None,
        }
    }

    #[allow(dead_code)]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(
        mut self,
        f: impl Fn(SharedString, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ToggleSection {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let [opt0, opt1] = self.options;
        let active_idx = if self.value == opt1.value { 1 } else { 0 };

        let border = if tokens.dark {
            rgba(255, 255, 255, 0.06)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        };
        let bg = if tokens.dark {
            rgba(255, 255, 255, 0.02)
        } else {
            rgba(250, 250, 250, 0.60)
        };

        let toggle_id = ElementId::NamedChild(Arc::new(self.id.clone()), "gt".into());
        let mut toggle = GlidingToggle::new(
            toggle_id,
            vec![
                GlidingToggleOption::text(opt0.value, opt0.label),
                GlidingToggleOption::text(opt1.value, opt1.label),
            ],
        )
        .value(self.value)
        .disabled(self.disabled);

        if let Some(cb) = self.on_change {
            toggle = toggle.on_change(move |val, w, cx| cb(val, w, cx));
        }

        let panels_id = ElementId::NamedChild(Arc::new(self.id.clone()), "panels".into());
        let panels = SlidingPanels::new(panels_id, active_idx, vec![opt0.content, opt1.content]);

        div()
            .w_full()
            .rounded(px(12.0))
            .border_1()
            .border_color(border)
            .bg(bg)
            .px(px(12.0))
            .pt(px(12.0))
            .pb(px(10.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(div().w_full().flex().justify_center().child(toggle))
            .child(panels)
    }
}
