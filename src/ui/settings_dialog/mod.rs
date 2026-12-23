//! CompressO Settings Modal (`src/routes/(root)/ui/app-settings/Setting.tsx` +
//! `SettingsLayout.tsx` + all 9 pages).
//!
//! Built 100% on CompressO's GPUI component library (`Modal`, `Button`, `Switch`, `Select`,
//! `Slider`, `TextInput`, `ThemeSwitcher`, `ColorPicker`, `Divider`, `Badge`, `Tooltip`,
//! `InfoTooltip`, `Card`, `Code`, `SettingLink`, `AnimatedLabel`, `AnimatedNumber`).

mod about;
pub use about::{trigger_update_check, request_restart, restart_update, RestartRequested, UpdatePhase};
mod cli;
mod drop_zone;
mod general;
mod history;
mod output;
mod presets;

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
    let mut entries = vec![
        SearchIndexEntry { title: t_or("settings.general.appearance.language.title", "Language"), keywords: "language locale i18n general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.appearance.uiScale.title", "UI scaling"), keywords: "ui scaling interface size zoom display dpi percentage general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.appearance.theme.title", "Theme"), keywords: "theme dark light system appearance general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.appearance.accentColor.title", "Accent Color"), keywords: "accent primary color appearance general", page: SettingsPageId::General },
        #[cfg(not(target_os = "linux"))]
        SearchIndexEntry { title: t_or("settings.general.appearance.tintedWindow.title", "Tinted Window"), keywords: "tinted window translucent blur opacity general", page: SettingsPageId::General },
        #[cfg(not(target_os = "linux"))]
        SearchIndexEntry { title: t_or("settings.general.appearance.tintOpacity.title", "Tint opacity"), keywords: "tint opacity blur transparency desktop general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or(if !cfg!(target_os = "macos") { "settings.general.tray.showIcon.title_windows" } else { "settings.general.tray.showIcon.title_macos" }, "Show Menu Bar Icon"), keywords: "menu bar tray icon general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.startup.openAtLogin.title", "Open at Login"), keywords: "startup login boot general", page: SettingsPageId::General },
        #[cfg(not(target_os = "linux"))]
        SearchIndexEntry { title: if cfg!(target_os = "macos") { i18n::t("settings.general.startup.openInTrayOnly.title_macos") } else { i18n::t("settings.general.startup.openInTrayOnly.title_windows") }, keywords: "open in menu bar tray only login startup hidden general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.performance.hardwareAcceleration.title", "Hardware Acceleration"), keywords: "gpu videotoolbox hardware performance general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.performance.retryTargetSizeOnCpu.title", "Reach target sizes without acceleration"), keywords: "target size cpu fallback retry hardware acceleration general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.performance.cpuThreadLimit.title", "CPU Thread Limit"), keywords: "cpu threads cores performance general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.sleep.preventSleep.title", "Prevent Sleep"), keywords: "sleep screen awake general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.sleep.keepScreenOn.title", "Keep screen on"), keywords: "keep screen on display awake sleep general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.sound.audioWaveforms.title", "Audio waveforms"), keywords: "waveform audio timeline preview general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.sound.completionSound.title", "Completion Sound"), keywords: "sound chime audio notification general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.general.troubleshooting.logFiles.title", "Log Files"), keywords: "logs diagnostics troubleshooting general", page: SettingsPageId::General },
        SearchIndexEntry { title: t_or("settings.output.saving.location.title", "Save Location"), keywords: "save folder destination output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.folder.title", "Folder"), keywords: "fixed folder save destination output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.prefix.title", "File Name Template"), keywords: "prefix suffix filename template output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.preserveFolders.title", "Preserve Folder Structure"), keywords: "folders directory structure output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.skipLarger.title", "Skip Larger Outputs"), keywords: "larger skip size output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.replaceOriginal.title", "Move original files to Trash"), keywords: "replace trash overwrite output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.saving.allowLargeImages.title", "Allow very large images"), keywords: "large gigapixel megapixel memory warning image output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.clipboard.copyOutput.title", "Copy Output to Clipboard"), keywords: "clipboard copy paste output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.clipboard.includeBatch.title", "Include batch outputs"), keywords: "clipboard copy batch output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.output.storage.clearCache.title", "Clear Cache"), keywords: "cache storage temp delete output", page: SettingsPageId::Output },
        SearchIndexEntry { title: t_or("settings.pages.presets", "Presets"), keywords: "presets standard default video image audio", page: SettingsPageId::Presets },
        SearchIndexEntry { title: t_or("settings.dropZone.compression.autoCompress.title", "Compress automatically"), keywords: "drop zone tray auto compress queue", page: SettingsPageId::DropZone },
        SearchIndexEntry { title: t_or("settings.pages.watchedFolders", "Watched Folders"), keywords: "watch folders auto monitor", page: SettingsPageId::WatchedFolders },
        SearchIndexEntry { title: t_or("settings.pages.commandLine", "Command Line & MCP"), keywords: "cli terminal mcp ai agent compresso", page: SettingsPageId::CommandLine },
        SearchIndexEntry { title: t_or("settings.pages.history", "Compression History"), keywords: "history saved stats log", page: SettingsPageId::History },
        SearchIndexEntry { title: t_or("settings.pages.about", "About & Updates"), keywords: "about version update check", page: SettingsPageId::About },
        SearchIndexEntry { title: t_or("settings.pages.credits", "Credits & Open Source"), keywords: "credits ffmpeg gifski pngquant license", page: SettingsPageId::Credits },
    ];
    if crate::sys::clipboard_watch::supported() {
        entries.push(SearchIndexEntry { title: t_or("settings.dropZone.clipboard.watch.title", "Watch clipboard"), keywords: "watch clipboard copy drop zone", page: SettingsPageId::DropZone });
    }
    entries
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
    pub ui_scale: Option<u16>,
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
    pub confirm_trash: bool,
    pub allow_large_images: bool,
    pub copy_to_clipboard: bool,
    pub copy_batch_to_clipboard: bool,
    pub confirm_clear_cache: bool,
    // Presets & Drop Zone & Watch Folder
    pub presets_tab: SharedString,
    pub presets_store: PresetsStoreData,
    pub import_contract_open: bool,
    pub import_contract_gen: u64,
    pub import_contract_errors: Vec<String>,
    pub import_contract_warnings: Vec<String>,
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
    // About / Updater
    pub auto_check_updates: bool,
    pub update_checking: bool,
    pub update_has_checked: bool,
    pub update_phase: UpdatePhase,
    pub available_update: Option<crate::sys::updater::UpdateInfo>,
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
            ui_scale: None,
            tinted_window: false,
            tint_opacity: 75.0,
            show_menu_bar_icon: true,
            open_at_login: false,
            open_at_login_needs_approval: false,
            open_in_menu_bar_only: true,
            hardware_acceleration: false,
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
            confirm_trash: false,
            allow_large_images: false,
            copy_to_clipboard: false,
            copy_batch_to_clipboard: true,
            confirm_clear_cache: false,
            presets_tab: "video".into(),
            presets_store: PresetsStoreData::default(),
            import_contract_open: false,
            import_contract_gen: 0,
            import_contract_errors: Vec::new(),
            import_contract_warnings: Vec::new(),
            drop_auto_compress: true,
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
            update_checking: false,
            update_has_checked: false,
            update_phase: UpdatePhase::Idle,
            available_update: None,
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
            ui_scale: ui.ui_scale.filter(|v| crate::ui_scale::STEPS.contains(v)),
            tinted_window: ui.window_tint_enabled(),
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
            confirm_trash: domain.trash_consent == Some(false),
            allow_large_images: domain.allow_large_images,
            copy_to_clipboard: domain.copy_output_to_clipboard,
            copy_batch_to_clipboard: domain.copy_batch_output_to_clipboard,
            confirm_clear_cache: false,
            presets_tab: "video".into(),
            presets_store,
            import_contract_open: false,
            import_contract_gen: 0,
            import_contract_errors: Vec::new(),
            import_contract_warnings: Vec::new(),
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
            update_checking: false,
            update_has_checked: false,
            update_phase: UpdatePhase::Idle,
            available_update: None,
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
            trash_consent: Some(!self.confirm_trash),
            allow_large_images: self.allow_large_images,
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

        let prev_ui = load_ui_preferences();
        let mut ui = UiPreferences {
            language: self.language.to_string(),
            theme: String::new(),
            primary_color: self.accent_rgb,
            ui_scale: self.ui_scale,
            tinted_window: self.tinted_window,
            tint_opacity: self.tint_opacity,
            compare_output: prev_ui.compare_output,
            show_edits: prev_ui.show_edits,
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
        if let Err(err) = save_presets(&self.presets_store) {
            log::error!("Could not save presets: {err}");
            return;
        }
        let host = crate::core::host::AppHandle::new();
        let domain = crate::core::settings::get(&host);
        crate::core::contract::sync_cli_settings_from_core(&host, &self.presets_store, &domain);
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

        Tooltip::new("settings-gear-tip", format!("{} ({})", crate::i18n::t("settings.groups.settings"), if cfg!(target_os = "macos") { "⌘," } else { "Ctrl+," }), btn)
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

/// Numeric local time avoids English month and AM/PM labels.
fn format_history_date(completed_at_ms: i64) -> String {
    let Ok(dt) = time::OffsetDateTime::from_unix_timestamp_nanos(
        (completed_at_ms as i128) * 1_000_000,
    ) else {
        return String::new();
    };
    let local = dt.to_offset(
        time::UtcOffset::local_offset_at(dt).unwrap_or(time::UtcOffset::UTC),
    );
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.year(), u8::from(local.month()), local.day(), local.hour(), local.minute()
    )
}

