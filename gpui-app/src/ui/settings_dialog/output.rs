use super::*;

impl SettingsDialog {
    pub(super) fn render_output(
        &self,
        st: &SettingsState,
        tokens: &ThemeTokens,
        template_input: Entity<InputState>,
    ) -> AnyElement {
        let s_loc = self.state.clone();
        let s_pf = self.state.clone();
        let s_sl = self.state.clone();
        let s_ro = self.state.clone();
        let s_ali = self.state.clone();
        let s_cp = self.state.clone();
        let s_cpb = self.state.clone();
        let s_clr = self.state.clone();

        let s_folder = self.state.clone();
        let is_fixed = st.save_location.as_ref() == "fixedFolder";
        let folder_label = st
            .save_folder
            .clone()
            .unwrap_or_else(|| crate::i18n::t("settings.output.saving.folder.none").to_string());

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
                RowKind::Standard,
                tokens,
                Switch::new("set-out-cp")
                    .checked(st.copy_to_clipboard)
                    .on_change(move |v, _w, cx| {
                        s_cp.update(cx, |s, cx| {
                            s.copy_to_clipboard = v;
                            if v {
                                s.copy_batch_to_clipboard = true;
                            }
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
                    RowKind::LastChild,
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
                t_fmt("settings.output.saving.prefix.preview", "{{example}}", &[("example", "video.mp4")])
            } else {
                let rendered = tpl
                    .replace("{name}", "video")
                    .replace("{date}", "2026-12-11")
                    .replace("{time}", "10-45")
                    .replace("{preset}", "Standard");
                t_fmt("settings.output.saving.prefix.preview", "{{example}}", &[("example", &format!("{rendered}.mp4"))])
            }
        };

        div()
            .flex()
            .flex_col()
            .child(settings_section(
                t_or("settings.output.saving.title", "Saving"),
                Some(crate::i18n::t("settings.output.saving.appliesTo")),
                tokens,
                vec![
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .child(settings_row(
                            t_or("settings.output.saving.location.title", "Save location"),
                            match st.save_location.as_ref() {
                                "ask" => t_or(
                                    "settings.output.saving.location.description_ask",
                                    "Ask where to save each time after compression.",
                                ),
                                "fixedFolder" => t_or(
                                    "settings.output.saving.location.description_fixedFolder",
                                    "Save all compressed files automatically into one fixed folder.",
                                ),
                                _ => t_or(
                                    "settings.output.saving.location.description_sameFolder",
                                    "Save automatically next to the original file, in the same folder.",
                                ),
                            },
                            RowKind::Standard,
                            tokens,
                            div().w(px(220.0)).child(
                                Select::new(
                                    "set-out-loc",
                                    vec![
                                        SelectOption::new(
                                            "sameFolder",
                                            t_or(
                                                "settings.output.saving.location.option_sameFolder",
                                                "Same folder as original",
                                            ),
                                        ),
                                        SelectOption::new(
                                            "ask",
                                            t_or(
                                                "settings.output.saving.location.option_ask",
                                                "Ask every time",
                                            ),
                                        ),
                                        SelectOption::new(
                                            "fixedFolder",
                                            t_or(
                                                "settings.output.saving.location.option_fixedFolder",
                                                "Fixed folder",
                                            ),
                                        ),
                                    ],
                                )
                                .selected_value(st.save_location.clone())
                                .on_change(move |v, _w, cx| {
                                    let needs_pick = v.as_ref() == "fixedFolder"
                                        && s_loc.read(cx).save_folder.is_none();
                                    let prev_loc = s_loc.read(cx).save_location.clone();
                                    s_loc.update(cx, |s, cx| {
                                        s.save_location = v.clone();
                                        s.persist_settings();
                                        cx.notify();
                                    });
                                    if needs_pick {
                                        let rx = cx.prompt_for_paths(PathPromptOptions {
                                            files: false,
                                            directories: true,
                                            multiple: false,
                                            prompt: Some(
                                                t_or("common.chooseFolder", "Choose folder").into(),
                                            ),
                                        });
                                        let state_ent = s_loc.clone();
                                        cx.spawn(async move |cx| {
                                            let picked = rx
                                                .await
                                                .ok()
                                                .and_then(|r| r.ok())
                                                .flatten()
                                                .and_then(|mut p| p.pop());
                                            let _ = cx.update(|cx| {
                                                state_ent.update(cx, |s, cx| {
                                                    if let Some(dir) = picked {
                                                        s.save_folder = Some(
                                                            dir.to_string_lossy().to_string(),
                                                        );
                                                    } else {
                                                        s.save_location = prev_loc;
                                                    }
                                                    s.persist_settings();
                                                    cx.notify();
                                                });
                                            });
                                        })
                                        .detach();
                                    }
                                }),
                            ),
                        ))
                        .child(CollapsibleRow::new(
                            "col-fixed-folder",
                            is_fixed,
                            settings_row(
                                t_or("settings.output.saving.folder.title", "Folder"),
                                folder_label,
                                RowKind::LastChild,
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
                                                        crate::ui::toast::success(cx, crate::i18n::t("nativeUi.folderUpdated"));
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
                        RowKind::Standard,
                        tokens,
                        div()
                            .w(px(240.0))
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(TextInput::new("set-out-tpl", template_input.clone()))
                            .child({
                                let chip_bg = if tokens.dark {
                                    rgba(255, 255, 255, 0.07)
                                } else {
                                    rgba(0, 0, 0, 0.06)
                                };
                                let chip_hover = if tokens.dark {
                                    rgba(255, 255, 255, 0.14)
                                } else {
                                    rgba(0, 0, 0, 0.12)
                                };
                                let chip_fg = tokens.foreground();
                                let tpl_ent = template_input.clone();
                                let s_tpl = self.state.clone();
                                let chip = move |id: &'static str, text: &'static str| {
                                    let te = tpl_ent.clone();
                                    let st_e = s_tpl.clone();
                                    div()
                                        .id(id)
                                        .flex_none()
                                        .px(px(5.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .bg(chip_bg)
                                        .hover(move |s| s.bg(chip_hover))
                                        .cursor_pointer()
                                        .font_family("Menlo")
                                        .text_size(px(10.0))
                                        .text_color(chip_fg)
                                        .on_click(move |_ev, w, cx| {
                                            let cur = te.read(cx).value().to_string();
                                            let next = format!("{cur}{text}");
                                            te.update(cx, |inp, cx| {
                                                inp.set_value(next.clone(), w, cx);
                                            });
                                            st_e.update(cx, |s, cx| {
                                                s.output_file_name_template = next;
                                                s.persist_settings();
                                                cx.notify();
                                            });
                                        })
                                        .child(text)
                                };
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(4.0))
                                    .child(chip("tpl-chip-name", "{name}"))
                                    .child(chip("tpl-chip-date", "{date}"))
                                    .child(chip("tpl-chip-time", "{time}"))
                                    .child(chip("tpl-chip-preset", "{preset}"))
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
                        RowKind::Standard,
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
                        RowKind::Standard,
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
                        RowKind::Standard,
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
                    settings_row(
                        t_or("settings.output.saving.allowLargeImages.title", "Allow very large images"),
                        t_or(
                            "settings.output.saving.allowLargeImages.description",
                            "Skip the high-memory confirmation when compressing images over 200 megapixels.",
                        ),
                        RowKind::Standard,
                        tokens,
                        Switch::new("set-out-ali")
                            .checked(st.allow_large_images)
                            .on_change(move |v, _w, cx| {
                                s_ali.update(cx, |s, cx| {
                                    s.allow_large_images = v;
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
                    RowKind::Standard,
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
                                crate::i18n::t("settings.output.storage.clearCache.confirm")
                            } else {
                                crate::i18n::t("settings.output.storage.clearCache.title")
                            },
                        ))
                        .on_click(move |_ev, _w, cx| {
                            let was_confirming = s_clr.read(cx).confirm_clear_cache;
                            s_clr.update(cx, |s, cx| {
                                s.confirm_clear_cache = !s.confirm_clear_cache;
                                cx.notify();
                            });
                            if was_confirming {
                                match clear_cache_dir() {
                                    Ok((files, bytes)) if files > 0 => {
                                        crate::ui::toast::success(
                                            cx,
                                            t_fmt("nativeUi.cacheFreed", "{{size}}", &[("size", &format_bytes(bytes))]),
                                        );
                                    }
                                    Ok(_) => {
                                        crate::ui::toast::success(cx, i18n::t("nativeUi.cacheEmpty"));
                                    }
                                    Err(err) => {
                                        log::warn!("[cache] {err}");
                                        let host = crate::core::host::AppHandle::new();
                                        let message = if crate::sys::fs_ops::cache_clear_block_reason(&host).is_some() {
                                            i18n::t("settings.output.storage.clearCache.mediaOpen")
                                        } else {
                                            i18n::t("settings.output.storage.clearCache.failed")
                                        };
                                        crate::ui::toast::error(cx, message);
                                    }
                                }
                            }
                        }),
                )],
            ))
            .into_any_element()
    }

}
