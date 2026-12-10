//! CompressO Design System & GPUI Component Library.
//!
//! 1:1 visual port of the Tauri/React UI (`src/utils/glass.ts`, `tailwind.config.ts`,
//! `src/global.css`, `src/components/*`).

pub mod button;
pub mod fonts;
pub mod glass;
pub mod icons;
pub mod slider;
pub mod switch;
pub mod tokens;

#[allow(unused_imports)]
pub use button::{Button, ButtonColor, ButtonRadius, ButtonSize, ButtonVariant};
pub use icons::{CompressoAssets, CompressoIcon, CompressoIconName};
#[allow(unused_imports)]
pub use slider::{Slider, SliderMark};
#[allow(unused_imports)]
pub use switch::{Switch, SwitchSize};
#[allow(unused_imports)]
pub use tokens::{ThemeTokens, UiAccent};
