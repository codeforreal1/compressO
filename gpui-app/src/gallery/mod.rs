//! Dev-only Unified Component Parity Gallery:
//! `--gallery [button|switch|...] [--theme light|dark] [--accent R,G,B]`
//!
//! Renders a left-sidebar Component Gallery matching `src/dev/ComponentGallery.tsx`
//! 1:1 so every ported component lives in one browsable place for Light/Dark
//! Before/After comparisons.

pub mod button;
pub mod composites;
pub mod feedback;
pub mod input;
pub mod overlays;
mod progress;
mod batch;
pub mod select;
pub mod slider;
pub mod switch;
pub mod tabs;
pub mod timeline;
pub mod utilities;

use gpui_kit::component::{Root, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::{
    actions, div, point, px, size, AnyElement, Bounds, Context, Entity, FocusHandle, FontWeight,
    IntoElement, KeyBinding, Render, TaskExt, TitlebarOptions, Window, WindowBounds, WindowOptions,
};

use crate::ui::glass::glass_border;
use crate::ui::tokens::{
    rgb, rgba, ThemeTokens, DEFAULT_PRIMARY_RGB, ZINC_100, ZINC_50, ZINC_600, ZINC_900,
};
use crate::ui::{
    Button, CompressoAssets, SettingsDialog, SettingsState, SettingsTriggerButton, ThemePreference,
    UiAccent,
};

actions!(gallery_settings, [OpenSettings, CloseSettings]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryItem {
    Button,
    Switch,
    Slider,
    Tabs,
    Input,
    Select,
    Feedback,
    Progress,
    Overlays,
    Composites,
    Timeline,
    Utilities,
}

impl GalleryItem {
    pub const ALL: &'static [Self] = &[
        Self::Button,
        Self::Switch,
        Self::Slider,
        Self::Tabs,
        Self::Input,
        Self::Select,
        Self::Feedback,
        Self::Progress,
        Self::Overlays,
        Self::Composites,
        Self::Timeline,
        Self::Utilities,
    ];

    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "switch" => Self::Switch,
            "slider" => Self::Slider,
            "tabs" | "toggle" | "gliding" => Self::Tabs,
            "input" | "inputs" | "textinput" | "numberinput" => Self::Input,
            "select" => Self::Select,
            "batch" | "progress" | "compression" => Self::Progress,
            "feedback" | "card" | "spinner" | "badge" | "tooltip" | "toast" => {
                Self::Feedback
            }
            "overlays" | "overlay" | "modal" | "dialog" | "alert" | "dropdown" | "popover"
            | "accordion" => Self::Overlays,
            "composites" | "composite" | "checkbox" | "textarea" | "stepper" | "unit"
            | "togglesection" | "code" | "shortcut" => Self::Composites,
            "timeline" | "trim" | "trimmer" | "waveform" => Self::Timeline,
            "utilities" | "util" | "dashed" | "theme" | "color" | "scroll" | "link" => {
                Self::Utilities
            }
            _ => Self::Button,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Switch => "switch",
            Self::Slider => "slider",
            Self::Tabs => "tabs",
            Self::Input => "input",
            Self::Select => "select",
            Self::Feedback => "feedback",
            Self::Progress => "progress",
            Self::Overlays => "overlays",
            Self::Composites => "composites",
            Self::Timeline => "timeline",
            Self::Utilities => "utilities",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Button => "Button",
            Self::Switch => "Switch",
            Self::Slider => "Slider",
            Self::Tabs => "Tabs & Toggle",
            Self::Input => "Inputs",
            Self::Select => "Select",
            Self::Feedback => "Feedback & Display",
            Self::Progress => crate::i18n::t("nativeUi.compressionProgress.title"),
            Self::Overlays => "Overlays & Dialogs",
            Self::Composites => "Settings Composites",
            Self::Timeline => "Video Timeline",
            Self::Utilities => "Utilities",
        }
    }
}

#[derive(Debug, Clone)]
pub struct GalleryOpts {
    pub component: GalleryItem,
    batch_selected: bool,
    pub dark: bool,
    pub accent: (u8, u8, u8),
    pub open_settings: bool,
    native_popup: bool,
}

