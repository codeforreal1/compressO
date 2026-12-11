//! CompressO Settings Modal (`src/routes/(root)/ui/app-settings/Setting.tsx` +
//! `SettingsLayout.tsx` + all 9 pages).
//!
//! Built 100% on CompressO's GPUI component library (`Modal`, `Button`, `Switch`, `Select`,
//! `Slider`, `TextInput`, `ThemeSwitcher`, `ColorPicker`, `Divider`, `Badge`, `Tooltip`,
//! `InfoTooltip`, `Card`, `Code`, `SettingLink`, `AnimatedLabel`, `AnimatedNumber`).

use std::cell::Cell;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::InputState;
use gpui_kit::component::ThemeMode;
use gpui_kit::{
    canvas, div, point, px, AnimationExt, AnyElement, BoxShadow, ElementId, Entity, FontWeight,
    InteractiveElement, IntoElement, ParentElement, PathBuilder, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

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
use super::motion::{anim, PANEL_MS, SMOOTH_MS};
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

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Output => "Output",
            Self::Presets => "Presets",
            Self::DropZone => "Drop Zone",
            Self::WatchedFolders => "Watch Folder",
            Self::CommandLine => "CLI & AI Agents",
            Self::History => "History",
            Self::About => "About",
            Self::Credits => "Credits",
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

const SEARCH_INDEX: &[SearchIndexEntry] = &[
    SearchIndexEntry { title: "Language", keywords: "language locale i18n general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Theme", keywords: "theme dark light system appearance general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Accent Color", keywords: "accent primary color appearance general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Tinted Window", keywords: "tinted window translucent blur opacity general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Show Menu Bar Icon", keywords: "menu bar tray icon general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Open at Login", keywords: "startup login boot general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Hardware Acceleration", keywords: "gpu videotoolbox hardware performance general", page: SettingsPageId::General },
    SearchIndexEntry { title: "CPU Thread Limit", keywords: "cpu threads cores performance general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Prevent Sleep", keywords: "sleep screen awake general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Completion Sound", keywords: "sound audio waveforms general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Log Files", keywords: "logs diagnostics troubleshooting general", page: SettingsPageId::General },
    SearchIndexEntry { title: "Save Location", keywords: "save folder destination output", page: SettingsPageId::Output },
    SearchIndexEntry { title: "File Name Template", keywords: "prefix suffix filename template output", page: SettingsPageId::Output },
    SearchIndexEntry { title: "Preserve Folder Structure", keywords: "folders directory structure output", page: SettingsPageId::Output },
    SearchIndexEntry { title: "Skip Larger Outputs", keywords: "larger skip size output", page: SettingsPageId::Output },
    SearchIndexEntry { title: "Replace Original Files", keywords: "replace trash overwrite output", page: SettingsPageId::Output },
    SearchIndexEntry { title: "Copy Output to Clipboard", keywords: "clipboard copy paste output", page: SettingsPageId::Output },
    SearchIndexEntry { title: "Clear Cache", keywords: "cache storage temp delete output", page: SettingsPageId::Output },
    SearchIndexEntry { title: "Presets", keywords: "presets standard default video image audio", page: SettingsPageId::Presets },
    SearchIndexEntry { title: "Drop Zone", keywords: "drop zone tray auto compress queue", page: SettingsPageId::DropZone },
    SearchIndexEntry { title: "Watched Folders", keywords: "watch folders auto monitor", page: SettingsPageId::WatchedFolders },
    SearchIndexEntry { title: "Command Line & MCP", keywords: "cli terminal mcp ai agent compresso", page: SettingsPageId::CommandLine },
    SearchIndexEntry { title: "Compression History", keywords: "history saved stats log", page: SettingsPageId::History },
    SearchIndexEntry { title: "About & Updates", keywords: "about version update check", page: SettingsPageId::About },
    SearchIndexEntry { title: "Credits & Open Source", keywords: "credits ffmpeg gifski pngquant license", page: SettingsPageId::Credits },
];

/// Reactive in-memory Settings state (will persist via native backend in Phase 3).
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
    pub preserve_folders: bool,
    pub skip_larger: bool,
    pub replace_original: bool,
    pub copy_to_clipboard: bool,
    pub copy_batch_to_clipboard: bool,
    pub confirm_clear_cache: bool,
    // Presets & Drop Zone & Watch Folder
    pub presets_tab: SharedString,
    pub drop_auto_compress: bool,
    pub drop_watch_clipboard: bool,
    pub watch_folder_enabled: bool,
    pub cli_installed: bool,
    pub cli_examples_open: bool,
    // About
    pub auto_check_updates: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            is_open: false,
            page: SettingsPageId::General,
            has_new_version: true,
            language: "en".into(),
            theme_pref: ThemePreference::Dark,
            accent_rgb: DEFAULT_PRIMARY_RGB,
            tinted_window: false,
            tint_opacity: 75.0,
            show_menu_bar_icon: true,
            open_at_login: false,
            open_in_menu_bar_only: false,
            hardware_acceleration: true,
            retry_target_size_on_cpu: true,
            cpu_thread_limit: 8.0,
            prevent_sleep: true,
            keep_screen_on: false,
            audio_waveforms: true,
            completion_sound: true,
            save_location: "sameFolder".into(),
            preserve_folders: true,
            skip_larger: false,
            replace_original: false,
            copy_to_clipboard: false,
            copy_batch_to_clipboard: true,
            confirm_clear_cache: false,
            presets_tab: "video".into(),
            drop_auto_compress: false,
            drop_watch_clipboard: false,
            watch_folder_enabled: true,
            cli_installed: true,
            cli_examples_open: false,
            auto_check_updates: true,
        }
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
    on_theme_change: Option<Rc<dyn Fn(bool, &mut Window, &mut gpui_kit::App)>>,
    on_accent_change: Option<Rc<dyn Fn((u8, u8, u8), &mut Window, &mut gpui_kit::App)>>,
}

