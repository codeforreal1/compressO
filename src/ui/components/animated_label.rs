//! CompressO AnimatedLabel (`src/components/AnimatedLabel/index.tsx`).
//!
//! Smoothly morphs width (`from_w -> to_w`) and crossfades `prev_text -> new_text`
//! over `SMOOTH_MS` (300ms) `ease_out_cubic` whenever the label changes — so any
//! `Button` containing an `AnimatedLabel` expands/shrinks smoothly without jumping.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, px, AnimationExt, ElementId, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window,
};

use crate::ui::motion::{anim, SMOOTH_MS};

#[derive(Clone)]
struct LabelAnimState {
    last_text: SharedString,
    prev_text: SharedString,
    from_w: f32,
    gen: usize,
    live_w: Rc<Cell<f32>>,
    target_w: Rc<Cell<f32>>,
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
            prev_text: text.clone(),
            from_w: 0.0,
            gen: 0,
            live_w: Rc::new(Cell::new(0.0)),
            target_w: Rc::new(Cell::new(0.0)),
        });

        let (prev_text, from_w, gen, live_w_cell, target_w_cell) = state.update(cx, |st, _cx| {
            if st.last_text != text {
                st.prev_text = st.last_text.clone();
                st.from_w = st.live_w.get();
                st.target_w.set(0.0);
                st.last_text = text.clone();
                st.gen = st.gen.wrapping_add(1);
            }
            (
                st.prev_text.clone(),
                st.from_w,
                st.gen,
                st.live_w.clone(),
                st.target_w.clone(),
            )
        });

        // Always measure the new text's exact intrinsic width off-flow so the very next
        // animation frame interpolates smoothly from `from_w -> target_w`.
        let tw_write = target_w_cell.clone();
        let lw_write = live_w_cell.clone();
        let measurer = div()
            .absolute()
            .top_0()
            .left(px(10000.0))
            .opacity(0.0)
            .whitespace_nowrap()
            .child(text.clone())
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        let w = f32::from(bounds.size.width);
                        if w > 0.5 {
                            tw_write.set(w);
                            lw_write.set(w);
                        }
                    },
                    |_b, (), _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            );

        if gen > 0 && from_w > 0.5 {
            let wrap_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), format!("lbl-w-{gen}").into());
            let tw_read = target_w_cell.clone();
            let text_new = text.clone();
            let text_old = prev_text.clone();

            // Estimate fallback target width by char ratio on frame 0 before `canvas` fires,
            // then smoothly lock to the exact measured `target_w` on frame 1+.
            let old_chars = text_old.len().max(1) as f32;
            let new_chars = text_new.len().max(1) as f32;
            let est_w = from_w * (new_chars / old_chars);

            div()
                .relative()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .whitespace_nowrap()
                .child(measurer)
                .with_animation(wrap_id, anim(SMOOTH_MS), move |el, delta| {
                    let measured_to = tw_read.get();
                    let to_w = if measured_to > 0.5 {
                        measured_to
                    } else {
                        est_w
                    };
                    let cur_w = from_w + (to_w - from_w) * delta;

                    let el = if delta >= 0.999 {
                        el
                    } else {
                        el.w(px(cur_w))
                    };

                    el.child(
                        div()
                            .whitespace_nowrap()
                            .opacity(delta)
                            .child(text_new.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .whitespace_nowrap()
                            .opacity((1.0 - delta).max(0.0))
                            .child(text_old.clone()),
                    )
                })
                .into_any_element()
        } else {
            div()
                .relative()
                .whitespace_nowrap()
                .child(measurer)
                .child(text)
                .into_any_element()
        }
    }
}
