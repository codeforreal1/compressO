//! CompressO Design System & GPUI Component Library.
//!
//! 1:1 visual port of the Tauri/React UI (`src/utils/glass.ts`, `tailwind.config.ts`,
//! `src/global.css`, `src/components/*`).

pub mod button;
pub mod fonts;
pub mod glass;
pub mod gliding_toggle;
pub mod icons;
pub mod input;
pub mod select;
pub mod slider;
pub mod switch;
pub mod tabs;
pub mod tokens;

#[allow(unused_imports)]
pub use button::{Button, ButtonColor, ButtonRadius, ButtonSize, ButtonVariant};
#[allow(unused_imports)]
pub use gliding_toggle::{GlidingToggle, GlidingToggleOption};
pub use icons::{CompressoAssets, CompressoIcon, CompressoIconName};
#[allow(unused_imports)]
pub use input::{NumberInput, TextInput};
#[allow(unused_imports)]
pub use select::{Select, SelectOption};
#[allow(unused_imports)]
pub use slider::{Slider, SliderMark};
#[allow(unused_imports)]
pub use switch::{Switch, SwitchSize};
#[allow(unused_imports)]
pub use tabs::{TabItem, Tabs};
#[allow(unused_imports)]
pub use tokens::{ThemeTokens, UiAccent};