impl SettingsDialog {
    pub fn new(state: Entity<SettingsState>) -> Self {
        Self {
            state,
            on_theme_change: None,
            on_accent_change: None,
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

        let (was_visible, gen, h_cell) = state.update(cx, |st, _cx| {
            if st.last_visible != visible {
                st.was_visible = st.last_visible;
                st.last_visible = visible;
                st.gen = st.gen.wrapping_add(1);
            }
            (st.was_visible, st.gen, st.measured_h.clone())
        });

        let transitioned = gen > 0 && (visible != was_visible);
        if !visible && !transitioned {
            return div().into_any_element();
        }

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

        if visible && !transitioned {
            return measured.into_any_element();
        }

        let anim_id =
            ElementId::NamedChild(Arc::new(self.id.clone()), format!("col-anim-{gen}").into());
        let dur = if visible { PANEL_MS } else { SMOOTH_MS };
        let h_read = h_cell.clone();
        div()
            .w_full()
            .overflow_hidden()
            .child(measured)
            .with_animation(anim_id, anim(dur), move |el, delta| {
                let p = if visible { delta } else { 1.0 - delta };
                let target_h = h_read.get();
                let natural_h = if target_h > 1.0 { target_h } else { 68.0 };
                if visible && delta >= 0.999 {
                    el.opacity(1.0)
                } else {
                    el.h(px(natural_h * p)).opacity(p)
                }
            })
            .into_any_element()
    }
}

fn settings_row(
    title: &'static str,
    description: &'static str,
    nested: bool,
    tokens: &ThemeTokens,
    control: impl IntoElement,
) -> AnyElement {
    let fg = tokens.foreground();
    let muted = tokens.muted_foreground();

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
        let st = self.state.read(cx).clone();
        if !st.is_open {
            return div().into_any_element();
        }

        let tokens = ThemeTokens::from_cx(cx);
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();

        let search_input = window.use_keyed_state(
            ElementId::Name("settings-search-input".into()),
            cx,
            |window, cx| InputState::new(window, cx).placeholder("Search settings"),
        );
        let template_input = window.use_keyed_state(
            ElementId::Name("settings-template-input".into()),
            cx,
            |window, cx| {
                InputState::new(window, cx)
                    .placeholder("Keep original name")
                    .default_value("compressO-{name}")
            },
        );
        let history_search_input = window.use_keyed_state(
            ElementId::Name("settings-history-search".into()),
            cx,
            |window, cx| InputState::new(window, cx).placeholder("Search by name, folder or preset"),
        );
        let preset_std_input = window.use_keyed_state(
            ElementId::Name("settings-preset-std-name".into()),
            cx,
            |window, cx| InputState::new(window, cx).default_value("Standard"),
        );
        let preset_custom_input = window.use_keyed_state(
            ElementId::Name("settings-preset-custom-name".into()),
            cx,
            |window, cx| {
                InputState::new(window, cx)
                    .placeholder("Preset name")
                    .default_value("Fast Web 1080p")
            },
        );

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
            let matches: Vec<&SearchIndexEntry> = SEARCH_INDEX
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
                        .child("No settings found."),
                );
            } else {
                for (i, entry) in matches.into_iter().enumerate() {
                    let st_go = self.state.clone();
                    let target_page = entry.page;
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
                        .id(ElementId::Name(format!("set-nav-{}", page.label()).into()))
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
            preset_custom_input,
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
        preset_custom_input: Entity<InputState>,
    ) -> AnyElement {
        match page {
            SettingsPageId::General => self.render_general(st, tokens),
            SettingsPageId::Output => self.render_output(st, tokens, template_input),
            SettingsPageId::Presets => {
                self.render_presets(st, tokens, preset_std_input, preset_custom_input)
            }
            SettingsPageId::DropZone => self.render_drop_zone(st, tokens),
            SettingsPageId::WatchedFolders => self.render_watched_folders(st, tokens),
            SettingsPageId::CommandLine => self.render_command_line(st, tokens),
            SettingsPageId::History => self.render_history(tokens, history_search_input),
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

        let appearance_rows = vec![
            settings_row(
                "Language",
                "The language of the app.",
                false,
                tokens,
                div().w(px(200.0)).child(
                    Select::new(
                        "set-gen-lang",
                        vec![
                            SelectOption::new("en", "English"),
                            SelectOption::new("zh-CN", "简体中文"),
                            SelectOption::new("zh-TW", "繁體中文"),
                            SelectOption::new("ru", "Русский"),
                            SelectOption::new("es", "Español"),
                            SelectOption::new("pt", "Português"),
                            SelectOption::new("de", "Deutsch"),
                            SelectOption::new("fr", "Français"),
                            SelectOption::new("ja", "日本語"),
                            SelectOption::new("ko", "한국어"),
                            SelectOption::new("pl", "Polski"),
                            SelectOption::new("tr", "Türkçe"),
                            SelectOption::new("it", "Italiano"),
                            SelectOption::new("id", "Bahasa Indonesia"),
                            SelectOption::new("vi", "Tiếng Việt"),
                            SelectOption::new("hi", "हिन्दी"),
                        ],
                    )
                    .selected_value(st.language.clone())
                    .on_change(move |v, _w, cx| {
                            s_lang.update(cx, |s, cx| {
                                s.language = v;
                                cx.notify();
                            });
                        }),
                ),
            ),
            settings_row(
                "Theme",
                "Follow the system, or always use light or dark.",
                false,
                tokens,
                ThemeSwitcher::new("set-gen-theme", st.theme_pref).on_change(move |pref, w, cx| {
                    let next_dark = !matches!(pref, ThemePreference::Light);
                    s_theme.update(cx, |s, cx| {
                        s.theme_pref = pref;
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
                "Accent color",
                "Color used for buttons, highlights and progress.",
                false,
                tokens,
                ColorPicker::new("set-gen-accent", st.accent_rgb).on_change(move |rgb_v, w, cx| {
                    s_acc.update(cx, |s, cx| {
                        s.accent_rgb = rgb_v;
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
                    "Tinted window",
                    "Let the desktop show softly through the window background.",
                    false,
                    tokens,
                    Switch::new("set-gen-tint")
                        .checked(st.tinted_window)
                        .on_change(move |v, _w, cx| {
                            s_tint.update(cx, |s, cx| {
                                s.tinted_window = v;
                                cx.notify();
                            });
                        }),
                ))
                .child(CollapsibleRow::new(
                    "col-tint-opacity",
                    st.tinted_window,
                    settings_row(
                        "Tint opacity",
                        "How much of the desktop shows through. Lower values show more of it.",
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
                "Open at login",
                "Open CompressO automatically when you log in to your computer.",
                false,
                tokens,
                Switch::new("set-gen-login")
                    .checked(st.open_at_login)
                    .on_change(move |v, _w, cx| {
                        s_login.update(cx, |s, cx| {
                            s.open_at_login = v;
                            cx.notify();
                        });
                    }),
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
                    "Use hardware acceleration",
                    "Compress videos faster with hardware acceleration (Files can be slightly larger)",
                    false,
                    tokens,
                    Switch::new("set-gen-hw")
                        .checked(st.hardware_acceleration)
                        .on_change(move |v, _w, cx| {
                            s_hw.update(cx, |s, cx| {
                                s.hardware_acceleration = v;
                                cx.notify();
                            });
                        }),
                ))
                .child(CollapsibleRow::new(
                    "col-retry-cpu",
                    st.hardware_acceleration,
                    settings_row(
                        "Reach target sizes without acceleration",
                        "Applies only to Target Size. When a video misses its target size, it is compressed again without hardware acceleration, which is slower but closer to the size.",
                        true,
                        tokens,
                        Switch::new("set-gen-retry-cpu")
                            .checked(st.retry_target_size_on_cpu)
                            .on_change(move |v, _w, cx| {
                                s_retry.update(cx, |s, cx| {
                                    s.retry_target_size_on_cpu = v;
                                    cx.notify();
                                });
                            }),
                    ),
                ))
                .into_any_element(),
            settings_row(
                "Maximum CPU cores",
                "Limits how many CPU cores FFmpeg uses when encoding on the CPU. All cores are used by default.",
                false,
                tokens,
                div().w(px(220.0)).child(
                    Slider::new("set-gen-cpu")
                        .min(1.0)
                        .max(12.0)
                        .step(1.0)
                        .value(st.cpu_thread_limit)
                        .on_change(move |v, _w, cx| {
                            s_cpu.update(cx, |s, cx| {
                                s.cpu_thread_limit = v;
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
                "Prevent sleep while compressing",
                "Keep the computer awake until the compression is done. The screen can still turn off. Closing the lid still puts it to sleep.",
                false,
                tokens,
                Switch::new("set-gen-sleep")
                    .checked(st.prevent_sleep)
                    .on_change(move |v, _w, cx| {
                        s_sleep.update(cx, |s, cx| {
                            s.prevent_sleep = v;
                            cx.notify();
                        });
                    }),
            ))
            .child(CollapsibleRow::new(
                "col-keep-screen",
                st.prevent_sleep,
                settings_row(
                    "Keep the screen on",
                    "Also keep the screen from turning off while compressing.",
                    true,
                    tokens,
                    Switch::new("set-gen-screen")
                        .checked(st.keep_screen_on)
                        .on_change(move |v, _w, cx| {
                            s_screen.update(cx, |s, cx| {
                                s.keep_screen_on = v;
                                cx.notify();
                            });
                        }),
                ),
            ))
            .into_any_element()];

        div()
            .flex()
            .flex_col()
            .child(settings_section("Appearance", None, tokens, appearance_rows))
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
                                cx.notify();
                            });
                        }),
                )],
            ))
            .child(settings_section("Startup", None, tokens, startup_rows))
            .child(settings_section("Performance", None, tokens, perf_rows))
            .child(settings_section("Sleep", None, tokens, sleep_rows))
            .child(settings_section(
                "Audio & Sound",
                None,
                tokens,
                vec![
                    settings_row(
                        "Audio waveforms",
                        "Show animated audio previews and waveforms on audio and video timelines.",
                        false,
                        tokens,
                        Switch::new("set-gen-wave")
                            .checked(st.audio_waveforms)
                            .on_change(move |v, _w, cx| {
                                s_wave.update(cx, |s, cx| {
                                    s.audio_waveforms = v;
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        "Completion sound",
                        "Play a sound when a compression completes.",
                        false,
                        tokens,
                        Switch::new("set-gen-sound")
                            .checked(st.completion_sound)
                            .on_change(move |v, _w, cx| {
                                s_sound.update(cx, |s, cx| {
                                    s.completion_sound = v;
                                    cx.notify();
                                });
                            }),
                    ),
                ],
            ))
            .child(settings_section(
                "Troubleshooting",
                None,
                tokens,
                vec![settings_row(
                    "Log files",
                    "A record of what the app did, which helps find the cause of a problem. Include them when reporting one. They contain the names of the files you compressed.",
                    false,
                    tokens,
                    Button::new("set-gen-logs")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Flat)
                        .label("Show log files"),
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

        let clip_rows = vec![div()
            .w_full()
            .flex()
            .flex_col()
            .child(settings_row(
                "Copy output to clipboard",
                "Copy the compressed media to the clipboard after each compression, so it can be pasted right away.",
                false,
                tokens,
                Switch::new("set-out-cp")
                    .checked(st.copy_to_clipboard)
                    .on_change(move |v, _w, cx| {
                        s_cp.update(cx, |s, cx| {
                            s.copy_to_clipboard = v;
                            cx.notify();
                        });
                    }),
            ))
            .child(CollapsibleRow::new(
                "col-copy-batch",
                st.copy_to_clipboard,
                settings_row(
                    "Include batch outputs",
                    "Also copy the files when several are compressed at once.",
                    true,
                    tokens,
                    Switch::new("set-out-cpb")
                        .checked(st.copy_batch_to_clipboard)
                        .on_change(move |v, _w, cx| {
                            s_cpb.update(cx, |s, cx| {
                                s.copy_batch_to_clipboard = v;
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
                "Saving",
                Some("These apply to the Standard preset only."),
                tokens,
                vec![
                    settings_row(
                        "Save location",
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
                                        cx.notify();
                                    });
                                }),
                        ),
                    ),
                    settings_row(
                        "File naming",
                        "Template for saved file names using tokens like {name}, {date}, {time}, or {preset}. Leave empty to keep the original names.",
                        false,
                        tokens,
                        div()
                            .w(px(240.0))
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(TextInput::new("set-out-tpl", template_input))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .flex_wrap()
                                    .gap(px(4.0))
                                    .child(Code::new("{name}"))
                                    .child(Code::new("{date}"))
                                    .child(Code::new("{time}"))
                                    .child(Code::new("{preset}")),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(tokens.muted_foreground())
                                    .child("Example: compressO-video.mp4"),
                            ),
                    ),
                ],
            ))
            .child(settings_section(
                "Saved files",
                None,
                tokens,
                vec![
                    settings_row(
                        "Preserve folder structure",
                        "Keep the original folder structure when saving.",
                        false,
                        tokens,
                        Switch::new("set-out-pf")
                            .checked(st.preserve_folders)
                            .on_change(move |v, _w, cx| {
                                s_pf.update(cx, |s, cx| {
                                    s.preserve_folders = v;
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        "Skip larger outputs",
                        "Do not save the compressed media when it is larger than the original.",
                        false,
                        tokens,
                        Switch::new("set-out-sl")
                            .checked(st.skip_larger)
                            .on_change(move |v, _w, cx| {
                                s_sl.update(cx, |s, cx| {
                                    s.skip_larger = v;
                                    cx.notify();
                                });
                            }),
                    ),
                    settings_row(
                        "Replace original files",
                        "When a compressed file is saved with the same name in the same folder as its original, the original is moved to the Trash and only the compressed file is kept.",
                        false,
                        tokens,
                        Switch::new("set-out-ro")
                            .checked(st.replace_original)
                            .on_change(move |v, _w, cx| {
                                s_ro.update(cx, |s, cx| {
                                    s.replace_original = v;
                                    cx.notify();
                                });
                            }),
                    ),
                ],
            ))
            .child(settings_section("Clipboard", None, tokens, clip_rows))
            .child(settings_section(
                "Storage",
                None,
                tokens,
                vec![settings_row(
                    "Clear cache",
                    "Free up space by deleting temporary files. Your saved files are not affected.",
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
                                super::toast::success(cx, "Cache cleared");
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
        preset_custom_input: Entity<InputState>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let danger = tokens.danger();
        let s_tab = self.state.clone();
        let s_go_out = self.state.clone();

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
            .child(
                Button::new("set-new-contract")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .start_content(CompressoIcon::new(CompressoIconName::Plus).size(15.0).color(fg))
                    .label("New from contract"),
            );

        let action_icons = |is_default: bool| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    CompressoIcon::new(CompressoIconName::Star)
                        .size(16.0)
                        .color(if is_default { primary } else { muted }),
                )
                .child(CompressoIcon::new(CompressoIconName::Copy).size(15.0).color(muted))
                .child(CompressoIcon::new(CompressoIconName::Terminal).size(15.0).color(muted))
                .child(
                    CompressoIcon::new(CompressoIconName::Trash)
                        .size(15.0)
                        .color(if is_default {
                            rgba(243, 18, 96, 0.35)
                        } else {
                            danger
                        }),
                )
        };

        let std_row = div()
            .w_full()
            .py(px(14.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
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
                    .child(action_icons(true)),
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
                                cx.notify();
                            });
                        }),
                    ),
            );

        let custom_row = div()
            .w_full()
            .py(px(14.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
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
                            .child(TextInput::new("set-preset-name-custom", preset_custom_input)),
                    )
                    .child(action_icons(false)),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child("MP4 · Quality 75% · 1080p · Metadata removed"),
            )
            .child(
                div().w(px(240.0)).child(
                    Select::new(
                        "set-preset-loc",
                        vec![
                            SelectOption::new("standard", "Same as the Standard preset"),
                            SelectOption::new("sameFolder", "Same folder as original"),
                            SelectOption::new("ask", "Ask every time"),
                        ],
                    )
                    .label("Save location")
                    .selected_value("standard"),
                ),
            );

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(header)
            .child(std_row)
            .child(Divider::horizontal())
            .child(custom_row)
            .into_any_element()
    }

    fn render_drop_zone(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let s_auto = self.state.clone();
        let s_clip = self.state.clone();
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(settings_section(
                "Compression",
                None,
                tokens,
                vec![settings_row(
                    "Compress automatically",
                    "Compress media as soon as it is added to the drop zone, one at a time, and save it to the save location of its preset.",
                    false,
                    tokens,
                    Switch::new("set-dz-auto")
                        .checked(st.drop_auto_compress)
                        .on_change(move |v, _w, cx| {
                            s_auto.update(cx, |s, cx| {
                                s.drop_auto_compress = v;
                                cx.notify();
                            });
                        }),
                )],
            ))
            .child(settings_section(
                "Clipboard",
                None,
                tokens,
                vec![settings_row(
                    "Watch clipboard",
                    "Add media you copy, such as files or images from a browser, to the drop zone in the menu bar.",
                    false,
                    tokens,
                    Switch::new("set-dz-clip")
                        .checked(st.drop_watch_clipboard)
                        .on_change(move |v, _w, cx| {
                            s_clip.update(cx, |s, cx| {
                                s.drop_watch_clipboard = v;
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
        let s_wf = self.state.clone();

        let preset_opts = || {
            vec![
                SelectOption::new("standard", "Default (Standard)"),
                SelectOption::new("web", "Fast Web 1080p"),
            ]
        };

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
                                    .child("photos"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child("/Users/niraj/Downloads/photos"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                CompressoIcon::new(CompressoIconName::FileExplorer)
                                    .size(18.0)
                                    .color(fg),
                            )
                            .child(
                                Switch::new("set-wf-en")
                                    .checked(st.watch_folder_enabled)
                                    .on_change(move |v, _w, cx| {
                                        s_wf.update(cx, |s, cx| {
                                            s.watch_folder_enabled = v;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Button::new("set-wf-del")
                                    .icon_only()
                                    .size(ButtonSize::Sm)
                                    .variant(ButtonVariant::Flat)
                                    .color(ButtonColor::Danger)
                                    .icon(CompressoIconName::Trash, 16.0),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .grid()
                    .grid_cols(2)
                    .gap(px(12.0))
                    .child(
                        Select::new("set-wf-vid", preset_opts())
                            .label("Videos")
                            .selected_value("standard"),
                    )
                    .child(
                        Select::new("set-wf-img", preset_opts())
                            .label("Images")
                            .selected_value("standard"),
                    )
                    .child(
                        Select::new("set-wf-aud", preset_opts())
                            .label("Audio")
                            .selected_value("standard"),
                    )
                    .child(
                        Select::new("set-wf-doc", preset_opts())
                            .label("Documents")
                            .selected_value("standard"),
                    ),
            )
            .into_any_element();

        settings_section(
            "Folders",
            None,
            tokens,
            vec![
                settings_row(
                    "Watch a folder",
                    "New media added to these folders, such as screen recordings or downloads, is compressed automatically.",
                    false,
                    tokens,
                    Button::new("set-add-watch")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Flat)
                        .label("Add folder"),
                ),
                folder_entry,
            ],
        )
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
                .py(px(12.0))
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
                                .size(15.0)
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
            .child(div().text_size(px(13.5)).text_color(fg).child("Usage"))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child("Add files or folders after the command. Media is compressed with the default presets unless a preset is chosen. To see every option, run compresso --help."),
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
                        .label("View Examples")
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
            .child(div().text_size(px(13.5)).text_color(fg).child("MCP server"))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child("AI agents, such as Claude, can compress media with your presets. Add this server to the MCP settings of the agent."),
            )
            .child(code_block(
                "mcp",
                "{\n  \"mcpServers\": {\n    \"compresso\": { \"command\": \"compresso\", \"args\": [\"mcp\"] }\n  }\n}",
            ))
            .into_any_element();

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(settings_section(
                "Terminal",
                None,
                tokens,
                vec![
                    settings_row(
                        "Terminal command",
                        "Compress media from a terminal with the compresso command, using your presets and output settings. Installing it asks for your password. It is installed. Open a new terminal window to use it.",
                        false,
                        tokens,
                        Button::new("set-cli-toggle")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label(if st.cli_installed { "Remove" } else { "Install" })
                            .on_click(move |_ev, _w, cx| {
                                s_cli.update(cx, |s, cx| {
                                    s.cli_installed = !s.cli_installed;
                                    cx.notify();
                                });
                            }),
                    ),
                    usage_block,
                ],
            ))
            .child(settings_section("AI Agents", None, tokens, vec![mcp_block]))
            .into_any_element()
    }

    fn render_history(
        &self,
        tokens: &ThemeTokens,
        history_search_input: Entity<InputState>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        let success_fg = tokens.success_flat_text();

        let stat_cell = |label: &'static str, value: AnyElement, right_border: bool| {
            let mut c = div()
                .flex_1()
                .px(px(12.0))
                .py(px(10.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(11.0)).text_color(muted).child(label))
                .child(value);
            if right_border {
                c = c.border_r_1().border_color(border);
            }
            c
        };

        let stats_strip = div()
            .w_full()
            .rounded(px(10.0))
            .border_1()
            .border_color(border)
            .flex()
            .flex_row()
            .child(stat_cell(
                "Space saved",
                AnimatedNumber::new("set-hist-saved", 3.79, |v| format!("{v:.2} GB"))
                    .font_size(15.0)
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                "Files compressed",
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child("66")
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                "Original size",
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child("4.1 GB")
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                "Compressed size",
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child("311 MB")
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                "Average reduction",
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child("92%")
                    .into_any_element(),
                false,
            ));

        let rows_data = [
            ("export-2026-12-09.mov", "Dec 9, 2026 at 11:12 AM · Main window · Standard", "161 kB to 15.8 kB", "90% smaller"),
            ("YCpeT9yFpQ_o9j4m00vKx.png", "Dec 7, 2026 at 1:51 PM · Main window · Standard", "12.9 MB to 693 kB", "95% smaller"),
            ("1206(1).mov", "Dec 6, 2026 at 11:05 PM · Main window · Standard", "88.6 MB to 19.3 MB", "78% smaller"),
            ("export.mp4", "Dec 6, 2026 at 9:31 PM · Main window · Standard", "48.1 MB to 6.86 MB", "86% smaller"),
            ("1205.mov", "Dec 5, 2026 at 7:51 PM · Main window · Standard", "66.8 MB to 17.3 MB", "74% smaller"),
        ];

        let mut table = div().w_full().flex().flex_col();
        for (i, (name, meta, sizes, pct)) in rows_data.into_iter().enumerate() {
            if i > 0 {
                table = table.child(Divider::horizontal());
            }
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
                            .gap(px(10.0))
                            .child(CompressoIcon::new(CompressoIconName::Redo).size(15.0).color(muted))
                            .child(
                                CompressoIcon::new(CompressoIconName::FileExplorer)
                                    .size(15.0)
                                    .color(muted),
                            )
                            .child(
                                CompressoIcon::new(CompressoIconName::ExternalLink)
                                    .size(15.0)
                                    .color(muted),
                            ),
                    ),
            );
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
                            .child(TextInput::new("set-hist-search", history_search_input)),
                    )
                    .child(
                        Button::new("set-hist-clear")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .color(ButtonColor::Danger)
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Trash)
                                    .size(15.0)
                                    .color(tokens.danger_flat_text()),
                            )
                            .label("Clear history"),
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
                                    .child("Compress any image/video into a tiny size."),
                            ),
                    ),
            )
            .child(settings_section(
                "About",
                None,
                tokens,
                vec![
                    settings_row(
                        "Version 5.0.0",
                        "You are on the latest version.",
                        false,
                        tokens,
                        Button::new("set-about-check")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label("Check for updates"),
                    ),
                    settings_row(
                        "Changelog",
                        "What's new in every version of CompressO?",
                        false,
                        tokens,
                        Button::new("set-about-changelog")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label("View changelog")
                            .end_content(
                                CompressoIcon::new(CompressoIconName::ExternalLink)
                                    .size(16.0)
                                    .color(fg),
                            ),
                    ),
                    settings_row(
                        "Website",
                        "Downloads, features and documentation.",
                        false,
                        tokens,
                        div()
                            .text_size(px(13.0))
                            .child(SettingLink::new("set-about-web", "compresso.codeforreal.com")),
                    ),
                    settings_row(
                        "Free and open-source",
                        "Licensed under AGPL-3.0",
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
                            .child(SettingLink::new("set-about-gh", "GitHub")),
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
                        .child("Made with")
                        .child(
                            CompressoIcon::new(CompressoIconName::LowResHeart)
                                .size(14.0)
                                .color(primary),
                        )
                        .child("in public by Code For Real ⚡")
                        .into_any_element(),
                ],
            ))
            .into_any_element()
    }

    fn render_credits(&self, tokens: &ThemeTokens) -> AnyElement {
        let credits = [
            (
                "FFmpeg & FFprobe",
                "Copyright © 2000-2024 Fabrice Bellard, et al.\nLicensed under GPL v2+, LGPL v2.1+",
                true,
            ),
            (
                "pngquant",
                "Copyright © 2009-2024 Kornel Lesiński\nLicensed under GPL v3+",
                true,
            ),
            (
                "jpegoptim",
                "Copyright © 1996-2024 Timo Kokkonen\nLicensed under GPL v3+",
                false,
            ),
            (
                "gifski",
                "Copyright © 2019-2024 ImageOptim LLC, Kornel Lesiński\nLicensed under AGPL v3+",
                true,
            ),
        ];

        let mut rows: Vec<AnyElement> = vec![settings_row(
            "Open-source tools",
            "CompressO would not be possible without these incredible open-source tools and libraries.",
            false,
            tokens,
            div(),
        )];

        for (idx, (name, desc, has_web)) in credits.into_iter().enumerate() {
            let mut links = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .text_size(px(13.0));
            if has_web {
                links = links.child(SettingLink::new(
                    ElementId::Name(format!("cred-web-{idx}").into()),
                    "Website",
                ));
            }
            links = links.child(SettingLink::new(
                ElementId::Name(format!("cred-gh-{idx}").into()),
                "GitHub",
            ));
            rows.push(settings_row(name, desc, false, tokens, links));
        }

        rows.push(settings_row(
            "Third-party notices",
            "Complete third-party notices and licenses.",
            false,
            tokens,
            div()
                .text_size(px(13.0))
                .child(SettingLink::new("cred-notices", "View")),
        ));

        settings_section("Credits", None, tokens, rows)
    }
}
