//! CompressO Settings Modal (`src/routes/(root)/ui/app-settings/Setting.tsx` +
//! `SettingsLayout.tsx` + all 9 pages).
//!
//! Built 100% on CompressO's GPUI component library (`Modal`, `Button`, `Switch`, `Select`,
//! `Slider`, `TextInput`, `ThemeSwitcher`, `ColorPicker`, `Divider`, `Badge`, `Tooltip`,
//! `InfoTooltip`, `Card`, `Code`, `SettingLink`, `AnimatedLabel`, `AnimatedNumber`).

use std::cell::Cell;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::InputState;
use gpui_kit::component::ThemeMode;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    canvas, div, point, px, AnimationExt, AnyElement, BoxShadow, ElementId, Entity, FontWeight,
    InteractiveElement, IntoElement, ParentElement, PathBuilder, PathPromptOptions, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, WindowAppearance,
    WindowBackgroundAppearance,
};

use crate::core::history::{compute_stats, load_history, HistoryEntry};
use crate::core::paths::{
    clear_cache_dir, cpu_thread_count, format_bytes, open_logs_folder, open_path, open_url,
    reveal_in_file_manager,
};
use crate::core::presets::{
    load_presets, save_presets, PresetsStoreData, STANDARD_PRESET_ID,
};
use crate::core::settings::{
    load_domain_settings, load_ui_preferences, save_domain_settings, save_ui_preferences,
    DomainSettings, SaveLocation, StoredWatchedFolder, UiPreferences, WatchedFolderPresetIds,
    DEFAULT_FILE_NAME_TEMPLATE,
};
use crate::i18n::{self, t_fmt, t_or};

use super::animated_label::AnimatedLabel;
use super::animated_number::AnimatedNumber;
use super::badge::{Badge, BadgeColor, BadgePlacement, BadgeShape};
use super::button::{Button, ButtonColor, ButtonSize, ButtonVariant};
use super::code::Code;
use super::color_picker::ColorPicker;
use super::divider::Divider;
use super::glass::glass_border;
use super::icons::{CompressoIcon, CompressoIconName};
use super::image::Image;
use super::input::TextInput;
use super::link::SettingLink;
use super::modal::{Modal, ModalMotion};
use super::motion::{anim, spring_to, PANEL_MS, SMOOTH_MS, SPRING_GENTLE};
use super::select::{Select, SelectOption};
use super::slider::Slider;
use super::switch::Switch;
use super::tabs::{TabItem, Tabs};
use super::theme_switcher::{ThemePreference, ThemeSwitcher};
use super::tokens::{
    rgb, rgba, ThemeTokens, UiAccent, DEFAULT_PRIMARY_RGB, WHITE1, ZINC_300, ZINC_500, ZINC_700,
    ZINC_800,
};
use super::tooltip::{Tooltip, TooltipPlacement};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsPageId {
    General,
    Output,
    Presets,
    DropZone,
    WatchedFolders,
    CommandLine,
    History,
    About,
    Credits,
}

impl SettingsPageId {
    pub const SETTINGS_GROUP: &'static [Self] = &[
        Self::General,
        Self::Output,
        Self::Presets,
        Self::DropZone,
        Self::WatchedFolders,
        Self::CommandLine,
        Self::History,
    ];

    pub const APP_GROUP: &'static [Self] = &[Self::About, Self::Credits];

    pub const fn id_key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Output => "output",
            Self::Presets => "presets",
            Self::DropZone => "dropZone",
            Self::WatchedFolders => "watchedFolders",
            Self::CommandLine => "commandLine",
            Self::History => "history",
            Self::About => "about",
            Self::Credits => "credits",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => t_or("settings.pages.general", "General"),
            Self::Output => t_or("settings.pages.output", "Output"),
            Self::Presets => t_or("settings.pages.presets", "Presets"),
            Self::DropZone => t_or("settings.pages.dropZone", "Drop Zone"),
            Self::WatchedFolders => t_or("settings.pages.watchedFolders", "Watch Folder"),
            Self::CommandLine => t_or("settings.pages.commandLine", "CLI & AI Agents"),
            Self::History => t_or("settings.pages.history", "History"),
            Self::About => t_or("settings.pages.about", "About"),
            Self::Credits => t_or("settings.pages.credits", "Credits"),
        }
    }

    pub const fn icon(self) -> CompressoIconName {
        match self {
            Self::General => CompressoIconName::Setting,
            Self::Output => CompressoIconName::FileExplorer,
            Self::Presets => CompressoIconName::Star,
            Self::DropZone => CompressoIconName::Dropzone,
            Self::WatchedFolders => CompressoIconName::WatchedFolder,
            Self::CommandLine => CompressoIconName::Terminal,
            Self::History => CompressoIconName::Clock,
            Self::About => CompressoIconName::Info,
            Self::Credits => CompressoIconName::LowResHeart,
        }
    }
}

struct SearchIndexEntry {
    title: &'static str,
    keywords: &'static str,
    page: SettingsPageId,
}

fn search_index() -> Vec<SearchIndexEntry> {
    vec![
        SearchIndexEntry { title: t_or("settings.general.appearance.language.title", "Language"), keywords: "language locale i18n general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.appearance.theme.title", "Theme"), keywords: "theme dark light system appearance general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.appearance.accentColor.title", "Accent Color"), keywords: "accent primary color appearance general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.appearance.tintedWindow.title", "Tinted Window"), keywords: "tinted window translucent blur opacity general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or(if cfg!(target_os = "windows") { "settings.general.tray.showIcon.title_windows" } else { "settings.general.tray.showIcon.title_macos" }, "Show Menu Bar Icon"), keywords: "menu bar tray icon general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.startup.openAtLogin.title", "Open at Login"), keywords: "startup login boot general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.performance.hardwareAcceleration.title", "Hardware Acceleration"), keywords: "gpu videotoolbox hardware performance general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.performance.cpuThreadLimit.title", "CPU Thread Limit"), keywords: "cpu threads cores performance general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.sleep.preventSleep.title", "Prevent Sleep"), keywords: "sleep screen awake general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.sound.completionSound.title", "Completion Sound"), keywords: "sound audio waveforms general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.troubleshooting.logFiles.title", "Log Files"), keywords: "logs diagnostics troubleshooting general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.output.saving.location.title", "Save Location"), keywords: "save folder destination output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.prefix.title", "File Name Template"), keywords: "prefix suffix filename template output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.preserveFolders.title", "Preserve Folder Structure"), keywords: "folders directory structure output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.skipLarger.title", "Skip Larger Outputs"), keywords: "larger skip size output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.replaceOriginal.title", "Replace Original Files"), keywords: "replace trash overwrite output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.clipboard.copyOutput.title", "Copy Output to Clipboard"), keywords: "clipboard copy paste output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.storage.clearCache.title", "Clear Cache"), keywords: "cache storage temp delete output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.pages.presets", "Presets"), keywords: "presets standard default video image audio", page: SettingsPageId::Presets },
        SearchIndexEntry { title: t_or("settings.pages.dropZone", "Drop Zone"), keywords: "drop zone tray auto compress queue", page: SettingsPageId::DropZone },
        SearchIndexEntry { title: t_or("settings.pages.watchedFolders", "Watched Folders"), keywords: "watch folders auto monitor", page: SettingsPageId::WatchedFolders },
        SearchIndexEntry { title: t_or("settings.pages.commandLine", "Command Line & MCP"), keywords: "cli terminal mcp ai agent compresso", page: SettingsPageId::CommandLine },
        SearchIndexEntry { title: t_or("settings.pages.history", "Compression History"), keywords: "history saved stats log", page: SettingsPageId::History },
        SearchIndexEntry { title: t_or("settings.pages.about", "About & Updates"), keywords: "about version update check", page: SettingsPageId::About },
        SearchIndexEntry { title: t_or("settings.pages.credits", "Credits & Open Source"), keywords: "credits ffmpeg gifski pngquant license", page: SettingsPageId::Credits },
    ]
}

/// Reactive Settings state persisted natively to `app_data_dir/{settings,ui_preferences,presets,history}.json`.
#[derive(Clone)]
pub struct SettingsState {
    pub is_open: bool,
    pub page: SettingsPageId,
    pub has_new_version: bool,
    // General
    pub language: SharedString,
    pub theme_pref: ThemePreference,
    pub accent_rgb: (u8, u8, u8),
    pub tinted_window: bool,
    pub tint_opacity: f64,
    pub show_menu_bar_icon: bool,
    pub open_at_login: bool,
    pub open_at_login_needs_approval: bool,
    pub open_in_menu_bar_only: bool,
    pub hardware_acceleration: bool,
    pub retry_target_size_on_cpu: bool,
    pub cpu_thread_limit: f64,
    pub prevent_sleep: bool,
    pub keep_screen_on: bool,
    pub audio_waveforms: bool,
    pub completion_sound: bool,
    // Output
    pub save_location: SharedString,
    pub save_folder: Option<String>,
    pub output_file_name_template: String,
    pub preserve_folders: bool,
    pub skip_larger: bool,
    pub replace_original: bool,
    pub copy_to_clipboard: bool,
    pub copy_batch_to_clipboard: bool,
    pub confirm_clear_cache: bool,
    // Presets & Drop Zone & Watch Folder
    pub presets_tab: SharedString,
    pub presets_store: PresetsStoreData,
    pub drop_auto_compress: bool,
    pub drop_watch_clipboard: bool,
    pub drop_video_preset_id: String,
    pub drop_image_preset_id: String,
    pub drop_audio_preset_id: String,
    pub drop_document_preset_id: String,
    pub watched_folders: Vec<StoredWatchedFolder>,
    pub cli_status: Option<crate::sys::cli_install::CliInstallStatus>,
    pub cli_busy: bool,
    /// Deep-link flash: row title to highlight + generation counter.
    pub flash_title: Option<SharedString>,
    pub flash_gen: u64,
    pub cli_examples_open: bool,
    // History (Arc-wrapped so cloning SettingsState on render is O(1))
    pub history_entries: Arc<Vec<HistoryEntry>>,
    pub confirm_clear_history: bool,
    // About
    pub auto_check_updates: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        let max_cores = cpu_thread_count() as f64;
        Self {
            is_open: false,
            page: SettingsPageId::General,
            has_new_version: false,
            language: "en".into(),
            theme_pref: ThemePreference::Dark,
            accent_rgb: DEFAULT_PRIMARY_RGB,
            tinted_window: false,
            tint_opacity: 75.0,
            show_menu_bar_icon: true,
            open_at_login: false,
            open_at_login_needs_approval: false,
            open_in_menu_bar_only: false,
            hardware_acceleration: true,
            retry_target_size_on_cpu: true,
            cpu_thread_limit: max_cores,
            prevent_sleep: true,
            keep_screen_on: false,
            audio_waveforms: true,
            completion_sound: false,
            save_location: "sameFolder".into(),
            save_folder: None,
            output_file_name_template: DEFAULT_FILE_NAME_TEMPLATE.to_string(),
            preserve_folders: true,
            skip_larger: false,
            replace_original: false,
            copy_to_clipboard: false,
            copy_batch_to_clipboard: true,
            confirm_clear_cache: false,
            presets_tab: "video".into(),
            presets_store: PresetsStoreData::default(),
            drop_auto_compress: false,
            drop_watch_clipboard: false,
            drop_video_preset_id: "default".to_string(),
            drop_image_preset_id: "default".to_string(),
            drop_audio_preset_id: "default".to_string(),
            drop_document_preset_id: "default".to_string(),
            watched_folders: Vec::new(),
            cli_status: None,
            cli_busy: false,
            flash_title: None,
            flash_gen: 0,
            cli_examples_open: false,
            history_entries: Arc::new(Vec::new()),
            confirm_clear_history: false,
            auto_check_updates: true,
        }
    }
}

impl SettingsState {
    /// Load persisted domain settings, UI preferences, presets, and history from disk.
    pub fn load_from_disk(is_open: bool) -> Self {
        let domain = load_domain_settings();
        let ui = load_ui_preferences();
        let presets_store = load_presets();
        let history_entries = load_history();
        let login_status = crate::sys::login_item::status();
        i18n::set_language(&ui.language);
        let max_cores = cpu_thread_count() as f64;
        Self {
            is_open,
            page: SettingsPageId::General,
            has_new_version: false,
            language: ui.language.clone().into(),
            theme_pref: ui.theme_preference(),
            accent_rgb: ui.primary_color,
            tinted_window: ui.tinted_window,
            tint_opacity: ui.tint_opacity,
            show_menu_bar_icon: domain.show_menu_bar_icon,
            open_at_login: login_status.enabled,
            open_at_login_needs_approval: login_status.needs_approval,
            open_in_menu_bar_only: domain.open_in_menu_bar_only,
            hardware_acceleration: domain.use_hardware_acceleration,
            retry_target_size_on_cpu: domain.retry_target_size_on_cpu,
            cpu_thread_limit: domain.cpu_thread_limit.map(|n| n as f64).unwrap_or(max_cores),
            prevent_sleep: domain.prevent_sleep_while_compressing,
            keep_screen_on: domain.keep_screen_on_while_compressing,
            audio_waveforms: domain.enable_audio_waveforms,
            completion_sound: domain.play_completion_sound,
            save_location: domain.save_location.as_str().into(),
            save_folder: domain.save_folder,
            output_file_name_template: domain.output_file_name_template,
            preserve_folders: domain.preserve_folder_structure,
            skip_larger: !domain.save_larger_outputs,
            replace_original: domain.replace_original_files,
            copy_to_clipboard: domain.copy_output_to_clipboard,
            copy_batch_to_clipboard: domain.copy_batch_output_to_clipboard,
            confirm_clear_cache: false,
            presets_tab: "video".into(),
            presets_store,
            drop_auto_compress: domain.auto_compress,
            drop_watch_clipboard: domain.watch_clipboard,
            drop_video_preset_id: domain.drop_zone_video_preset_id,
            drop_image_preset_id: domain.drop_zone_image_preset_id,
            drop_audio_preset_id: domain.drop_zone_audio_preset_id,
            drop_document_preset_id: domain.drop_zone_document_preset_id,
            watched_folders: domain.watched_folders,
            cli_status: Some(crate::sys::cli_install::get_cli_install_status()),
            cli_busy: false,
            flash_title: None,
            flash_gen: 0,
            cli_examples_open: false,
            history_entries: Arc::new(history_entries),
            confirm_clear_history: false,
            auto_check_updates: true,
        }
    }

