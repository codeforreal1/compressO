//! CompressO Design System, Building-Block Components, and Composite UI.
//!
//! Layout:
//! - `tokens`, `glass`, `motion`, `fonts`, `icons`: shared design-system primitives.
//! - `components/`: domain-agnostic low-level building blocks (`Button`, `Switch`,
//!   `Modal`, `Select`, `Card`, `Accordion`, etc.).
//! - Root composite modules (`timeline`, `video_player`, `settings_dialog`): complex
//!   feature UI composed from `components/`.

// Design-system foundation
#[cfg(not(compresso_release))]
pub(crate) mod dev_fps;
pub mod fonts;
pub mod glass;
pub mod icons;
pub mod motion;
pub mod tokens;

// Low-level reusable building blocks
pub mod components;

// Composite UI built from `components/`
pub mod pdf_viewer;
pub mod settings_dialog;
pub mod timeline;
pub mod video_player;

// Re-export building blocks & design system for ergonomic imports.
#[allow(unused_imports)]
pub use components::*;
pub use icons::{CompressoAssets, CompressoIcon, CompressoIconName};
#[allow(unused_imports)]
pub use settings_dialog::{SettingsDialog, SettingsPageId, SettingsState, SettingsTriggerButton};
#[allow(unused_imports)]
pub use timeline::model::{
    format_timecode, OverlayRange, TimelineDrag, TimelineModel, TimelineSelection, TrimSegment,
};
pub use timeline::time_scrubber::TimeScrubber;
#[allow(unused_imports)]
pub use timeline::VideoTimeline;
#[allow(unused_imports)]
pub use tokens::{ThemeTokens, UiAccent};
#[allow(unused_imports)]
pub use video_player::VideoPlayer;
