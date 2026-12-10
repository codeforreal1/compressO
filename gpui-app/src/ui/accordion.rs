//! CompressO Accordion (`src/components/Accordion/index.tsx` + HeroUI `Accordion`).
//!
//! Expandable sections separated by `Divider::horizontal()`, with smooth `180ms`
//! chevron rotation (`90°` pointing left when collapsed -> `0°` pointing down when expanded)
//! and smooth content reveal animation.

use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    div, ease_out_quint, px, Animation, AnimationExt, AnyElement, ElementId, FontWeight,
    InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::divider::Divider;
use super::icons::{CompressoIcon, CompressoIconName};
use super::tokens::ThemeTokens;

pub struct AccordionItem {
    pub key: SharedString,
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub content: AnyElement,
}

impl AccordionItem {
    pub fn new(
        key: impl Into<SharedString>,
        title: impl Into<SharedString>,
        content: impl IntoElement,
    ) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            subtitle: None,
            content: content.into_any_element(),
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
}

#[derive(Clone)]
struct AccordionState {
    expanded: HashSet<SharedString>,
    last_toggled: Option<SharedString>,
    anim_gen: usize,
}

#[derive(IntoElement)]
pub struct Accordion {
    id: ElementId,
    items: Vec<AccordionItem>,
    default_expanded: Vec<SharedString>,
    multiple: bool,
}

impl Accordion {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            default_expanded: Vec::new(),
            multiple: false,
        }
    }

    pub fn item(mut self, item: AccordionItem) -> Self {
        self.items.push(item);
        self
    }

    pub fn default_expanded(mut self, keys: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.default_expanded = keys.into_iter().map(Into::into).collect();
        self
    }

    #[allow(dead_code)]
    pub fn multiple(mut self, multiple: bool) -> Self {
        self.multiple = multiple;
        self
    }
}

impl RenderOnce for Accordion {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();

        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "acc-state".into());
        let init_keys = self.default_expanded.clone();
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| AccordionState {
            expanded: init_keys.into_iter().collect(),
            last_toggled: None,
            anim_gen: 0,
        });

        let (expanded_set, last_toggled, anim_gen) = {
            let st = state.read(cx);
            (st.expanded.clone(), st.last_toggled.clone(), st.anim_gen)
        };

        let mut root = div().w_full().flex().flex_col().font_family("Poppins");
        let multiple = self.multiple;

        for (idx, item) in self.items.into_iter().enumerate() {
            if idx > 0 {
                root = root.child(Divider::horizontal());
            }

            let is_open = expanded_set.contains(&item.key);
            let is_animating = anim_gen > 0 && last_toggled.as_ref() == Some(&item.key);
            let key_toggle = item.key.clone();
            let st_toggle = state.clone();

            let mut title_col = div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(item.title),
                );
            if let Some(sub) = item.subtitle {
                title_col = title_col.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child(sub),
                );
            }

            // HeroUI chevron: pointing left (FRAC_PI_2) when closed, down (0.0) when open
            let (from_rot, to_rot) = if is_open {
                (FRAC_PI_2, 0.0)
            } else {
                (0.0, FRAC_PI_2)
            };

            let chevron_el = if is_animating {
                let chev_id = ElementId::NamedChild(
                    Arc::new(self.id.clone()),
                    format!("acc-chev-{idx}-{anim_gen}").into(),
                );
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .with_animation(
                        chev_id,
                        Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                        move |el, delta| {
                            let angle = from_rot + (to_rot - from_rot) * delta;
                            el.child(
                                CompressoIcon::new(CompressoIconName::Chevron)
                                    .size(16.0)
                                    .color(muted)
                                    .rotate_rad(angle),
                            )
                        },
                    )
                    .into_any_element()
            } else {
                CompressoIcon::new(CompressoIconName::Chevron)
                    .size(16.0)
                    .color(muted)
                    .rotate_rad(to_rot)
                    .into_any_element()
            };

            let header = div()
                .id(ElementId::NamedChild(
                    Arc::new(self.id.clone()),
                    format!("acc-hdr-{idx}").into(),
                ))
                .w_full()
                .py(px(10.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .cursor_default()
                .on_click(move |_ev, _w, cx| {
                    st_toggle.update(cx, |s, cx| {
                        if s.expanded.contains(&key_toggle) {
                            s.expanded.remove(&key_toggle);
                        } else {
                            if !multiple {
                                s.expanded.clear();
                            }
                            s.expanded.insert(key_toggle.clone());
                        }
                        s.last_toggled = Some(key_toggle.clone());
                        s.anim_gen = s.anim_gen.wrapping_add(1);
                        cx.notify();
                    });
                })
                .child(title_col)
                .child(chevron_el);

            let mut section = div().w_full().flex().flex_col().child(header);

            if is_open {
                let body = div().w_full().pb(px(10.0)).child(item.content);
                if is_animating {
                    let body_id = ElementId::NamedChild(
                        Arc::new(self.id.clone()),
                        format!("acc-body-{idx}-{anim_gen}").into(),
                    );
                    section = section.child(body.with_animation(
                        body_id,
                        Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(delta).mt(px(-4.0 * (1.0 - delta))),
                    ));
                } else {
                    section = section.child(body);
                }
            }

            root = root.child(section);
        }

        root
    }
}
