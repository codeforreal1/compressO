//! CompressO SettingLink & Link (`src/components/SettingLink/index.tsx`).
//!
//! Inline primary-colored text button (`text-primary`, hover underline) for jumping to
//! settings rows or opening external documentation URLs.

use std::rc::Rc;

use gpui_kit::{
    div, px, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::ui::icons::{CompressoIcon, CompressoIconName};
use crate::ui::tokens::ThemeTokens;

#[derive(IntoElement)]
pub struct SettingLink {
    id: ElementId,
    label: SharedString,
    external: bool,
    on_click: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
}

impl SettingLink {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            external: false,
            on_click: None,
        }
    }

    #[allow(dead_code)]
    pub fn external(mut self, external: bool) -> Self {
        self.external = external;
        self
    }

    #[allow(dead_code)]
    pub fn on_click(mut self, f: impl Fn(&mut Window, &mut gpui_kit::App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for SettingLink {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let primary = tokens.primary();

        let mut el = div()
            .id(self.id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .font_family("Poppins")
            .font_weight(FontWeight::MEDIUM)
            .text_color(primary)
            .cursor_pointer()
            .hover(|s| s.underline())
            .child(self.label);

        if self.external {
            el = el.child(
                CompressoIcon::new(CompressoIconName::ExternalLink)
                    .size(14.0)
                    .color(primary),
            );
        }

        if let Some(cb) = self.on_click {
            el = el.on_click(move |_ev, w, cx| cb(w, cx));
        }

        el
    }
}
