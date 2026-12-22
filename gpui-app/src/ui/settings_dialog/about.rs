use crate::sys::updater::{
    check_for_updates, download_and_install, InstallOutcome, UpdateCheckResult, CURRENT_VERSION,
    RELEASES_TAG_URL,
};

use super::*;

/// Runs a non-blocking update check against `latest.json` on the Tokio runtime
/// and updates `SettingsState` (including the Settings gear / About dot badge).
pub fn trigger_update_check(state: Entity<SettingsState>, silent: bool, cx: &mut gpui_kit::App) {
    {
        let s = state.read(cx);
        if s.update_checking || s.update_installing {
            return;
        }
    }
    state.update(cx, |s, cx| {
        s.update_checking = true;
        cx.notify();
    });

    let (tx, rx) = tokio::sync::oneshot::channel();
    crate::core::host::spawn(async move {
        let res = check_for_updates().await;
        let _ = tx.send(res);
    });

    cx.spawn(async move |cx| {
        let Ok(result) = rx.await else {
            let _ = cx.update(|cx| {
                state.update(cx, |s, cx| {
                    s.update_checking = false;
                    cx.notify();
                });
            });
            return;
        };
        let _ = cx.update(|cx| match result {
            Ok(UpdateCheckResult::Available(info)) => {
                let ver = info.version.clone();
                state.update(cx, |s, cx| {
                    s.available_update = Some(info);
                    s.has_new_version = true;
                    s.update_has_checked = true;
                    s.update_checking = false;
                    cx.notify();
                });
                if !silent {
                    crate::ui::toast::info(
                        cx,
                        t_fmt(
                            "settings.about.newVersion",
                            "Version {{version}} is available.",
                            &[("version", &ver)],
                        ),
                    );
                }
            }
            Ok(UpdateCheckResult::UpToDate { .. }) => {
                state.update(cx, |s, cx| {
                    s.available_update = None;
                    s.has_new_version = false;
                    s.update_has_checked = true;
                    s.update_checking = false;
                    cx.notify();
                });
                if !silent {
                    crate::ui::toast::info(
                        cx,
                        t_or("settings.about.upToDate", "You are on the latest version."),
                    );
                }
            }
            Err(err) => {
                log::warn!("[updater] check failed: {err}");
                state.update(cx, |s, cx| {
                    s.update_checking = false;
                    cx.notify();
                });
                if !silent {
                    crate::ui::toast::error(cx, err);
                }
            }
        });
    })
    .detach();
}

/// Downloads, minisign-verifies, and installs the pending update (or opens the
/// GitHub release page on non-self-updating installs like Linux `.deb`).
pub fn trigger_update_install(state: Entity<SettingsState>, cx: &mut gpui_kit::App) {
    let info = {
        let s = state.read(cx);
        if s.update_installing {
            return;
        }
        match s.available_update.clone() {
            Some(info) => info,
            None => return,
        }
    };

    state.update(cx, |s, cx| {
        s.update_installing = true;
        s.update_progress = 0;
        cx.notify();
    });

    let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<u8>();
    let (done_tx, done_rx) = tokio::sync::oneshot::channel();
    crate::core::host::spawn(async move {
        let res = download_and_install(info, move |pct| {
            let _ = prog_tx.send(pct);
        })
        .await;
        let _ = done_tx.send(res);
    });

    // Forward download progress into SettingsState while the download runs.
    let st_prog = state.clone();
    cx.spawn(async move |cx| {
        while let Some(pct) = prog_rx.recv().await {
            let _ = cx.update(|cx| {
                st_prog.update(cx, |s, cx| {
                    if s.update_progress != pct {
                        s.update_progress = pct;
                        cx.notify();
                    }
                });
            });
        }
    })
    .detach();

    cx.spawn(async move |cx| {
        let Ok(result) = done_rx.await else {
            let _ = cx.update(|cx| {
                state.update(cx, |s, cx| {
                    s.update_installing = false;
                    s.update_progress = 0;
                    cx.notify();
                });
            });
            return;
        };
        let _ = cx.update(|cx| match result {
            Ok(InstallOutcome::Relaunched) => {
                // New version is already spawned; quit cleanly so it takes over.
                cx.quit();
            }
            Ok(InstallOutcome::OpenReleasePage(url)) => {
                state.update(cx, |s, cx| {
                    s.update_installing = false;
                    s.update_progress = 0;
                    cx.notify();
                });
                if let Err(err) = open_url(&url) {
                    crate::ui::toast::error(cx, err);
                }
            }
            Err(err) => {
                log::error!("[updater] install failed: {err}");
                state.update(cx, |s, cx| {
                    s.update_installing = false;
                    s.update_progress = 0;
                    cx.notify();
                });
                crate::ui::toast::error(cx, err);
            }
        });
    })
    .detach();
}

