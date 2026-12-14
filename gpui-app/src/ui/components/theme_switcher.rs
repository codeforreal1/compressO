//! CompressO ThemeSwitcher (`src/components/ThemeSwitcher/index.tsx`).
//!
//! 3-way icon `GlidingToggle` (`System`, `Light`, `Dark`) matching React's `ThemeSwitcher`.

use std::rc::Rc;

use gpui_kit::{ElementId, IntoElement, RenderOnce, SharedString, Window};

use super::gliding_toggle::{GlidingToggle, GlidingToggleOption};
use crate::ui::icons::CompressoIconName;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }
}

#[derive(IntoElement)]
pub struct ThemeSwitcher {
    id: ElementId,
    value: ThemePreference,
    on_change: Option<Rc<dyn Fn(ThemePreference, &mut Window, &mut gpui_kit::App)>>,
}

impl ThemeSwitcher {
    pub fn new(id: impl Into<ElementId>, value: ThemePreference) -> Self {
        Self {
            id: id.into(),
            value,
            on_change: None,
        }
    }

    pub fn on_change(
        mut self,
        f: impl Fn(ThemePreference, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ThemeSwitcher {
    fn render(self, _window: &mut Window, _cx: &mut gpui_kit::App) -> impl IntoElement {
        let mut toggle = GlidingToggle::new(
            self.id,
            vec![
                GlidingToggleOption::icon("system", CompressoIconName::ThemeSystem, 16.0),
                GlidingToggleOption::icon("light", CompressoIconName::ThemeLight, 16.0),
                GlidingToggleOption::icon("dark", CompressoIconName::ThemeDark, 16.0),
            ],
        )
        .value(SharedString::from(self.value.as_str()));

        if let Some(cb) = self.on_change {
            toggle = toggle.on_change(move |val, w, cx| {
                cb(ThemePreference::from_str(val.as_ref()), w, cx);
            });
        }

        toggle
    }
}
