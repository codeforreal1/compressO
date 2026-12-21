//! Common frame for media details. The tabs stay put as content loads or scrolls.
use gpui_kit::{
    div, px, relative, AnimationExt, AnyElement, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window,
};

use super::CompressoApp;
use crate::i18n::t_or;
use crate::ui::motion::{anim, FAST_MS};
use crate::ui::{Modal, ModalBody, ModalMotion, Tabs, ThemeTokens};

pub(super) fn row(tokens: &ThemeTokens, label: &str, value: String) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_start()
        .gap(px(20.0))
        .text_size(px(13.0))
        .line_height(px(21.0))
        .child(
            div()
                .w(relative(0.25))
                .flex_shrink_0()
                .text_color(tokens.muted_foreground())
                .child(label.to_owned()),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_color(tokens.foreground())
                .child(if value.is_empty() {
                    t_or("mediaInfo.notAvailable", "N/A").to_string()
                } else {
                    value
                }),
        )
        .into_any_element()
}

pub(super) fn field(tokens: &ThemeTokens, label: &str, value: String) -> impl IntoElement {
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(tokens.muted_foreground())
                .child(label.to_owned()),
        )
        .child(
            div()
                .text_size(px(14.))
                .line_height(px(22.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.foreground())
                .child(value),
        )
}

impl CompressoApp {
    pub(super) fn media_info_modal(
        &self,
        id: &'static str,
        tab: &str,
        tabs: Tabs,
        content: AnyElement,
        app: Entity<Self>,
        window: &Window,
    ) -> AnyElement {
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) - 48.).clamp(0., 700.);
        // Office has just one row of stats. Reserve room for one wrapped
        // field at desktop width, and more lines on narrow windows.
        let office = self
            .active_single_media()
            .is_some_and(|m| crate::core::ooxml::is_ooxml_extension(&m.extension));
        let preferred_height = if office && width >= 652. { 276. } else { 352. };
        let body_height = (f32::from(viewport.height) - 150.).clamp(0., preferred_height);
        // Separate scroll and animation identities keep stale offsets out of
        // newly selected tabs. Neither the header nor the surface moves.
        let panel = div()
            .id(format!("{id}-{tab}-scroll"))
            .w_full()
            .h(px(body_height))
            .overflow_y_scroll()
            .child(div().w_full().py(px(4.)).child(content))
            .with_animation(format!("{id}-{tab}-enter"), anim(FAST_MS), |el, t| {
                el.opacity(t).relative().top(px(5. * (1. - t)))
            });
        Modal::new(id, self.show_full_info)
            .max_width(width)
            .motion(ModalMotion::ZoomIn)
            .on_close(move |_w, cx| {
                app.update(cx, |this, cx| {
                    this.show_full_info = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w_full()
                    .px(px(10.))
                    .pt(px(20.))
                    .pb(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .child(tabs.tab_height(28.).font_size(12.)),
                    )
                    .child(ModalBody::new().child(panel)),
            )
            .into_any_element()
    }
}

/// lodash `startCase` approximation for EXIF tag keys
/// (`dateTimeOriginal` -> "Date Time Original").
pub(super) fn start_case(key: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in key.chars() {
        if ch == '_' || ch == '-' || ch == ' ' {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if ch.is_uppercase() && !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
        .iter()
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(first) => first.to_uppercase().collect::<String>() + cs.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