    pub fn persist_settings(&self) {
        let max_cores = cpu_thread_count();
        let limit_usize = (self.cpu_thread_limit.round() as usize).clamp(1, max_cores);
        let domain = DomainSettings {
            output_file_name_template: self.output_file_name_template.clone(),
            save_location: SaveLocation::from_str(&self.save_location),
            save_folder: self.save_folder.clone(),
            preserve_folder_structure: self.preserve_folders,
            save_larger_outputs: !self.skip_larger,
            replace_original_files: self.replace_original,
            copy_output_to_clipboard: self.copy_to_clipboard,
            copy_batch_output_to_clipboard: self.copy_batch_to_clipboard,
            show_menu_bar_icon: self.show_menu_bar_icon,
            watch_clipboard: self.drop_watch_clipboard,
            play_completion_sound: self.completion_sound,
            enable_audio_waveforms: self.audio_waveforms,
            auto_compress: self.drop_auto_compress,
            drop_zone_video_preset_id: self.drop_video_preset_id.clone(),
            drop_zone_image_preset_id: self.drop_image_preset_id.clone(),
            drop_zone_audio_preset_id: self.drop_audio_preset_id.clone(),
            drop_zone_document_preset_id: self.drop_document_preset_id.clone(),
            watched_folders: self.watched_folders.clone(),
            use_hardware_acceleration: self.hardware_acceleration,
            cpu_thread_limit: if limit_usize >= max_cores {
                None
            } else {
                Some(limit_usize)
            },
            retry_target_size_on_cpu: self.retry_target_size_on_cpu,
            prevent_sleep_while_compressing: self.prevent_sleep,
            keep_screen_on_while_compressing: self.keep_screen_on,
            open_in_menu_bar_only: self.open_in_menu_bar_only,
            open_at_login: self.open_at_login,
            ..DomainSettings::default()
        };
        let _ = save_domain_settings(&domain);

        let mut ui = UiPreferences {
            language: self.language.to_string(),
            theme: String::new(),
            primary_color: self.accent_rgb,
            tinted_window: self.tinted_window,
            tint_opacity: self.tint_opacity,
        };
        ui.set_theme_preference(self.theme_pref);
        let _ = save_ui_preferences(&ui);
        self.sync_backend_runtime();
    }

    /// Pushes live runtime settings to backend atomics and OS services.
    pub fn sync_backend_runtime(&self) {
        let max_cores = cpu_thread_count();
        let limit_usize = (self.cpu_thread_limit.round() as usize).clamp(1, max_cores);
        let cpu_limit_val = if limit_usize >= max_cores {
            0
        } else {
            limit_usize
        };
        crate::core::cpu_limit::set_thread_limit(cpu_limit_val);
        crate::core::hardware_encoder::set_enabled(self.hardware_acceleration);
        crate::sys::keep_awake::set_settings(self.prevent_sleep, self.keep_screen_on);

        let host_app = crate::core::host::AppHandle::new();
        crate::core::drop_queue::sync_auto_compress_from_core(&host_app);
        crate::sys::clipboard_watch::set_enabled(&host_app, self.drop_watch_clipboard);
        crate::sys::watch_folders::sync_from_core(&host_app);
        let domain = crate::core::settings::get(&host_app);
        crate::sys::cli_settings::patch_from_domain_settings(&host_app, &domain);
    }

    pub fn persist_presets(&self) {
        let _ = save_presets(&self.presets_store);
    }
}

/// Bottom-left Settings icon trigger button (`Setting.tsx`).
#[derive(IntoElement)]
pub struct SettingsTriggerButton {
    has_new_version: bool,
    on_open: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
}

impl SettingsTriggerButton {
    pub fn new(has_new_version: bool) -> Self {
        Self {
            has_new_version,
            on_open: None,
        }
    }

    pub fn on_open(mut self, f: impl Fn(&mut Window, &mut gpui_kit::App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for SettingsTriggerButton {
    fn render(self, _window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let tokens = ThemeTokens::from_cx(cx);
        let mut btn = Button::new("settings-gear-trigger")
            .icon_only()
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Light)
            .start_content(
                Badge::new(
                    CompressoIcon::new(CompressoIconName::Setting)
                        .size(23.0)
                        .color(tokens.foreground()),
                )
                .color(BadgeColor::Primary)
                .placement(BadgePlacement::BottomRight)
                .shape(BadgeShape::Circle)
                .invisible(!self.has_new_version),
            );

        if let Some(cb) = self.on_open {
            btn = btn.on_click(move |_ev, w, cx| cb(w, cx));
        }

        Tooltip::new("settings-gear-tip", "Settings (⌘ ,)", btn)
            .placement(TooltipPlacement::Right)
    }
}

/// Full Settings Modal dialog (`SettingsDialogHost` + `SettingsDialog`).
#[derive(IntoElement)]
pub struct SettingsDialog {
    state: Entity<SettingsState>,
    on_reopen_history: Option<
        Rc<dyn Fn(&crate::core::history::HistoryEntry, &mut gpui_kit::App)>,
    >,
    on_theme_change: Option<Rc<dyn Fn(bool, &mut Window, &mut gpui_kit::App)>>,
    on_accent_change: Option<Rc<dyn Fn((u8, u8, u8), &mut Window, &mut gpui_kit::App)>>,
}

impl SettingsDialog {
    pub fn new(state: Entity<SettingsState>) -> Self {
        Self {
            state,
            on_theme_change: None,
            on_accent_change: None,
            on_reopen_history: None,
        }
    }

    pub fn on_theme_change(
        mut self,
        f: impl Fn(bool, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_theme_change = Some(Rc::new(f));
        self
    }

    pub fn on_accent_change(
        mut self,
        f: impl Fn((u8, u8, u8), &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_accent_change = Some(Rc::new(f));
        self
    }

    /// History "Open with same settings" (reload) action, handled by
    /// the main window (needs the live media/config state).
    pub fn on_reopen_history(
        mut self,
        f: impl Fn(&crate::core::history::HistoryEntry, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_reopen_history = Some(Rc::new(f));
        self
    }
}

#[derive(Clone)]
struct NavGlideState {
    last_page: SettingsPageId,
    from_y: f32,
    to_y: f32,
    pill_h: f32,
    gen: usize,
    nav_origin_y: Rc<Cell<f32>>,
    item_rects: HashMap<SettingsPageId, Rc<Cell<(f32, f32)>>>,
}

fn settings_section(
    title: &'static str,
    note: Option<&'static str>,
    tokens: &ThemeTokens,
    rows: Vec<AnyElement>,
) -> AnyElement {
    let fg = tokens.foreground();
    let muted = tokens.muted_foreground();

    let mut heading = div()
        .flex()
        .flex_row()
        .items_baseline()
        .gap(px(6.0))
        .mb(px(10.0))
        .child(
            div()
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
                .child(title),
        );
    if let Some(n) = note {
        heading = heading.child(
            div()
                .text_size(px(12.0))
                .text_color(muted)
                .child(format!("({n})")),
        );
    }

    let mut list = div().w_full().flex().flex_col();
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            list = list.child(Divider::horizontal());
        }
        list = list.child(row);
    }

    div()
        .w_full()
        .mb(px(44.0))
        .flex()
        .flex_col()
        .child(heading)
        .child(list)
        .into_any_element()
}

#[derive(Clone)]
struct CollapsibleState {
    last_visible: bool,
    was_visible: bool,
    gen: usize,
    measured_h: Rc<Cell<f32>>,
}

/// Smoothly slides & fades a conditional nested settings row in and out (`340ms` / `300ms`).
#[derive(IntoElement)]
struct CollapsibleRow {
    id: ElementId,
    visible: bool,
    child: AnyElement,
}

impl CollapsibleRow {
    fn new(id: impl Into<ElementId>, visible: bool, child: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            visible,
            child: child.into_any_element(),
        }
    }
}

impl RenderOnce for CollapsibleRow {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let visible = self.visible;
        let state_id = ElementId::NamedChild(Arc::new(self.id.clone()), "col-state".into());
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| CollapsibleState {
            last_visible: visible,
            was_visible: visible,
            gen: 0,
            measured_h: Rc::new(Cell::new(0.0)),
        });

        let h_cell = state.read(cx).measured_h.clone();
        let h_write = h_cell.clone();
        let measured = div()
            .relative()
            .w_full()
            .child(self.child)
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        let h = f32::from(bounds.size.height);
                        if h > 1.0 {
                            h_write.set(h);
                        }
                    },
                    |_b, (), _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            );

        let anim_id = ElementId::NamedChild(Arc::new(self.id.clone()), "col-spring".into());
        let h_read = h_cell.clone();
        let target = if visible { 1.0_f32 } else { 0.0_f32 };
        div()
            .w_full()
            .overflow_hidden()
            .child(measured)
            .with_spring(anim_id, spring_to(SPRING_GENTLE, target), move |el, val| {
                let target_h = h_read.get();
                let opacity = val.clamp(0.0, 1.0);
                if !visible && val <= 0.002 {
                    el.h(px(0.0)).opacity(0.0).invisible()
                } else if visible && (val - 1.0).abs() < 0.002 {
                    el.opacity(1.0)
                } else if target_h > 1.0 {
                    el.h(px((target_h * val).max(0.0))).opacity(opacity)
                } else {
                    el.opacity(opacity)
                }
            })
            .into_any_element()
    }
}

/// "Dec 12, 2026 at 7:27 PM" from epoch milliseconds (local time),
/// matching Tauri's Intl date+time format for history rows.
fn format_history_date(completed_at_ms: i64) -> String {
    let Ok(dt) = time::OffsetDateTime::from_unix_timestamp_nanos(
        (completed_at_ms as i128) * 1_000_000,
    ) else {
        return String::new();
    };
    let local = dt.to_offset(
        time::UtcOffset::local_offset_at(dt).unwrap_or(time::UtcOffset::UTC),
    );
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let hour = local.hour();
    let (h12, ampm) = match hour {
        0 => (12, "AM"),
        1..=11 => (hour, "AM"),
        12 => (12, "PM"),
        _ => (hour - 12, "PM"),
    };
    format!(
        "{} {}, {} at {}:{:02} {}",
        MONTHS[(local.month() as usize - 1) as usize],
        local.day(),
        local.year(),
        h12,
        local.minute(),
        ampm
    )
}

fn settings_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    nested: bool,
    tokens: &ThemeTokens,
    control: impl IntoElement,
) -> AnyElement {
    let title: SharedString = title.into();
    let description: SharedString = description.into();
    let fg = tokens.foreground();
    let muted = tokens.muted_foreground();
    let flash_this = tokens
        .flash_title
        .as_ref()
        .is_some_and(|t| t == &title);

    let mut row = div()
        .relative()
        .w_full()
        .py(px(13.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(24.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(div().text_size(px(13.5)).text_color(fg).child(title))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child(description),
                ),
        )
        .child(div().flex_shrink_0().child(control));

    if flash_this {
        let gen = tokens.flash_gen;
        row = row.child(
            div()
                .absolute()
                .left(px(-12.0))
                .right(px(-12.0))
                .top(px(4.0))
                .bottom(px(4.0))
                .rounded(px(8.0))
                .bg(tokens.primary_alpha(0.15))
                .with_animation(
                    ElementId::Name(format!("row-flash-{gen}").into()),
                    anim(1400),
                    move |el, delta| {
                        let o = if delta < 0.15 {
                            delta / 0.15
                        } else if delta < 0.7 {
                            1.0
                        } else {
                            1.0 - (delta - 0.7) / 0.3
                        };
                        el.opacity(o.clamp(0.0, 1.0))
                    },
                ),
        );
    }

    if nested {
        let thread_color = if tokens.dark {
            rgba(255, 255, 255, 0.16)
        } else {
            rgba(0, 0, 0, 0.16)
        };
        row = row.pl(px(28.0)).pt(px(6.0)).child(
            canvas(
                |_b, _w, _cx| {},
                move |bounds, (), window, _cx| {
                    let x0 = f32::from(bounds.origin.x) + 8.0;
                    let y0 = f32::from(bounds.origin.y);
                    let mid_y = y0 + f32::from(bounds.size.height) * 0.42;
                    let r = 8.0_f32.min((mid_y - y0).max(0.0));
                    let mut pb = PathBuilder::stroke(px(1.5));
                    pb.move_to(point(px(x0), px(y0)));
                    pb.line_to(point(px(x0), px(mid_y - r)));
                    // Smooth 90-degree curve turning right toward the nested row title
                    let steps = 8usize;
                    let cx_a = x0 + r;
                    let cy_a = mid_y - r;
                    for i in 1..=steps {
                        let a = std::f32::consts::PI - FRAC_PI_2 * (i as f32 / steps as f32);
                        pb.line_to(point(px(cx_a + r * a.cos()), px(cy_a + r * a.sin())));
                    }
                    pb.line_to(point(px(x0 + 18.0), px(mid_y)));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, thread_color);
                    }
                },
            )
            .absolute()
            .inset_0(),
        );
    }

    row.into_any_element()
}

