//! CompressO Design System & GPUI Component Library.
//!
//! 1:1 visual port of the Tauri/React UI (`src/utils/glass.ts`, `tailwind.config.ts`,
//! `src/global.css`, `src/components/*`).

pub mod accordion;
pub mod alert_dialog;
pub mod animated_label;
pub mod animated_number;
pub mod badge;
pub mod button;
pub mod card;
pub mod checkbox;
pub mod code;
pub mod color_picker;
pub mod dashed_border;
pub mod divider;
pub mod dropdown;
pub mod fonts;
pub mod glass;
pub mod gliding_toggle;
pub mod icons;
pub mod image;
pub mod input;
pub mod link;
pub mod modal;
pub mod motion;
pub mod popover;
pub mod progress;
pub mod scroll_shadow;
pub mod select;
pub mod settings_dialog;
pub mod shortcut_hint;
pub mod slider;
pub mod spinner;
pub mod stepper_input;
pub mod switch;
pub mod tabs;
pub mod textarea;
pub mod theme_switcher;
pub mod timeline;
pub mod toast;
pub mod toggle_section;
pub mod tokens;
pub mod tooltip;
pub mod unit_switch;
pub mod video_player;

#[allow(unused_imports)]
pub use accordion::{Accordion, AccordionItem};
#[allow(unused_imports)]
pub use alert_dialog::{AlertDialogCard, AlertType};
#[allow(unused_imports)]
pub use animated_label::AnimatedLabel;
#[allow(unused_imports)]
pub use animated_number::AnimatedNumber;
#[allow(unused_imports)]
pub use badge::{Badge, BadgeColor, BadgePlacement, BadgeShape};
#[allow(unused_imports)]
pub use button::{Button, ButtonColor, ButtonRadius, ButtonSize, ButtonVariant};
#[allow(unused_imports)]
pub use card::{Card, CardBody, CardFooter};
#[allow(unused_imports)]
pub use checkbox::Checkbox;
#[allow(unused_imports)]
pub use code::{Code, CodeColor};
#[allow(unused_imports)]
pub use color_picker::ColorPicker;
#[allow(unused_imports)]
pub use dashed_border::DashedBorder;
#[allow(unused_imports)]
pub use divider::{Divider, DividerOrientation};
#[allow(unused_imports)]
pub use dropdown::{render_dropdown_menu_card, Dropdown, DropdownItem, DropdownItemColor};
#[allow(unused_imports)]
pub use gliding_toggle::{GlidingToggle, GlidingToggleOption};
pub use icons::{CompressoAssets, CompressoIcon, CompressoIconName};
#[allow(unused_imports)]
pub use image::{Image, ImageFit, ImageRadius};
#[allow(unused_imports)]
pub use input::{NumberInput, TextInput};
#[allow(unused_imports)]
pub use link::SettingLink;
#[allow(unused_imports)]
pub use modal::{Modal, ModalBody, ModalFooter, ModalHeader, ModalMotion};
#[allow(unused_imports)]
pub use popover::Popover;
#[allow(unused_imports)]
pub use progress::{CircularProgress, CircularProgressSize, Progress, ProgressColor, ProgressSize};
#[allow(unused_imports)]
pub use scroll_shadow::ScrollShadow;
#[allow(unused_imports)]
pub use select::{Select, SelectOption};
#[allow(unused_imports)]
pub use settings_dialog::{SettingsDialog, SettingsPageId, SettingsState, SettingsTriggerButton};
#[allow(unused_imports)]
pub use shortcut_hint::ShortcutHint;
#[allow(unused_imports)]
pub use slider::{Slider, SliderMark};
#[allow(unused_imports)]
pub use spinner::{CompressionBars, CompressionBarsSize, Spinner, SpinnerColor, SpinnerSize};
#[allow(unused_imports)]
pub use stepper_input::StepperInput;
#[allow(unused_imports)]
pub use switch::{Switch, SwitchSize};
#[allow(unused_imports)]
pub use tabs::{TabItem, Tabs};
#[allow(unused_imports)]
pub use textarea::TextArea;
#[allow(unused_imports)]
pub use theme_switcher::{ThemePreference, ThemeSwitcher};
#[allow(unused_imports)]
pub use timeline::VideoTimeline;
pub use timeline::time_scrubber::TimeScrubber;
#[allow(unused_imports)]
pub use timeline::model::{
    format_timecode, OverlayRange, TimelineDrag, TimelineModel, TimelineSelection, TrimSegment,
};
#[allow(unused_imports)]
pub use toast::{Toast, ToastVariant, Toaster};
#[allow(unused_imports)]
pub use toggle_section::{SlidingPanels, ToggleSection, ToggleSectionOption};
#[allow(unused_imports)]
pub use tokens::{ThemeTokens, UiAccent};
#[allow(unused_imports)]
pub use tooltip::{InfoTooltip, InfoTooltipVariant, Tooltip, TooltipPlacement};
#[allow(unused_imports)]
pub use unit_switch::UnitSwitch;
#[allow(unused_imports)]
pub use video_player::VideoPlayer;
