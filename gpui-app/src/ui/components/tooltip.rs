//! CompressO Tooltip & InfoTooltip (`src/components/Tooltip/index.tsx`,
//! `src/components/InfoTooltip/index.tsx`).
//!
//! - `Tooltip`: hover-triggered floating pill (`max_w(256px)`, `rounded-[8px]`, `text_size(12px)`)
//!   with smooth `140ms` fade+slide entrance via `deferred(anchored()...)`.
//! - `InfoTooltip`: fixed `20×20px` slot with `Info` (`warning-300`) or `Warning` (`warning-400`)
//!   icon that fades cleanly without shifting sibling layout.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    canvas, div, point, px, AnimationExt, AnyElement, Bounds, BoxShadow,
    ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::ui::motion::{anim, FAST_MS};

use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_200, ZINC_800, ZINC_900};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum TooltipPlacement {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone)]
struct TooltipState {
    hovered: super::overlay::PopupState,
    gen: usize,
    anchor_bounds: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(IntoElement)]
pub struct Tooltip {
    blur: Option<bool>,
    id: ElementId,
    content: SharedString,
    child: AnyElement,
    placement: TooltipPlacement,
    disabled: bool,
    force_open: bool,
    dark_override: Option<bool>,
}

impl Tooltip {
    pub fn new(
        id: impl Into<ElementId>,
        content: impl Into<SharedString>,
        child: impl IntoElement,
    ) -> Self {
        Self {
            blur: None,
            id: id.into(),
            content: content.into(),
            child: child.into_any_element(),
            placement: TooltipPlacement::Top,
            disabled: false,
            force_open: false,
            dark_override: None,
        }
    }

    /// Override the host's default overlay finish.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }

    pub fn dark(mut self, dark: bool) -> Self {
        self.dark_override = Some(dark);
        self
    }

    pub fn placement(mut self, placement: TooltipPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    #[allow(dead_code)]
    pub fn force_open(mut self, force_open: bool) -> Self {
        self.force_open = force_open;
        self
    }
}

impl RenderOnce for Tooltip {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let mut tokens = ThemeTokens::from_cx(cx);
        if let Some(dark) = self.dark_override {
            tokens.dark = dark;
        }
        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "tip-state".into());
        let state = window.use_keyed_state(state_id, cx, |window, cx| TooltipState {
            hovered: {
                let tip = super::overlay::PopupState::default();
                if self.force_open && !self.disabled {
                    tip.open(window, cx, true);
                }
                tip
            },
            gen: 0,
            anchor_bounds: Rc::new(Cell::new(Bounds::default())),
        });

        let (is_hovered, gen, bounds_cell) = {
            let st = state.read(cx);
            (st.hovered.is_open(), st.gen, st.anchor_bounds.clone())
        };
        let show = !self.disabled && is_hovered;