impl RenderOnce for SettingsDialog {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        // Fast path when closed: avoid cloning `SettingsState` (history_entries,
        // presets, watched_folders) on every single frame of the main app.
        let is_open = self.state.read(cx).is_open;
        if !is_open {
            let login_sync = window.use_keyed_state(
                ElementId::Name("login-status-sync".into()),
                cx,
                |_w, _cx| false,
            );
            if *login_sync.read(cx) {
                login_sync.update(cx, |s, _cx| *s = false);
            }
            let cli_sync = window.use_keyed_state(
                ElementId::Name("cli-status-sync".into()),
                cx,
                |_w, _cx| false,
            );
            if *cli_sync.read(cx) {
                cli_sync.update(cx, |s, _cx| *s = false);
            }
            return div().into_any_element();
        }
        let st = self.state.read(cx).clone();
        // Re-read the OS login-item state on each dialog open (Tauri
        // General parity), so changes made in System Settings show up.
        let login_sync = window.use_keyed_state(
            ElementId::Name("login-status-sync".into()),
            cx,
            |_w, _cx| false,
        );
        let do_login_sync = login_sync.update(cx, |synced, _cx| {
            if !st.is_open {
                *synced = false;
                return false;
            }
            let do_sync = !*synced;
            *synced = true;
            do_sync
        });
        let cli_sync = window.use_keyed_state(
            ElementId::Name("cli-status-sync".into()),
            cx,
            |_w, _cx| false,
        );
        let do_cli_sync = cli_sync.update(cx, |synced, _cx| {
            if !st.is_open || st.page != SettingsPageId::CommandLine {
                *synced = false;
                return false;
            }
            let do_sync = !*synced;
            *synced = true;
            do_sync
        });
        if do_cli_sync {
            let state_ent = self.state.clone();
            cx.spawn(async move |cx| {
                let res = crate::core::host::spawn(async move {
                    crate::sys::cli_install::get_cli_install_status()
                })
                .await;
                if let Ok(status) = res {
                    let _ = cx.update(|cx| {
                        state_ent.update(cx, |s, cx| {
                            s.cli_status = Some(status);
                            cx.notify();
                        });
                    });
                }
            })
            .detach();
        }
        if do_login_sync {
            let state_ent = self.state.clone();
            cx.spawn(async move |cx| {
                let status = crate::sys::login_item::status();
                let _ = cx.update(|cx| {
                    state_ent.update(cx, |s, cx| {
                        if s.open_at_login != status.enabled
                            || s.open_at_login_needs_approval != status.needs_approval
                        {
                            s.open_at_login = status.enabled;
                            s.open_at_login_needs_approval = status.needs_approval;
                            cx.notify();
                        }
                    });
                });
            })
            .detach();
        }
        if !st.is_open {
            return div().into_any_element();
        }

        let mut tokens = ThemeTokens::from_cx(cx);
        tokens.flash_title = st.flash_title.clone();
        tokens.flash_gen = st.flash_gen;
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();

        let initial_template = st.output_file_name_template.clone();
        let search_input = window.use_keyed_state(
            ElementId::Name("settings-search-input".into()),
            cx,
            |window, cx| InputState::new(window, cx).placeholder(t_or("settings.search.label", "Search settings")),
        );
        let template_input = window.use_keyed_state(
            ElementId::Name("settings-template-input".into()),
            cx,
            |window, cx| {
                InputState::new(window, cx)
                    .placeholder("Keep original name")
                    .default_value(initial_template)
            },
        );
        let history_search_input = window.use_keyed_state(
            ElementId::Name("settings-history-search".into()),
            cx,
            |window, cx| {
                InputState::new(window, cx)
                    .placeholder(t_or("settings.history.search", "Search by name, folder or preset"))
            },
        );
        let preset_std_input = window.use_keyed_state(
            ElementId::Name("settings-preset-std-name".into()),
            cx,
            |window, cx| InputState::new(window, cx).default_value("Standard"),
        );

        // Persist template edits whenever the input value diverges from stored state
        let cur_tpl = template_input.read(cx).value().to_string();
        if cur_tpl != st.output_file_name_template {
            self.state.update(cx, |s, _cx| {
                s.output_file_name_template = cur_tpl;
                s.persist_settings();
            });
        }

        let search_query = search_input.read(cx).value().to_string();
        let query_trimmed = search_query.trim().to_ascii_lowercase();
        let is_searching = !query_trimmed.is_empty();

        let sidebar_border = if tokens.dark {
            rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
        } else {
            rgb(ZINC_300.0, ZINC_300.1, ZINC_300.2)
        };
        let active_nav_bg = if tokens.dark {
            rgb(ZINC_700.0, ZINC_700.1, ZINC_700.2)
        } else {
            rgb(WHITE1.0, WHITE1.1, WHITE1.2)
        };
        let hover_nav_bg = if tokens.dark {
            rgba(255, 255, 255, 0.05)
        } else {
            rgba(24, 24, 27, 0.04)
        };
        let inactive_nav_fg = if tokens.dark {
            rgb(ZINC_300.0, ZINC_300.1, ZINC_300.2)
        } else {
            rgb(ZINC_700.0, ZINC_700.1, ZINC_700.2)
        };

        // Sidebar navigation
        let mut nav_content = div().w_full().flex().flex_col();

        if is_searching {
            let words: Vec<&str> = query_trimmed.split_whitespace().collect();
            let index = search_index();
            let matches: Vec<&SearchIndexEntry> = index
                .iter()
                .filter(|e| {
                    let hay = format!("{} {}", e.title.to_ascii_lowercase(), e.keywords);
                    words.iter().all(|w| hay.contains(w))
                })
                .collect();

            nav_content = nav_content.mt(px(14.0));
            if matches.is_empty() {
                nav_content = nav_content.child(
                    div()
                        .px(px(12.0))
                        .text_size(px(13.0))
                        .text_color(muted)
                        .child(t_or("settings.search.noResults", "No settings found.")),
                );
            } else {
                for (i, entry) in matches.into_iter().enumerate() {
                    let st_go = self.state.clone();
                    let target_page = entry.page;
                    let entry_title = entry.title;
                    nav_content = nav_content.child(
                        div()
                            .id(ElementId::Name(format!("set-sr-{i}").into()))
                            .w_full()
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .flex()
                            .flex_col()
                            .cursor_default()
                            .hover(move |s| s.bg(hover_nav_bg))
                            .on_click(move |_ev, _w, cx| {
                                st_go.update(cx, |s, cx| {
                                    s.page = target_page;
                                    s.flash_title = Some(entry_title.into());
                                    s.flash_gen += 1;
                                    cx.notify();
                                });
                            })
                            .child(div().text_size(px(13.0)).text_color(fg).child(entry.title))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child(entry.page.label()),
                            ),
                    );
                }
            }
        } else {
            let nav_glide = window.use_keyed_state(
                ElementId::Name("settings-nav-glide".into()),
                cx,
                |_w, _cx| {
                    let mut rects = HashMap::new();
                    for &p in SettingsPageId::SETTINGS_GROUP
                        .iter()
                        .chain(SettingsPageId::APP_GROUP.iter())
                    {
                        rects.insert(p, Rc::new(Cell::new((0.0, 0.0))));
                    }
                    NavGlideState {
                        last_page: st.page,
                        from_y: 0.0,
                        to_y: 0.0,
                        pill_h: 30.0,
                        gen: 0,
                        nav_origin_y: Rc::new(Cell::new(0.0)),
                        item_rects: rects,
                    }
                },
            );

            let (from_y, to_y, pill_h, glide_gen, nav_origin_y_cell, item_rects) =
                nav_glide.update(cx, |g, _cx| {
                    let base_y = g.nav_origin_y.get();
                    if g.last_page != st.page {
                        let (py, ph) = g
                            .item_rects
                            .get(&g.last_page)
                            .map(|c| c.get())
                            .unwrap_or((0.0, 0.0));
                        let (ny, nh) = g
                            .item_rects
                            .get(&st.page)
                            .map(|c| c.get())
                            .unwrap_or((0.0, 0.0));
                        if ph > 1.0 && nh > 1.0 {
                            g.from_y = py - base_y;
                            g.to_y = ny - base_y;
                            g.pill_h = nh;
                            g.gen = g.gen.wrapping_add(1);
                        }
                        g.last_page = st.page;
                    } else if let Some(c) = g.item_rects.get(&st.page) {
                        let (ny, nh) = c.get();
                        if nh > 1.0 {
                            g.to_y = ny - base_y;
                            g.pill_h = nh;
                        }
                    }
                    (
                        g.from_y,
                        g.to_y,
                        g.pill_h,
                        g.gen,
                        g.nav_origin_y.clone(),
                        g.item_rects.clone(),
                    )
                });

            let has_measured = item_rects
                .get(&st.page)
                .map(|c| c.get().1 > 1.0)
                .unwrap_or(false);

            let nav_oy_write = nav_origin_y_cell.clone();
            nav_content = nav_content.relative().child(
                canvas(
                    move |bounds, _w, _cx| {
                        nav_oy_write.set(f32::from(bounds.origin.y));
                    },
                    |_b, (), _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            );

            // Gliding vertical selection pill rendered behind the nav items
            if has_measured {
                let mut pill = div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .h(px(pill_h))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(glass_border(tokens.dark))
                    .bg(active_nav_bg);
                if !tokens.dark {
                    pill = pill.shadow(vec![
                        BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.08))
                            .blur_radius(px(3.0)),
                    ]);
                }

                if glide_gen > 0 {
                    let pill_id = ElementId::Name(format!("set-nav-pill-{glide_gen}").into());
                    nav_content = nav_content.child(pill.with_animation(
                        pill_id,
                        anim(SMOOTH_MS),
                        move |el, delta| {
                            let cur_y = from_y + (to_y - from_y) * delta;
                            el.top(px(cur_y))
                        },
                    ));
                } else {
                    nav_content = nav_content.child(pill.top(px(to_y)));
                }
            }

            let groups: [(&'static str, &[SettingsPageId]); 2] = [
                ("Settings", SettingsPageId::SETTINGS_GROUP),
                ("CompressO", SettingsPageId::APP_GROUP),
            ];
            for (g_idx, (group_title, pages)) in groups.into_iter().enumerate() {
                let mut group_el = div()
                    .w_full()
                    .mt(px(if g_idx == 0 { 12.0 } else { 16.0 }))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(12.0))
                            .mb(px(3.0))
                            .text_size(px(11.5))
                            .text_color(rgb(ZINC_500.0, ZINC_500.1, ZINC_500.2))
                            .child(group_title),
                    );

                for &page in pages {
                    let is_selected = st.page == page;
                    let st_sel = self.state.clone();
                    let icon_col = if is_selected { fg } else { inactive_nav_fg };
                    let rect_cell = item_rects.get(&page).cloned();

                    let mut btn = div()
                        .id(ElementId::Name(format!("set-nav-{}", page.id_key()).into()))
                        .relative()
                        .w_full()
                        .px(px(12.0))
                        .py(px(4.5))
                        .my(px(1.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(rgba(0, 0, 0, 0.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .text_size(px(13.5))
                        .cursor_default()
                        .child(CompressoIcon::new(page.icon()).size(18.0).color(icon_col))
                        .child(div().flex_1().child(page.label()));

                    if let Some(rc) = rect_cell {
                        btn = btn.child(
                            canvas(
                                move |bounds, _w, _cx| {
                                    rc.set((
                                        f32::from(bounds.origin.y),
                                        f32::from(bounds.size.height),
                                    ));
                                },
                                |_b, (), _w, _cx| {},
                            )
                            .absolute()
                            .inset_0(),
                        );
                    }

                    if page == SettingsPageId::About && st.has_new_version {
                        btn = btn.child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(primary));
                    }

                    if is_selected {
                        btn = btn.font_weight(FontWeight::MEDIUM).text_color(fg);
                        if !has_measured {
                            btn = btn
                                .bg(active_nav_bg)
                                .border_color(glass_border(tokens.dark));
                        }
                    } else {
                        btn = btn
                            .text_color(inactive_nav_fg)
                            .hover(move |s| s.bg(hover_nav_bg));
                    }

                    btn = btn.on_click(move |_ev, _w, cx| {
                        st_sel.update(cx, |s, cx| {
                            s.page = page;
                            cx.notify();
                        });
                    });

                    group_el = group_el.child(btn);
                }

                nav_content = nav_content.child(group_el);
            }
        }

        let sidebar = div()
            .w(px(240.0))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(sidebar_border)
            .p(px(12.0))
            .flex()
            .flex_col()
            .child(
                div().mt(px(4.0)).child(
                    TextInput::new("set-search-field", search_input)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Search)
                                .size(18.0)
                                .color(muted),
                        )
                        .clearable(true),
                ),
            )
            .child(
                div()
                    .id("settings-nav-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(nav_content),
            );

        // Right page content
        let page_content = self.render_page(
            st.page,
            &st,
            &tokens,
            template_input,
            history_search_input,
            preset_std_input,
            window,
            cx,
        );

        let vp = window.viewport_size();
        let modal_w = (f32::from(vp.width) * 0.90).min(1000.0).max(640.0);
        let modal_h = (f32::from(vp.height) * 0.85).min(720.0).max(480.0);

        let st_close = self.state.clone();
        let body = div()
            .w_full()
            .h(px(modal_h))
            .flex()
            .flex_row()
            .overflow_hidden()
            .child(sidebar)
            .child(
                div()
                    .id("settings-page-scroll")
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .px(px(40.0))
                    .py(px(36.0))
                    .child(div().w_full().min_w(px(0.0)).child(page_content)),
            );

        Modal::new("compresso-settings-modal", true)
            .max_width(modal_w)
            .motion(ModalMotion::BottomToTop)
            .on_close(move |_w, cx| {
                st_close.update(cx, |s, cx| {
                    s.is_open = false;
                    cx.notify();
                });
            })
            .child(body)
            .into_any_element()
    }
}

