//! CompressO Dropdown (`src/components/Dropdown/index.tsx`).
//!
//! Trigger + floating `glassBorder` menu aligned flush with the trigger's outer border,
//! `170ms` `ease_out_quint` fade+slide entrance, `glassMenuItem` hover wash, icons,
//! shortcut hints, dividers, `Danger` item color, and outside-click dismiss.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, point, px, AnimationExt, AnyElement, Bounds, BoxShadow,
    DispatchPhase, ElementId, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::BackdropBlur;
use crate::ui::motion::{anim, NORMAL_MS};

use super::divider::Divider;
use crate::ui::glass::{glass_border, glass_menu_item_hover};
use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_400, ZINC_900};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DropdownItemColor {
    #[default]
    Default,
    Danger,
}

#[derive(Clone)]
pub struct DropdownItem {
    pub key: SharedString,
    pub label: SharedString,
    pub icon: Option<CompressoIconName>,
    pub shortcut: Option<SharedString>,
    pub color: DropdownItemColor,
    pub divider_before: bool,
    pub disabled: bool,
    pub highlighted: bool,
}

impl DropdownItem {
    pub fn new(key: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon: None,
            shortcut: None,
            color: DropdownItemColor::Default,
            divider_before: false,
            disabled: false,
            highlighted: false,
        }
    }

    pub fn icon(mut self, icon: CompressoIconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn danger(mut self) -> Self {
        self.color = DropdownItemColor::Danger;
        self
    }

    pub fn divider_before(mut self) -> Self {
        self.divider_before = true;
        self
    }

    #[allow(dead_code)]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Force hover wash on this row (used for static surface previews).
    pub fn highlighted(mut self) -> Self {
        self.highlighted = true;
        self
    }
}

/// Renders the floating glass menu card (reused by both `Dropdown` and static gallery previews).
pub fn render_dropdown_menu_card(
    id_prefix: &ElementId,
    items: Vec<DropdownItem>,
    width: Option<f32>,
    tokens: &ThemeTokens,
    on_pick: Option<Rc<dyn Fn(SharedString, &mut Window, &mut gpui_kit::App)>>,
) -> gpui_kit::Div {
    menu_card(id_prefix, items, width, tokens, on_pick, 0.)
}

