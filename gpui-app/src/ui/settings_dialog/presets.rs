use gpui_kit::component::input::TextareaState;
use gpui_kit::{AppContext, ClipboardItem};

use crate::core::contract::spec::{
    default_audio_contract, default_document_contract, default_image_contract, default_video_contract,
};
use crate::core::contract::translate::{contract_to_preset, preset_to_contract, standard_preset};
use crate::core::contract::validate::{validate_and_normalize_contract, ValidationMode};
use crate::core::presets::StoredPreset;
use crate::ui::components::dropdown::{Dropdown, DropdownItem};
use crate::ui::components::modal::{ModalBody, ModalFooter, ModalHeader};
use crate::ui::components::textarea::TextArea;

use super::*;

fn starter_contract_json(media_type: &str) -> String {
    let mut base = match media_type {
        "image" => default_image_contract(),
        "document" => default_document_contract(),
        "audio" => default_audio_contract(),
        _ => default_video_contract(),
    };
    if let Some(obj) = base.as_object_mut() {
        obj.insert(String::from("name"), serde_json::Value::String(String::new()));
    }
    serde_json::to_string_pretty(&base).unwrap_or_default()
}

fn slugify_preset_name(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        String::from("preset")
    } else {
        trimmed
    }
}

fn parse_and_validate_contract(raw: &str) -> Result<(serde_json::Value, Vec<String>), (Vec<String>, Vec<String>)> {
    let parsed: serde_json::Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(err) => {
            let msg = t_fmt(
                "contract.import.invalidJson",
                "Invalid JSON: {{message}}",
                &[("message", &err.to_string())],
            );
            return Err((vec![msg], Vec::new()));
        }
    };
    let res = validate_and_normalize_contract(&parsed, ValidationMode::Preset, true);
    let warnings: Vec<String> = res.warnings.into_iter().map(|w| w.message).collect();
    if !res.ok {
        let errors: Vec<String> = res
            .errors
            .into_iter()
            .map(|issue| {
                if issue.path.is_empty() {
                    issue.message
                } else {
                    format!("{}: {}", issue.path, issue.message)
                }
            })
            .collect();
        return Err((errors, warnings));
    }
    Ok((res.contract.unwrap_or(parsed), warnings))
}

fn export_preset_contract_action(preset: StoredPreset, action: &str, cx: &mut gpui_kit::App) {
    let contract = preset_to_contract(&preset);
    let json_text = match serde_json::to_string_pretty(&contract) {
        Ok(s) => format!("{s}\n"),
        Err(_) => {
            crate::ui::toast::error(
                cx,
                if action == "copy" {
                    t_or("contract.copyFailed", "Could not copy JSON contract.")
                } else {
                    t_or("contract.exportFailed", "Could not export JSON contract.")
                },
            );
            return;
        }
    };

    if action == "copy" {
        cx.write_to_clipboard(ClipboardItem::new_string(json_text));
        crate::ui::toast::success(
            cx,
            t_or("contract.copied", "JSON contract copied to clipboard."),
        );
        return;
    }

    let slug = slugify_preset_name(&preset.name);
    let suggested = format!("{slug}.contract.json");
    let default_dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(dest))) = rx.await {
            let res = std::fs::write(&dest, json_text);
            let _ = cx.update(|cx| match res {
                Ok(()) => crate::ui::toast::success(
                    cx,
                    t_or("contract.exported", "JSON contract exported."),
                ),
                Err(_) => crate::ui::toast::error(
                    cx,
                    t_or("contract.exportFailed", "Could not export JSON contract."),
                ),
            });
        }
    })
    .detach();
}