impl SettingsDialog {
    fn render_page(
        &self,
        page: SettingsPageId,
        st: &SettingsState,
        tokens: &ThemeTokens,
        template_input: Entity<InputState>,
        history_search_input: Entity<InputState>,
        preset_std_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> AnyElement {
        match page {
            SettingsPageId::General => self.render_general(st, tokens),
            SettingsPageId::Output => self.render_output(st, tokens, template_input),
            SettingsPageId::Presets => {
                self.render_presets(st, tokens, preset_std_input, window, cx)
            }
            SettingsPageId::DropZone => self.render_drop_zone(st, tokens),
            SettingsPageId::WatchedFolders => self.render_watched_folders(st, tokens),
            SettingsPageId::CommandLine => self.render_command_line(st, tokens),
            SettingsPageId::History => self.render_history(st, tokens, history_search_input, cx),
            SettingsPageId::About => self.render_about(tokens),
            SettingsPageId::Credits => self.render_credits(tokens),
        }
    }

    fn render_general(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let s_lang = self.state.clone();
        let s_theme = self.state.clone();
        let cb_theme = self.on_theme_change.clone();
        let s_acc = self.state.clone();
        let cb_acc = self.on_accent_change.clone();
        let s_tint = self.state.clone();
        let s_op = self.state.clone();
        let s_tray = self.state.clone();
        let s_login = self.state.clone();
        let s_login_tray = self.state.clone();
        let s_hw = self.state.clone();
        let s_retry = self.state.clone();
        let s_cpu = self.state.clone();
        let s_sleep = self.state.clone();
        let s_screen = self.state.clone();
        let s_wave = self.state.clone();
        let s_sound = self.state.clone();

        let max_cores = cpu_thread_count() as f64;
        let lang_options: Vec<SelectOption> = i18n::language_names()
            .into_iter()
            .map(|(code, name)| SelectOption::new(code, name))
            .collect();

        let appearance_rows = vec![
            settings_row(
                t_or("settings.general.appearance.language.title", "Language"),
                t_or("settings.general.appearance.language.description", "The language of the app."),
                false,
                tokens,
                div().w(px(200.0)).child(
                    Select::new("set-gen-lang", lang_options)
                        .selected_value(st.language.clone())
                        .on_change(move |v, _w, cx| {
                            i18n::set_language(&v);
                            s_lang.update(cx, |s, cx| {
                                s.language = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        }),
                ),
            ),
            settings_row(
                t_or("settings.general.appearance.theme.title", "Theme"),
                t_or(
                    "settings.general.appearance.theme.description",
                    "Follow the system, or always use light or dark.",
                ),
                false,
                tokens,
                ThemeSwitcher::new("set-gen-theme", st.theme_pref).on_change(move |pref, w, cx| {
                    let next_dark = match pref {
                        ThemePreference::Light => false,
                        ThemePreference::Dark => true,
                        ThemePreference::System => matches!(
                            w.appearance(),
                            WindowAppearance::Dark | WindowAppearance::VibrantDark
                        ),
                    };
                    s_theme.update(cx, |s, cx| {
                        s.theme_pref = pref;
                        s.persist_settings();
                        cx.notify();
                    });
                    crate::theme::apply_mode(
                        cx,
                        if next_dark {
                            ThemeMode::Dark
                        } else {
                            ThemeMode::Light
                        },
                    );
                    if let Some(ref cb) = cb_theme {
                        cb(next_dark, w, cx);
                    }
                }),
            ),
            settings_row(
                t_or("settings.general.appearance.accentColor.title", "Accent color"),
                t_or(
                    "settings.general.appearance.accentColor.description",
                    "Color used for buttons, highlights and progress.",
                ),
                false,
                tokens,
                ColorPicker::new("set-gen-accent", st.accent_rgb).on_change(move |rgb_v, w, cx| {
                    s_acc.update(cx, |s, cx| {
                        s.accent_rgb = rgb_v;
                        s.persist_settings();
                        cx.notify();
                    });
                    UiAccent::set(cx, rgb_v);
                    if let Some(ref cb) = cb_acc {
                        cb(rgb_v, w, cx);
                    }
                }),
            ),
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(settings_row(
                    t_or("settings.general.appearance.tintedWindow.title", "Tinted window"),
                    t_or(
                        "settings.general.appearance.tintedWindow.description",
                        "Let the desktop show softly through the window background.",
                    ),
                    false,
                    tokens,
                    Switch::new("set-gen-tint")
                        .checked(st.tinted_window)
                        .on_change(move |v, w, cx| {
                            w.set_background_appearance(if v {
                                WindowBackgroundAppearance::Blurred
                            } else {
                                WindowBackgroundAppearance::Opaque
                            });
                            let is_dark = ThemeTokens::from_cx(cx).dark;
                            crate::theme::set_window_tint(cx, is_dark, v);
                            s_tint.update(cx, |s, cx| {
                                s.tinted_window = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        }),
                ))
                .child(CollapsibleRow::new(
                    "col-tint-opacity",
                    st.tinted_window,
                    settings_row(
                        t_or("settings.general.appearance.tintOpacity.title", "Tint opacity"),
                        t_or(
                            "settings.general.appearance.tintOpacity.description",
                            "How much of the desktop shows through. Lower values show more of it.",
                        ),
                        true,
                        tokens,
                        div().w(px(220.0)).child(
                            Slider::new("set-gen-tint-op")
                                .min(30.0)
                                .max(100.0)
                                .step(5.0)
                                .value(st.tint_opacity)
                                .on_change(move |v, _w, cx| {
                                    s_op.update(cx, |s, cx| {
                                        s.tint_opacity = v;
                                        s.persist_settings();
                                        cx.notify();
                                    });
                                }),
                        ),
                    ),
                ))
                .into_any_element(),
        ];

        let startup_rows = vec![div()
            .w_full()
            .flex()
            .flex_col()
            .child(settings_row(
                t_or("settings.general.startup.openAtLogin.title", "Open at login"),
                t_or(
                    "settings.general.startup.openAtLogin.description",
                    "Open CompressO automatically when you log in to your computer.",
                ),
                false,
                tokens,
                Switch::new("set-gen-login")
                    .checked(st.open_at_login)
                    .on_change(move |v, _w, cx| {
                        s_login.update(cx, |s, cx| {
                            if let Err(err) = crate::sys::login_item::set_enabled(v) {
                                crate::ui::toast::error(cx, err);
                            }
                            // Read back the OS truth (e.g. still needs
                            // approval in System Settings).
                            let status = crate::sys::login_item::status();
                            s.open_at_login = status.enabled;
                            s.open_at_login_needs_approval = status.needs_approval;
                            s.persist_settings();
                            cx.notify();
                        });
                    }),
            ))
            .child(CollapsibleRow::new(
                "col-login-approval",
                st.open_at_login_needs_approval,
                settings_row(
                    t_or(
                        "settings.general.startup.needsApproval.title",
                        "Turned off in System Settings",
                    ),
                    t_or(
                        "settings.general.startup.needsApproval.description",
                        "CompressO is not allowed to open at login. Allow it in System Settings, under General and Login Items.",
                    ),
                    true,
                    tokens,
                    Button::new("set-login-items-btn")
                        .size(ButtonSize::Sm)
                        .label(t_or(
                            "settings.general.startup.needsApproval.button",
                            "Open Login Items",
                        ))
                        .on_click(|_ev, _w, cx| {
                            let _ = open_url(
                                "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
                            );
                        }),
                ),
            ))
            .child(CollapsibleRow::new(
                "col-login-tray",
                st.open_at_login,
                settings_row(
                    "Open in the menu bar only",
                    "Do not show the main window when opened at login. Media can still be compressed from the menu bar.",
                    true,
                    tokens,
                    Switch::new("set-gen-login-tray")
                        .checked(st.open_in_menu_bar_only)
                        .on_change(move |v, _w, cx| {
                            s_login_tray.update(cx, |s, cx| {
                                s.open_in_menu_bar_only = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        }),
                ),
            ))
            .into_any_element()];

        let perf_rows = vec![
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(settings_row(
                    t_or("settings.general.performance.hardwareAcceleration.title", "Use hardware acceleration"),
                    t_or(
                        "settings.general.performance.hardwareAcceleration.description",
                        "Compress videos faster with hardware acceleration (Files can be slightly larger)",
                    ),
                    false,
                    tokens,
                    Switch::new("set-gen-hw")
                        .checked(st.hardware_acceleration)
                        .on_change(move |v, _w, cx| {
                            s_hw.update(cx, |s, cx| {
                                s.hardware_acceleration = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        }),
                ))
                .child(CollapsibleRow::new(
                    "col-retry-cpu",
                    st.hardware_acceleration,
                    settings_row(
                        t_or(
                            "settings.general.performance.retryTargetSizeOnCpu.title",
                            "Reach target sizes without acceleration",
                        ),
                        t_or(
                            "settings.general.performance.retryTargetSizeOnCpu.description",
                            "Applies only to Target Size. When a video misses its target size, it is compressed again without hardware acceleration, which is slower but closer to the size.",
                        ),
                        true,
                        tokens,
                        Switch::new("set-gen-retry-cpu")
                            .checked(st.retry_target_size_on_cpu)
                            .on_change(move |v, _w, cx| {
                                s_retry.update(cx, |s, cx| {
                                    s.retry_target_size_on_cpu = v;
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                ))
                .into_any_element(),
            settings_row(
                t_or("settings.general.performance.cpuThreadLimit.title", "Maximum CPU cores"),
                t_or(
                    "settings.general.performance.cpuThreadLimit.description",
                    "Limits how many CPU cores FFmpeg uses when encoding on the CPU. All cores are used by default.",
                ),
                false,
                tokens,
                div().w(px(220.0)).child(
                    Slider::new("set-gen-cpu")
                        .min(1.0)
                        .max(max_cores)
                        .step(1.0)
                        .value(st.cpu_thread_limit.clamp(1.0, max_cores))
                        .on_change(move |v, _w, cx| {
                            s_cpu.update(cx, |s, cx| {
                                s.cpu_thread_limit = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        }),
                ),
            ),
        ];

        let sleep_rows = vec![div()
            .w_full()
            .flex()
            .flex_col()
            .child(settings_row(
                t_or("settings.general.sleep.preventSleep.title", "Prevent sleep while compressing"),
                t_or(
                    "settings.general.sleep.preventSleep.description",
                    "Keep the computer awake until the compression is done. The screen can still turn off. Closing the lid still puts it to sleep.",
                ),
                false,
                tokens,
                Switch::new("set-gen-sleep")
                    .checked(st.prevent_sleep)
                    .on_change(move |v, _w, cx| {
                        s_sleep.update(cx, |s, cx| {
                            s.prevent_sleep = v;
                            s.persist_settings();
                            cx.notify();
                        });
                    }),
            ))
            .child(CollapsibleRow::new(
                "col-keep-screen",
                st.prevent_sleep,
                settings_row(
                    t_or("settings.general.sleep.keepScreenOn.title", "Keep the screen on"),
                    t_or(
                        "settings.general.sleep.keepScreenOn.description",
                        "Also keep the screen from turning off while compressing.",
                    ),
                    true,
                    tokens,
                    Switch::new("set-gen-screen")
                        .checked(st.keep_screen_on)
                        .on_change(move |v, _w, cx| {
                            s_screen.update(cx, |s, cx| {
                                s.keep_screen_on = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        }),
                ),
            ))
            .into_any_element()];

        div()
            .flex()
            .flex_col()
            .child(settings_section(
                t_or("settings.general.appearance.title", "Appearance"),
                None,
                tokens,
                appearance_rows,
            ))
            .child(settings_section(
                "Menu bar",
                None,
                tokens,
                vec![settings_row(
                    "Show menu bar icon",
                    "Show the CompressO icon, the compression progress and the drop zone in the menu bar.",
                    false,
                    tokens,
                    Switch::new("set-gen-tray")
                        .checked(st.show_menu_bar_icon)
                        .on_change(move |v, _w, cx| {
                            s_tray.update(cx, |s, cx| {
                                s.show_menu_bar_icon = v;
                                s.persist_settings();
                                crate::app::tray_window::sync_menu_bar_icon(v);
                                cx.notify();
                            });
                        }),
                )],
            ))
            .child(settings_section(
                t_or("settings.general.startup.title", "Startup"),
                None,
                tokens,
                startup_rows,
            ))
            .child(settings_section(
                t_or("settings.general.performance.title", "Performance"),
                None,
                tokens,
                perf_rows,
            ))
            .child(settings_section(
                t_or("settings.general.sleep.title", "Sleep"),
                None,
                tokens,
                sleep_rows,
            ))
            .child(settings_section(
                t_or("settings.general.sound.title", "Audio & Sound"),
                None,
                tokens,
                vec![
                    settings_row(
                        t_or("settings.general.sound.audioWaveforms.title", "Audio waveforms"),
                        t_or(
                            "settings.general.sound.audioWaveforms.description",
                            "Show animated audio previews and waveforms on audio and video timelines.",
                        ),
                        false,
                        tokens,
                        Switch::new("set-gen-wave")
                            .checked(st.audio_waveforms)
                            .on_change(move |v, _w, cx| {
                                s_wave.update(cx, |s, cx| {
                                    s.audio_waveforms = v;
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        t_or("settings.general.sound.completionSound.title", "Completion sound"),
                        t_or(
                            "settings.general.sound.completionSound.description",
                            "Play a sound when a compression completes.",
                        ),
                        false,
                        tokens,
                        Switch::new("set-gen-sound")
                            .checked(st.completion_sound)
                            .on_change(move |v, _w, cx| {
                                s_sound.update(cx, |s, cx| {
                                    s.completion_sound = v;
                                    s.persist_settings();
                                    cx.notify();
                                });
                                if v {
                                    crate::sys::sound::play_completion_sound();
                                }
                            }),
                    ),
                ],
            ))
            .child(settings_section(
                t_or("settings.general.troubleshooting.title", "Troubleshooting"),
                None,
                tokens,
                vec![settings_row(
                    t_or("settings.general.troubleshooting.logFiles.title", "Log files"),
                    t_or(
                        "settings.general.troubleshooting.logFiles.description",
                        "A record of what the app did, which helps find the cause of a problem. Include them when reporting one. They contain the names of the files you compressed.",
                    ),
                    false,
                    tokens,
                    Button::new("set-gen-logs")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Flat)
                        .label(t_or("settings.general.troubleshooting.logFiles.button", "Show log files"))
                        .on_click(|_ev, _w, cx| {
                            if let Err(err) = open_logs_folder() {
                                super::toast::error(cx, err);
                            }
                        }),
                )],
            ))
            .into_any_element()
    }

    fn render_output(
        &self,
        st: &SettingsState,
        tokens: &ThemeTokens,
        template_input: Entity<InputState>,
    ) -> AnyElement {
        let s_loc = self.state.clone();
        let s_pf = self.state.clone();
        let s_sl = self.state.clone();
        let s_ro = self.state.clone();
        let s_cp = self.state.clone();
        let s_cpb = self.state.clone();
        let s_clr = self.state.clone();

        let s_folder = self.state.clone();
        let is_fixed = st.save_location.as_ref() == "fixedFolder";
        let folder_label = st
            .save_folder
            .clone()
            .unwrap_or_else(|| "No folder selected".to_string());

        let clip_rows = vec![div()
            .w_full()
            .flex()
            .flex_col()
            .child(settings_row(
                t_or("settings.output.clipboard.copyOutput.title", "Copy output to clipboard"),
                t_or(
                    "settings.output.clipboard.copyOutput.description",
                    "Copy the compressed media to the clipboard after each compression, so it can be pasted right away.",
                ),
                false,
                tokens,
                Switch::new("set-out-cp")
                    .checked(st.copy_to_clipboard)
                    .on_change(move |v, _w, cx| {
                        s_cp.update(cx, |s, cx| {
                            s.copy_to_clipboard = v;
                            s.persist_settings();
                            cx.notify();
                        });
                    }),
            ))
            .child(CollapsibleRow::new(
                "col-copy-batch",
                st.copy_to_clipboard,
                settings_row(
                    t_or("settings.output.clipboard.includeBatch.title", "Include batch outputs"),
                    t_or(
                        "settings.output.clipboard.includeBatch.description",
                        "Also copy the files when several are compressed at once.",
                    ),
                    true,
                    tokens,
                    Switch::new("set-out-cpb")
                        .checked(st.copy_batch_to_clipboard)
                        .on_change(move |v, _w, cx| {
                            s_cpb.update(cx, |s, cx| {
                                s.copy_batch_to_clipboard = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        }),
                ),
            ))
            .into_any_element()];

        let example_name = {
            let tpl = st.output_file_name_template.trim();
            if tpl.is_empty() {
                "Example: video.mp4".to_string()
            } else {
                let rendered = tpl
                    .replace("{name}", "video")
                    .replace("{date}", "2026-12-11")
                    .replace("{time}", "10-45")
                    .replace("{preset}", "Standard");
                format!("Example: {rendered}.mp4")
            }
        };

        div()
            .flex()
            .flex_col()
            .child(settings_section(
                t_or("settings.output.saving.title", "Saving"),
                Some("These apply to the Standard preset only."),
                tokens,
                vec![
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .child(settings_row(
                            t_or("settings.output.saving.location.title", "Save location"),
                            "Save automatically next to the original file, in the same folder.",
                            false,
                            tokens,
                            div().w(px(220.0)).child(
                                Select::new(
                                    "set-out-loc",
                                    vec![
                                        SelectOption::new("sameFolder", "Same folder as original"),
                                        SelectOption::new("ask", "Ask every time"),
                                        SelectOption::new("fixedFolder", "Fixed folder"),
                                    ],
                                )
                                .selected_value(st.save_location.clone())
                                .on_change(move |v, _w, cx| {
                                    s_loc.update(cx, |s, cx| {
                                        s.save_location = v;
                                        s.persist_settings();
                                        cx.notify();
                                    });
                                }),
                            ),
                        ))
                        .child(CollapsibleRow::new(
                            "col-fixed-folder",
                            is_fixed,
                            settings_row(
                                t_or("settings.output.saving.folder.title", "Folder"),
                                folder_label,
                                true,
                                tokens,
                                Button::new("set-out-choose-folder")
                                    .variant(ButtonVariant::Flat)
                                    .label(t_or("common.chooseFolder", "Choose folder"))
                                    .on_click(move |_ev, _w, cx| {
                                        let rx = cx.prompt_for_paths(PathPromptOptions {
                                            files: false,
                                            directories: true,
                                            multiple: false,
                                            prompt: Some(t_or("common.chooseFolder", "Choose folder").into()),
                                        });
                                        let state_ent = s_folder.clone();
                                        cx.spawn(async move |cx| {
                                            if let Ok(Ok(Some(paths))) = rx.await {
                                                if let Some(dir) = paths.into_iter().next() {
                                                    let dir_str = dir.to_string_lossy().to_string();
                                                    let _ = cx.update(|cx| {
                                                        state_ent.update(cx, |s, cx| {
                                                            s.save_folder = Some(dir_str);
                                                            s.persist_settings();
                                                            cx.notify();
                                                        });
                                                        super::toast::success(cx, "Output folder updated");
                                                    });
                                                }
                                            }
                                        })
                                        .detach();
                                    }),
                            ),
                        ))
                        .into_any_element(),
                    settings_row(
                        t_or("settings.output.saving.prefix.title", "File naming"),
                        t_or(
                            "settings.output.saving.prefix.description",
                            "Template for saved file names using tokens like {name}, {date}, {time}, or {preset}. Leave empty to keep the original names.",
                        ),
                        false,
                        tokens,
                        div()
                            .w(px(240.0))
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(TextInput::new("set-out-tpl", template_input))
                            .child({
                                let chip_bg = if tokens.dark {
                                    rgba(255, 255, 255, 0.07)
                                } else {
                                    rgba(0, 0, 0, 0.06)
                                };
                                let chip_fg = tokens.foreground();
                                let chip = |text: &'static str| {
                                    div()
                                        .flex_none()
                                        .px(px(5.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .bg(chip_bg)
                                        .font_family("Menlo")
                                        .text_size(px(10.0))
                                        .text_color(chip_fg)
                                        .child(text)
                                };
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(4.0))
                                    .child(chip("{name}"))
                                    .child(chip("{date}"))
                                    .child(chip("{time}"))
                                    .child(chip("{preset}"))
                            })
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(tokens.muted_foreground())
                                    .child(example_name),
                            ),
                    ),
                ],
            ))
            .child(settings_section(
                t_or("settings.output.savedFiles.title", "Saved files"),
                None,
                tokens,
                vec![
                    settings_row(
                        t_or("settings.output.saving.preserveFolders.title", "Preserve folder structure"),
                        t_or(
                            "settings.output.saving.preserveFolders.description",
                            "Keep the original folder structure when saving.",
                        ),
                        false,
                        tokens,
                        Switch::new("set-out-pf")
                            .checked(st.preserve_folders)
                            .on_change(move |v, _w, cx| {
                                s_pf.update(cx, |s, cx| {
                                    s.preserve_folders = v;
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        t_or("settings.output.saving.skipLarger.title", "Skip larger outputs"),
                        t_or(
                            "settings.output.saving.skipLarger.description",
                            "Do not save the compressed media when it is larger than the original.",
                        ),
                        false,
                        tokens,
                        Switch::new("set-out-sl")
                            .checked(st.skip_larger)
                            .on_change(move |v, _w, cx| {
                                s_sl.update(cx, |s, cx| {
                                    s.skip_larger = v;
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        t_or("settings.output.saving.replaceOriginal.title", "Replace original files"),
                        t_or(
                            "settings.output.saving.replaceOriginal.description",
                            "When a compressed file is saved with the same name in the same folder as its original, the original is moved to the Trash and only the compressed file is kept.",
                        ),
                        false,
                        tokens,
                        Switch::new("set-out-ro")
                            .checked(st.replace_original)
                            .on_change(move |v, _w, cx| {
                                s_ro.update(cx, |s, cx| {
                                    s.replace_original = v;
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                ],
            ))
            .child(settings_section(
                t_or("settings.output.clipboard.title", "Clipboard"),
                None,
                tokens,
                clip_rows,
            ))
            .child(settings_section(
                t_or("settings.output.storage.title", "Storage"),
                None,
                tokens,
                vec![settings_row(
                    t_or("settings.output.storage.clearCache.title", "Clear cache"),
                    t_or(
                        "settings.output.storage.clearCache.description",
                        "Free up space by deleting temporary files. Your saved files are not affected.",
                    ),
                    false,
                    tokens,
                    Button::new("set-out-clear")
                        .size(ButtonSize::Sm)
                        .variant(if st.confirm_clear_cache {
                            ButtonVariant::Solid
                        } else {
                            ButtonVariant::Flat
                        })
                        .color(ButtonColor::Danger)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Trash)
                                .size(15.0)
                                .color(if st.confirm_clear_cache {
                                    rgb(WHITE1.0, WHITE1.1, WHITE1.2)
                                } else {
                                    tokens.danger_flat_text()
                                }),
                        )
                        .end_content(AnimatedLabel::new(
                            "set-out-clear-lbl",
                            if st.confirm_clear_cache {
                                "Clear now"
                            } else {
                                "Clear cache"
                            },
                        ))
                        .on_click(move |_ev, _w, cx| {
                            let was_confirming = s_clr.read(cx).confirm_clear_cache;
                            s_clr.update(cx, |s, cx| {
                                s.confirm_clear_cache = !s.confirm_clear_cache;
                                cx.notify();
                            });
                            if was_confirming {
                                let host_app = crate::core::host::AppHandle::new();
                                if let Some(reason) =
                                    crate::sys::fs_ops::cache_clear_block_reason(&host_app)
                                {
                                    super::toast::error(cx, reason);
                                } else {
                                    match clear_cache_dir() {
                                        Ok((files, bytes)) if files > 0 => {
                                            super::toast::success(
                                                cx,
                                                format!("Cache cleared ({} freed)", format_bytes(bytes)),
                                            );
                                        }
                                        Ok(_) => {
                                            super::toast::success(cx, "Cache is already empty");
                                        }
                                        Err(err) => {
                                            super::toast::error(cx, err);
                                        }
                                    }
                                }
                            }
                        }),
                )],
            ))
            .into_any_element()
    }

    fn render_presets(
        &self,
        st: &SettingsState,
        tokens: &ThemeTokens,
        preset_std_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let danger = tokens.danger();
        let s_tab = self.state.clone();
        let s_go_out = self.state.clone();
        let s_dup_std = self.state.clone();
        let s_def_std = self.state.clone();
        let media_type = st.presets_tab.to_string();
        let default_id = st.presets_store.default_preset_ids.get(&media_type).to_string();
        let std_is_default = default_id == STANDARD_PRESET_ID;

        let header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .mb(px(16.0))
            .child(
                Tabs::new(
                    "set-preset-tabs",
                    vec![
                        TabItem::new("video", "Video"),
                        TabItem::new("image", "Image"),
                        TabItem::new("audio", "Audio"),
                    ],
                )
                .selected_key(st.presets_tab.clone())
                .on_change(move |key, _w, cx| {
                    s_tab.update(cx, |s, cx| {
                        s.presets_tab = key;
                        cx.notify();
                    });
                }),
            )
            .child({
                let s_new = self.state.clone();
                let mt_new = media_type.clone();
                Button::new("set-new-contract")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .start_content(CompressoIcon::new(CompressoIconName::Plus).size(15.0).color(fg))
                    .label(t_or("presets.newFromContract", "New from contract"))
                    .on_click(move |_ev, _w, cx| {
                        s_new.update(cx, |s, cx| {
                            s.presets_store.duplicate(STANDARD_PRESET_ID, &mt_new);
                            s.persist_presets();
                            cx.notify();
                        });
                        super::toast::success(cx, "Preset created");
                    })
            });

        let mt_std_def = media_type.clone();
        let mt_std_dup = media_type.clone();
        let std_actions = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .child(
                Button::new("set-preset-star-std")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .disabled(std_is_default)
                    .start_content(
                        CompressoIcon::new(CompressoIconName::Star)
                            .size(16.0)
                            .color(if std_is_default { primary } else { muted }),
                    )
                    .on_click(move |_ev, _w, cx| {
                        s_def_std.update(cx, |s, cx| {
                            s.presets_store.set_default(&mt_std_def, STANDARD_PRESET_ID);
                            s.persist_presets();
                            cx.notify();
                        });
                        super::toast::success(cx, "Default preset set to Standard");
                    }),
            )
            .child(
                Button::new("set-preset-dup-std")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .start_content(CompressoIcon::new(CompressoIconName::Copy).size(15.0).color(muted))
                    .on_click(move |_ev, _w, cx| {
                        s_dup_std.update(cx, |s, cx| {
                            s.presets_store.duplicate(STANDARD_PRESET_ID, &mt_std_dup);
                            s.persist_presets();
                            cx.notify();
                        });
                        super::toast::success(cx, "Preset duplicated");
                    }),
            );

        let std_row = div()
            .w_full()
            .py(px(10.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .w(px(260.0))
                            .child(TextInput::new("set-preset-name-std", preset_std_input).disabled(true)),
                    )
                    .child(std_actions),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child("Same format as input · Quality 50% · Metadata removed"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child("Its save location and file naming are set in")
                    .child(
                        SettingLink::new("set-preset-go-out", "Output.").on_click(move |_w, cx| {
                            s_go_out.update(cx, |s, cx| {
                                s.page = SettingsPageId::Output;
                                s.flash_title = Some(
                                    t_or("settings.output.saving.location.title", "Save location")
                                        .into(),
                                );
                                s.flash_gen += 1;
                                cx.notify();
                            });
                        }),
                    ),
            );

        let matching: Vec<_> = st
            .presets_store
            .presets
            .iter()
            .filter(|p| p.media_type == media_type)
            .cloned()
            .collect();
        let total = matching.len();

        let mut list = div()
            .w_full()
            .flex()
            .flex_col()
            .child(header)
            .child(std_row);

        for (idx, preset) in matching.into_iter().enumerate() {
            let pid = preset.id.clone();
            let is_default = default_id == pid;
            let is_first = idx == 0;
            let is_last = idx + 1 == total;
            let initial_name = preset.name.clone();
            let input_key = ElementId::Name(format!("settings-preset-name-{pid}").into());
            let name_input = window.use_keyed_state(input_key, cx, |window, cx| {
                InputState::new(window, cx)
                    .placeholder("Preset name")
                    .default_value(initial_name)
            });

            // Persist inline preset renames when edited
            let cur_name = name_input.read(cx).value().to_string();
            if cur_name.trim() != preset.name && !cur_name.trim().is_empty() {
                let rename_id = pid.clone();
                self.state.update(cx, |s, _cx| {
                    if s.presets_store.rename(&rename_id, &cur_name) {
                        s.persist_presets();
                    }
                });
            }

            let s_star = self.state.clone();
            let s_up = self.state.clone();
            let s_down = self.state.clone();
            let s_dup = self.state.clone();
            let s_del = self.state.clone();
            let s_loc = self.state.clone();
            let pid_star = pid.clone();
            let pid_up = pid.clone();
            let pid_down = pid.clone();
            let pid_dup = pid.clone();
            let pid_del = pid.clone();
            let pid_loc = pid.clone();
            let mt_star = media_type.clone();
            let mt_dup = media_type.clone();

            let actions = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(
                    Button::new(ElementId::Name(format!("set-preset-star-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Star)
                                .size(16.0)
                                .color(if is_default { primary } else { muted }),
                        )
                        .on_click(move |_ev, _w, cx| {
                            let next = if is_default {
                                STANDARD_PRESET_ID.to_string()
                            } else {
                                pid_star.clone()
                            };
                            s_star.update(cx, |s, cx| {
                                s.presets_store.set_default(&mt_star, &next);
                                s.persist_presets();
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new(ElementId::Name(format!("set-preset-up-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .disabled(is_first)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Chevron)
                                .size(15.0)
                                .color(muted)
                                .rotate_rad(std::f32::consts::PI),
                        )
                        .on_click(move |_ev, _w, cx| {
                            s_up.update(cx, |s, cx| {
                                if s.presets_store.move_in_media_type(&pid_up, -1) {
                                    s.persist_presets();
                                    cx.notify();
                                }
                            });
                        }),
                )
                .child(
                    Button::new(ElementId::Name(format!("set-preset-down-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .disabled(is_last)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Chevron)
                                .size(15.0)
                                .color(muted),
                        )
                        .on_click(move |_ev, _w, cx| {
                            s_down.update(cx, |s, cx| {
                                if s.presets_store.move_in_media_type(&pid_down, 1) {
                                    s.persist_presets();
                                    cx.notify();
                                }
                            });
                        }),
                )
                .child(
                    Button::new(ElementId::Name(format!("set-preset-dup-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .start_content(CompressoIcon::new(CompressoIconName::Copy).size(15.0).color(muted))
                        .on_click(move |_ev, _w, cx| {
                            s_dup.update(cx, |s, cx| {
                                s.presets_store.duplicate(&pid_dup, &mt_dup);
                                s.persist_presets();
                                cx.notify();
                            });
                            super::toast::success(cx, "Preset duplicated");
                        }),
                )
                .child(
                    Button::new(ElementId::Name(format!("set-preset-del-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .start_content(CompressoIcon::new(CompressoIconName::Trash).size(15.0).color(danger))
                        .on_click(move |_ev, _w, cx| {
                            s_del.update(cx, |s, cx| {
                                if s.presets_store.delete(&pid_del) {
                                    s.persist_presets();
                                    cx.notify();
                                }
                            });
                            super::toast::success(cx, "Preset deleted");
                        }),
                );

            let row = div()
                .w_full()
                .py(px(10.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(div().w(px(260.0)).child(TextInput::new(
                            ElementId::Name(format!("set-preset-input-{pid}").into()),
                            name_input,
                        )))
                        .child(actions),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child(preset.summary()),
                )
                .child(
                    div().w(px(240.0)).child(
                        Select::new(
                            ElementId::Name(format!("set-preset-loc-{pid}").into()),
                            vec![
                                SelectOption::new("standard", "Same as the Standard preset"),
                                SelectOption::new("sameFolder", "Same folder as original"),
                                SelectOption::new("ask", "Ask every time"),
                            ],
                        )
                        .label(t_or("presets.output.location", "Save location"))
                        .selected_value(preset.save_location())
                        .on_change(move |v, _w, cx| {
                            s_loc.update(cx, |s, cx| {
                                if s.presets_store.set_save_location(&pid_loc, &v) {
                                    s.persist_presets();
                                    cx.notify();
                                }
                            });
                        }),
                    ),
                );

            list = list.child(Divider::horizontal()).child(row);
        }

        list.into_any_element()
    }

    fn render_drop_zone(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let s_auto = self.state.clone();
        let s_clip = self.state.clone();
        let s_vid = self.state.clone();
        let s_img = self.state.clone();
        let s_aud = self.state.clone();
        let s_doc = self.state.clone();

        let preset_opts_for = |media_type: &str| {
            let mut opts = vec![
                SelectOption::new("default", t_or("codecs.default", "Default")),
                SelectOption::new("standard", t_or("presets.standard", "Standard")),
            ];
            for p in &st.presets_store.presets {
                if p.media_type == media_type {
                    opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
                }
            }
            opts
        };

        let can_auto = crate::app::tray_window::can_auto_compress_from_core();

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(settings_section(
                t_or("settings.dropZone.compression.title", "Compression"),
                None,
                tokens,
                vec![
                    settings_row(
                        t_or("settings.dropZone.compression.autoCompress.title", "Compress automatically"),
                        t_or(
                            "settings.dropZone.compression.autoCompress.description",
                            "Compress media as soon as it is added to the drop zone, one at a time, and save it to the save location of its preset.",
                        ),
                        false,
                        tokens,
                        Switch::new("set-dz-auto")
                            .checked(st.drop_auto_compress && can_auto)
                            .disabled(!can_auto)
                            .on_change(move |v, _w, cx| {
                                s_auto.update(cx, |s, cx| {
                                    s.drop_auto_compress = v;
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        t_or("settings.dropZone.preset.title_video", "Video preset"),
                        "Preset applied to videos dropped into the menu bar drop zone.",
                        false,
                        tokens,
                        Select::new("set-dz-vid-preset", preset_opts_for("video"))
                            .selected_value(st.drop_video_preset_id.clone())
                            .on_change(move |v, _w, cx| {
                                s_vid.update(cx, |s, cx| {
                                    s.drop_video_preset_id = v.to_string();
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        t_or("settings.dropZone.preset.title_image", "Image preset"),
                        "Preset applied to images dropped into the menu bar drop zone.",
                        false,
                        tokens,
                        Select::new("set-dz-img-preset", preset_opts_for("image"))
                            .selected_value(st.drop_image_preset_id.clone())
                            .on_change(move |v, _w, cx| {
                                s_img.update(cx, |s, cx| {
                                    s.drop_image_preset_id = v.to_string();
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        t_or("settings.dropZone.preset.title_audio", "Audio preset"),
                        "Preset applied to audio files dropped into the menu bar drop zone.",
                        false,
                        tokens,
                        Select::new("set-dz-aud-preset", preset_opts_for("audio"))
                            .selected_value(st.drop_audio_preset_id.clone())
                            .on_change(move |v, _w, cx| {
                                s_aud.update(cx, |s, cx| {
                                    s.drop_audio_preset_id = v.to_string();
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        t_or("settings.dropZone.preset.title_document", "Document preset"),
                        "Preset applied to documents dropped into the menu bar drop zone.",
                        false,
                        tokens,
                        Select::new("set-dz-doc-preset", preset_opts_for("document"))
                            .selected_value(st.drop_document_preset_id.clone())
                            .on_change(move |v, _w, cx| {
                                s_doc.update(cx, |s, cx| {
                                    s.drop_document_preset_id = v.to_string();
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ),
                ],
            ))
            .child(settings_section(
                t_or("settings.dropZone.clipboard.title", "Clipboard"),
                None,
                tokens,
                vec![settings_row(
                    t_or("settings.dropZone.clipboard.watch.title", "Watch clipboard"),
                    "Add media you copy, such as files or images from a browser, to the drop zone in the menu bar.",
                    false,
                    tokens,
                    Switch::new("set-dz-clip")
                        .checked(st.drop_watch_clipboard)
                        .on_change(move |v, _w, cx| {
                            s_clip.update(cx, |s, cx| {
                                s.drop_watch_clipboard = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        }),
                )],
            ))
            .into_any_element()
    }

    fn render_watched_folders(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let s_add = self.state.clone();

        let preset_opts_for = |media_type: &str| {
            let mut opts = vec![
                SelectOption::new("default", "Default"),
                SelectOption::new("standard", "Standard"),
            ];
            for p in &st.presets_store.presets {
                if p.media_type == media_type {
                    opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
                }
            }
            opts
        };

        let mut rows: Vec<AnyElement> = vec![settings_row(
            t_or("settings.dropZone.watchedFolders.add.title", "Watch a folder"),
            t_or(
                "settings.dropZone.watchedFolders.add.description",
                "New media added to these folders, such as screen recordings or downloads, is compressed automatically.",
            ),
            false,
            tokens,
            Button::new("set-add-watch")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Flat)
                .label(t_or("settings.dropZone.watchedFolders.add.button", "Add folder"))
                .on_click(move |_ev, _w, cx| {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some("Choose folder to watch".into()),
                    });
                    let state_ent = s_add.clone();
                    cx.spawn(async move |cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            if let Some(dir) = paths.into_iter().next() {
                                let path_str = dir.to_string_lossy().to_string();
                                let now_ms = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_millis())
                                    .unwrap_or(0);
                                let _ = cx.update(|cx| {
                                    let added = state_ent.update(cx, |s, cx| {
                                        if s.watched_folders.iter().any(|w| w.path == path_str) {
                                            return false;
                                        }
                                        s.watched_folders.push(StoredWatchedFolder {
                                            id: format!("wf-{now_ms}"),
                                            path: path_str.clone(),
                                            is_enabled: true,
                                            preset_ids: None,
                                        });
                                        s.persist_settings();
                                        cx.notify();
                                        true
                                    });
                                    if added {
                                        super::toast::success(cx, "Watched folder added");
                                    } else {
                                        super::toast::info(cx, "Folder is already watched");
                                    }
                                });
                            }
                        }
                    })
                    .detach();
                }),
        )];

        for wf in &st.watched_folders {
            let wf_id = wf.id.clone();
            let wf_path = wf.path.clone();
            let wf_name = PathBuf::from(&wf.path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&wf.path)
                .to_string();
            let s_toggle = self.state.clone();
            let s_del = self.state.clone();
            let id_toggle = wf_id.clone();
            let id_del = wf_id.clone();
            let path_open = wf_path.clone();

            let folder_entry = div()
                .w_full()
                .py(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(fg)
                                        .child(wf_name),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(muted)
                                        .child(wf_path),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    Button::new(ElementId::Name(format!("set-wf-open-{wf_id}").into()))
                                        .variant(ButtonVariant::Light)
                                        .icon_only()
                                        .start_content(
                                            CompressoIcon::new(CompressoIconName::FileExplorer)
                                                .size(16.0)
                                                .color(fg),
                                        )
                                        .on_click(move |_ev, _w, cx| {
                                            if let Err(err) = open_path(&PathBuf::from(&path_open)) {
                                                super::toast::error(cx, err);
                                            }
                                        }),
                                )
                                .child(
                                    Switch::new(ElementId::Name(format!("set-wf-en-{wf_id}").into()))
                                        .checked(wf.is_enabled)
                                        .on_change(move |v, _w, cx| {
                                            s_toggle.update(cx, |s, cx| {
                                                if let Some(item) = s
                                                    .watched_folders
                                                    .iter_mut()
                                                    .find(|w| w.id == id_toggle)
                                                {
                                                    item.is_enabled = v;
                                                    s.persist_settings();
                                                    cx.notify();
                                                }
                                            });
                                        }),
                                )
                                .child(
                                    Button::new(ElementId::Name(format!("set-wf-del-{wf_id}").into()))
                                        .icon_only()
                                        .size(ButtonSize::Sm)
                                        .variant(ButtonVariant::Flat)
                                        .color(ButtonColor::Danger)
                                        .icon(CompressoIconName::Trash, 16.0)
                                        .on_click(move |_ev, _w, cx| {
                                            s_del.update(cx, |s, cx| {
                                                s.watched_folders.retain(|w| w.id != id_del);
                                                s.persist_settings();
                                                cx.notify();
                                            });
                                            super::toast::success(cx, "Watched folder removed");
                                        }),
                                ),
                        ),
                )
                .child({
                    let s_vid = self.state.clone();
                    let s_img = self.state.clone();
                    let s_aud = self.state.clone();
                    let s_doc = self.state.clone();
                    let id_vid = wf_id.clone();
                    let id_img = wf_id.clone();
                    let id_aud = wf_id.clone();
                    let id_doc = wf_id.clone();
                    let pids = wf.preset_ids.as_ref();
                    let sel_vid = pids
                        .and_then(|p| p.video.clone())
                        .unwrap_or_else(|| "default".to_string());
                    let sel_img = pids
                        .and_then(|p| p.image.clone())
                        .unwrap_or_else(|| "default".to_string());
                    let sel_aud = pids
                        .and_then(|p| p.audio.clone())
                        .unwrap_or_else(|| "default".to_string());
                    let sel_doc = pids
                        .and_then(|p| p.document.clone())
                        .unwrap_or_else(|| "default".to_string());

                    div()
                        .w_full()
                        .grid()
                        .grid_cols(2)
                        .gap(px(12.0))
                        .child(
                            Select::new(
                                ElementId::Name(format!("set-wf-vid-{wf_id}").into()),
                                preset_opts_for("video"),
                            )
                            .label(t_or("settings.dropZone.watchedFolders.preset_video", "Videos"))
                            .selected_value(sel_vid)
                            .on_change(move |v, _w, cx| {
                                s_vid.update(cx, |s, cx| {
                                    if let Some(item) =
                                        s.watched_folders.iter_mut().find(|w| w.id == id_vid)
                                    {
                                        let ids = item
                                            .preset_ids
                                            .get_or_insert_with(WatchedFolderPresetIds::default);
                                        ids.video = Some(v.to_string());
                                        s.persist_settings();
                                        cx.notify();
                                    }
                                });
                            }),
                        )
                        .child(
                            Select::new(
                                ElementId::Name(format!("set-wf-img-{wf_id}").into()),
                                preset_opts_for("image"),
                            )
                            .label(t_or("settings.dropZone.watchedFolders.preset_image", "Images"))
                            .selected_value(sel_img)
                            .on_change(move |v, _w, cx| {
                                s_img.update(cx, |s, cx| {
                                    if let Some(item) =
                                        s.watched_folders.iter_mut().find(|w| w.id == id_img)
                                    {
                                        let ids = item
                                            .preset_ids
                                            .get_or_insert_with(WatchedFolderPresetIds::default);
                                        ids.image = Some(v.to_string());
                                        s.persist_settings();
                                        cx.notify();
                                    }
                                });
                            }),
                        )
                        .child(
                            Select::new(
                                ElementId::Name(format!("set-wf-aud-{wf_id}").into()),
                                preset_opts_for("audio"),
                            )
                            .label(t_or("settings.dropZone.watchedFolders.preset_audio", "Audio"))
                            .selected_value(sel_aud)
                            .on_change(move |v, _w, cx| {
                                s_aud.update(cx, |s, cx| {
                                    if let Some(item) =
                                        s.watched_folders.iter_mut().find(|w| w.id == id_aud)
                                    {
                                        let ids = item
                                            .preset_ids
                                            .get_or_insert_with(WatchedFolderPresetIds::default);
                                        ids.audio = Some(v.to_string());
                                        s.persist_settings();
                                        cx.notify();
                                    }
                                });
                            }),
                        )
                        .child(
                            Select::new(
                                ElementId::Name(format!("set-wf-doc-{wf_id}").into()),
                                preset_opts_for("document"),
                            )
                            .label(t_or("settings.dropZone.watchedFolders.preset_document", "Documents"))
                            .selected_value(sel_doc)
                            .on_change(move |v, _w, cx| {
                                s_doc.update(cx, |s, cx| {
                                    if let Some(item) =
                                        s.watched_folders.iter_mut().find(|w| w.id == id_doc)
                                    {
                                        let ids = item
                                            .preset_ids
                                            .get_or_insert_with(WatchedFolderPresetIds::default);
                                        ids.document = Some(v.to_string());
                                        s.persist_settings();
                                        cx.notify();
                                    }
                                });
                            }),
                        )
                })
                .into_any_element();
            rows.push(folder_entry);
        }

        settings_section("Folders", None, tokens, rows)
    }

    fn render_command_line(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let s_cli = self.state.clone();
        let code_bg = if tokens.dark {
            rgba(255, 255, 255, 0.05)
        } else {
            rgba(0, 0, 0, 0.05)
        };

        let code_block = |id_suffix: &'static str, text: &'static str| {
            let copy_text = text;
            div()
                .w_full()
                .px(px(14.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(code_bg)
                .flex()
                .flex_row()
                .items_start()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .py(px(4.0))
                        .font_family("Menlo")
                        .text_size(px(12.0))
                        .text_color(fg)
                        .child(text),
                )
                .child(
                    Button::new(ElementId::Name(format!("set-cli-copy-{id_suffix}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Copy)
                                .size(20.0)
                                .color(muted),
                        )
                        .on_click(move |_ev, _w, cx| {
                            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                copy_text.to_string(),
                            ));
                            super::toast::success(cx, "Copied to clipboard");
                        }),
                )
        };

        let examples_open = st.cli_examples_open;
        let primary = tokens.primary();
        let s_ex = self.state.clone();
        let caret_angle = if examples_open { -FRAC_PI_2 } else { 0.0 };

        let cli_examples: &[(&str, &str, &str)] = &[
            (
                "one",
                "compresso ~/Movies/clip.mov",
                "Compress one file with your default preset.",
            ),
            (
                "folder",
                "compresso ~/Photos/vacation --image-preset=\"Web\"",
                "Compress every supported file in a folder using a specific preset.",
            ),
            (
                "out",
                "compresso ~/Movies/clip.mov --output=~/Desktop",
                "Save compressed output to a custom folder.",
            ),
            (
                "watch",
                "compresso watch list",
                "List, add, update, or remove watched folders.",
            ),
            (
                "history",
                "compresso history --limit=10",
                "Show your most recent compression history entries.",
            ),
            ("help", "compresso --help", "Show all commands and flags."),
        ];

        let mut examples_list = div().w_full().pt(px(6.0)).flex().flex_col().gap(px(10.0));
        for (i, (key, cmd, desc)) in cli_examples.iter().enumerate() {
            if i > 0 {
                examples_list = examples_list.child(Divider::horizontal());
            }
            examples_list = examples_list.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(code_block(key, cmd))
                    .child(div().text_size(px(11.5)).text_color(muted).child(*desc)),
            );
        }

        let usage_block = div()
            .w_full()
            .py(px(14.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(div().text_size(px(13.5)).text_color(fg).child(t_or("settings.commandLine.terminal.usage.title", "Usage")))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(t_or("settings.commandLine.terminal.usage.description", "Add files or folders after the command. Media is compressed with the default presets unless a preset is chosen. To see every option, run compresso --help.")),
            )
            .child(code_block(
                "usage",
                "compresso ~/Movies/clip.mov --video-preset=\"Standard\"",
            ))
            .child(
                div().flex().flex_row().items_center().child(
                    Button::new("set-cli-examples")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Light)
                        .color(ButtonColor::Primary)
                        .label(t_or("settings.commandLine.terminal.examples.title", "View Examples"))
                        .end_content(
                            CompressoIcon::new(CompressoIconName::Caret)
                                .size(14.0)
                                .color(primary)
                                .rotate_rad(caret_angle),
                        )
                        .on_click(move |_ev, _w, cx| {
                            s_ex.update(cx, |s, cx| {
                                s.cli_examples_open = !s.cli_examples_open;
                                cx.notify();
                            });
                        }),
                ),
            )
            .child(CollapsibleRow::new(
                "set-cli-examples-body",
                examples_open,
                examples_list.into_any_element(),
            ))
            .into_any_element();

        let mcp_block = div()
            .w_full()
            .py(px(14.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(div().text_size(px(13.5)).text_color(fg).child(t_or("settings.commandLine.agents.mcp.title", "MCP server")))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(t_or("settings.commandLine.agents.mcp.description", "AI agents, such as Claude, can compress media with your presets. Add this server to the MCP settings of the agent.")),
            )
            .child(code_block(
                "mcp",
                "{\n  \"mcpServers\": {\n    \"compresso\": { \"command\": \"compresso\", \"args\": [\"mcp\"] }\n  }\n}",
            ))
            .into_any_element();

        let cli_status_text: Option<String> = st.cli_status.as_ref().map(|status| {
            let fallback = match status.state {
                "installed" => "It is installed. Open a new terminal window to use it.",
                "broken" => {
                    "It refers to a copy of CompressO that was moved or removed. Install it again."
                }
                "unavailable" => "It is not included in this version of CompressO.",
                _ => "It is not installed.",
            };
            t_or(
                &format!(
                    "settings.commandLine.terminal.command.status_{}",
                    status.state
                ),
                fallback,
            )
            .to_string()
        });
        let cli_description = match &cli_status_text {
            Some(status_text) => format!(
                "Compress media from a terminal with the compresso command, using your presets and output settings. Installing it asks for your password. {status_text}"
            ),
            None => "Compress media from a terminal with the compresso command, using your presets and output settings. Installing it asks for your password.".to_string(),
        };
        let cli_installed_now = st
            .cli_status
            .as_ref()
            .map(|status| status.state == "installed")
            .unwrap_or(false);
        let cli_can_install = st
            .cli_status
            .as_ref()
            .map(|status| status.can_install)
            .unwrap_or(false);
        let cli_control: AnyElement = if cli_can_install {
            let (label_key, label_fallback, failed_key, failed_fallback) = if cli_installed_now {
                (
                    "settings.commandLine.terminal.command.remove",
                    "Remove",
                    "settings.commandLine.terminal.command.removeFailed",
                    "The command could not be removed.",
                )
            } else {
                (
                    "settings.commandLine.terminal.command.install",
                    "Install",
                    "settings.commandLine.terminal.command.installFailed",
                    "The command could not be installed.",
                )
            };
            let currently_installed = cli_installed_now;
            let s_ent = s_cli.clone();
            let failed_msg: &'static str = t_or(failed_key, failed_fallback);
            let mut btn = Button::new("set-cli-toggle")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Solid)
                .color(if cli_installed_now {
                    ButtonColor::Default
                } else {
                    ButtonColor::Primary
                })
                .label(t_or(label_key, label_fallback))
                .loading(st.cli_busy)
                .disabled(st.cli_busy)
                .on_click(move |_ev, _w, cx| {
                    s_ent.update(cx, |s, cx| {
                        if s.cli_busy {
                            return;
                        }
                        s.cli_busy = true;
                        cx.notify();
                    });
                    let s_ent2 = s_ent.clone();
                    cx.spawn(async move |cx| {
                        let res = crate::core::host::spawn(async move {
                            if currently_installed {
                                crate::sys::cli_install::uninstall_cli().await
                            } else {
                                crate::sys::cli_install::install_cli().await
                            }
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|inner| inner);
                        let refreshed = match &res {
                            Ok(status) => Some(status.clone()),
                            Err(_) => {
                                crate::core::host::spawn(async move {
                                    crate::sys::cli_install::get_cli_install_status()
                                })
                                .await
                                .ok()
                            }
                        };
                        let _ = cx.update(|cx| {
                            if let Err(err) = &res {
                                // Cancelled at the password prompt: nothing to tell
                                if err != "CANCELLED" {
                                    super::toast::error(cx, failed_msg);
                                }
                            }
                            s_ent2.update(cx, |s, cx| {
                                s.cli_busy = false;
                                if let Some(status) = refreshed {
                                    s.cli_status = Some(status);
                                }
                                cx.notify();
                            });
                        });
                    })
                    .detach();
                });
            let _ = &mut btn;
            btn.into_any_element()
        } else {
            div().into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(settings_section(
                "Terminal",
                None,
                tokens,
                vec![
                    settings_row("Terminal command", &cli_description, false, tokens, cli_control),
                    usage_block,
                ],
            ))
            .child(settings_section("AI Agents", None, tokens, vec![mcp_block]))
            .into_any_element()
    }

    fn render_history(
        &self,
        st: &SettingsState,
        tokens: &ThemeTokens,
        history_search_input: Entity<InputState>,
        cx: &gpui_kit::App,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        let success_fg = tokens.success_flat_text();
        let s_clr = self.state.clone();

        let query = history_search_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let filtered: Vec<&HistoryEntry> = st
            .history_entries
            .iter()
            .rev()
            .filter(|e| {
                if query.is_empty() {
                    return true;
                }
                e.file_name().to_ascii_lowercase().contains(&query)
                    || e.original_path.to_ascii_lowercase().contains(&query)
                    || e.preset_name
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&query)
            })
            .take(50)
            .collect();

        let stats = compute_stats(&st.history_entries);
        let total_orig: u64 = st
            .history_entries
            .iter()
            .filter_map(|e| e.original_size)
            .sum();
        let total_out: u64 = st
            .history_entries
            .iter()
            .filter_map(|e| e.output_size)
            .sum();

        let stat_cell = |label: &'static str, value: AnyElement, right_border: bool| {
            let mut c = div()
                .flex_1()
                .min_w(px(0.0))
                .px(px(12.0))
                .py(px(10.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(label),
                )
                .child(value);
            if right_border {
                c = c.border_r_1().border_color(border);
            }
            c
        };

        let saved_gb = stats.total_saved_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let saved_val = if saved_gb >= 1.0 {
            AnimatedNumber::new("set-hist-saved", saved_gb, |v| format!("{v:.2} GB"))
                .font_size(15.0)
                .font_weight(FontWeight::MEDIUM)
                .into_any_element()
        } else {
            div()
                .text_size(px(15.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(format_bytes(stats.total_saved_bytes))
                .into_any_element()
        };

        let stats_strip = div()
            .w_full()
            .rounded(px(10.0))
            .border_1()
            .border_color(border)
            .flex()
            .flex_row()
            .child(stat_cell("Space saved", saved_val, true))
            .child(stat_cell(
                "Files compressed",
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(stats.total_files.to_string())
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                "Original size",
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(format_bytes(total_orig))
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                "Compressed size",
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(format_bytes(total_out))
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                "Average reduction",
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(format!("{:.0}%", stats.avg_reduction_pct))
                    .into_any_element(),
                false,
            ));

        let mut table = div().w_full().flex().flex_col();
        if filtered.is_empty() {
            table = table.child(
                div()
                    .w_full()
                    .py(px(36.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(muted)
                    .child(if st.history_entries.is_empty() {
                        "No compression history yet."
                    } else {
                        "No matching history entries."
                    }),
            );
        } else {
            for (i, entry) in filtered.into_iter().enumerate() {
                if i > 0 {
                    table = table.child(Divider::horizontal());
                }
                let name = entry.file_name();
                let preset = entry.preset_name.as_deref().unwrap_or("Standard");
                let src = match entry.source.as_str() {
                    "dropZone" => "Drop Zone",
                    "watchedFolder" => "Watch Folder",
                    "commandLine" => "CLI",
                    _ => "Main window",
                };
                let date = format_history_date(entry.completed_at);
                let meta = if date.is_empty() {
                    format!("{src} · {preset}")
                } else {
                    format!("{date} · {src} · {preset}")
                };
                let sizes = match (entry.original_size, entry.output_size) {
                    (Some(o), Some(out)) => format!("{} to {}", format_bytes(o), format_bytes(out)),
                    (Some(o), None) => format_bytes(o),
                    _ => String::new(),
                };
                let pct = entry
                    .reduction_pct()
                    .map(|p| format!("{p:.0}% smaller"))
                    .unwrap_or_default();
                // Tauri FileButton parity: folder reveals the ORIGINAL
                // file, external-link reveals the OUTPUT; tooltips are
                // the labels, or why-missing when there is no path.
                let original_path = entry.original_path.clone();
                let output_path = entry.output_path.clone();
                let eid = entry.id.clone();

                table = table.child(
                    div()
                        .w_full()
                        .py(px(10.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(div().text_size(px(13.0)).text_color(fg).child(name))
                                .child(div().text_size(px(11.0)).text_color(muted).child(meta)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .gap(px(1.0))
                                .child(div().text_size(px(11.5)).text_color(muted).child(sizes))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(success_fg)
                                        .child(pct),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                                .when(entry.contract.is_some(), |d| {
                                    let missing =
                                        !std::path::Path::new(&entry.original_path).exists();
                                    let tooltip = if missing {
                                        t_or(
                                            "settings.history.missingOriginal",
                                            "The original file was moved or deleted.",
                                        )
                                    } else {
                                        t_or(
                                            "settings.history.reopenWithSettings",
                                            "Open with same settings",
                                        )
                                    };
                                    let reopen_entry = entry.clone();
                                    let on_reopen = self.on_reopen_history.clone();
                                    d.child(Tooltip::new(
                                        ElementId::Name(
                                            format!("hist-reopen-tip-{eid}").into(),
                                        ),
                                        tooltip,
                                        Button::new(ElementId::Name(
                                            format!("hist-reopen-{eid}").into(),
                                        ))
                                        .variant(ButtonVariant::Light)
                                        .icon_only()
                                        .disabled(missing)
                                        .start_content(
                                            CompressoIcon::new(CompressoIconName::Redo)
                                                .size(15.0)
                                                .color(muted),
                                        )
                                        .on_click(move |_ev, _w, cx| {
                                            if let Some(cb) = &on_reopen {
                                                cb(&reopen_entry, cx);
                                            }
                                        }),
                                    ))
                                })
                                .child(Tooltip::new(
                                    ElementId::Name(format!("hist-orig-tip-{eid}").into()),
                                    t_or("settings.history.original", "Original"),
                                    Button::new(ElementId::Name(format!("hist-rev-{eid}").into()))
                                        .variant(ButtonVariant::Light)
                                        .icon_only()
                                        .start_content(
                                            CompressoIcon::new(CompressoIconName::FileExplorer)
                                                .size(15.0)
                                                .color(muted),
                                        )
                                        .on_click({
                                            let original_path = original_path.clone();
                                            move |_ev, _w, cx| {
                                                let path = PathBuf::from(&original_path);
                                                if !path.exists() {
                                                    super::toast::error(
                                                        cx,
                                                        t_or(
                                                            "settings.history.missing",
                                                            "This file was moved or deleted.",
                                                        ),
                                                    );
                                                    return;
                                                }
                                                if let Err(err) =
                                                    reveal_in_file_manager(&path)
                                                {
                                                    super::toast::error(cx, err);
                                                }
                                            }
                                        }),
                                ))
                                .child(Tooltip::new(
                                    ElementId::Name(format!("hist-out-tip-{eid}").into()),
                                    match &output_path {
                                        Some(_) => {
                                            t_or("settings.history.output", "Output")
                                        }
                                        None => t_or(
                                            "settings.history.notSaved",
                                            "This output was not saved.",
                                        ),
                                    },
                                    Button::new(ElementId::Name(format!("hist-open-{eid}").into()))
                                        .variant(ButtonVariant::Light)
                                        .icon_only()
                                        .disabled(output_path.is_none())
                                        .start_content(
                                            CompressoIcon::new(CompressoIconName::ExternalLink)
                                                .size(15.0)
                                                .color(muted),
                                        )
                                        .on_click({
                                            let output_path = output_path.clone();
                                            move |_ev, _w, cx| {
                                                let Some(out) = &output_path else {
                                                    return;
                                                };
                                                let path = PathBuf::from(out);
                                                if !path.exists() {
                                                    super::toast::error(
                                                        cx,
                                                        t_or(
                                                            "settings.history.missing",
                                                            "This file was moved or deleted.",
                                                        ),
                                                    );
                                                    return;
                                                }
                                                if let Err(err) =
                                                    reveal_in_file_manager(&path)
                                                {
                                                    super::toast::error(cx, err);
                                                }
                                            }
                                        }),
                                )),
                        ),
                );
            }
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .child(
                                TextInput::new("set-hist-search", history_search_input)
                                    .start_content(
                                        CompressoIcon::new(CompressoIconName::Search)
                                            .size(16.0)
                                            .color(muted),
                                    ),
                            ),
                    )
                    .child(
                        Button::new("set-hist-clear")
                            .size(ButtonSize::Sm)
                            .font_weight(FontWeight::NORMAL)
                            .variant(ButtonVariant::Solid)
                            .color(if st.confirm_clear_history {
                                ButtonColor::Danger
                            } else {
                                ButtonColor::Default
                            })
                            .custom_text_color(if st.confirm_clear_history {
                                rgb(WHITE1.0, WHITE1.1, WHITE1.2)
                            } else {
                                tokens.danger_flat_text()
                            })
                            .disabled(st.history_entries.is_empty())
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Trash)
                                    .size(14.0)
                                    .color(if st.confirm_clear_history {
                                        rgb(WHITE1.0, WHITE1.1, WHITE1.2)
                                    } else {
                                        tokens.danger_flat_text()
                                    }),
                            )
                            .end_content(AnimatedLabel::new(
                                "set-hist-clear-lbl",
                                if st.confirm_clear_history {
                                    t_or("settings.history.clearConfirm", "Clear all entries")
                                } else {
                                    t_or("settings.history.clear", "Clear history")
                                },
                            ))
                            .on_click(move |_ev, _w, cx| {
                                let was_confirming = s_clr.read(cx).confirm_clear_history;
                                s_clr.update(cx, |s, cx| {
                                    if was_confirming {
                                        let _ = crate::core::history::clear_history();
                                        s.history_entries = Arc::new(Vec::new());
                                        s.confirm_clear_history = false;
                                    } else {
                                        s.confirm_clear_history = true;
                                    }
                                    cx.notify();
                                });
                                if was_confirming {
                                    super::toast::success(cx, "History cleared");
                                }
                            }),
                    ),
            )
            .child(stats_strip)
            .child(table)
            .into_any_element()
    }

    fn render_about(&self, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(16.0))
                    .mb(px(36.0))
                    .child(Image::asset("images/logo.png").size(56.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(22.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(primary)
                                    .child("CompressO"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(muted)
                                    .child(t_or("settings.about.tagline", "Compress any image/video into a tiny size.")),
                            ),
                    ),
            )
            .child(settings_section(
                t_or("settings.pages.about", "About"),
                None,
                tokens,
                vec![
                    settings_row(
                        t_fmt("settings.about.version", "Version {{version}}", &[("version", "5.0.0")]),
                        t_or("settings.about.upToDate", "You are on the latest version."),
                        false,
                        tokens,
                        Button::new("set-about-check")
                            .font_weight(FontWeight::NORMAL)
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label(t_or("settings.about.checkForUpdates", "Check for updates"))
                            .on_click(|_ev, _w, cx| {
                                super::toast::info(cx, t_or("settings.about.upToDate", "You are on the latest version."));
                            }),
                    ),
                    settings_row(
                        t_or("settings.about.changelog.title", "Changelog"),
                        t_or(
                            "settings.about.changelog.description",
                            "What's new in every version of CompressO?",
                        ),
                        false,
                        tokens,
                        Button::new("set-about-changelog")
                            .font_weight(FontWeight::NORMAL)
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label(t_or("settings.about.changelog.view", "View changelog"))
                            .end_content(
                                CompressoIcon::new(CompressoIconName::ExternalLink)
                                    .size(16.0)
                                    .color(fg),
                            )
                            .on_click(|_ev, _w, cx| {
                                if let Err(err) =
                                    open_url("https://compresso.codeforreal.com/changelog")
                                {
                                    super::toast::error(cx, err);
                                }
                            }),
                    ),
                    settings_row(
                        t_or("settings.about.website.title", "Website"),
                        t_or(
                            "settings.about.website.description",
                            "Downloads, features and documentation.",
                        ),
                        false,
                        tokens,
                        div().text_size(px(13.0)).child(
                            SettingLink::new("set-about-web", "compresso.codeforreal.com")
                                .on_click(|_w, cx| {
                                    if let Err(err) = open_url("https://compresso.codeforreal.com")
                                    {
                                        super::toast::error(cx, err);
                                    }
                                }),
                        ),
                    ),
                    settings_row(
                        t_or("settings.about.openSource.title", "Free and open-source"),
                        t_or("settings.about.openSource.license", "Licensed under AGPL-3.0"),
                        false,
                        tokens,
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(13.0))
                            .child(
                                CompressoIcon::new(CompressoIconName::Github)
                                    .size(17.0)
                                    .color(primary),
                            )
                            .child(SettingLink::new("set-about-gh", "GitHub").on_click(|_w, cx| {
                                if let Err(err) =
                                    open_url("https://github.com/codeforreal1/compressO")
                                {
                                    super::toast::error(cx, err);
                                }
                            })),
                    ),
                    div()
                        .w_full()
                        .py(px(14.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child(t_or("settings.about.madeWith", "Made with"))
                        .child(
                            CompressoIcon::new(CompressoIconName::LowResHeart)
                                .size(14.0)
                                .color(primary),
                        )
                        .child(t_or("settings.about.inPublicBy", "in public by Code For Real ⚡"))
                        .into_any_element(),
                ],
            ))
            .into_any_element()
    }

    fn render_credits(&self, tokens: &ThemeTokens) -> AnyElement {
        let credits: [(&str, &str, Option<&str>, &str); 4] = [
            (
                "FFmpeg & FFprobe",
                "Copyright © 2000-2024 Fabrice Bellard, et al.\nLicensed under GPL v2+, LGPL v2.1+",
                Some("https://ffmpeg.org"),
                "https://github.com/FFmpeg/FFmpeg",
            ),
            (
                "pngquant",
                "Copyright © 2009-2024 Kornel Lesiński\nLicensed under GPL v3+",
                Some("https://pngquant.org"),
                "https://github.com/kornelski/pngquant",
            ),
            (
                "jpegoptim",
                "Copyright © 1996-2024 Timo Kokkonen\nLicensed under GPL v3+",
                None,
                "https://github.com/tjko/jpegoptim",
            ),
            (
                "gifski",
                "Copyright © 2019-2024 ImageOptim LLC, Kornel Lesiński\nLicensed under AGPL v3+",
                Some("https://gif.ski"),
                "https://github.com/ImageOptim/gifski",
            ),
        ];

        let mut rows: Vec<AnyElement> = vec![settings_row(
            t_or("settings.credits.tools.title", "Open-source tools"),
            t_or(
                "settings.credits.tools.description",
                "CompressO would not be possible without these incredible open-source tools and libraries.",
            ),
            false,
            tokens,
            div(),
        )];

        for (idx, (name, desc, web_url, gh_url)) in credits.into_iter().enumerate() {
            let mut links = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .text_size(px(13.0));
            if let Some(url) = web_url {
                links = links.child(
                    SettingLink::new(ElementId::Name(format!("cred-web-{idx}").into()), "Website")
                        .on_click(move |_w, cx| {
                            if let Err(err) = open_url(url) {
                                super::toast::error(cx, err);
                            }
                        }),
                );
            }
            links = links.child(
                SettingLink::new(ElementId::Name(format!("cred-gh-{idx}").into()), "GitHub")
                    .on_click(move |_w, cx| {
                        if let Err(err) = open_url(gh_url) {
                            super::toast::error(cx, err);
                        }
                    }),
            );
            rows.push(settings_row(name, desc, false, tokens, links));
        }

        rows.push(settings_row(
            t_or("settings.credits.notices.title", "Third-party notices"),
            t_or(
                "settings.credits.notices.description",
                "Complete third-party notices and licenses.",
            ),
            false,
            tokens,
            div().text_size(px(13.0)).child(
                SettingLink::new("cred-notices", "View").on_click(|_w, cx| {
                    if let Err(err) =
                        open_url("https://github.com/codeforreal1/compressO/blob/main/THIRD_PARTY_NOTICES.md")
                    {
                        super::toast::error(cx, err);
                    }
                }),
            ),
        ));

        settings_section(t_or("settings.pages.credits", "Credits"), None, tokens, rows)
    }
}