        let st_hover = state.clone();
        let bc = bounds_cell.clone();
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .child(self.child)
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        bc.set(bounds);
                    },
                    |_b, (), _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            )
            .on_hover(move |hovered, window, cx| {
                st_hover.update(cx, |s, cx| {
                    if s.hovered.is_open() != *hovered {
                        if *hovered && !self.disabled {
                            s.hovered.open(window, cx, true);
                            s.gen = s.gen.wrapping_add(1);
                        } else {
                            s.hovered.close();
                        }
                        cx.notify();
                    }
                });
            });

        if show {
            let b = bounds_cell.get();
            // Resolve placement so the pill never covers its anchor:
            // flip Top<->Bottom when the requested side lacks room,
            // center on the anchor, and clamp inside the window with
            // an 8px margin (anchored snap is the final backstop).
            let vp = window.viewport_size();
            let vw = f32::from(vp.width);
            let vh = f32::from(vp.height);
            let text_len = self.content.len() as f32;
            let est_w = (text_len * 6.0 + 28.0).min(256.0).max(48.0);
            let lines = (text_len / 38.0).ceil().max(1.0);
            let est_h = 14.0 + lines * 16.0;
            let ax = f32::from(b.origin.x);
            let ay = f32::from(b.origin.y);
            let aw = f32::from(b.size.width);
            let ah = f32::from(b.size.height);
            let center_x = ax + aw / 2.0;
            let center_y = ay + ah / 2.0;
            let clamp_x = |x: f32| x.clamp(8.0, (vw - est_w - 8.0).max(8.0));
            let clamp_y = |y: f32| y.clamp(8.0, (vh - est_h - 8.0).max(8.0));
            let mut placement = self.placement;
            if placement == TooltipPlacement::Top && ay < est_h + 16.0 {
                placement = TooltipPlacement::Bottom;
            }
            if placement == TooltipPlacement::Bottom && vh - (ay + ah) < est_h + 16.0 {
                placement = TooltipPlacement::Top;
            }
            let (pos, slide_y) = match placement {
                TooltipPlacement::Top => (
                    point(
                        px(clamp_x(center_x - est_w / 2.0)),
                        px((ay - est_h - 8.0).max(8.0)),
                    ),
                    4.0,
                ),
                TooltipPlacement::Bottom => (
                    point(px(clamp_x(center_x - est_w / 2.0)), px(ay + ah + 8.0)),
                    -4.0,
                ),
                TooltipPlacement::Right => (
                    point(px(ax + aw + 8.0), px(clamp_y(center_y - est_h / 2.0))),
                    0.0,
                ),
                TooltipPlacement::Left => (
                    point(
                        px((ax - est_w - 8.0).max(8.0)),
                        px(clamp_y(center_y - est_h / 2.0)),
                    ),
                    0.0,
                ),
            };

            let bg = if tokens.dark {
                rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
            } else {
                rgb(WHITE1.0, WHITE1.1, WHITE1.2)
            };
            let border = if tokens.dark {
                rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
            } else {
                rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
            };
            let shadow = if tokens.dark {
                vec![BoxShadow::new(px(0.0), px(4.0), rgba(0, 0, 0, 0.45)).blur_radius(px(14.0))]
            } else {
                vec![BoxShadow::new(px(0.0), px(4.0), rgba(0, 0, 0, 0.12)).blur_radius(px(12.0))]
            };

            let anim_id = ElementId::NamedChild(
                Arc::new(self.id.clone()),
                format!("tip-pop-{gen}").into(),
            );
            let radius = super::BackdropBlur::overlay_radius(cx, self.blur);
            let pill = super::BackdropBlur::background(div(), bg, radius, 7.)
                .max_w(px(256.0))
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(border)
                .shadow(shadow)
                .font_family("Poppins")
                .text_size(px(12.0))
                .text_color(tokens.foreground())
                .child(self.content)
                .with_animation(
                    anim_id,
                    anim(FAST_MS),
                    move |el, delta| el.opacity(delta).mt(px(slide_y * (1.0 - delta))),
                );

            root = root.child(super::overlay(
                state.read(cx).hovered.clone(),
                pos, gpui_kit::Anchor::TopLeft, radius, 60, pill,
            ));
        }

        root
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InfoTooltipVariant {
    #[default]
    Info,
    Warning,
}

#[derive(IntoElement)]
pub struct InfoTooltip {
    blur: Option<bool>,
    id: ElementId,
    content: Option<SharedString>,
    variant: InfoTooltipVariant,
}

impl InfoTooltip {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            blur: None,
            id: id.into(),
            content: None,
            variant: InfoTooltipVariant::Info,
        }
    }

    /// Override the host's default overlay finish.
    pub fn blur(mut self, enabled: bool) -> Self {
        self.blur = Some(enabled);
        self
    }

    pub fn content(mut self, content: impl Into<SharedString>) -> Self {
        self.content = Some(content.into());
        self
    }

    pub fn variant(mut self, variant: InfoTooltipVariant) -> Self {
        self.variant = variant;
        self
    }
}

impl RenderOnce for InfoTooltip {
    fn render(self, _window: &mut Window, _cx: &mut gpui_kit::App) -> impl IntoElement {
        // Exact HeroUI warning-300 (#f7b750) and warning-400 (#f5a524)
        let (icon_name, icon_color) = match self.variant {
            InfoTooltipVariant::Info => (CompressoIconName::Info, rgb(247, 183, 80)),
            InfoTooltipVariant::Warning => (CompressoIconName::Warning, rgb(245, 165, 36)),
        };

        let slot = div()
            .w(px(20.0))
            .h(px(20.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center();

        if let Some(content) = self.content {
            let tip = Tooltip::new(
                self.id,
                content,
                CompressoIcon::new(icon_name).size(18.0).color(icon_color),
            );
            slot.child(match self.blur {
                Some(enabled) => tip.blur(enabled),
                None => tip,
            })
        } else {
            slot.opacity(0.0)
        }
    }
}
