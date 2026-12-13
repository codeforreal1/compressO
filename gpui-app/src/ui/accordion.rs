//! CompressO Accordion (`src/components/Accordion/index.tsx` + HeroUI `Accordion`).
//!
//! Expandable sections separated by `Divider::horizontal()`, with:
//! - Smooth `220ms` `ease_out_quint` height + opacity expand AND collapse transitions
//!   (items remain mounted while collapsing to `0px`, so closing is just as smooth as opening).
//! - Independent per-item `180ms` chevron rotation (`90°` pointing left `<` when closed
//!   ↔ `0°` pointing down `∨` when open), so switching items in single-expand mode
//!   smoothly animates both the closing item and the opening item simultaneously.

use std::cell::Cell;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, px, AnimationExt, AnyElement, ElementId, FontWeight, InteractiveElement,
    IntoElement, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled,
    Window,
};

use super::motion::{anim, PANEL_MS, SMOOTH_MS};

use super::divider::Divider;
use super::icons::{CompressoIcon, CompressoIconName};
use super::tokens::ThemeTokens;

pub struct AccordionItem {
    pub key: SharedString,
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub icon: Option<CompressoIconName>,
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
            icon: None,
            content: content.into_any_element(),
        }
    }

    pub fn icon(mut self, icon: CompressoIconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
}

#[derive(Clone)]
struct ItemAnimState {
    is_open: bool,
    was_open: bool,
    gen: usize,
    measured_h: Rc<Cell<f32>>,
}

#[derive(Clone)]
struct AccordionState {
    items: HashMap<SharedString, ItemAnimState>,
}

#[derive(IntoElement)]
pub struct Accordion {
    id: ElementId,
    items: Vec<AccordionItem>,
    default_expanded: Vec<SharedString>,
    multiple: bool,
    splitted: bool,
}

