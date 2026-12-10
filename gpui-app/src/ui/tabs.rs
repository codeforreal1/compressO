//! CompressO `Tabs` component — 1:1 GPUI port of `src/components/Tabs/index.tsx`
//! and HeroUI `Tabs` (`size="sm"`).
//!
//! Recessed `glassTrack` container with a smoothly gliding `glassSurface` active
//! pill behind the selected tab (`200ms` ease-out, zero jump on initial mount).
//! Supports both full-width equal tabs (Output Settings: Video / Audio / Others)
//! and compact auto/equal filter tabs (Batch: All / Videos / Images / Audio).

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{
    div, ease_out_quint, px, relative, Animation, AnimationExt, App, ElementId, FontWeight,
    IntoElement, RenderOnce, SharedString, Window,
};

use crate::ui::glass::{glass_surface, glass_track};
use crate::ui::tokens::{
    rgb, ThemeTokens, WHITE1, ZINC_200, ZINC_400, ZINC_500, ZINC_700, ZINC_900,
};

#[derive(Debug, Clone)]
pub struct TabItem {
    pub key: SharedString,
    pub label: SharedString,
    pub disabled: bool,
}

impl TabItem {
    pub fn new(key: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            disabled: false,
        }
    }

    #[allow(dead_code)]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

type SelectHandler = Rc<dyn Fn(SharedString, &mut Window, &mut App) + 'static>;

struct TabsAnimState {
    last_idx: usize,
    from_idx: f32,
    to_idx: f32,
    anim_gen: usize,
}

#[derive(IntoElement)]
pub struct Tabs {
    id: ElementId,
    items: Vec<TabItem>,
    selected_key: SharedString,
    full_width: bool,
    tab_height: f32,
    font_size: f32,
    disabled: bool,
    on_change: Option<SelectHandler>,
}

#[allow(dead_code)]
impl Tabs {
    pub fn new(id: impl Into<ElementId>, items: Vec<TabItem>) -> Self {
        let first_key = items
            .first()
            .map(|i| i.key.clone())
            .unwrap_or_else(|| SharedString::from(""));
        Self {
            id: id.into(),
            items,
            selected_key: first_key,
            full_width: false,
            tab_height: 24.0,
            font_size: 11.0,
            disabled: false,
            on_change: None,
        }
    }

    pub fn selected_key(mut self, key: impl Into<SharedString>) -> Self {
        self.selected_key = key.into();
        self
    }

    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }

    pub fn tab_height(mut self, height: f32) -> Self {
        self.tab_height = height;
        self
    }

    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Tabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let count = self.items.len().max(1);
        let selected_idx = self
            .items
            .iter()
            .position(|it| it.key == self.selected_key)
            .unwrap_or(0);

        let state_entity = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "tabs-anim".into()),
            cx,
            |_w, _cx| TabsAnimState {
                last_idx: selected_idx,
                from_idx: selected_idx as f32,
                to_idx: selected_idx as f32,
                anim_gen: 0,
            },
        );

        let (from_idx, to_idx, anim_gen) = state_entity.update(cx, |st, _cx| {
            if st.last_idx != selected_idx {
                st.from_idx = st.last_idx as f32;
                st.to_idx = selected_idx as f32;
                st.last_idx = selected_idx;
                st.anim_gen = st.anim_gen.wrapping_add(1);
            }
            (st.from_idx, st.to_idx, st.anim_gen)
        });

        let (track_bg, track_border) = glass_track(tokens.dark);
        let surface = glass_surface(tokens.dark);

        let active_text = if tokens.dark {
            rgb(WHITE1.0, WHITE1.1, WHITE1.2)
        } else {
            rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
        };
        let inactive_text = if tokens.dark {
            rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2)
        } else {
            rgb(ZINC_500.0, ZINC_500.1, ZINC_500.2)
        };
        let hover_text = if tokens.dark {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        } else {
            rgb(ZINC_700.0, ZINC_700.1, ZINC_700.2)
        };

        let slot_frac = 1.0_f32 / count as f32;
        let tab_h = self.tab_height;

        // Gliding frosted-glass active pill behind the selected tab
        let pill_base = div()
            .absolute()
            .top(px(0.0))
            .bottom(px(0.0))
            .w(relative(slot_frac))
            .rounded(px(8.0))
            .border_1()
            .border_color(surface.border)
            .bg(surface.background)
            .shadow(surface.shadows);

        let gliding_pill = if anim_gen > 0 {
            let anim_id = ElementId::NamedChild(
                Arc::new(self.id.clone()),
                format!("tabs-pill-{anim_gen}").into(),
            );
            pill_base
                .with_animation(
                    anim_id,
                    Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
                    move |el, delta| {
                        let cur = from_idx + (to_idx - from_idx) * delta;
                        el.left(relative(cur * slot_frac))
                    },
                )
                .into_any_element()
        } else {
            pill_base.left(relative(to_idx * slot_frac)).into_any_element()
        };

        let mut inner = div()
            .relative()
            .grid()
            .grid_cols(count as u16)
            .items_center()
            .h(px(tab_h))
            .child(gliding_pill);

        if self.full_width {
            inner = inner.w_full();
        }

        for (idx, item) in self.items.into_iter().enumerate() {
            let is_selected = idx == selected_idx;
            let item_disabled = self.disabled || item.disabled;
            let key = item.key.clone();

            let mut tab_btn = div()
                .id(ElementId::NamedChild(
                    Arc::new(self.id.clone()),
                    format!("tab-{idx}").into(),
                ))
                .relative()
                .h(px(tab_h))
                .px(px(12.0))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .font_family("Poppins")
                .font_weight(FontWeight::NORMAL)
                .text_size(px(self.font_size))
                .text_color(if is_selected {
                    active_text
                } else {
                    inactive_text
                })
                .whitespace_nowrap()
                .cursor_default()
                .child(item.label);

            if item_disabled {
                tab_btn = tab_btn.opacity(0.45);
            } else {
                if !is_selected {
                    tab_btn = tab_btn.hover(move |s| s.text_color(hover_text));
                }
                if let Some(cb) = self.on_change.clone() {
                    tab_btn = tab_btn.on_click(move |_ev, w, cx| {
                        if !is_selected {
                            cb(key.clone(), w, cx);
                        }
                    });
                }
            }

            inner = inner.child(tab_btn);
        }

        let mut track = div()
            .id(self.id)
            .p(px(4.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(track_border)
            .bg(track_bg)
            .child(inner);

        if self.full_width {
            track = track.w_full();
        }
        if self.disabled {
            track = track.opacity(0.60);
        }

        track
    }
}
