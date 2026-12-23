//! CompressO `Select` component — 1:1 GPUI port of `src/components/Select/index.tsx`
//! and HeroUI `Select` (`size="sm"`, `radius="md"`, `labelPlacement="outside"`).
//!
//! Features:
//! - `h=32px`, `rounded-[12px]` `glassTrack` + `glassTrackHover` trigger with chevron
//! - Outside label, placeholder, optional item descriptions, and section headers
//! - Floating `deferred` + `anchored` popover menu (`glassBorder`, elevation shadow,
//!   `glassMenuItem` hover wash, `Tick` checkmark on selected option)
//! - Outside-click dismiss & native macOS arrow cursor.

use std::cell::Cell;
use std::f32::consts::PI;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, point, px, AnimationExt, App, Bounds, BoxShadow,
    DispatchPhase, ElementId, FontWeight, IntoElement, MouseButton, MouseDownEvent, Pixels,
    RenderOnce, SharedString, Window,
};

use crate::ui::motion::{anim, NORMAL_MS, SMOOTH_MS};

use crate::ui::glass::{glass_border, glass_menu_item_hover, glass_track, glass_track_hover};
use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_900};

#[derive(Debug, Clone)]
pub struct SelectOption {
    pub value: SharedString,
    pub label: SharedString,
    pub description: Option<SharedString>,
    pub section: Option<SharedString>,
    pub disabled: bool,
}

