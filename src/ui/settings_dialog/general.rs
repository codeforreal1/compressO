use super::*;
#[cfg(not(target_os = "linux"))]
use gpui_kit::WindowBackgroundAppearance;

impl SettingsDialog {
    pub(super) fn render_general(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let s_lang = self.state.clone();
        let s_theme = self.state.clone();
        let cb_theme = self.on_theme_change.clone();
        let s_acc = self.state.clone();
        let cb_acc = self.on_accent_change.clone();
        #[cfg(not(target_os = "linux"))]
        let s_tint = self.state.clone();
        #[cfg(not(target_os = "linux"))]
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

        let s_scale = self.state.clone();
        let scale_options = std::iter::once(SelectOption::new(
            "auto",
            format!("{} ({}%)", t_or("settings.general.appearance.uiScale.automatic", "Automatic"), crate::ui_scale::detected_percent()),
        ))
        .chain(crate::ui_scale::STEPS.into_iter().map(|p| SelectOption::new(p.to_string(), format!("{p}%"))))
        .collect();

        let appearance_rows = vec![
            settings_row(
                t_or("settings.general.appearance.uiScale.title", "UI scaling"),
                t_or("settings.general.appearance.uiScale.description", "Adjust the size of text and controls."),
                RowKind::Standard,
                tokens,
                div().w(px(200.0)).child(
                    Select::new("set-gen-scale", scale_options)
                        .selected_value(st.ui_scale.map_or_else(|| "auto".into(), |p| p.to_string()))
                        .on_change(move |value, window, cx| {
                            let percent = value.parse::<u16>().ok().filter(|v| crate::ui_scale::STEPS.contains(v));
                            s_scale.update(cx, |s, cx| {
                                s.ui_scale = percent;
                                s.persist_settings();
                                cx.notify();
                            });
                            crate::ui_scale::apply(percent, window, cx);
                        }),
                ),
            ),
            settings_row(
                t_or("settings.general.appearance.language.title", "Language"),
                t_or("settings.general.appearance.language.description", "The language of the app."),
                RowKind::Standard,
                tokens,
                div().w(px(200.0)).child(
                    Select::new("set-gen-lang", lang_options)
                        .selected_value(st.language.clone())
                        .on_change(move |v, _w, cx| {
                            i18n::set_language(&v);
                            cx.set_menus(crate::app::build_native_menus());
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
                RowKind::Standard,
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
                RowKind::Standard,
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
            #[cfg(not(target_os = "linux"))]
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
                    RowKind::Standard,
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
                        RowKind::LastChild,
                        tokens,
                        div().w(px(220.0)).child(
                            Slider::new("set-gen-tint-op")
                                .min(5.0)
                                .max(95.0)
                                .step(5.0)
                                .value(st.tint_opacity.clamp(5.0, 95.0))
                                .value_text(format!("{:.0}%", st.tint_opacity.clamp(5.0, 95.0)))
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
                RowKind::Standard,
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
                    if st.open_at_login { RowKind::Branch } else { RowKind::LastChild },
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
                !cfg!(target_os = "linux") && st.open_at_login,
                settings_row(
                    if cfg!(windows) {
                        t_or("settings.general.startup.openInTrayOnly.title_windows", "Open in the system tray only")
                    } else {
                        t_or("settings.general.startup.openInTrayOnly.title_macos", "Open in the menu bar only")
                    },
                    if cfg!(windows) {
                        t_or("settings.general.startup.openInTrayOnly.description_windows", "Do not show the main window when opened at login. Media can still be compressed from the system tray.")
                    } else {
                        t_or("settings.general.startup.openInTrayOnly.description_macos", "Do not show the main window when opened at login. Media can still be compressed from the menu bar.")
                    },
                    RowKind::LastChild,
                    tokens,
                    Switch::new("set-gen-login-tray")
                        .checked(st.open_in_menu_bar_only)
                        .disabled(!st.show_menu_bar_icon)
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
                    RowKind::Standard,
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
                        RowKind::LastChild,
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
                t_or("settings.general.performance.cpuThreadLimit.title", "CPU thread limit"),
                t_or(
                    "settings.general.performance.cpuThreadLimit.description",
                    "Limits CPU threads separately for decoding, filtering and software encoding. Total CPU usage can vary.",
                ),
                RowKind::Standard,
                tokens,
                div().w(px(220.0)).child({
                    let cur_cores = st.cpu_thread_limit.clamp(1.0, max_cores).round() as usize;
                    let max_i = max_cores.round() as usize;
                    let cpu_label = if cur_cores >= max_i {
                        format!("{} ({max_i})", i18n::t("settings.general.performance.cpuThreadLimit.all"))
                    } else if cur_cores == 1 {
                        "1 core".to_string()
                    } else {
                        format!("{cur_cores} cores")
                    };
                    Slider::new("set-gen-cpu")
                        .min(1.0)
                        .max(max_cores)
                        .step(1.0)
                        .disabled(max_i <= 1)
                        .value(st.cpu_thread_limit.clamp(1.0, max_cores))
                        .value_text(cpu_label)
                        .on_change(move |v, _w, cx| {
                            s_cpu.update(cx, |s, cx| {
                                s.cpu_thread_limit = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        })
                }),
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
                RowKind::Standard,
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
                    RowKind::LastChild,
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
                if !cfg!(target_os = "macos") {
                    t_or("settings.general.tray.title_windows", "System tray")
                } else {
                    t_or("settings.general.tray.title_macos", "Menu bar")
                },
                None,
                tokens,
                vec![settings_row(
                    if !cfg!(target_os = "macos") {
                        t_or("settings.general.tray.showIcon.title_windows", "Show system tray icon")
                    } else {
                        t_or("settings.general.tray.showIcon.title_macos", "Show menu bar icon")
                    },
                    if cfg!(target_os = "linux") {
                        t_or("settings.general.tray.showIcon.description_linux", "On supported desktops, show the Drop Zone in the system tray and keep CompressO running when the main window closes.")
                    } else if cfg!(windows) {
                        t_or("settings.general.tray.showIcon.description_windows", "Show the CompressO icon, the compression progress and the drop zone in the system tray.")
                    } else {
                        t_or("settings.general.tray.showIcon.description_macos", "Show the CompressO icon, the compression progress and the drop zone in the menu bar.")
                    },
                    RowKind::Standard,
                    tokens,
                    Switch::new("set-gen-tray")
                        .checked(st.show_menu_bar_icon)
                        .on_change(move |v, _w, cx| {
                            s_tray.update(cx, |s, cx| {
                                s.show_menu_bar_icon = v;
                                s.persist_settings();
                                crate::app::tray_window::sync_menu_bar_icon(v, cx);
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
                        RowKind::Standard,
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
                        RowKind::Standard,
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
                    RowKind::Standard,
                    tokens,
                    Button::new("set-gen-logs")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Flat)
                        .label(t_or("settings.general.troubleshooting.logFiles.button", "Show log files"))
                        .on_click(|_ev, _w, cx| {
                            if let Err(err) = open_logs_folder() {
                                crate::ui::toast::error(cx, err);
                            }
                        }),
                )],
            ))
            .into_any_element()
    }

}