/// Parse `--gallery [name] [--theme light|dark] [--accent R,G,B]` from args.
pub fn parse_args() -> Option<GalleryOpts> {
    let args: Vec<String> = std::env::args().collect();
    let idx = args.iter().position(|a| a == "--gallery")?;
    let next_arg = args.get(idx + 1).map(String::as_str);
    let open_settings = matches!(
        next_arg.map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("settings" | "setting")
    );
    let component = match next_arg {
        Some(name) if !name.starts_with("--") => GalleryItem::from_name(name),
        _ => GalleryItem::Button,
    };
    let mut dark = true;
    let mut accent = DEFAULT_PRIMARY_RGB;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--theme" {
            if let Some(t) = args.get(i + 1) {
                dark = t != "light";
            }
            i += 2;
            continue;
        }
        if args[i] == "--accent" {
            if let Some(raw) = args.get(i + 1) {
                let parts: Vec<u8> = raw
                    .split(|c| c == ',' || c == ' ')
                    .filter_map(|s| s.trim().parse::<u8>().ok())
                    .collect();
                if parts.len() == 3 {
                    accent = (parts[0], parts[1], parts[2]);
                }
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    Some(GalleryOpts {
        native_popup: args.iter().any(|arg| arg == "--native-popup"),
        batch_selected: next_arg.is_some_and(|s| s.eq_ignore_ascii_case("batch")),
        component,
        dark,
        accent,
        open_settings,
    })
}

/// Shared card container used by every component gallery section.
pub fn section_card(tokens: &ThemeTokens, title: &'static str) -> gpui_kit::Div {
    let surface_bg = if tokens.dark {
        rgba(ZINC_900.0, ZINC_900.1, ZINC_900.2, 0.60)
    } else {
        rgba(ZINC_50.0, ZINC_50.1, ZINC_50.2, 0.60)
    };
    div()
        .w_full()
        .rounded(px(12.0))
        .border_1()
        .border_color(tokens.border())
        .bg(surface_bg)
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .font_family("Poppins")
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(12.0))
                .text_color(tokens.muted_foreground())
                .child(title),
        )
}

pub struct ComponentGalleryView {
    pub active: GalleryItem,
    pub dark: bool,
    pub accent: (u8, u8, u8),
    pub button_clicks: usize,
    progress: progress::Playback,
    batch: batch::Playback,
    blur_preview: Option<std::path::PathBuf>,
    batch_selected: bool,
    pub switch_state: switch::SwitchGalleryState,
    pub slider_state: slider::SliderGalleryState,
    pub tabs_state: tabs::TabsGalleryState,
    pub input_state: input::InputGalleryState,
    pub select_state: select::SelectGalleryState,
    pub settings_state: Entity<SettingsState>,
    pub focus_handle: FocusHandle,
}

impl ComponentGalleryView {
    pub fn new(
        active: GalleryItem,
        batch_selected: bool,
        dark: bool,
        accent: (u8, u8, u8),
        open_settings: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let toast_store = crate::ui::toast::init(cx);
        cx.observe(&toast_store, |_, _, cx| cx.notify()).detach();
        let mut loaded_settings = SettingsState::load_from_disk(open_settings);
        let effective_dark = if open_settings {
            !matches!(loaded_settings.theme_pref, ThemePreference::Light)
        } else {
            loaded_settings.theme_pref = if dark {
                ThemePreference::Dark
            } else {
                ThemePreference::Light
            };
            loaded_settings.accent_rgb = accent;
            dark
        };
        let effective_accent = loaded_settings.accent_rgb;
        UiAccent::set(cx, effective_accent);
        crate::theme::apply_mode(
            cx,
            if effective_dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
        );
        let settings_state = cx.new(|_cx| loaded_settings);
        // Optional companion built with node gpui-app/gallery-blur/build.mjs.
        let preview = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("gallery-blur/target/debug")
            .join(format!("compresso-gallery-blur{}", std::env::consts::EXE_SUFFIX));
        Self {
            active,
            batch_selected,
            dark: effective_dark,
            accent: effective_accent,
            button_clicks: 0,
            progress: progress::Playback::default(),
            batch: batch::Playback::default(),
            blur_preview: (cfg!(any(target_os = "macos", target_os = "windows")) && preview.is_file()).then_some(preview),
            switch_state: switch::SwitchGalleryState::default(),
            slider_state: slider::SliderGalleryState::default(),
            tabs_state: tabs::TabsGalleryState::default(),
            input_state: input::InputGalleryState::new(window, cx),
            select_state: select::SelectGalleryState::default(),
            settings_state,
            focus_handle,
        }
    }

    fn restart_demo(&mut self) {
        if self.batch_selected {
            self.batch = batch::Playback::default();
        } else {
            self.progress.restart();
        }
    }

