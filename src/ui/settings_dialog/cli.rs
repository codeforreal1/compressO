use super::*;

impl SettingsDialog {
    pub(super) fn render_command_line(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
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
                            crate::ui::toast::success(cx, crate::i18n::t("common.copied"));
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
                crate::i18n::t("settings.commandLine.terminal.examples.one"),
            ),
            (
                "folder",
                "compresso ~/Photos/vacation --image-preset=\"Web\"",
                crate::i18n::t("nativeUi.folderPreset"),
            ),
            (
                "out",
                "compresso ~/Movies/clip.mov --output=~/Desktop",
                crate::i18n::t("settings.commandLine.terminal.examples.outputFolder"),
            ),
            (
                "watch",
                "compresso watch list",
                crate::i18n::t("nativeUi.watchList"),
            ),
            (
                "history",
                "compresso history --limit=10",
                crate::i18n::t("settings.commandLine.terminal.examples.history"),
            ),
            ("help", "compresso --help", crate::i18n::t("settings.commandLine.terminal.examples.help")),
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
        let description = t_or(
            if cfg!(target_os = "macos") {
                "settings.commandLine.terminal.command.description_macos"
            } else if cfg!(windows) {
                "settings.commandLine.terminal.command.description_windows"
            } else {
                "settings.commandLine.terminal.command.description_linux"
            },
            "Compress media from a terminal with the compresso command, using your presets and output settings.",
        );
        let cli_description = match cli_status_text {
            Some(status) => format!("{description} {status}"),
            None => description.to_string(),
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
                                    crate::ui::toast::error(cx, failed_msg);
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
                t_or("settings.commandLine.terminal.title", "Terminal"),
                None,
                tokens,
                vec![
                    settings_row(t_or("settings.commandLine.terminal.command.title", "Terminal command"), &cli_description, RowKind::Standard, tokens, cli_control),
                    usage_block,
                ],
            ))
            .child(settings_section(t_or("settings.commandLine.agents.title", "AI Agents"), None, tokens, vec![mcp_block]))
            .into_any_element()
    }

}
