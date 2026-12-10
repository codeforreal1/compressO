//! CompressO Settings Modal (`src/routes/(root)/ui/app-settings/Setting.tsx` +
//! `SettingsLayout.tsx` + all 9 pages).
//!
//! Built 100% on CompressO's GPUI component library (`Modal`, `Button`, `Switch`, `Select`,
//! `Slider`, `TextInput`, `ThemeSwitcher`, `ColorPicker`, `Divider`, `Badge`, `Tooltip`,
//! `InfoTooltip`, `Card`, `Code`, `SettingLink`, `AnimatedLabel`, `AnimatedNumber`).

use std::cell::Cell;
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
use super::card::{Card, CardBody};
use super::code::{Code, CodeColor};
use super::color_picker::ColorPicker;
use super::divider::Divider;
use super::glass::glass_border;
use super::icons::{CompressoIcon, CompressoIconName};
use super::input::TextInput;
use super::link::SettingLink;
use super::modal::{Modal, ModalMotion};
use super::motion::{anim, PANEL_MS, SMOOTH_MS};
use super::select::{Select, SelectOption};
use super::slider::Slider;
use super::switch::Switch;
use super::theme_switcher::{ThemePreference, ThemeSwitcher};
use super::tokens::{
    rgb, rgba, ThemeTokens, UiAccent, DEFAULT_PRIMARY_RGB, WHITE1, ZINC_300, ZINC_500, ZINC_700,
    ZINC_800,
};
use super::tooltip::{Tooltip, TooltipPlacement};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    // Drop Zone
    pub drop_auto_compress: bool,
    pub drop_video_preset: SharedString,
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
            skip_larger: true,
            replace_original: false,
            copy_to_clipboard: false,
            copy_batch_to_clipboard: true,
            confirm_clear_cache: false,
            drop_auto_compress: true,
            drop_video_preset: "standard".into(),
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
                    .placeholder("{name}_compressed")
                    .default_value("{name}_compressed")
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
            let groups: [(&'static str, &[SettingsPageId]); 2] = [
                ("Settings", SettingsPageId::SETTINGS_GROUP),
                ("CompressO", SettingsPageId::APP_GROUP),
            ];
            for (g_idx, (group_title, pages)) in groups.into_iter().enumerate() {
                let mut group_el = div()
                    .w_full()
                    .mt(px(if g_idx == 0 { 14.0 } else { 20.0 }))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(12.0))
                            .mb(px(4.0))
                            .text_size(px(11.5))
                            .text_color(rgb(ZINC_500.0, ZINC_500.1, ZINC_500.2))
                            .child(group_title),
                    );

                for &page in pages {
                    let is_selected = st.page == page;
                    let st_sel = self.state.clone();
                    let icon_col = if is_selected { fg } else { inactive_nav_fg };

                    let mut btn = div()
                        .id(ElementId::Name(format!("set-nav-{}", page.label()).into()))
                        .w_full()
                        .px(px(12.0))
                        .py(px(6.0))
                        .my(px(2.0))
                        .rounded(px(8.0))
                        .border_1()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .text_size(px(13.5))
                        .cursor_default()
                        .child(CompressoIcon::new(page.icon()).size(18.0).color(icon_col))
                        .child(div().flex_1().child(page.label()));

                    if page == SettingsPageId::About && st.has_new_version {
                        btn = btn.child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(primary));
                    }

                    if is_selected {
                        btn = btn
                            .bg(active_nav_bg)
                            .border_color(glass_border(tokens.dark))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg);
                        if !tokens.dark {
                            btn = btn.shadow(vec![
                                BoxShadow::new(px(0.0), px(1.0), rgba(0, 0, 0, 0.08))
                                    .blur_radius(px(3.0)),
                            ]);
                        }
                    } else {
                        btn = btn
                            .border_color(rgba(0, 0, 0, 0.0))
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
        let page_content = self.render_page(st.page, &st, &tokens, template_input);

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
    ) -> AnyElement {
        match page {
            SettingsPageId::General => self.render_general(st, tokens),
            SettingsPageId::Output => self.render_output(st, tokens, template_input),
            SettingsPageId::Presets => self.render_presets(tokens),
            SettingsPageId::DropZone => self.render_drop_zone(st, tokens),
            SettingsPageId::WatchedFolders => self.render_watched_folders(tokens),
            SettingsPageId::CommandLine => self.render_command_line(tokens),
            SettingsPageId::History => self.render_history(tokens),
            SettingsPageId::About => self.render_about(st, tokens),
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
                            SelectOption::new("es", "Español"),
                            SelectOption::new("fr", "Français"),
                            SelectOption::new("de", "Deutsch"),
                            SelectOption::new("ja", "日本語"),
                            SelectOption::new("ko", "한국어"),
                            SelectOption::new("zh-CN", "简体中文"),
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
                            .child(TextInput::new("set-out-tpl", template_input)),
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
                        "Recreate nested subfolders when saving a dropped directory",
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
                        "Keep outputs in cache instead of auto-saving if larger than the source",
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
                        "Move original files to the Trash after saving compressed outputs",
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
                    "Delete temporary thumbnails and unsaved compressed outputs",
                    false,
                    tokens,
                    Button::new("set-out-clear")
                        .size(ButtonSize::Sm)
                        .variant(if st.confirm_clear_cache {
                            ButtonVariant::Solid
                        } else {
                            ButtonVariant::Flat
                        })
                        .color(if st.confirm_clear_cache {
                            ButtonColor::Danger
                        } else {
                            ButtonColor::Default
                        })
                        .start_content(AnimatedLabel::new(
                            "set-out-clear-lbl",
                            if st.confirm_clear_cache {
                                "Clear now"
                            } else {
                                "Clear cache"
                            },
                        ))
                        .on_click(move |_ev, _w, cx| {
                            s_clr.update(cx, |s, cx| {
                                s.confirm_clear_cache = !s.confirm_clear_cache;
                                cx.notify();
                            });
                        }),
                )],
            ))
            .into_any_element()
    }

    fn render_presets(&self, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let presets = [
            ("Standard", "Default · Video / Image / Audio · Same folder", true),
            ("Web Fast (1080p)", "MP4 H.264 · Quality 75 · AAC 128k", false),
            ("Discord 10 MB", "Target size 9.5 MB · Auto bitrate", false),
            ("HEVC Archive", "MKV H.265 10-bit · Keep HDR & Metadata", false),
        ];

        let mut list = div().flex().flex_col().gap(px(10.0));
        for (name, desc, is_default) in presets {
            list = list.child(
                Card::new().flat().child(
                    CardBody::new().child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(fg)
                                                    .child(name),
                                            )
                                            .children(is_default.then(|| {
                                                Code::new("Default").color(CodeColor::Primary)
                                            })),
                                    )
                                    .child(div().text_size(px(12.0)).text_color(muted).child(desc)),
                            ),
                    ),
                ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child("Presets"),
                    )
                    .child(
                        Button::new("set-new-preset")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Solid)
                            .color(ButtonColor::Primary)
                            .label("New Preset"),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    fn render_drop_zone(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let s_auto = self.state.clone();
        let s_vp = self.state.clone();
        settings_section(
            "Drop Zone",
            Some("macOS menu bar queue"),
            tokens,
            vec![
                settings_row(
                    "Auto-compress dropped files",
                    "Start compressing immediately when files are dropped onto the menu bar icon",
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
                ),
                settings_row(
                    "Default video preset",
                    "Preset applied to videos dropped into the menu bar queue",
                    false,
                    tokens,
                    div().w(px(200.0)).child(
                        Select::new(
                            "set-dz-vp",
                            vec![
                                SelectOption::new("standard", "Standard"),
                                SelectOption::new("web", "Web Fast (1080p)"),
                                SelectOption::new("discord", "Discord 10 MB"),
                            ],
                        )
                        .selected_value(st.drop_video_preset.clone())
                        .on_change(move |v, _w, cx| {
                                s_vp.update(cx, |s, cx| {
                                    s.drop_video_preset = v;
                                    cx.notify();
                                });
                            }),
                    ),
                ),
            ],
        )
    }

    fn render_watched_folders(&self, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child("Watched Folders"),
                    )
                    .child(
                        Button::new("set-add-watch")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Solid)
                            .color(ButtonColor::Primary)
                            .label("Add Folder"),
                    ),
            )
            .child(
                Card::new().flat().child(
                    CardBody::new().child(
                        div()
                            .py(px(18.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                CompressoIcon::new(CompressoIconName::WatchedFolder)
                                    .size(28.0)
                                    .color(muted),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child("No watched folders yet"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child("New files added to watched folders are compressed automatically."),
                            ),
                    ),
                ),
            )
            .into_any_element()
    }

    fn render_command_line(&self, tokens: &ThemeTokens) -> AnyElement {
        settings_section(
            "Command Line & MCP",
            None,
            tokens,
            vec![
                settings_row(
                    "CLI Binary",
                    "Run CompressO directly from your terminal using compresso",
                    false,
                    tokens,
                    Code::new("compresso compress video.mp4").color(CodeColor::Primary),
                ),
                settings_row(
                    "MCP Server for AI Agents",
                    "Expose compress, list_presets, and watched-folder tools over stdio MCP",
                    false,
                    tokens,
                    Code::new("compresso mcp").color(CodeColor::Success),
                ),
            ],
        )
    }

    fn render_history(&self, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let items = [
            ("demo_recording.mov", "148.2 MB → 26.4 MB", "82% saved"),
            ("hero_screenshot.png", "8.4 MB → 1.9 MB", "77% saved"),
            ("podcast_master.wav", "64.0 MB → 9.2 MB", "86% saved"),
        ];

        let mut list = div().flex().flex_col().gap(px(8.0));
        for (name, sizes, pct) in items {
            list = list.child(
                Card::new().flat().child(
                    CardBody::new().child(
                        div()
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
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(fg)
                                            .child(name),
                                    )
                                    .child(div().text_size(px(11.5)).text_color(muted).child(sizes)),
                            )
                            .child(Code::new(pct).color(CodeColor::Success)),
                    ),
                ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(12.0)).text_color(muted).child("Total Space Saved"))
                            .child(AnimatedNumber::new("set-hist-total", 183.1, |v| {
                                format!("{v:.1} MB")
                            })),
                    )
                    .child(
                        Button::new("set-hist-clear")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .color(ButtonColor::Danger)
                            .label("Clear History"),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    fn render_about(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let s_upd = self.state.clone();

        div()
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        CompressoIcon::new(CompressoIconName::Compresso)
                            .size(48.0)
                            .color(tokens.primary()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child("CompressO"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child("Native GPUI · Version 5.0.0 · 100% Offline"),
                            ),
                    ),
            )
            .child(settings_section(
                "Updates",
                None,
                tokens,
                vec![
                    settings_row(
                        "Check for updates",
                        "Checks GitHub Releases for newer CompressO builds",
                        false,
                        tokens,
                        Button::new("set-about-check")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label("Check Now"),
                    ),
                    settings_row(
                        "Automatically check for updates",
                        "Check silently in the background when CompressO launches",
                        false,
                        tokens,
                        Switch::new("set-about-auto")
                            .checked(st.auto_check_updates)
                            .on_change(move |v, _w, cx| {
                                s_upd.update(cx, |s, cx| {
                                    s.auto_check_updates = v;
                                    cx.notify();
                                });
                            }),
                    ),
                ],
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(16.0))
                    .text_size(px(12.0))
                    .child(SettingLink::new("set-about-gh", "GitHub Repository").external(true))
                    .child(SettingLink::new("set-about-notes", "Release Notes").external(true)),
            )
            .into_any_element()
    }

    fn render_credits(&self, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let tools = [
            ("FFmpeg", "Bundled video, audio & subtitle engine"),
            ("gifski", "High-quality cross-frame palette GIF encoder"),
            ("pngquant & jpegoptim", "Lossy/lossless PNG and JPEG optimizers"),
            ("GPUI", "GPU-accelerated native Rust UI framework"),
        ];

        let mut list = div().flex().flex_col().gap(px(10.0));
        for (name, desc) in tools {
            list = list.child(
                Card::new().flat().child(
                    CardBody::new().child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(name),
                            )
                            .child(div().text_size(px(12.0)).text_color(muted).child(desc)),
                    ),
                ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child("Open Source Credits"),
            )
            .child(list)
            .into_any_element()
    }
}