    fn compression_progress(
        &self,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::i18n::t;
        use crate::ui::{TabItem, Tabs};

        let entity = cx.entity().downgrade();
        let tabs = Tabs::new(
            "gallery-compression-tabs",
            vec![
                TabItem::new("single", t("nativeUi.compressionProgress.single")),
                TabItem::new("batch", t("nativeUi.compressionProgress.batch")),
            ],
        )
        .full_width()
        .tab_height(28.)
        .font_size(12.)
        .selected_key(if self.batch_selected { "batch" } else { "single" })
        .on_change(move |key, _, cx| {
            let _ = entity.update(cx, |this, cx| {
                let batch = key.as_ref() == "batch";
                if this.batch_selected != batch {
                    this.batch_selected = batch;
                    this.restart_demo();
                    cx.notify();
                }
            });
        });
        let demo = if self.batch_selected {
            batch::render(self, tokens, window, cx)
        } else {
            progress::render(self, tokens, window, cx)
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div().flex().justify_center().items_center().gap(px(10.))
                    .child(div().w(px(240.)).child(tabs))
                    .when_some(self.blur_preview.clone().filter(|_| self.batch_selected), |row, path| {
                        row.child(Button::new("batch-blur-preview").sm().flat()
                            .label(t("nativeUi.compressionProgress.blur"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let result = std::process::Command::new(&path)
                                    .arg(crate::i18n::language())
                                    .arg(if this.dark { "dark" } else { "light" })
                                    .spawn();
                                match result {
                                    Ok(mut child) => {
                                        std::thread::spawn(move || { let _ = child.wait(); });
                                    }
                                    Err(error) => crate::ui::toast::error(cx, error.to_string()),
                                }
                            })))
                    }),
            )
            .child(demo)
            .into_any_element()
    }

    fn render_sidebar(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let mut nav = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .px(px(10.0))
                    .py(px(8.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(12.0))
                    .text_color(tokens.muted_foreground())
                    .child("COMPONENTS"),
            );

        for &item in GalleryItem::ALL {
            let selected = item == self.active;
            let active_bg = if tokens.dark {
                rgb(ZINC_900.0, ZINC_900.1, ZINC_900.2)
            } else {
                rgb(ZINC_100.0, ZINC_100.1, ZINC_100.2)
            };
            let hover_bg = if tokens.dark {
                rgba(255, 255, 255, 0.04)
            } else {
                rgba(ZINC_100.0, ZINC_100.1, ZINC_100.2, 0.60)
            };
            let inactive_text = if tokens.dark {
                tokens.muted_foreground()
            } else {
                rgb(ZINC_600.0, ZINC_600.1, ZINC_600.2)
            };

            let mut btn = div()
                .id(format!("gallery-nav-{}", item.id()))
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .text_size(px(14.0))
                .cursor_default()
                .on_click(cx.listener(move |this, _e, _w, cx| {
                    if item == GalleryItem::Progress && this.active != item {
                        this.restart_demo();
                    }
                    this.active = item;
                    cx.notify();
                }))
                .child(item.label());

            if selected {
                btn = btn
                    .bg(active_bg)
                    .border_color(glass_border(tokens.dark))
                    .text_color(tokens.foreground())
                    .font_weight(FontWeight::MEDIUM);
            } else {
                btn = btn
                    .border_color(rgba(0, 0, 0, 0.0))
                    .text_color(inactive_text)
                    .font_weight(FontWeight::NORMAL)
                    .hover(move |s| s.bg(hover_bg));
            }
            nav = nav.child(btn);
        }

        div()
            .w(px(210.0))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(tokens.border())
            .p(px(12.0))
            .flex()
            .flex_col()
            .justify_between()
            .child(nav)
            .child(
                div()
                    .pt(px(12.0))
                    .border_t_1()
                    .border_color(tokens.border())
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child({
                        let st_open = self.settings_state.clone();
                        SettingsTriggerButton::new(self.settings_state.read(cx).has_new_version)
                            .on_open(move |_w, cx| {
                                st_open.update(cx, |s, cx| {
                                    s.is_open = true;
                                    cx.notify();
                                });
                            })
                    })
                    .child(
                        div().flex_1().child(
                            Button::new("gal-toggle-theme")
                                .full_width()
                                .sm()
                                .flat()
                                .label(if self.dark { "Light" } else { "Dark" })
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    this.dark = !this.dark;
                                    crate::theme::apply_mode(
                                        cx,
                                        if this.dark {
                                            ThemeMode::Dark
                                        } else {
                                            ThemeMode::Light
                                        },
                                    );
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(
                        div().flex_1().child(
                            Button::new("gal-toggle-accent")
                                .full_width()
                                .sm()
                                .flat()
                                .label("Accent")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    this.accent = if this.accent == DEFAULT_PRIMARY_RGB {
                                        (127, 70, 226)
                                    } else {
                                        DEFAULT_PRIMARY_RGB
                                    };
                                    UiAccent::set(cx, this.accent);
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for ComponentGalleryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = ThemeTokens::new(self.dark, self.accent);
        let content = match self.active {
            GalleryItem::Progress => self.compression_progress(&tokens, window, cx),
            GalleryItem::Button => button::render_section(self, &tokens, cx),
            GalleryItem::Switch => switch::render_section(self, &tokens, cx),
            GalleryItem::Slider => slider::render_section(self, &tokens, cx),
            GalleryItem::Tabs => tabs::render_section(self, &tokens, cx),
            GalleryItem::Input => input::render_section(self, &tokens, cx),
            GalleryItem::Select => select::render_section(self, &tokens, cx),
            GalleryItem::Feedback => feedback::render_feedback_section(&tokens, window, cx),
            GalleryItem::Overlays => overlays::render_overlays_section(&tokens, window, cx),
            GalleryItem::Composites => composites::render_composites_section(&tokens, window, cx),
            GalleryItem::Timeline => timeline::render_timeline_section(&tokens, window, cx),
            GalleryItem::Utilities => utilities::render_utilities_section(&tokens, window, cx),
        };

        let view_entity_theme = cx.entity().clone();
        let view_entity_accent = cx.entity().clone();

        let root = div()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &OpenSettings, _w, cx| {
                this.settings_state.update(cx, |s, cx| {
                    s.is_open = !s.is_open;
                    cx.notify();
                });
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseSettings, _w, cx| {
                if this.settings_state.read(cx).is_open {
                    this.settings_state.update(cx, |s, cx| {
                        s.is_open = false;
                        cx.notify();
                    });
                    cx.notify();
                }
            }))
            .relative()
            .w_full()
            .h_full()
            .bg(tokens.canvas())
            .child(
                div()
                    .relative()
                    .w_full()
                    .h_full()
                    .bg(tokens.canvas())
                    .text_color(tokens.foreground())
                    .font_family("Poppins")
                    .flex()
                    .flex_row()
                    .child(self.render_sidebar(&tokens, cx))
                    .child(
                        div()
                            .id("gallery-content-scroll")
                            .flex_1()
                            .min_w(px(0.0))
                            .min_h(px(0.0))
                            .overflow_y_scroll()
                            .child(div().p(px(24.0)).child(content)),
                    )
                    .child(
                        SettingsDialog::new(self.settings_state.clone())
                            .on_theme_change(move |next_dark, _w, cx| {
                                view_entity_theme.update(cx, |this, cx| {
                                    this.dark = next_dark;
                                    cx.notify();
                                });
                            })
                            .on_accent_change(move |next_accent, _w, cx| {
                                view_entity_accent.update(cx, |this, cx| {
                                    this.accent = next_accent;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(crate::ui::Toaster::new()),
            );
        root
    }
}

/// Launch the standalone GPUI Component Parity Gallery window.
pub fn run(opts: GalleryOpts) {
    gpui_kit::application()
        .with_assets(CompressoAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.set_global(crate::ui::components::backdrop_blur::FrostedOverlays(true));
            cx.bind_keys([
                KeyBinding::new("cmd-,", OpenSettings, None),
                KeyBinding::new("ctrl-,", OpenSettings, None),
                KeyBinding::new("escape", CloseSettings, None),
            ]);
            crate::ui::fonts::register(cx);
            UiAccent::set(cx, opts.accent);
            crate::theme::apply_mode(
                cx,
                if opts.dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
            );

            let title = format!(
                "CompressO Component Gallery — {} ({})",
                opts.component.label(),
                if opts.dark { "dark" } else { "light" }
            );
            cx.set_global(overlays::NativePopupPreview(opts.native_popup));
            let window_options = WindowOptions {
                is_resizable: !opts.native_popup,
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(120.0), px(80.0)),
                    size(px(1080.0), px(720.0)),
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            let initial_active = opts.component;
            let initial_dark = opts.dark;
            let initial_accent = opts.accent;
            let initial_open_settings = opts.open_settings;
            cx.activate(true);
            gpui_kit::open_window(window_options, cx, move |window, cx| {
                let view = cx.new(|cx| {
                    ComponentGalleryView::new(
                        initial_active,
                        opts.batch_selected,
                        initial_dark,
                        initial_accent,
                        initial_open_settings,
                        window,
                        cx,
                    )
                });
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