#[allow(dead_code)]
impl SelectOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            description: None,
            section: None,
            disabled: false,
        }
    }

    pub fn description(mut self, desc: impl Into<SharedString>) -> Self {
        self.description = Some(desc.into());
        self
    }

    pub fn section(mut self, section: impl Into<SharedString>) -> Self {
        self.section = Some(section.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

type SelectChangeHandler = Rc<dyn Fn(SharedString, &mut Window, &mut App) + 'static>;

struct SelectOverlayState {
    open: super::overlay::PopupState,
    last_open: bool,
    from_rot: f32,
    to_rot: f32,
    anim_gen: usize,
    trigger_bounds: Rc<Cell<Bounds<Pixels>>>,
    menu_bounds: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(IntoElement)]
pub struct Select {
    blur: Option<bool>,
    id: ElementId,
    label: Option<SharedString>,
    trigger_text_size: f32,
    trigger_prefix: Option<SharedString>,
    placeholder: SharedString,
    options: Vec<SelectOption>,
    selected_value: Option<SharedString>,
    disabled: bool,
    force_open: bool,
    on_change: Option<SelectChangeHandler>,
}

#[allow(dead_code)]
impl Select {
    pub fn new(id: impl Into<ElementId>, options: Vec<SelectOption>) -> Self {
        Self {
            blur: None,
            id: id.into(),
            label: None,
            trigger_text_size: 12.,
            trigger_prefix: None,
            placeholder: "…".into(),
            options,
            selected_value: None,
            disabled: false,
            force_open: false,
            on_change: None,
        }
    }

    /// Override the host's default overlay finish.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }

    pub fn trigger_text_size(mut self, size: f32) -> Self {
        self.trigger_text_size = size;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Muted prefix inside the trigger, before the selected option's
    /// label (e.g. "Preset:"); menu items keep their plain labels.
    pub fn trigger_prefix(mut self, prefix: impl Into<SharedString>) -> Self {
        self.trigger_prefix = Some(prefix.into());
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn selected_value(mut self, value: impl Into<SharedString>) -> Self {
        self.selected_value = Some(value.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Gallery helper to preview the open dropdown menu deterministically.
    pub fn force_open(mut self, open: bool) -> Self {
        self.force_open = open;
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

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);

        let state_entity = window.use_keyed_state(
            ElementId::NamedChild(Arc::new(self.id.clone()), "select-state".into()),
            cx,
            |window, cx| SelectOverlayState {
                open: {
                    let open = super::overlay::PopupState::default();
                    if self.force_open && !self.disabled {
                        open.open(window, cx, false);
                    }
                    open
                },
                last_open: false,
                from_rot: 0.0,
                to_rot: 0.0,
                anim_gen: 0,
                trigger_bounds: Rc::new(Cell::new(Bounds::default())),
                menu_bounds: Rc::new(Cell::new(Bounds::default())),
            },
        );

        let (is_open_state, is_open, from_rot, to_rot, anim_gen, trigger_bounds_cell, menu_bounds_cell) =
            state_entity.update(cx, |st, _cx| {
                if self.disabled {
                    st.open.close();
                }
                let effective_open = st.open.is_open();
                if effective_open != st.last_open {
                    st.from_rot = if st.last_open { PI } else { 0.0 };
                    st.to_rot = if effective_open { PI } else { 0.0 };
                    st.last_open = effective_open;
                    st.anim_gen = st.anim_gen.wrapping_add(1);
                }
                (
                    st.open.is_open(),
                    effective_open,
                    st.from_rot,
                    st.to_rot,
                    st.anim_gen,
                    st.trigger_bounds.clone(),
                    st.menu_bounds.clone(),
                )
            });

        let selected_label = self.selected_value.as_ref().and_then(|val| {
            self.options
                .iter()
                .find(|o| &o.value == val)
                .map(|o| o.label.clone())
        });

        let (track_bg, track_border) = glass_track(tokens.dark);
        let track_hover = glass_track_hover(tokens.dark);
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();

        let trigger_text = selected_label.clone().unwrap_or_else(|| self.placeholder.clone());
        let trigger_text_color = if selected_label.is_some() { fg } else { muted };

        let tb_for_canvas = trigger_bounds_cell.clone();
        let st_outside = state_entity.clone();
        let tb_outside = trigger_bounds_cell.clone();
        let mb_outside = menu_bounds_cell.clone();
        let force_open = self.force_open;

        // Label default: rendered as a muted in-trigger prefix
        // (e.g. "Extension: Same as input") instead of a row above
        // the select — saves a level everywhere. An explicit
        // trigger_prefix wins over label.
        let effective_prefix = self.trigger_prefix.clone().or_else(|| self.label.clone());
        let trigger_text_el = {
            let mut row = div().flex().flex_row().items_center().gap(px(4.0));
            if let Some(prefix) = &effective_prefix {
                row = row.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_color(muted)
                        .child(prefix.clone()),
                );
            }
            row.child(
                div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(trigger_text),
            )
            .into_any_element()
        };

        let mut trigger = div()
            .id(self.id.clone())
            .w_full()
            .h(px(32.0))
            .px(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(track_border)
            .bg(track_bg)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .font_family("Poppins")
            .text_size(px(self.trigger_text_size))
            .cursor_default()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(trigger_text_color)
                    .child(trigger_text_el),
            )
            .child(if anim_gen > 0 {
                let chev_id = ElementId::NamedChild(
                    Arc::new(self.id.clone()),
                    format!("chev-{anim_gen}").into(),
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
                                CompressoIcon::new(CompressoIconName::Chevron)
                                    .size(15.0)
                                    .color(muted)
                                    .rotate_rad(angle),
                            )
                        },
                    )
                    .into_any_element()
            } else {
                CompressoIcon::new(CompressoIconName::Chevron)
                    .size(15.0)
                    .color(muted)
                    .rotate_rad(to_rot)
                    .into_any_element()
            });

        if self.disabled {
            trigger = trigger.opacity(0.50);
        } else {
            let st_toggle = state_entity.clone();
            trigger = trigger
                .hover(move |s| s.bg(track_hover))
                .on_click(move |_ev, window, cx| {
                    st_toggle.update(cx, |s, cx| {
                        s.open.toggle(window, cx);
                        cx.notify();
                    });
                });
        }

        let mut root = div().w_full().flex().flex_col();

        // Zero-padding wrapper so `canvas` captures the trigger's exact outer border-box
        // (left edge, bottom edge, and full width) without any padding/border inset.
        let trigger_wrap = div()
            .relative()
            .w_full()
            .child(trigger)
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        tb_for_canvas.set(bounds);
                    },
                    move |_bounds, (), window, _cx| {
                        if !is_open_state || force_open {
                            return;
                        }
                        let st = st_outside.clone();
                        let tb = tb_outside.clone();
                        let mb = mb_outside.clone();
                        window.on_mouse_event(move |ev: &MouseDownEvent, phase, _w, cx| {
                            if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                                return;
                            }
                            let inside_trigger = tb.get().contains(&ev.position);
                            let inside_menu = mb.get().contains(&ev.position);
                            if !inside_trigger && !inside_menu && st.read(cx).open.is_open() {
                                st.update(cx, |s, cx| {
                                    s.open.close();
                                    cx.notify();
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );

        root = root.child(trigger_wrap);

        // Floating glass popover menu
        if is_open {
            let tb = trigger_bounds_cell.get();
            let menu_w = f32::from(tb.size.width).max(160.0);
            let menu_pos = point(tb.origin.x, tb.bottom() + px(6.0));
            let menu_bg = if tokens.dark {
                rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
            } else {
                rgb(WHITE1.0, WHITE1.1, WHITE1.2)
            };
            let menu_shadow = if tokens.dark {
                vec![BoxShadow::new(px(0.0), px(8.0), rgba(0, 0, 0, 0.50)).blur_radius(px(24.0))]
            } else {
                vec![BoxShadow::new(px(0.0), px(8.0), rgba(0, 0, 0, 0.14)).blur_radius(px(20.0))]
            };
            let item_hover_bg = glass_menu_item_hover(tokens.dark);

            let mb_for_canvas = menu_bounds_cell.clone();
            let menu_scroll_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), "menu-scroll".into());
            let mut list = div()
                .id(menu_scroll_id)
                .w_full()
                .max_h((window.viewport_size().height - px(32.)).clamp(px(48.), px(260.)))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(2.0));

            let mut last_section: Option<SharedString> = None;
            for (idx, opt) in self.options.into_iter().enumerate() {
                if let Some(ref sec) = opt.section {
                    if last_section.as_ref() != Some(sec) {
                        list = list.child(
                            div()
                                .px(px(8.0))
                                .pt(px(if idx == 0 { 2.0 } else { 6.0 }))
                                .pb(px(2.0))
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(muted)
                                .child(sec.clone()),
                        );
                        last_section = Some(sec.clone());
                    }
                }

                let is_selected = self.selected_value.as_ref() == Some(&opt.value);
                let opt_val = opt.value.clone();
                let st_pick = state_entity.clone();
                let cb_pick = self.on_change.clone();

                let mut label_col = div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(fg)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(opt.label),
                    );
                if let Some(desc) = opt.description {
                    // Wrap to at most 2 lines, then ellipsize — and never
                    // run past the column into the checkmark.
                    label_col = label_col.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(muted)
                            .overflow_hidden()
                            .text_ellipsis()
                            .line_clamp(2)
                            .child(desc),
                    );
                }

                let mut row = div()
                    .id(ElementId::NamedChild(
                        Arc::new(self.id.clone()),
                        format!("opt-{idx}").into(),
                    ))
                    .w_full()
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .cursor_default()
                    .child(label_col);

                if is_selected {
                    row = row.child(div().flex_none().child(
                        CompressoIcon::new(CompressoIconName::Tick)
                            .size(14.0)
                            .color(fg),
                    ));
                }

                if opt.disabled {
                    row = row.opacity(0.45);
                } else {
                    row = row
                        .hover(move |s| s.bg(item_hover_bg))
                        .on_click(move |_ev, w, cx| {
                            st_pick.update(cx, |s, cx| {
                                s.open.close();
                                cx.notify();
                            });
                            if let Some(ref cb) = cb_pick {
                                cb(opt_val.clone(), w, cx);
                            }
                        });
                }

                list = list.child(row);
            }

            let radius = super::BackdropBlur::overlay_radius(cx, self.blur);
            let menu = super::BackdropBlur::background(div(), menu_bg, radius, 11.)
                .occlude()
                .relative()
                .w(px(menu_w))
                .p(px(6.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(glass_border(tokens.dark))
                .shadow(menu_shadow)
                .font_family("Poppins")
                .child(list)
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            mb_for_canvas.set(bounds);
                        },
                        |_bounds, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                );

            let menu_anim_id = ElementId::NamedChild(
                Arc::new(self.id.clone()),
                format!("menu-open-{anim_gen}").into(),
            );
            let animated_menu = menu.with_animation(
                menu_anim_id,
                anim(NORMAL_MS),
                move |el, delta| {
                    let y_off = -8.0 * (1.0 - delta);
                    el.opacity(delta).mt(px(y_off))
                },
            );

            root = root.child(super::overlay(
                state_entity.read(cx).open.clone(),
                super::overlay::Placement::At(menu_pos, gpui_kit::Anchor::TopLeft), radius, 50, animated_menu,
            ));
        }

        root
    }
}
