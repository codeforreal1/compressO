use super::*;

impl SettingsDialog {
    pub(super) fn render_drop_zone(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let s_auto = self.state.clone();
        let s_clip = self.state.clone();
        let s_vid = self.state.clone();
        let s_img = self.state.clone();
        let s_aud = self.state.clone();
        let s_doc = self.state.clone();

        let preset_opts_for = |media_type: &str| {
            let mut opts = vec![
                SelectOption::new("default", t_or("codecs.default", "Default")),
                SelectOption::new("standard", t_or("presets.standard", "Standard")),
            ];
            for p in &st.presets_store.presets {
                if p.media_type == media_type {
                    opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
                }
            }
            opts
        };

        let can_auto =
            (cfg!(target_os = "linux") || st.show_menu_bar_icon) && crate::app::tray_window::can_auto_compress_from_core();
        let show_presets = st.drop_auto_compress && can_auto;

        let content = div().w_full();
        #[cfg(target_os = "linux")]
        let content = content.child(
            div().flex().justify_end().child(
                Button::new("open-linux-drop-zone")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .label(t_or("queue.showDropZone", "Show the drop zone"))
                    .on_click(|_, _, _| crate::app::tray_window::linux::toggle()),
            ),
        );
        content
            .flex()
            .flex_col()
            .child(settings_section(
                t_or("settings.dropZone.compression.title", "Compression"),
                None,
                tokens,
                vec![div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(settings_row(
                        t_or("settings.dropZone.compression.autoCompress.title", "Compress automatically"),
                        t_or(
                            "settings.dropZone.compression.autoCompress.description",
                            "Compress media as soon as it is added to the drop zone, one at a time, and save it to the save location of its preset.",
                        ),
                        RowKind::Standard,
                        tokens,
                        Switch::new("set-dz-auto")
                            .checked(st.drop_auto_compress && can_auto)
                            .disabled(!can_auto)
                            .on_change(move |v, _w, cx| {
                                s_auto.update(cx, |s, cx| {
                                    s.drop_auto_compress = v;
                                    s.persist_settings();
                                    cx.notify();
                                });
                            }),
                    ))
                    .child(CollapsibleRow::new(
                        "col-dz-presets",
                        show_presets,
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .child(settings_row(
                                t_or("settings.dropZone.preset.title_video", "Video preset"),
                                t_or("settings.dropZone.preset.description_video", "Preset applied to videos dropped into the menu bar drop zone."),
                                RowKind::Branch,
                                tokens,
                                Select::new("set-dz-vid-preset", preset_opts_for("video"))
                                    .selected_value(st.drop_video_preset_id.clone())
                                    .on_change(move |v, _w, cx| {
                                        s_vid.update(cx, |s, cx| {
                                            s.drop_video_preset_id = v.to_string();
                                            s.persist_settings();
                                            cx.notify();
                                        });
                                    }),
                            ))
                            .child(settings_row(
                                t_or("settings.dropZone.preset.title_image", "Image preset"),
                                t_or("settings.dropZone.preset.description_image", "Preset applied to images dropped into the menu bar drop zone."),
                                RowKind::Branch,
                                tokens,
                                Select::new("set-dz-img-preset", preset_opts_for("image"))
                                    .selected_value(st.drop_image_preset_id.clone())
                                    .on_change(move |v, _w, cx| {
                                        s_img.update(cx, |s, cx| {
                                            s.drop_image_preset_id = v.to_string();
                                            s.persist_settings();
                                            cx.notify();
                                        });
                                    }),
                            ))
                            .child(settings_row(
                                t_or("settings.dropZone.preset.title_audio", "Audio preset"),
                                t_or("settings.dropZone.preset.description_audio", "Preset applied to audio files dropped into the menu bar drop zone."),
                                RowKind::Branch,
                                tokens,
                                Select::new("set-dz-aud-preset", preset_opts_for("audio"))
                                    .selected_value(st.drop_audio_preset_id.clone())
                                    .on_change(move |v, _w, cx| {
                                        s_aud.update(cx, |s, cx| {
                                            s.drop_audio_preset_id = v.to_string();
                                            s.persist_settings();
                                            cx.notify();
                                        });
                                    }),
                            ))
                            .child(settings_row(
                                t_or("settings.dropZone.preset.title_document", "Document preset"),
                                t_or("settings.dropZone.preset.description_document", "Preset applied to documents dropped into the menu bar drop zone."),
                                RowKind::LastChild,
                                tokens,
                                Select::new("set-dz-doc-preset", preset_opts_for("document"))
                                    .selected_value(st.drop_document_preset_id.clone())
                                    .on_change(move |v, _w, cx| {
                                        s_doc.update(cx, |s, cx| {
                                            s.drop_document_preset_id = v.to_string();
                                            s.persist_settings();
                                            cx.notify();
                                        });
                                    }),
                            )),
                    ))
                    .into_any_element()],
            ))
            .when(crate::sys::clipboard_watch::supported(), |el| el.child(settings_section(
                t_or("settings.dropZone.clipboard.title", "Clipboard"),
                None,
                tokens,
                vec![settings_row(
                    t_or("settings.dropZone.clipboard.watch.title", "Watch clipboard"),
                    if cfg!(target_os = "macos") {
                        i18n::t("settings.dropZone.clipboard.watch.description_macos")
                    } else {
                        i18n::t("settings.dropZone.clipboard.watch.description_windows")
                    },
                    RowKind::Standard,
                    tokens,
                    Switch::new("set-dz-clip")
                        .checked(st.drop_watch_clipboard && st.show_menu_bar_icon)
                        .disabled(!st.show_menu_bar_icon)
                        .on_change(move |v, _w, cx| {
                            s_clip.update(cx, |s, cx| {
                                s.drop_watch_clipboard = v;
                                s.persist_settings();
                                cx.notify();
                            });
                        }),
                )],
            )))
            .into_any_element()
    }

