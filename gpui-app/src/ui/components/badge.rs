//! CompressO Badge (`src/components/Badge/index.tsx` + HeroUI `Badge`).
//!
//! Overlays a notification dot (empty content) or counter pill at any corner of a child element
//! with a crisp 2px cutout border matching the page background.

use gpui_kit::{
    div, px, AnyElement, FontWeight, Hsla, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window,
};

use crate::ui::tokens::{rgb, ThemeTokens, WHITE1};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum BadgeColor {
    #[default]
    Primary,
    Danger,
    Success,
    Warning,
    Default,
}

impl BadgeColor {
    fn resolve(self, tokens: &ThemeTokens) -> Hsla {
        match self {
            Self::Primary => tokens.primary(),
            Self::Danger => tokens.danger(),
            Self::Success => tokens.success(),
            Self::Warning => tokens.warning(),
            Self::Default => tokens.muted_foreground(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum BadgePlacement {
    #[default]
    TopRight,
    BottomRight,
    TopLeft,
    BottomLeft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BadgeShape {
    #[default]
    Circle,
    Rectangle,
}

#[derive(IntoElement)]
pub struct Badge {
    child: AnyElement,
    content: SharedString,
    color: BadgeColor,
    placement: BadgePlacement,
    shape: BadgeShape,
    invisible: bool,
}

impl Badge {
    pub fn new(child: impl IntoElement) -> Self {
        Self {
            child: child.into_any_element(),
            content: SharedString::default(),
            color: BadgeColor::Primary,
            placement: BadgePlacement::TopRight,
            shape: BadgeShape::Circle,
            invisible: false,
        }
    }

    pub fn content(mut self, content: impl Into<SharedString>) -> Self {
        self.content = content.into();
        self
    }

    pub fn color(mut self, color: BadgeColor) -> Self {
        self.color = color;
        self
    }

    pub fn placement(mut self, placement: BadgePlacement) -> Self {
        self.placement = placement;
        self
    }

    pub fn shape(mut self, shape: BadgeShape) -> Self {
        self.shape = shape;
        self
    }

    pub fn invisible(mut self, invisible: bool) -> Self {
        self.invisible = invisible;
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let mut root = div().relative().flex().child(self.child);

        if self.invisible {
            return root;
        }

        let bg = self.color.resolve(&tokens);
        let ring = tokens.canvas();
        let white = rgb(WHITE1.0, WHITE1.1, WHITE1.2);
        let is_dot = self.content.is_empty();

        let offset = match (self.shape, is_dot) {
            (_, true) => -3.0,
            (BadgeShape::Circle, false) => -6.0,
            (BadgeShape::Rectangle, false) => -7.0,
        };

        let mut pill = div()
            .absolute()
            .bg(bg)
            .border_2()
            .border_color(ring)
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family("Poppins");

        pill = match self.placement {
            BadgePlacement::TopRight => pill.top(px(offset)).right(px(offset)),
            BadgePlacement::BottomRight => pill.bottom(px(offset)).right(px(offset)),
            BadgePlacement::TopLeft => pill.top(px(offset)).left(px(offset)),
            BadgePlacement::BottomLeft => pill.bottom(px(offset)).left(px(offset)),
        };

        if is_dot {
            pill = pill.w(px(12.0)).h(px(12.0));
        } else {
            pill = pill
                .min_w(px(20.0))
                .h(px(20.0))
                .px(px(4.0))
                .text_size(px(10.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(white)
                .child(self.content);
        }

        root = root.child(pill);
        root
    }
}