fn menu_card(
    id_prefix: &ElementId,
    items: Vec<DropdownItem>,
    width: Option<f32>,
    tokens: &ThemeTokens,
    on_pick: Option<Rc<dyn Fn(SharedString, &mut Window, &mut gpui_kit::App)>>,
    radius: f32,
) -> gpui_kit::Div {
    let fg = tokens.foreground();
    let danger = tokens.danger();
    let shortcut_color = rgb(ZINC_400.0, ZINC_400.1, ZINC_400.2);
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

    let mut menu = BackdropBlur::background(div(), menu_bg, radius, 11.)
        .occlude()
        .relative()
        .p(px(6.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(glass_border(tokens.dark))
        .shadow(menu_shadow)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .font_family("Poppins");

    if let Some(w) = width {
        menu = menu.w(px(w));
    } else {
        menu = menu.w_full();
    }

    for (idx, item) in items.into_iter().enumerate() {
        if item.divider_before {
            menu = menu.child(div().my(px(4.0)).child(Divider::horizontal()));
        }

        let text_color = match item.color {
            DropdownItemColor::Default => fg,
            DropdownItemColor::Danger => danger,
        };

        let mut left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .text_size(px(12.0))
            .text_color(text_color);

        if let Some(ic) = item.icon {
            left = left.child(CompressoIcon::new(ic).size(15.0).color(text_color));
        }
        left = left.child(item.label);

        let mut row = div()
            .id(ElementId::NamedChild(
                Arc::new(id_prefix.clone()),
                format!("dd-item-{idx}").into(),
            ))
            .w_full()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .cursor_default()
            .child(left);

        if item.highlighted {
            row = row.bg(item_hover_bg);
        }

        if let Some(sc) = item.shortcut {
            row = row.child(
                div()
                    .text_size(px(11.0))
                    .text_color(shortcut_color)
                    .child(sc),
            );
        }

        if item.disabled {
            row = row.opacity(0.45);
        } else {
            let key = item.key.clone();
            let cb = on_pick.clone();
            row = row
                .hover(move |s| s.bg(item_hover_bg))
                .on_click(move |_ev, w, cx| {
                    if let Some(ref f) = cb {
                        f(key.clone(), w, cx);
                    }
                });
        }

        menu = menu.child(row);
    }

    menu
}

#[derive(Clone)]
struct DropdownState {
    open: super::overlay::PopupState,
    gen: usize,
    trigger_bounds: Rc<Cell<Bounds<Pixels>>>,
    menu_bounds: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(IntoElement)]
pub struct Dropdown {
    id: ElementId,
    trigger: AnyElement,
    trigger_button: MouseButton,
    items: Vec<DropdownItem>,
    blur: Option<bool>,
    menu_width: f32,
    on_action: Option<Rc<dyn Fn(SharedString, &mut Window, &mut gpui_kit::App)>>,
}

impl Dropdown {
    pub fn new(id: impl Into<ElementId>, trigger: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            trigger: trigger.into_any_element(),
            trigger_button: MouseButton::Left,
            items: Vec::new(),
            blur: None,
            menu_width: 210.0,
            on_action: None,
        }
    }

    /// Override the host's default overlay finish. Linux always uses a solid fill.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }

    /// Keep the trigger's primary click and open this menu on secondary click.
    pub fn context_menu(mut self) -> Self {
        self.trigger_button = MouseButton::Right;
        self
    }

    pub fn items(mut self, items: Vec<DropdownItem>) -> Self {
        self.items = items;
        self
    }

    #[allow(dead_code)]
    pub fn menu_width(mut self, px_w: f32) -> Self {
        self.menu_width = px_w;
        self
    }

    #[allow(dead_code)]
    pub fn on_action(
        mut self,
        f: impl Fn(SharedString, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Dropdown {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "dd-state".into());
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| DropdownState {
            open: Default::default(),
            gen: 0,
            trigger_bounds: Rc::new(Cell::new(Bounds::default())),
            menu_bounds: Rc::new(Cell::new(Bounds::default())),
        });

        let (is_open, gen, tb_cell, mb_cell) = {
            let st = state.read(cx);
            (
                st.open.is_open(),
                st.gen,
                st.trigger_bounds.clone(),
                st.menu_bounds.clone(),
            )
        };

        let st_toggle = state.clone();
        let tb_for_canvas = tb_cell.clone();
        let st_outside = state.clone();
        let tb_outside = tb_cell.clone();
        let mb_outside = mb_cell.clone();

        let trigger_button = self.trigger_button;
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .on_mouse_down(trigger_button, move |_ev, window, cx| {
                st_toggle.update(cx, |s, cx| {
                    s.open.toggle(window, cx);
                    if s.open.is_open() {
                        s.gen = s.gen.wrapping_add(1);
                    }
                    cx.notify();
                });
            })
            .child(self.trigger)
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        tb_for_canvas.set(bounds);
                    },
                    move |_b, (), window, _cx| {
                        if !is_open {
                            return;
                        }
                        let st = st_outside.clone();
                        let tb = tb_outside.clone();
                        let mb = mb_outside.clone();
                        window.on_mouse_event(move |ev: &MouseDownEvent, phase, _w, cx| {
                            if trigger_button == MouseButton::Right {
                                if phase != DispatchPhase::Capture {
                                    return;
                                }
                            } else if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                                return;
                            }
                            if (ev.button != trigger_button || !tb.get().contains(&ev.position))
                                && !mb.get().contains(&ev.position)
                                && st.read(cx).open.is_open()
                            {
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

        if is_open {
            let tb = tb_cell.get();
            let menu_w = f32::from(tb.size.width).max(self.menu_width);
            let menu_pos = point(tb.origin.x, tb.bottom() + px(6.0));
            let st_pick = state.clone();
            let cb_action = self.on_action.clone();
            let on_pick: Rc<dyn Fn(SharedString, &mut Window, &mut gpui_kit::App)> =
                Rc::new(move |key, w, cx| {
                    st_pick.update(cx, |s, cx| {
                        s.open.close();
                        cx.notify();
                    });
                    if let Some(ref f) = cb_action {
                        f(key, w, cx);
                    }
                });

            let mb_for_canvas = mb_cell.clone();
            let radius = BackdropBlur::overlay_radius(cx, self.blur);
            let menu = menu_card(
                &self.id,
                self.items,
                Some(menu_w),
                &tokens,
                Some(on_pick),
                radius,
            )
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        mb_for_canvas.set(bounds);
                    },
                    |_b, (), _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            );

            let anim_id =
                ElementId::NamedChild(Arc::new(self.id.clone()), format!("dd-open-{gen}").into());
            let animated = menu.with_animation(
                anim_id,
                anim(NORMAL_MS),
                |el, delta| el.opacity(delta).mt(px(-8.0 * (1.0 - delta))),
            );

            root = root.child(super::overlay(
                state.read(cx).open.clone(),
                super::overlay::Placement::At(menu_pos, gpui_kit::Anchor::TopLeft), radius, 50, animated,
            ));
        }

        root
    }
}