    pub(super) fn render_watched_folders(&self, st: &SettingsState, tokens: &ThemeTokens) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let s_add = self.state.clone();

        let preset_opts_for = |media_type: &str| {
            let mut opts = vec![
                SelectOption::new("default", crate::i18n::t("codecs.default")),
                SelectOption::new("standard", crate::i18n::t("presets.standard")),
            ];
            for p in &st.presets_store.presets {
                if p.media_type == media_type {
                    opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
                }
            }
            opts
        };

        let mut rows: Vec<AnyElement> = vec![settings_row(
            t_or("settings.dropZone.watchedFolders.add.title", "Watch a folder"),
            t_or(
                if cfg!(target_os = "linux") {
                    "settings.dropZone.watchedFolders.add.description_linux"
                } else {
                    "settings.dropZone.watchedFolders.add.description"
                },
                if cfg!(target_os = "linux") {
                    i18n::t("settings.dropZone.watchedFolders.add.description_linux")
                } else {
                    i18n::t("settings.dropZone.watchedFolders.add.description")
                },
            ),
            RowKind::Standard,
            tokens,
            Button::new("set-add-watch")
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Flat)
                .label(t_or("settings.dropZone.watchedFolders.add.button", "Add folder"))
                .on_click(move |_ev, _w, cx| {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some(t_or("settings.dropZone.watchedFolders.add.dialogTitle", "Choose a folder to watch.").into()),
                    });
                    let state_ent = s_add.clone();
                    cx.spawn(async move |cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            if let Some(dir) = paths.into_iter().next() {
                                let path_str = dir.to_string_lossy().to_string();
                                let now_ms = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_millis())
                                    .unwrap_or(0);
                                let _ = cx.update(|cx| {
                                    let added = state_ent.update(cx, |s, cx| {
                                        if s.watched_folders.iter().any(|w| w.path == path_str) {
                                            return false;
                                        }
                                        s.watched_folders.push(StoredWatchedFolder {
                                            id: format!("wf-{now_ms}"),
                                            path: path_str.clone(),
                                            is_enabled: true,
                                            preset_ids: None,
                                        });
                                        s.persist_settings();
                                        cx.notify();
                                        true
                                    });
                                    if added {
                                        crate::ui::toast::success(cx, crate::i18n::t("nativeUi.folderAdded"));
                                    } else {
                                        crate::ui::toast::info(cx, crate::i18n::t("settings.dropZone.watchedFolders.add.alreadyWatched"));
                                    }
                                });
                            }
                        }
                    })
                    .detach();
                }),
        )];

        for wf in &st.watched_folders {
            let wf_id = wf.id.clone();
            let wf_path = wf.path.clone();
            let wf_name = PathBuf::from(&wf.path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&wf.path)
                .to_string();
            let is_missing = !std::path::Path::new(&wf.path).is_dir();
            let s_toggle = self.state.clone();
            let s_del = self.state.clone();
            let id_toggle = wf_id.clone();
            let id_del = wf_id.clone();
            let path_open = wf_path.clone();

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
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(fg)
                                                .child(wf_name),
                                        )
                                        .when(is_missing, |d| {
                                            d.child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded(px(6.0))
                                                    .bg(rgba(245, 158, 11, 0.14))
                                                    .border_1()
                                                    .border_color(rgba(245, 158, 11, 0.35))
                                                    .text_size(px(10.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tokens.warning())
                                                    .child(t_or(
                                                        "settings.dropZone.watchedFolders.missing",
                                                        "Folder missing",
                                                    )),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(muted)
                                        .child(wf_path),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    Button::new(ElementId::Name(format!("set-wf-open-{wf_id}").into()))
                                        .variant(ButtonVariant::Light)
                                        .icon_only()
                                        .start_content(
                                            CompressoIcon::new(CompressoIconName::FileExplorer)
                                                .size(16.0)
                                                .color(fg),
                                        )
                                        .on_click(move |_ev, _w, cx| {
                                            if let Err(err) = open_path(&PathBuf::from(&path_open)) {
                                                crate::ui::toast::error(cx, err);
                                            }
                                        }),
                                )
                                .child(
                                    Switch::new(ElementId::Name(format!("set-wf-en-{wf_id}").into()))
                                        .checked(wf.is_enabled)
                                        .on_change(move |v, _w, cx| {
                                            s_toggle.update(cx, |s, cx| {
                                                if let Some(item) = s
                                                    .watched_folders
                                                    .iter_mut()
                                                    .find(|w| w.id == id_toggle)
                                                {
                                                    item.is_enabled = v;
                                                    s.persist_settings();
                                                    cx.notify();
                                                }
                                            });
                                        }),
                                )
                                .child(
                                    Button::new(ElementId::Name(format!("set-wf-del-{wf_id}").into()))
                                        .icon_only()
                                        .size(ButtonSize::Sm)
                                        .variant(ButtonVariant::Flat)
                                        .color(ButtonColor::Danger)
                                        .icon(CompressoIconName::Trash, 16.0)
                                        .on_click(move |_ev, _w, cx| {
                                            s_del.update(cx, |s, cx| {
                                                s.watched_folders.retain(|w| w.id != id_del);
                                                s.persist_settings();
                                                cx.notify();
                                            });
                                            crate::ui::toast::success(cx, crate::i18n::t("nativeUi.folderRemoved"));
                                        }),
                                ),
                        ),
                )
                .child({
                    let s_vid = self.state.clone();
                    let s_img = self.state.clone();
                    let s_aud = self.state.clone();
                    let s_doc = self.state.clone();
                    let id_vid = wf_id.clone();
                    let id_img = wf_id.clone();
                    let id_aud = wf_id.clone();
                    let id_doc = wf_id.clone();
                    let pids = wf.preset_ids.as_ref();
                    let sel_vid = pids
                        .and_then(|p| p.video.clone())
                        .unwrap_or_else(|| "default".to_string());
                    let sel_img = pids
                        .and_then(|p| p.image.clone())
                        .unwrap_or_else(|| "default".to_string());
                    let sel_aud = pids
                        .and_then(|p| p.audio.clone())
                        .unwrap_or_else(|| "default".to_string());
                    let sel_doc = pids
                        .and_then(|p| p.document.clone())
                        .unwrap_or_else(|| "default".to_string());

                    div()
                        .w_full()
                        .grid()
                        .grid_cols(2)
                        .gap(px(12.0))
                        .child(
                            Select::new(
                                ElementId::Name(format!("set-wf-vid-{wf_id}").into()),
                                preset_opts_for("video"),
                            )
                            .label(t_or("settings.dropZone.watchedFolders.preset_video", "Videos"))
                            .selected_value(sel_vid)
                            .on_change(move |v, _w, cx| {
                                s_vid.update(cx, |s, cx| {
                                    if let Some(item) =
                                        s.watched_folders.iter_mut().find(|w| w.id == id_vid)
                                    {
                                        let ids = item
                                            .preset_ids
                                            .get_or_insert_with(WatchedFolderPresetIds::default);
                                        ids.video = Some(v.to_string());
                                        s.persist_settings();
                                        cx.notify();
                                    }
                                });
                            }),
                        )
                        .child(
                            Select::new(
                                ElementId::Name(format!("set-wf-img-{wf_id}").into()),
                                preset_opts_for("image"),
                            )
                            .label(t_or("settings.dropZone.watchedFolders.preset_image", "Images"))
                            .selected_value(sel_img)
                            .on_change(move |v, _w, cx| {
                                s_img.update(cx, |s, cx| {
                                    if let Some(item) =
                                        s.watched_folders.iter_mut().find(|w| w.id == id_img)
                                    {
                                        let ids = item
                                            .preset_ids
                                            .get_or_insert_with(WatchedFolderPresetIds::default);
                                        ids.image = Some(v.to_string());
                                        s.persist_settings();
                                        cx.notify();
                                    }
                                });
                            }),
                        )
                        .child(
                            Select::new(
                                ElementId::Name(format!("set-wf-aud-{wf_id}").into()),
                                preset_opts_for("audio"),
                            )
                            .label(t_or("settings.dropZone.watchedFolders.preset_audio", "Audio"))
                            .selected_value(sel_aud)
                            .on_change(move |v, _w, cx| {
                                s_aud.update(cx, |s, cx| {
                                    if let Some(item) =
                                        s.watched_folders.iter_mut().find(|w| w.id == id_aud)
                                    {
                                        let ids = item
                                            .preset_ids
                                            .get_or_insert_with(WatchedFolderPresetIds::default);
                                        ids.audio = Some(v.to_string());
                                        s.persist_settings();
                                        cx.notify();
                                    }
                                });
                            }),
                        )
                        .child(
                            Select::new(
                                ElementId::Name(format!("set-wf-doc-{wf_id}").into()),
                                preset_opts_for("document"),
                            )
                            .label(t_or("settings.dropZone.watchedFolders.preset_document", "Documents"))
                            .selected_value(sel_doc)
                            .on_change(move |v, _w, cx| {
                                s_doc.update(cx, |s, cx| {
                                    if let Some(item) =
                                        s.watched_folders.iter_mut().find(|w| w.id == id_doc)
                                    {
                                        let ids = item
                                            .preset_ids
                                            .get_or_insert_with(WatchedFolderPresetIds::default);
                                        ids.document = Some(v.to_string());
                                        s.persist_settings();
                                        cx.notify();
                                    }
                                });
                            }),
                        )
                })
                .into_any_element();
            rows.push(folder_entry);
        }

        settings_section(t_or("settings.watchedFolders.folders", "Folders"), None, tokens, rows)
    }

}
