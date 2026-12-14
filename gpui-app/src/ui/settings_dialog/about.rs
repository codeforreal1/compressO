use super::*;

impl SettingsDialog {
    pub(super) fn render_about(&self, tokens: &ThemeTokens) -> AnyElement {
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
                        t_fmt("settings.about.version", "Version {{version}}", &[("version", env!("CARGO_PKG_VERSION"))]),
                        t_or("settings.about.upToDate", "You are on the latest version."),
                        false,
                        tokens,
                        Button::new("set-about-check")
                            .font_weight(FontWeight::NORMAL)
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label(t_or("settings.about.checkForUpdates", "Check for updates"))
                            .on_click(|_ev, _w, cx| {
                                crate::ui::toast::info(cx, t_or("settings.about.upToDate", "You are on the latest version."));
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
                        false,
                        tokens,
                        div().text_size(px(13.0)).child(
                            SettingLink::new("set-about-web", "compresso.codeforreal.com")
                                .on_click(|_w, cx| {
                                    if let Err(err) = open_url("https://compresso.codeforreal.com")
                                    {
                                        crate::ui::toast::error(cx, err);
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
                        .child(t_or("settings.about.inPublicByPrefix", "in public by"))
                        .child(
                            SettingLink::new("set-about-cfr", "Code For Real ⚡").on_click(|_w, cx| {
                                if let Err(err) = open_url("https://codeforreal.com") {
                                    crate::ui::toast::error(cx, err);
                                }
                            }),
                        )
                        .into_any_element(),
                ],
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
                        crate::ui::toast::error(cx, err);
                    }
                }),
            ),
        ));

        settings_section(t_or("settings.pages.credits", "Credits"), None, tokens, rows)
    }
}