fn render_export_contract_dropdown(
    id: ElementId,
    preset: StoredPreset,
    muted: gpui_kit::Hsla,
) -> Dropdown {
    Dropdown::new(
        id,
        Button::new(ElementId::Name(format!("set-preset-contract-btn-{}", preset.id).into()))
            .variant(ButtonVariant::Light)
            .icon_only()
            .start_content(
                CompressoIcon::new(CompressoIconName::Terminal)
                    .size(15.0)
                    .color(muted),
            ),
    )
    .menu_width(210.0)
    .items(vec![
        DropdownItem::new("copy", t_or("contract.copy", "Copy contract JSON"))
            .icon(CompressoIconName::Copy),
        DropdownItem::new("save", t_or("contract.saveFile", "Save contract as .json"))
            .icon(CompressoIconName::Download),
    ])
    .on_action(move |key, _w, cx| {
        export_preset_contract_action(preset.clone(), key.as_ref(), cx);
    })
}

impl SettingsDialog {
    pub(super) fn render_presets(
        &self,
        st: &SettingsState,
        tokens: &ThemeTokens,
        preset_std_input: Entity<InputState>,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let danger = tokens.danger();
        let s_tab = self.state.clone();
        let s_go_out = self.state.clone();
        let s_dup_std = self.state.clone();
        let s_def_std = self.state.clone();
        let media_type = st.presets_tab.to_string();
        let default_id = st.presets_store.default_preset_ids.get(&media_type).to_string();
        let std_is_default = default_id == STANDARD_PRESET_ID;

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
                        TabItem::new("video", t_or("outputSettings.tabs.video", "Video")),
                        TabItem::new("image", t_or("outputSettings.tabs.image", "Image")),
                        TabItem::new("audio", t_or("outputSettings.tabs.audio", "Audio")),
                        TabItem::new("document", t_or("outputSettings.tabs.document", "Document")),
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
            .child({
                let s_new = self.state.clone();
                Button::new("set-new-contract")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .start_content(CompressoIcon::new(CompressoIconName::Plus).size(15.0).color(fg))
                    .label(t_or("settings.presets.newFromContract", "New from contract"))
                    .on_click(move |_ev, _w, cx| {
                        s_new.update(cx, |s, cx| {
                            s.import_contract_open = true;
                            s.import_contract_gen = s.import_contract_gen.wrapping_add(1);
                            s.import_contract_errors.clear();
                            s.import_contract_warnings.clear();
                            cx.notify();
                        });
                    })
            });

        let mt_std_def = media_type.clone();
        let mt_std_dup = media_type.clone();
        let std_actions = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .child(
                Button::new("set-preset-star-std")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .disabled(std_is_default)
                    .start_content(
                        CompressoIcon::new(CompressoIconName::Star)
                            .size(16.0)
                            .color(if std_is_default { primary } else { muted }),
                    )
                    .on_click(move |_ev, _w, cx| {
                        s_def_std.update(cx, |s, cx| {
                            s.presets_store.set_default(&mt_std_def, STANDARD_PRESET_ID);
                            s.persist_presets();
                            cx.notify();
                        });
                        crate::ui::toast::success(cx, crate::i18n::t("nativeUi.standardDefault"));
                    }),
            )
            .child(
                Button::new("set-preset-dup-std")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .start_content(CompressoIcon::new(CompressoIconName::Copy).size(15.0).color(muted))
                    .on_click(move |_ev, _w, cx| {
                        s_dup_std.update(cx, |s, cx| {
                            s.presets_store.duplicate(STANDARD_PRESET_ID, &mt_std_dup);
                            s.persist_presets();
                            cx.notify();
                        });
                        crate::ui::toast::success(cx, crate::i18n::t("nativeUi.duplicated"));
                    }),
            )
            .child(render_export_contract_dropdown(
                ElementId::Name(format!("set-preset-export-std-{media_type}").into()),
                standard_preset(&media_type),
                muted,
            ));

        let hint = t_or("settings.presets.standardOutput", "<setting>Output</setting>");
        let (before, marked) = hint.split_once("<setting>").unwrap_or(("", hint));
        let (label, after) = marked.split_once("</setting>").unwrap_or((marked, ""));
        let std_row = div()
            .w_full()
            .py(px(10.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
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
                    .child(std_actions),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(format!("{} · {} · {}",
                        t_or("common.sameFormatAsInput", "Same format as input"),
                        t_fmt("presets.summary.quality", "Quality {{value}}%", &[("value", "50")]),
                        t_or("presets.summary.metadataRemoved", "Metadata removed"),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(before.trim())
                    .child(
                        SettingLink::new("set-preset-go-out", label).on_click(move |_w, cx| {
                            s_go_out.update(cx, |s, cx| {
                                s.page = SettingsPageId::Output;
                                s.flash_title = Some(
                                    t_or("settings.output.saving.location.title", "Save location")
                                        .into(),
                                );
                                s.flash_gen += 1;
                                cx.notify();
                            });
                        }),
                    )
                    .child(after.trim()),
            );

        let matching: Vec<_> = st
            .presets_store
            .presets
            .iter()
            .filter(|p| p.media_type == media_type)
            .cloned()
            .collect();
        let total = matching.len();

        let mut list = div()
            .w_full()
            .flex()
            .flex_col()
            .child(header)
            .child(std_row);

        for (idx, preset) in matching.into_iter().enumerate() {
            let pid = preset.id.clone();
            let is_default = default_id == pid;
            let is_first = idx == 0;
            let is_last = idx + 1 == total;
            let initial_name = preset.name.clone();
            let input_key = ElementId::Name(format!("settings-preset-name-{pid}").into());
            let name_input = window.use_keyed_state(input_key, cx, |window, cx| {
                InputState::new(window, cx)
                    .placeholder(t_or("settings.presets.name", "Preset name"))
                    .default_value(initial_name)
            });

            // Persist inline preset renames when edited
            let cur_name = name_input.read(cx).value().to_string();
            if cur_name.trim() != preset.name && !cur_name.trim().is_empty() {
                let rename_id = pid.clone();
                self.state.update(cx, |s, _cx| {
                    if s.presets_store.rename(&rename_id, &cur_name) {
                        s.persist_presets();
                    }
                });
            }

            let s_star = self.state.clone();
            let s_up = self.state.clone();
            let s_down = self.state.clone();
            let s_dup = self.state.clone();
            let s_del = self.state.clone();
            let s_loc = self.state.clone();
            let pid_star = pid.clone();
            let pid_up = pid.clone();
            let pid_down = pid.clone();
            let pid_dup = pid.clone();
            let pid_del = pid.clone();
            let pid_loc = pid.clone();
            let mt_star = media_type.clone();
            let mt_dup = media_type.clone();

            let actions = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(
                    Button::new(ElementId::Name(format!("set-preset-star-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Star)
                                .size(16.0)
                                .color(if is_default { primary } else { muted }),
                        )
                        .on_click(move |_ev, _w, cx| {
                            let next = if is_default {
                                STANDARD_PRESET_ID.to_string()
                            } else {
                                pid_star.clone()
                            };
                            s_star.update(cx, |s, cx| {
                                s.presets_store.set_default(&mt_star, &next);
                                s.persist_presets();
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new(ElementId::Name(format!("set-preset-up-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .disabled(is_first)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Chevron)
                                .size(15.0)
                                .color(muted)
                                .rotate_rad(std::f32::consts::PI),
                        )
                        .on_click(move |_ev, _w, cx| {
                            s_up.update(cx, |s, cx| {
                                if s.presets_store.move_in_media_type(&pid_up, -1) {
                                    s.persist_presets();
                                    cx.notify();
                                }
                            });
                        }),
                )
                .child(
                    Button::new(ElementId::Name(format!("set-preset-down-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .disabled(is_last)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Chevron)
                                .size(15.0)
                                .color(muted),
                        )
                        .on_click(move |_ev, _w, cx| {
                            s_down.update(cx, |s, cx| {
                                if s.presets_store.move_in_media_type(&pid_down, 1) {
                                    s.persist_presets();
                                    cx.notify();
                                }
                            });
                        }),
                )
                .child(
                    Button::new(ElementId::Name(format!("set-preset-dup-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .start_content(CompressoIcon::new(CompressoIconName::Copy).size(15.0).color(muted))
                        .on_click(move |_ev, _w, cx| {
                            s_dup.update(cx, |s, cx| {
                                s.presets_store.duplicate(&pid_dup, &mt_dup);
                                s.persist_presets();
                                cx.notify();
                            });
                            crate::ui::toast::success(cx, crate::i18n::t("nativeUi.duplicated"));
                        }),
                )
                .child(render_export_contract_dropdown(
                    ElementId::Name(format!("set-preset-export-{pid}").into()),
                    preset.clone(),
                    muted,
                ))
                .child({
                    let confirm_del = window.use_keyed_state(
                        ElementId::Name("set-preset-confirm-del".into()),
                        cx,
                        |_w, _cx| None::<String>,
                    );
                    let is_armed = confirm_del.read(cx).as_deref() == Some(pid.as_str());
                    let cd_click = confirm_del.clone();
                    let pid_arm = pid.clone();
                    if is_armed {
                        Button::new(ElementId::Name(format!("set-preset-del-confirm-{pid}").into()))
                            .size(ButtonSize::Xs)
                            .variant(ButtonVariant::Solid)
                            .color(ButtonColor::Danger)
                            .label(t_or("common.delete", "Delete"))
                            .on_click(move |_ev, _w, cx| {
                                cd_click.update(cx, |c, _| *c = None);
                                s_del.update(cx, |s, cx| {
                                    if s.presets_store.delete(&pid_del) {
                                        s.persist_presets();
                                        cx.notify();
                                    }
                                });
                                crate::ui::toast::success(
                                    cx,
                                    t_or("presets.deleted", "Preset deleted"),
                                );
                            })
                            .into_any_element()
                    } else {
                        Button::new(ElementId::Name(format!("set-preset-del-{pid}").into()))
                            .variant(ButtonVariant::Light)
                            .icon_only()
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Trash)
                                    .size(15.0)
                                    .color(danger),
                            )
                            .on_click(move |_ev, _w, cx| {
                                cd_click.update(cx, |c, cx| {
                                    *c = Some(pid_arm.clone());
                                    cx.notify();
                                });
                            })
                            .into_any_element()
                    }
                });

            let save_loc = preset.save_location();
            let save_folder = preset.save_folder();
            let cur_tpl = preset.file_name_template().unwrap_or_default();
            let tpl_input = window.use_keyed_state(
                ElementId::Name(format!("set-preset-tpl-in-{pid}").into()),
                cx,
                |w, cx| {
                    InputState::new(w, cx)
                        .placeholder(t_or("presets.output.templatePlaceholder", "Inherit global template"))
                        .default_value(cur_tpl.clone())
                },
            );
            let typed_tpl = tpl_input.read(cx).value().to_string();
            if typed_tpl != cur_tpl {
                let s_tpl = self.state.clone();
                let pid_tpl = pid.clone();
                let val = if typed_tpl.trim().is_empty() {
                    None
                } else {
                    Some(typed_tpl)
                };
                cx.spawn(async move |cx| {
                    let _ = cx.update(|cx| {
                        s_tpl.update(cx, |s, _cx| {
                            if s.presets_store.set_file_name_template(&pid_tpl, val) {
                                s.persist_presets();
                            }
                        });
                    });
                })
                .detach();
            }

            let s_folder = self.state.clone();
            let pid_folder = pid.clone();
            let mut output_row = div()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    div().w(px(240.0)).child(
                        Select::new(
                            ElementId::Name(format!("set-preset-loc-{pid}").into()),
                            vec![
                                SelectOption::new("standard", crate::i18n::t("presets.output.followStandard")),
                                SelectOption::new("sameFolder", crate::i18n::t("settings.output.saving.location.option_sameFolder")),
                                SelectOption::new("fixedFolder", crate::i18n::t("settings.output.saving.location.option_fixedFolder")),
                                SelectOption::new("ask", crate::i18n::t("settings.output.saving.location.option_ask")),
                            ],
                        )
                        .label(t_or("presets.output.location", "Save location"))
                        .selected_value(save_loc.clone())
                        .on_change(move |v, _w, cx| {
                            s_loc.update(cx, |s, cx| {
                                if s.presets_store.set_save_location(&pid_loc, &v) {
                                    s.persist_presets();
                                    cx.notify();
                                }
                            });
                        }),
                    ),
                );
            if save_loc == "fixedFolder" {
                let folder_label = save_folder
                    .as_deref()
                    .and_then(|p| std::path::Path::new(p).file_name().and_then(|n| n.to_str()))
                    .unwrap_or(crate::i18n::t("common.chooseFolder"))
                    .to_string();
                output_row = output_row.child(
                    Button::new(ElementId::Name(format!("set-preset-folder-{pid}").into()))
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Flat)
                        .label(folder_label)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::WatchedFolder)
                                .size(14.0)
                                .color(muted),
                        )
                        .on_click(move |_ev, _w, cx| {
                            let rx = cx.prompt_for_paths(PathPromptOptions {
                                files: false,
                                directories: true,
                                multiple: false,
                                prompt: Some(crate::i18n::t("settings.output.saving.folder.dialogTitle").into()),
                            });
                            let s_f = s_folder.clone();
                            let pid_f = pid_folder.clone();
                            cx.spawn(async move |cx| {
                                if let Ok(Ok(Some(mut paths))) = rx.await {
                                    if let Some(dir) = paths.pop() {
                                        let dir_s = dir.to_string_lossy().to_string();
                                        let _ = cx.update(|cx| {
                                            s_f.update(cx, |s, cx| {
                                                if s.presets_store
                                                    .set_save_folder(&pid_f, Some(dir_s))
                                                {
                                                    s.persist_presets();
                                                    cx.notify();
                                                }
                                            });
                                        });
                                    }
                                }
                            })
                            .detach();
                        }),
                );
            }
            if save_loc != "standard" {
                output_row = output_row.child(
                    div().w(px(220.0)).child(
                        TextInput::new(
                            ElementId::Name(format!("set-preset-tpl-{pid}").into()),
                            tpl_input,
                        )
                        .label(t_or("presets.output.template", "File name")),
                    ),
                );
            }

            let row = div()
                .w_full()
                .py(px(10.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(div().w(px(260.0)).child(TextInput::new(
                            ElementId::Name(format!("set-preset-input-{pid}").into()),
                            name_input,
                        )))
                        .child(actions),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child(preset.summary()),
                )
                .child(output_row);

            list = list.child(Divider::horizontal()).child(row);
        }

        list.into_any_element()
    }

    /// Tauri `ImportContractModal.tsx` parity: "New preset from JSON contract".
    pub(super) fn render_import_contract_modal(
        &self,
        st: &SettingsState,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut gpui_kit::App,
    ) -> AnyElement {
        if !Modal::should_mount("set-import-contract-modal", st.import_contract_open, window, cx) {
            return div().into_any_element();
        }

        let fg = tokens.foreground();
        let danger = tokens.danger();
        let warning = tokens.warning();
        let media_type = st.presets_tab.to_string();

        let textarea = window.use_keyed_state(
            ElementId::Name("set-import-contract-textarea".into()),
            cx,
            |window, cx| TextareaState::new(window, cx),
        );
        let last_gen = window.use_keyed_state(
            ElementId::Name("set-import-contract-last-gen".into()),
            cx,
            |_w, _cx| 0u64,
        );
        if *last_gen.read(cx) != st.import_contract_gen {
            let tpl = starter_contract_json(&media_type);
            let gen_now = st.import_contract_gen;
            last_gen.update(cx, |g, _| *g = gen_now);
            textarea.update(cx, |ta, cx| {
                ta.set_value(tpl, window, cx);
            });
        }

        // Clear stale error banner as soon as the user edits the JSON text.
        let last_text = window.use_keyed_state(
            ElementId::Name("set-import-contract-last-text".into()),
            cx,
            |_w, _cx| String::new(),
        );
        let cur_text = textarea.read(cx).value().to_string();
        if *last_text.read(cx) != cur_text {
            last_text.update(cx, |t, _| *t = cur_text.clone());
            if !st.import_contract_errors.is_empty() {
                let s_clr = self.state.clone();
                cx.spawn(async move |cx| {
                    let _ = cx.update(|cx| {
                        s_clr.update(cx, |s, cx| {
                            if !s.import_contract_errors.is_empty() {
                                s.import_contract_errors.clear();
                                cx.notify();
                            }
                        });
                    });
                })
                .detach();
            }
        }

        let s_close_backdrop = self.state.clone();
        let s_close_cancel = self.state.clone();
        let s_load = self.state.clone();
        let ta_load = textarea.clone();
        let s_val = self.state.clone();
        let ta_val = textarea.clone();
        let s_create = self.state.clone();
        let ta_create = textarea.clone();

        let header = ModalHeader::new().child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(t_or(
                            "contract.import.title",
                            "New preset from JSON contract",
                        )),
                )
                .child(
                    Button::new("set-import-contract-load")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Flat)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::FileExplorer)
                                .size(14.0)
                                .color(fg),
                        )
                        .label(t_or("contract.import.loadFile", "Load .json file"))
                        .on_click(move |_ev, window, cx| {
                            let ta = ta_load.clone();
                            let s_l = s_load.clone();
                            let win_handle = window.window_handle();
                            let rx = crate::sys::fs_ops::open_filtered_paths(
                                crate::i18n::t("contract.import.loadFile"),
                                true,
                                false,
                                false,
                                &["json"],
                            );
                            cx.spawn(async move |cx| {
                                if let Ok(Some(mut paths)) = rx.await {
                                    if let Some(path) = paths.pop() {
                                        match std::fs::read_to_string(&path) {
                                            Ok(contents) => {
                                                let _ = cx.update_window(
                                                    win_handle,
                                                    |_root, window, cx| {
                                                        ta.update(cx, |t, cx| {
                                                            t.set_value(contents, window, cx);
                                                        });
                                                        s_l.update(cx, |s, cx| {
                                                            s.import_contract_errors.clear();
                                                            s.import_contract_warnings.clear();
                                                            cx.notify();
                                                        });
                                                    },
                                                );
                                            }
                                            Err(_) => {
                                                let _ = cx.update(|cx| {
                                                    crate::ui::toast::error(
                                                        cx,
                                                        t_or(
                                                            "contract.import.readFailed",
                                                            "Could not read the contract file.",
                                                        ),
                                                    );
                                                });
                                            }
                                        }
                                    }
                                }
                            })
                            .detach();
                        }),
                ),
        );

        let mut body = ModalBody::new().child(
            TextArea::new(textarea)
                .label(t_or("contract.import.jsonLabel", "CompressO JSON contract"))
                .height(320.0)
                .monospace(true),
        );

        if !st.import_contract_errors.is_empty() {
            let mut err_box = div()
                .id("set-import-contract-errors")
                .w_full()
                .max_h(px(128.0))
                .overflow_y_scroll()
                .rounded(px(12.0))
                .border_1()
                .border_color(rgba(239, 68, 68, 0.40))
                .bg(rgba(239, 68, 68, 0.10))
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .font_family("Menlo")
                .text_size(px(12.0))
                .text_color(danger);
            for err in &st.import_contract_errors {
                err_box = err_box.child(div().w_full().child(err.clone()));
            }
            body = body.child(err_box);
        }

        if !st.import_contract_warnings.is_empty() {
            let mut warn_box = div()
                .id("set-import-contract-warnings")
                .w_full()
                .max_h(px(96.0))
                .overflow_y_scroll()
                .rounded(px(12.0))
                .border_1()
                .border_color(rgba(245, 158, 11, 0.40))
                .bg(rgba(245, 158, 11, 0.10))
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .text_size(px(12.0))
                .text_color(warning);
            for warn in &st.import_contract_warnings {
                warn_box = warn_box.child(div().w_full().child(warn.clone()));
            }
            body = body.child(warn_box);
        }

        let footer = ModalFooter::new().child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    Button::new("set-import-contract-validate")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Flat)
                        .label(t_or("contract.import.validate", "Validate"))
                        .on_click(move |_ev, _w, cx| {
                            let raw = ta_val.read(cx).value().to_string();
                            match parse_and_validate_contract(&raw) {
                                Ok((_contract, warnings)) => {
                                    s_val.update(cx, |s, cx| {
                                        s.import_contract_errors.clear();
                                        s.import_contract_warnings = warnings;
                                        cx.notify();
                                    });
                                    crate::ui::toast::success(cx, crate::i18n::t("nativeUi.valid"));
                                }
                                Err((errors, warnings)) => {
                                    s_val.update(cx, |s, cx| {
                                        s.import_contract_errors = errors;
                                        s.import_contract_warnings = warnings;
                                        cx.notify();
                                    });
                                }
                            }
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            Button::new("set-import-contract-cancel")
                                .size(ButtonSize::Sm)
                                .variant(ButtonVariant::Flat)
                                .label(t_or("common.cancel", "Cancel"))
                                .on_click(move |_ev, _w, cx| {
                                    s_close_cancel.update(cx, |s, cx| {
                                        s.import_contract_open = false;
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("set-import-contract-create")
                                .size(ButtonSize::Sm)
                                .variant(ButtonVariant::Solid)
                                .color(ButtonColor::Primary)
                                .label(t_or("contract.import.create", "Create preset"))
                                .on_click(move |_ev, _w, cx| {
                                    let raw = ta_create.read(cx).value().to_string();
                                    let (normalized, warnings) =
                                        match parse_and_validate_contract(&raw) {
                                            Ok(ok) => ok,
                                            Err((errors, warnings)) => {
                                                s_create.update(cx, |s, cx| {
                                                    s.import_contract_errors = errors;
                                                    s.import_contract_warnings = warnings;
                                                    cx.notify();
                                                });
                                                return;
                                            }
                                        };

                                    let mut created_toast: Option<String> = None;
                                    s_create.update(cx, |s, cx| {
                                        let mt = normalized["mediaType"]
                                            .as_str()
                                            .unwrap_or("video")
                                            .to_string();
                                        let wanted_name = normalized["name"]
                                            .as_str()
                                            .unwrap_or("")
                                            .trim()
                                            .to_string();

                                        let conflict = wanted_name.eq_ignore_ascii_case("standard")
                                            || s.presets_store.presets.iter().any(|p| {
                                                p.media_type == mt
                                                    && p.name.eq_ignore_ascii_case(&wanted_name)
                                            });
                                        if conflict {
                                            s.import_contract_errors = vec![format!(
                                                "A {mt} preset named \"{wanted_name}\" already exists."
                                            )];
                                            s.import_contract_warnings = warnings;
                                            cx.notify();
                                            return;
                                        }

                                        let mut preset = contract_to_preset(
                                            nanoid::nanoid!(10),
                                            &normalized,
                                        );
                                        preset.revision = Some(1);
                                        preset.updated_at = Some(
                                            time::OffsetDateTime::now_utc()
                                                .format(
                                                    &time::format_description::well_known::Rfc3339,
                                                )
                                                .unwrap_or_else(|_| {
                                                    String::from("1970-01-01T00:00:00Z")
                                                }),
                                        );
                                        let preset_name = preset.name.clone();
                                        let preset_mt = preset.media_type.clone();
                                        s.presets_store.presets.push(preset);
                                        s.persist_presets();
                                        s.presets_tab = preset_mt.into();
                                        s.import_contract_errors.clear();
                                        s.import_contract_warnings.clear();
                                        s.import_contract_open = false;
                                        created_toast = Some(t_fmt(
                                            "presets.saved",
                                            "Saved preset \"{{name}}\"",
                                            &[("name", &preset_name)],
                                        ));
                                        cx.notify();
                                    });
                                    if let Some(msg) = created_toast {
                                        crate::ui::toast::success(cx, msg);
                                    }
                                }),
                        ),
                ),
        );

        Modal::new("set-import-contract-modal", st.import_contract_open)
            .max_width(580.0)
            .priority(20)
            .motion(ModalMotion::ZoomIn)
            .on_close(move |_w, cx| {
                s_close_backdrop.update(cx, |s, cx| {
                    s.import_contract_open = false;
                    cx.notify();
                });
            })
            .child(header)
            .child(body)
            .child(footer)
            .into_any_element()
    }
}
