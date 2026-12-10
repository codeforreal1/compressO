//! CompressO `GlidingToggle` component — 1:1 GPUI port of
//! `src/components/GlidingToggle/index.tsx`.
//!
//! Pill-shaped segmented radiogroup (`rounded-full p-0.5` `glassTrack`) where a
//! frosted `glassSurface` pill glides smoothly behind the chosen option (`220ms`
//! ease-out). Supports both text options (`Quality | Target Size`) and icon
//! options (`ThemeSwitcher`: System / Light / Dark).

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{
    div, ease_out_quint, px, relative, Animation, AnimationExt, App, ElementId, FontWeight,
    IntoElement, RenderOnce, SharedString, Window,
};

use crate::ui::glass::{glass_surface, glass_track};
use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::tokens::{
    rgb, ThemeTokens, WHITE1, ZINC_200, ZINC_400, ZINC_500, ZINC_700, ZINC_900,
};

#[derive(Debug, Clone)]
pub enum GlidingOptionContent {
    Text(SharedString),
    Icon(CompressoIconName, f32),
}

#[derive(Debug, Clone)]
pub struct GlidingToggleOption {
    pub value: SharedString,
    pub content: GlidingOptionContent,
}

impl GlidingToggleOption {
    pub fn text(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            content: GlidingOptionContent::Text(label.into()),
        }
    }

    pub fn icon(value: impl Into<SharedString>, name: CompressoIconName, react_size: f32) -> Self {
        Self {
            value: value.into(),
            content: GlidingOptionContent::Icon(name, react_size),
        }
    }
}

type ChangeHandler = Rc<dyn Fn(SharedString, &mut Window, &mut App) + 'static>;

struct GlidingAnimState {
    last_idx: usize,
    from_idx: f32,
    to_idx: f32,
    anim_gen: usize,
}

#[derive(IntoElement)]
pub struct GlidingToggle {
    id: ElementId,
    options: Vec<GlidingToggleOption>,
    value: SharedString,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

#[allow(dead_code)]
impl GlidingToggle {
    pub fn new(id: impl Into<ElementId>, options: Vec<GlidingToggleOption>) -> Self {
        let first_val = options
            .first()
            .map(|o| o.value.clone())
            .unwrap_or_else(|| SharedString::from(""));
        Self {
            id: id.into(),
            options,
            value: first_val,
            disabled: false,
            on_change: None,
        }
    }

    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = value.into();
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

impl RenderOnce for GlidingToggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let count = self.options.len().max(1);
        let chosen_idx = self
            .options
            .iter()
            .position(|o| o.value == self.value)
            .unwrap_or(0);

        let state_entity = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "glide-anim".into()),
            cx,
            |_w, _cx| GlidingAnimState {
                last_idx: chosen_idx,
                from_idx: chosen_idx as f32,
                to_idx: chosen_idx as f32,
                anim_gen: 0,
            },
        );

        let (from_idx, to_idx, anim_gen) = state_entity.update(cx, |st, _cx| {
            if st.last_idx != chosen_idx {
                st.from_idx = st.last_idx as f32;
                st.to_idx = chosen_idx as f32;
                st.last_idx = chosen_idx;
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

        // Gliding frosted glass pill
        let pill_base = div()
            .absolute()
            .top(px(0.0))
            .bottom(px(0.0))
            .w(relative(slot_frac))
            .rounded(px(9999.0))
            .border_1()
            .border_color(surface.border)
            .bg(surface.background)
            .shadow(surface.shadows);

        let gliding_pill = if anim_gen > 0 {
            let anim_id = ElementId::NamedChild(
                Arc::new(self.id.clone()),
                format!("glide-pill-{anim_gen}").into(),
            );
            pill_base
                .with_animation(
                    anim_id,
                    Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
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
            .h(px(22.0))
            .child(gliding_pill);

        for (idx, opt) in self.options.into_iter().enumerate() {
            let is_chosen = idx == chosen_idx;
            let color = if is_chosen { active_text } else { inactive_text };
            let opt_val = opt.value.clone();

            let mut btn = div()
                .id(ElementId::NamedChild(
                    Arc::new(self.id.clone()),
                    format!("opt-{idx}").into(),
                ))
                .relative()
                .h(px(22.0))
                .px(px(12.0))
                .rounded(px(9999.0))
                .flex()
                .items_center()
                .justify_center()
                .font_family("Poppins")
                .font_weight(FontWeight::NORMAL)
                .text_size(px(11.0))
                .text_color(color)
                .whitespace_nowrap()
                .cursor_default();

            btn = match opt.content {
                GlidingOptionContent::Text(lbl) => btn.child(lbl),
                GlidingOptionContent::Icon(name, sz) => {
                    btn.child(CompressoIcon::new(name).size(sz).color(color))
                }
            };

            if !self.disabled {
                if !is_chosen {
                    btn = btn.hover(move |s| s.text_color(hover_text));
                }
                if let Some(cb) = self.on_change.clone() {
                    btn = btn.on_click(move |_ev, w, cx| {
                        if !is_chosen {
                            cb(opt_val.clone(), w, cx);
                        }
                    });
                }
            }

            inner = inner.child(btn);
        }

        let mut track = div()
            .id(self.id)
            .p(px(2.0))
            .rounded(px(9999.0))
            .border_1()
            .border_color(track_border)
            .bg(track_bg)
            .child(inner);

        if self.disabled {
            track = track.opacity(0.60);
        }

        track
    }
}
