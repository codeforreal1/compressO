use crate::sys::updater::{
    check_for_updates, download_update, install_update, PendingUpdate, UpdateCheckResult,
    CURRENT_VERSION, RELEASES_TAG_URL,
};

use super::*;

/// Runs a non-blocking update check against `latest.json` on the Tokio runtime
/// and updates `SettingsState` (including the Settings gear / About dot badge).
pub fn trigger_update_check(state: Entity<SettingsState>, silent: bool, cx: &mut gpui_kit::App) {
    {
        let s = state.read(cx);
        if s.update_checking || !matches!(s.update_phase, UpdatePhase::Idle | UpdatePhase::Failed) {
            return;
        }
    }
    state.update(cx, |s, cx| {
        s.update_phase = UpdatePhase::Idle;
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
            cx.update(|cx| {
                state.update(cx, |s, cx| {
                    s.update_checking = false;
                    cx.notify();
                });
            });
            return;
        };
        cx.update(|cx| match result {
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
                        format!(
                            "{} · {ver}",
                            t_or("settings.about.updateAvailable", "Update available")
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

#[derive(Clone)]
pub enum UpdatePhase {
    Idle,
    Downloading(u8),
    Ready(Arc<PendingUpdate>),
    Restarting,
    Failed,
}

pub struct RestartRequested;
impl gpui_kit::EventEmitter<RestartRequested> for SettingsState {}

pub fn request_restart(state: &Entity<SettingsState>, cx: &mut gpui_kit::App) {
    state.update(cx, |s, cx| {
        if matches!(s.update_phase, UpdatePhase::Ready(_)) {
            cx.emit(RestartRequested);
        }
    });
}

fn ready_text() -> &'static str {
    t_or("update.ready", "Update ready")
}

fn download(state: Entity<SettingsState>, cx: &mut gpui_kit::App) {
    let s = state.read(cx);
    if s.update_checking || !matches!(s.update_phase, UpdatePhase::Idle | UpdatePhase::Failed) {
        return;
    }
    let Some(info) = s.available_update.clone() else {
        return;
    };
    if !info.can_self_install {
        if let Err(err) = open_url(&format!("{RELEASES_TAG_URL}/{}", info.version)) {
            crate::ui::toast::error(cx, err);
        }
        return;
    }
    state.update(cx, |s, cx| {
        s.update_phase = UpdatePhase::Downloading(0);
        cx.notify();
    });
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let task = crate::core::host::spawn(async move {
        download_update(info, move |pct| {
            let _ = tx.send(pct);
        })
        .await
    });
    cx.spawn(async move |cx| {
        // Drain progress before publishing Ready so a late 100% cannot replace Restart.
        while let Some(pct) = rx.recv().await {
            cx.update(|cx| {
                state.update(cx, |s, cx| {
                    s.update_phase = UpdatePhase::Downloading(pct);
                    cx.notify();
                })
            });
        }
        let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        cx.update(|cx| {
            let phase = match result {
                Ok(file) => {
                    let target = state.clone();
                    crate::ui::toast::success_with_action(
                        cx,
                        ready_text(),
                        t_or("settings.general.preview.restart", "Restart"),
                        move |cx| request_restart(&target, cx),
                    );
                    UpdatePhase::Ready(Arc::new(file))
                }
                Err(err) => {
                    log::error!("[updater] download failed: {err}");
                    crate::ui::toast::error(
                        cx,
                        t_or("update.downloadFailed", "Update download failed."),
                    );
                    UpdatePhase::Failed
                }
            };
            state.update(cx, |s, cx| {
                s.update_phase = phase;
                cx.notify();
            });
        });
    })
    .detach();
}

pub fn restart_update(state: Entity<SettingsState>, cx: &mut gpui_kit::App) {
    let UpdatePhase::Ready(file) = &state.read(cx).update_phase else {
        return;
    };
    let file = file.clone();
    state.update(cx, |s, cx| {
        s.update_phase = UpdatePhase::Restarting;
        cx.notify();
    });
    let task = crate::core::host::spawn_blocking(move || install_update(&file));
    cx.spawn(async move |cx| {
        let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        cx.update(|cx| match result {
            Ok(()) => cx.quit(),
            Err(err) => {
                crate::core::drop_queue::cancel_update_restart();
                log::error!("[updater] install failed: {err}");
                state.update(cx, |s, cx| {
                    s.update_phase = UpdatePhase::Failed;
                    cx.notify();
                });
                crate::ui::toast::error(
                    cx,
                    t_or(
                        "update.installFailed",
                        "Failed to install update. Please try again.",
                    ),
                );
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

        let update_desc = if matches!(
            st.update_phase,
            UpdatePhase::Ready(_) | UpdatePhase::Restarting
        ) {
            ready_text().to_string()
        } else if let Some(ref u) = st.available_update {
            format!(
                "{} · {}",
                t_or("settings.about.updateAvailable", "Update available"),
                u.version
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
            let ready = matches!(st.update_phase, UpdatePhase::Ready(_));
            let label = match st.update_phase {
                UpdatePhase::Idle => t_or("settings.about.updateNow", "Update now").to_string(),
                UpdatePhase::Downloading(100) => t_or("update.verifying", "Verifying…").to_string(),
                UpdatePhase::Downloading(pct) => {
                    format!("{} {pct}%", t_or("mediaInfo.downloading", "Downloading…"))
                }
                UpdatePhase::Ready(_) => {
                    t_or("settings.general.preview.restart", "Restart").to_string()
                }
                UpdatePhase::Restarting => t_or("update.restarting", "Restarting…").to_string(),
                UpdatePhase::Failed => t_or("toolPreparation.retry", "Retry").to_string(),
            };
            Button::new("set-about-update-now")
                .font_weight(FontWeight::MEDIUM)
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Solid)
                .color(ButtonColor::Primary)
                .disabled(
                    st.update_checking
                        || matches!(
                            st.update_phase,
                            UpdatePhase::Downloading(_) | UpdatePhase::Restarting
                        ),
                )
                .label(label)
                .on_click(move |_ev, _w, cx| {
                    if ready {
                        request_restart(&st_install, cx);
                    } else {
                        download(st_install.clone(), cx);
                    }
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

