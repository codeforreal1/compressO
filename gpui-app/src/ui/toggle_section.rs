//! CompressO ToggleSection & SlidingPanels
//! (`src/components/ToggleSection/index.tsx`, `src/components/SlidingPanels/index.tsx`).
//!
//! - `SlidingPanels`: mirrors React's `SlidingPanels.tsx` — mounts all panels so every
//!   panel's natural height is known immediately, then animates **both** container height
//!   (`from_h -> to_h`) and horizontal slide (`dir * 28px -> 0`) simultaneously over `240ms`
//!   `ease_out_quint`.
//! - `ToggleSection`: subtle `rounded-[12px]` container (`border-zinc-200 bg-zinc-50/60` light /
//!   `border-white/[0.06] bg-white/[0.02]` dark) with a centered `GlidingToggle` on top and
//!   `SlidingPanels` below.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    canvas, div, ease_out_quint, px, Animation, AnimationExt, AnyElement, ElementId, IntoElement,
    ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::gliding_toggle::{GlidingToggle, GlidingToggleOption};
use super::tokens::{rgb, rgba, ThemeTokens, ZINC_200};

#[derive(Clone)]
struct SlideAnimState {
    last_index: usize,
    dir: f32,
    from_h: f32,
    to_h: f32,
    gen: usize,
    panel_heights: Vec<Rc<Cell<f32>>>,
}

#[derive(IntoElement)]
pub struct SlidingPanels {
    id: ElementId,
    index: usize,
    panels: Vec<AnyElement>,
}

impl SlidingPanels {
    pub fn new(id: impl Into<ElementId>, index: usize, panels: Vec<AnyElement>) -> Self {
        Self {
            id: id.into(),
            index,
            panels,
        }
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
            from_h: 0.0,
            to_h: 0.0,
            gen: 0,
            panel_heights: (0..count).map(|_| Rc::new(Cell::new(0.0))).collect(),
        });

        let (dir, from_h, to_h, gen, heights) = state.update(cx, |st, _cx| {
            while st.panel_heights.len() < count {
                st.panel_heights.push(Rc::new(Cell::new(0.0)));
            }
            if st.last_index != idx {
                let prev_h = st
                    .panel_heights
                    .get(st.last_index)
                    .map(|c| c.get())
                    .unwrap_or(0.0);
                let next_h = st.panel_heights.get(idx).map(|c| c.get()).unwrap_or(0.0);
                st.dir = if idx > st.last_index { 1.0 } else { -1.0 };
                st.from_h = prev_h;
                st.to_h = next_h;
                st.last_index = idx;
                st.gen = st.gen.wrapping_add(1);
            }
            (st.dir, st.from_h, st.to_h, st.gen, st.panel_heights.clone())
        });

        let mut active_slot: Option<AnyElement> = None;
        let mut hidden_measurers: Vec<AnyElement> = Vec::new();

        for (panel_idx, panel) in self.panels.into_iter().enumerate() {
            let h_cell = heights[panel_idx].clone();
            let measured = div()
                .relative()
                .w_full()
                .child(panel)
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            let h = f32::from(bounds.size.height);
                            if h > 1.0 {
                                h_cell.set(h);
                            }
                        },
                        |_b, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                );

            if panel_idx == idx {
                active_slot = Some(measured.into_any_element());
            } else {
                // Keep inactive panels mounted off-canvas (clipped by parent `overflow_hidden`)
                // so their natural heights are measured before the very first toggle.
                hidden_measurers.push(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(10000.0))
                        .w_full()
                        .opacity(0.0)
                        .child(measured)
                        .into_any_element(),
                );
            }
        }

        let active_el = active_slot.unwrap();

        if gen > 0 {
            let anim_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), format!("panel-{gen}").into());
            let h_target_cell = heights[idx].clone();
            let slide_child = div()
                .w_full()
                .child(active_el)
                .with_animation(
                    ElementId::NamedChild(
                        Arc::new(self.id.clone()),
                        format!("panel-x-{gen}").into(),
                    ),
                    Animation::new(Duration::from_millis(240)).with_easing(ease_out_quint()),
                    move |el, delta| {
                        let x_off = dir * 28.0 * (1.0 - delta);
                        el.opacity(delta).ml(px(x_off))
                    },
                );

            div()
                .relative()
                .w_full()
                .overflow_hidden()
                .child(slide_child)
                .children(hidden_measurers)
                .with_animation(
                    anim_id,
                    Animation::new(Duration::from_millis(240)).with_easing(ease_out_quint()),
                    move |el, delta| {
                        let live_to = if to_h > 1.0 {
                            to_h
                        } else {
                            h_target_cell.get()
                        };
                        if from_h > 1.0 && live_to > 1.0 && delta < 0.999 {
                            let h = from_h + (live_to - from_h) * delta;
                            el.h(px(h))
                        } else {
                            el
                        }
                    },
                )
                .into_any_element()
        } else {
            div()
                .relative()
                .w_full()
                .overflow_hidden()
                .child(active_el)
                .children(hidden_measurers)
                .into_any_element()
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