impl Accordion {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            default_expanded: Vec::new(),
            multiple: false,
            splitted: false,
        }
    }

    pub fn splitted(mut self, splitted: bool) -> Self {
        self.splitted = splitted;
        self
    }

    pub fn item(mut self, item: AccordionItem) -> Self {
        self.items.push(item);
        self
    }

    pub fn default_expanded(
        mut self,
        keys: impl IntoIterator<Item = impl Into<SharedString>>,
    ) -> Self {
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
        let init_defaults = self.default_expanded.clone();
        let item_keys: Vec<SharedString> = self.items.iter().map(|i| i.key.clone()).collect();
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| {
            let mut map = HashMap::new();
            for k in &item_keys {
                let open = init_defaults.contains(k);
                map.insert(
                    k.clone(),
                    ItemAnimState {
                        is_open: open,
                        was_open: open,
                        gen: 0,
                        measured_h: Rc::new(Cell::new(0.0)),
                    },
                );
            }
            AccordionState { items: map }
        });

        let snapshot = state.read(cx).items.clone();
        let splitted = self.splitted;
        let mut root = div().w_full().flex().flex_col().font_family("Poppins");
        if splitted {
            root = root.gap(px(8.0));
        }
        let multiple = self.multiple;

        for (idx, item) in self.items.into_iter().enumerate() {
            if idx > 0 && !splitted {
                root = root.child(Divider::horizontal());
            }

            let entry = snapshot.get(&item.key).cloned().unwrap_or_else(|| {
                let open = self.default_expanded.contains(&item.key);
                ItemAnimState {
                    is_open: open,
                    was_open: open,
                    gen: 0,
                    measured_h: Rc::new(Cell::new(0.0)),
                }
            });

            let is_open = entry.is_open;
            let was_open = entry.was_open;
            let gen = entry.gen;
            let h_cell = entry.measured_h.clone();
            let transitioned = gen > 0 && (is_open != was_open);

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
            let from_rot = if was_open { 0.0 } else { FRAC_PI_2 };
            let to_rot = if is_open { 0.0 } else { FRAC_PI_2 };

            let ind_icon = if splitted {
                CompressoIconName::Caret
            } else {
                CompressoIconName::Chevron
            };
            let ind_size = if splitted { 18.0 } else { 16.0 };

            let chevron_el = if transitioned {
                let chev_id = ElementId::NamedChild(
                    Arc::new(self.id.clone()),
                    format!("acc-chev-{idx}-{gen}").into(),
                );
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .with_animation(
                        chev_id,
                        anim(SMOOTH_MS),
                        move |el, delta| {
                            let angle = from_rot + (to_rot - from_rot) * delta;
                            el.child(
                                CompressoIcon::new(ind_icon)
                                    .size(ind_size)
                                    .color(muted)
                                    .rotate_rad(angle),
                            )
                        },
                    )
                    .into_any_element()
            } else {
                CompressoIcon::new(ind_icon)
                    .size(ind_size)
                    .color(muted)
                    .rotate_rad(to_rot)
                    .into_any_element()
            };

            let mut header = div()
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
                .gap(px(10.0))
                .cursor_pointer()
                .on_click(move |_ev, _w, cx| {
                    st_toggle.update(cx, |s, cx| {
                        let currently_open =
                            s.items.get(&key_toggle).map(|e| e.is_open).unwrap_or(false);
                        let target_open = !currently_open;

                        if !multiple && target_open {
                            for (k, e) in s.items.iter_mut() {
                                if k != &key_toggle && e.is_open {
                                    e.was_open = true;
                                    e.is_open = false;
                                    e.gen = e.gen.wrapping_add(1);
                                }
                            }
                        }

                        let e = s.items.entry(key_toggle.clone()).or_insert_with(|| {
                            ItemAnimState {
                                is_open: false,
                                was_open: false,
                                gen: 0,
                                measured_h: Rc::new(Cell::new(0.0)),
                            }
                        });
                        e.was_open = e.is_open;
                        e.is_open = target_open;
                        e.gen = e.gen.wrapping_add(1);
                        cx.notify();
                    });
                });
            if let Some(icon_name) = item.icon {
                header = header.child(
                    CompressoIcon::new(icon_name)
                        .size(24.0)
                        .color(fg),
                );
            }
            let header = header.child(title_col).child(chevron_el);

            let mut section = div().w_full().flex().flex_col();
            if splitted {
                section = section
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(tokens.border())
                    .bg(tokens.surface())
                    .px(px(12.0));
            }
            section = section.child(header);

            // Inner content block with invisible bounds canvas so we always know its exact natural height
            let h_measure = h_cell.clone();
            let measured_body = div()
                .relative()
                .w_full()
                .pb(px(10.0))
                .child(item.content)
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            let h = f32::from(bounds.size.height);
                            if h > 1.0 {
                                h_measure.set(h);
                            }
                        },
                        |_b, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                );

            if is_open && !transitioned {
                // Initially expanded (resting open): full natural height + measures height on first paint
                section = section.child(measured_body);
            } else if transitioned {
                // Smoothly expanding (0 -> H) or smoothly collapsing (H -> 0)
                let body_id = ElementId::NamedChild(
                    Arc::new(self.id.clone()),
                    format!("acc-body-{idx}-{gen}").into(),
                );
                let h_read = h_cell.clone();
                let dur = if is_open { PANEL_MS } else { SMOOTH_MS };
                section = section.child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .child(measured_body)
                        .with_animation(
                            body_id,
                            anim(dur),
                            move |el, delta| {
                                let p = if is_open { delta } else { 1.0 - delta };
                                let natural_h = h_read.get();
                                if natural_h > 1.0 {
                                    // At resting open (is_open && delta >= 0.999), leave unconstrained
                                    // so dynamic/wrapping content never clips.
                                    if is_open && delta >= 0.999 {
                                        el.opacity(1.0)
                                    } else {
                                        el.h(px(natural_h * p)).opacity(p)
                                    }
                                } else {
                                    // Very first open before height was measured once:
                                    // animate from 0 -> 48px fallback while canvas measures actual height.
                                    if is_open && delta >= 0.999 {
                                        el.opacity(1.0)
                                    } else {
                                        el.h(px(48.0 * p)).opacity(p)
                                    }
                                }
                            },
                        ),
                );
            }

            root = root.child(section);
        }

        root
    }
}