enum RowKind {
    Standard,
    Branch,
    LastChild,
}

fn settings_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    kind: RowKind,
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
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(24.0))
        .child(
            div()
                .flex_1()
                .min_w(px(148.0))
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

    if let RowKind::Branch | RowKind::LastChild = kind {
        let continues = matches!(kind, RowKind::Branch);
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
                    if continues {
                        pb.line_to(point(px(x0), bounds.bottom()));
                        pb.move_to(point(px(x0), px(mid_y - r)));
                    }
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
        if !Modal::should_mount("compresso-settings-modal", st.is_open, window, cx) {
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
                    .placeholder(t_or("settings.output.saving.prefix.placeholder", "Keep original name"))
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
            ElementId::Name(format!("settings-preset-std-name-{}", i18n::language()).into()),
            cx,
            |window, cx| InputState::new(window, cx).default_value(i18n::t("presets.standard")),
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
            crate::ui::glass::glass_border(false)
        };
        let active_nav_bg = if tokens.dark {
            rgb(ZINC_700.0, ZINC_700.1, ZINC_700.2)
        } else {
            rgba(255, 255, 255, 0.64)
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
                (crate::i18n::t("settings.groups.settings"), SettingsPageId::SETTINGS_GROUP),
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
                            .text_color(if tokens.dark { rgb(ZINC_500.0, ZINC_500.1, ZINC_500.2) } else { muted })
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

        let compact = f32::from(window.viewport_size().width) < 800.;
        let sidebar = div()
            .w(px(if compact { 160. } else { 240. }))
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
        let modal_w = (f32::from(vp.width) * if compact { 0.96 } else { 0.90 }).min(1000.0);
        let modal_h = (f32::from(vp.height) * 0.85).min(720.0);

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
                    .px(px(if compact { 12. } else { 40. }))
                    .py(px(if compact { 16. } else { 36. }))
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            // History scrolls its virtual list below a fixed toolbar.
                            .when(st.page == SettingsPageId::History, |page| page.h_full())
                            .child(page_content),
                    ),
            );

        let import_modal = self.render_import_contract_modal(&st, &tokens, window, cx);

        div()
            .child(
                Modal::new("compresso-settings-modal", st.is_open)
                    .max_width(modal_w)
                    .motion(ModalMotion::ZoomIn)
                    .on_close(move |_w, cx| {
                        st_close.update(cx, |s, cx| {
                            s.is_open = false;
                            s.import_contract_open = false;
                            cx.notify();
                        });
                    })
                    .child(body),
            )
            .child(import_modal)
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
            SettingsPageId::About => self.render_about(st, tokens),
            SettingsPageId::Credits => self.render_credits(tokens),
        }
    }

}