impl SettingsDialog {
    pub(super) fn render_about(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let border = tokens.border();
        let surface_bg = if tokens.dark {
            rgba(39, 39, 42, 0.55)
        } else {
            rgba(244, 244, 245, 0.85)
        };

        let update_desc = if let Some(ref u) = st.available_update {
            t_fmt(
                "settings.about.newVersion",
                "Version {{version}} is available.",
                &[("version", &u.version)],
            )
        } else if st.update_has_checked {
            t_or("settings.about.upToDate", "You are on the latest version.").to_string()
        } else {
            t_or(
                "settings.about.checkDescription",
                "Check if a newer version of CompressO is available.",
            )
            .to_string()
        };

        let st_check = self.state.clone();
        let st_install = self.state.clone();
        let update_btn: AnyElement = if st.available_update.is_some() {
            let label = if st.update_installing {
                format!(
                    "{} ({}%)",
                    t_or("settings.about.updateNow", "Update now"),
                    st.update_progress
                )
            } else {
                t_or("settings.about.updateNow", "Update now").to_string()
            };
            Button::new("set-about-update-now")
                .font_weight(FontWeight::MEDIUM)
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Solid)
                .color(ButtonColor::Primary)
                .disabled(st.update_installing)
                .label(label)
                .on_click(move |_ev, _w, cx| {
                    trigger_update_install(st_install.clone(), cx);
                })
                .into_any_element()
        } else {
            let label = if st.update_checking {
                t_or("common.loading", "Checking…").to_string()
            } else {
                t_or("settings.about.checkForUpdates", "Check for updates").to_string()
            };
            Button::new("set-about-check")
                .font_weight(FontWeight::NORMAL)
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Flat)
                .disabled(st.update_checking)
                .label(label)
                .on_click(move |_ev, _w, cx| {
                    trigger_update_check(st_check.clone(), false, cx);
                })
                .into_any_element()
        };

        let mut about_rows: Vec<AnyElement> = vec![settings_row(
            t_fmt(
                "settings.about.version",
                "Version {{version}}",
                &[("version", CURRENT_VERSION)],
            ),
            update_desc,
            RowKind::Standard,
            tokens,
            update_btn,
        )];

        if let Some(ref u) = st.available_update {
            if let Some(ref notes) = u.notes {
                let trimmed = notes.trim();
                if !trimmed.is_empty() {
                    let release_url = format!("{RELEASES_TAG_URL}/{}", u.version);
                    let mut notes_col = div().flex().flex_col().gap(px(4.0));
                    for line in trimmed.lines() {
                        let l = line.trim();
                        if l.is_empty() {
                            continue;
                        }
                        notes_col = notes_col.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(fg)
                                .child(l.to_string()),
                        );
                    }
                    let notes_card = div()
                        .w_full()
                        .my(px(8.0))
                        .p(px(14.0))
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(border)
                        .bg(surface_bg)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(fg)
                                        .child(t_fmt("settings.about.releaseNotesOnline.title", "{{version}}", &[("version", &u.version)])),
                                )
                                .child(
                                    div().text_size(px(12.0)).child(
                                        SettingLink::new("set-about-release-notes", crate::i18n::t("settings.about.releaseNotesOnline.view"))
                                            .on_click(move |_w, cx| {
                                                if let Err(err) = open_url(&release_url) {
                                                    crate::ui::toast::error(cx, err);
                                                }
                                            }),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .id("set-about-notes-scroll")
                                .max_h(px(160.0))
                                .overflow_y_scroll()
                                .child(notes_col),
                        )
                        .into_any_element();
                    about_rows.push(notes_card);
                }
            }
        }

        about_rows.extend([
            settings_row(
                t_or("settings.about.changelog.title", "Changelog"),
                t_or(
                    "settings.about.changelog.description",
                    "What's new in every version of CompressO?",
                ),
                RowKind::Standard,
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
                        if let Err(err) = open_url("https://compresso.codeforreal.com/changelog") {
                            crate::ui::toast::error(cx, err);
                        }
                    }),
            ),
            settings_row(
                t_or("settings.about.website.title", "Website"),
                t_or(
                    "settings.about.website.description",
                    "Downloads, features and documentation.",
                ),
                RowKind::Standard,
                tokens,
                div().text_size(px(13.0)).child(
                    SettingLink::new("set-about-web", "compresso.codeforreal.com").on_click(
                        |_w, cx| {
                            if let Err(err) = open_url("https://compresso.codeforreal.com") {
                                crate::ui::toast::error(cx, err);
                            }
                        },
                    ),
                ),
            ),
            settings_row(
                t_or("settings.about.openSource.title", "Free and open-source"),
                t_or("settings.about.openSource.license", "Licensed under AGPL-3.0"),
                RowKind::Standard,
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
                        if let Err(err) = open_url("https://github.com/codeforreal1/compressO") {
                            crate::ui::toast::error(cx, err);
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
                .child(
                    SettingLink::new("set-about-cfr", t_or("settings.about.inPublicBy", "in public by Code For Real ⚡")).on_click(|_w, cx| {
                        if let Err(err) = open_url("https://codeforreal.com") {
                            crate::ui::toast::error(cx, err);
                        }
                    }),
                )
                .into_any_element(),
        ]);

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
                                    .child(t_or(
                                        "settings.about.tagline",
                                        "Compress any image/video into a tiny size.",
                                    )),
                            ),
                    ),
            )
            .child(settings_section(
                t_or("settings.pages.about", "About"),
                None,
                tokens,
                about_rows,
            ))
            .into_any_element()
    }

    pub(super) fn render_credits(&self, tokens: &ThemeTokens) -> AnyElement {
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
            RowKind::Standard,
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
                    SettingLink::new(ElementId::Name(format!("cred-web-{idx}").into()), crate::i18n::t("settings.about.website.title"))
                        .on_click(move |_w, cx| {
                            if let Err(err) = open_url(url) {
                                crate::ui::toast::error(cx, err);
                            }
                        }),
                );
            }
            links = links.child(
                SettingLink::new(ElementId::Name(format!("cred-gh-{idx}").into()), "GitHub")
                    .on_click(move |_w, cx| {
                        if let Err(err) = open_url(gh_url) {
                            crate::ui::toast::error(cx, err);
                        }
                    }),
            );
            rows.push(settings_row(name, desc, RowKind::Standard, tokens, links));
        }

        rows.push(settings_row(
            t_or("settings.credits.notices.title", "Third-party notices"),
            t_or(
                "settings.credits.notices.description",
                "Complete third-party notices and licenses.",
            ),
            RowKind::Standard,
            tokens,
            div().text_size(px(13.0)).child(
                SettingLink::new("cred-notices", crate::i18n::t("nativeUi.view")).on_click(|_w, cx| {
                    if let Err(err) =
                        open_url("https://github.com/codeforreal1/compressO/blob/main/THIRD_PARTY_NOTICES.md")
                    {
                        crate::ui::toast::error(cx, err);
                    }
                }),
            ),
        ));

        settings_section(t_or("settings.pages.credits", "Credits"), None, tokens, rows)
    }
}

