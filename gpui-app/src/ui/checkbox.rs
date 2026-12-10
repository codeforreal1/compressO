//! CompressO Checkbox (`src/components/Checkbox/index.tsx` + HeroUI `Checkbox size="sm"`).
//!
//! 16×16px `rounded-[5px]` box with `border-2` when unchecked, primary accent fill + white
//! `Tick` icon when checked (with smooth `150ms` transition), `12px` Poppins label, and `0.50`
//! disabled opacity.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    div, ease_out_quint, px, Animation, AnimationExt, ElementId, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::icons::{CompressoIcon, CompressoIconName};
use super::tokens::{rgb, rgba, ThemeTokens, WHITE1};

#[derive(Clone)]
struct CheckboxAnimState {
    last_checked: bool,
    gen: usize,
}

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    label: Option<SharedString>,
    disabled: bool,
    on_change: Option<Rc<dyn Fn(bool, &mut Window, &mut gpui_kit::App)>>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            label: None,
            disabled: false,
            on_change: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(
        mut self,
        f: impl Fn(bool, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let checked = self.checked;

        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "cb-state".into());
        let anim_state = window.use_keyed_state(state_id, cx, |_w, _cx| CheckboxAnimState {
            last_checked: checked,
            gen: 0,
        });

        let gen = anim_state.update(cx, |st, _cx| {
            if st.last_checked != checked {
                st.last_checked = checked;
                st.gen = st.gen.wrapping_add(1);
            }
            st.gen
        });

        let border_unchecked = if tokens.dark {
            rgba(113, 113, 122, 0.70)
        } else {
            rgba(161, 161, 170, 0.75)
        };
        let white = rgb(WHITE1.0, WHITE1.1, WHITE1.2);
        let primary = tokens.primary();

        let mut box_el = div()
            .w(px(16.0))
            .h(px(16.0))
            .flex_shrink_0()
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center();

        if checked {
            box_el = box_el.bg(primary);
            let tick = CompressoIcon::new(CompressoIconName::Tick)
                .size(12.0)
                .color(white);
            if gen > 0 {
                let tick_id = ElementId::NamedChild(
                    Arc::new(self.id.clone()),
                    format!("cb-tick-{gen}").into(),
                );
                box_el = box_el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(tick)
                        .with_animation(
                            tick_id,
                            Animation::new(Duration::from_millis(150))
                                .with_easing(ease_out_quint()),
                            |el, delta| el.opacity(delta),
                        ),
                );
            } else {
                box_el = box_el.child(tick);
            }
        } else {
            box_el = box_el.border_2().border_color(border_unchecked);
        }

        let mut row = div()
            .id(self.id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .font_family("Poppins")
            .cursor_default()
            .child(box_el);

        if let Some(lbl) = self.label {
            row = row.child(
                div()
                    .text_size(px(12.0))
                    .text_color(tokens.foreground())
                    .child(lbl),
            );
        }

        if self.disabled {
            row = row.opacity(0.50);
        } else if let Some(cb) = self.on_change {
            let next = !checked;
            row = row.on_click(move |_ev, w, cx| {
                cb(next, w, cx);
            });
        }

        row
    }
}
