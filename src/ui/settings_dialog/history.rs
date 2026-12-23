use super::*;

impl SettingsDialog {
    pub(super) fn render_history(
        &self,
        st: &SettingsState,
        tokens: &ThemeTokens,
        history_search_input: Entity<InputState>,
        cx: &gpui_kit::App,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.divider();
        let success_fg = tokens.success_flat_text();
        let s_clr = self.state.clone();

        let query = history_search_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let filtered: Arc<Vec<HistoryEntry>> = Arc::new(
            st.history_entries
                .iter()
                .rev()
                .filter(|e| {
                    if query.is_empty() {
                        return true;
                    }
                    e.file_name().to_ascii_lowercase().contains(&query)
                        || e.original_path.to_ascii_lowercase().contains(&query)
                        || e.preset_name
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&query)
                        || e.watch_folder_name
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&query)
                })
                .cloned()
                .collect(),
        );

        let stats = compute_stats(&st.history_entries);
        let total_orig: u64 = st
            .history_entries
            .iter()
            .filter_map(|e| e.original_size)
            .sum();
        let total_out: u64 = st
            .history_entries
            .iter()
            .filter_map(|e| e.output_size)
            .sum();

        let stat_cell = |label: &'static str, value: AnyElement, right_border: bool| {
            let mut c = div()
                .flex_1()
                .min_w(px(0.0))
                .px(px(12.0))
                .py(px(10.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(muted)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(label),
                )
                .child(value);
            if right_border {
                c = c.border_r_1().border_color(border);
            }
            c
        };

        let saved_gb = stats.total_saved_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let saved_val = if saved_gb >= 1.0 {
            AnimatedNumber::new("set-hist-saved", saved_gb, |v| format!("{v:.2} GB"))
                .font_size(15.0)
                .font_weight(FontWeight::MEDIUM)
                .into_any_element()
        } else {
            div()
                .text_size(px(15.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(format_bytes(stats.total_saved_bytes))
                .into_any_element()
        };

        let stats_strip = div()
            .flex_shrink_0()
            .w_full()
            .rounded(px(10.0))
            .border_1()
            .border_color(border)
            .flex()
            .flex_row()
            .child(stat_cell(crate::i18n::t("settings.history.stats.saved"), saved_val, true))
            .child(stat_cell(
                crate::i18n::t("settings.history.stats.files"),
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(stats.total_files.to_string())
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                crate::i18n::t("settings.history.stats.original"),
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(format_bytes(total_orig))
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                crate::i18n::t("settings.history.stats.output"),
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(format_bytes(total_out))
                    .into_any_element(),
                true,
            ))
            .child(stat_cell(
                crate::i18n::t("settings.history.stats.reduction"),
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(format!("{:.0}%", stats.avg_reduction_pct))
                    .into_any_element(),
                false,
            ));

        let mut table = div().w_full().flex_1().min_h(px(56.)).flex().flex_col();
        if filtered.is_empty() {
            table = table.child(
                div()
                    .w_full()
                    .py(px(36.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(muted)
                    .child(if st.history_entries.is_empty() {
                        crate::i18n::t("settings.history.empty")
                    } else {
                        crate::i18n::t("settings.history.noResults")
                    }),
            );
        } else {
            let row_count = filtered.len();
            let items = filtered.clone();
            let on_reopen_cb = self.on_reopen_history.clone();
            table = table.child(
                gpui_kit::uniform_list("set-history-virtual", row_count, move |range, _w, _cx| {
                    let mut out: Vec<AnyElement> = Vec::with_capacity(range.len());
                    for i in range {
                        let Some(entry) = items.get(i) else {
                            continue;
                        };
                        let name = entry.file_name();
                        let preset = entry.preset_name.as_deref().filter(|name| *name != "Standard").unwrap_or(crate::i18n::t("presets.standard"));
                        let src = match entry.source.as_str() {
                            "dropZone" => crate::i18n::t("settings.history.source_dropZone"),
                            "watchedFolder" => {
                                entry.watch_folder_name.as_deref().unwrap_or(crate::i18n::t("settings.pages.watchedFolders"))
                            }
                            "commandLine" => "CLI",
                            _ => crate::i18n::t("settings.history.source_main"),
                        };
                        let date = format_history_date(entry.completed_at);
                        let folder_tag = entry
                            .folder_name
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .map(|f| format!("📁 {f}"));
                        let mut meta_parts: Vec<String> = Vec::new();
                        if !date.is_empty() {
                            meta_parts.push(date);
                        }
                        if let Some(ft) = folder_tag {
                            meta_parts.push(ft);
                        }
                        meta_parts.push(src.to_string());
                        meta_parts.push(preset.to_string());
                        let meta = meta_parts.join(" · ");
                        let sizes = match (entry.original_size, entry.output_size) {
                            (Some(o), Some(out_s)) => {
                                format!("{} → {}", format_bytes(o), format_bytes(out_s))
                            }
                            (Some(o), None) => format_bytes(o),
                            _ => String::new(),
                        };
                        let sizes = if entry.output_count > 1 {
                            let key = if entry.media_type == "document" {
                                "settings.history.pageOutputs_other"
                            } else {
                                "clips.count_other"
                            };
                            let count = crate::i18n::t_fmt(key, "{{count}}", &[("count", &entry.output_count.to_string())]);
                            format!("{sizes} · {count}")
                        } else {
                            sizes
                        };
                        let pct = entry
                            .reduction_pct()
                            .filter(|&p| p > 0.0)
                            .map(|p| crate::i18n::t_fmt("queue.status.smaller", "{{value}}% smaller", &[("value", &format!("{p:.0}"))]))
                            .unwrap_or_default();
                        let original_path = entry.original_path.clone();
                        let output_path = entry.output_path.clone();
                        let replaced = output_path.as_ref() == Some(&original_path);
                        let missing = replaced || !PathBuf::from(&original_path).is_file();
                        let eid = entry.id.clone();

                        // uniform_list measures one row, including the separator slot.
                        let mut row_wrap = div().w_full().h(px(56.)).flex().flex_col();
                        if i > 0 {
                            row_wrap = row_wrap.child(Divider::horizontal());
                        }
                        row_wrap = row_wrap.child(
                            div()
                                .w_full()
                                .h(px(55.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .text_color(fg)
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(muted)
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(meta),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_end()
                                        .gap(px(1.0))
                                        .child(
                                            div().text_size(px(11.5)).text_color(muted).child(sizes),
                                        )
                                        .when(!pct.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(success_fg)
                                                    .child(pct),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(2.0))
                                        .when(entry.contract.is_some(), |d| {
                                            let tooltip = if missing {
                                                t_or(
                                                    "settings.history.missingOriginal",
                                                    "The original file was moved or deleted.",
                                                )
                                            } else {
                                                t_or(
                                                    "settings.history.reopenWithSettings",
                                                    "Open with same settings",
                                                )
                                            };
                                            let reopen_entry = entry.clone();
                                            let on_reopen = on_reopen_cb.clone();
                                            d.child(Tooltip::new(
                                                ElementId::Name(
                                                    format!("hist-reopen-tip-{eid}").into(),
                                                ),
                                                tooltip,
                                                Button::new(ElementId::Name(
                                                    format!("hist-reopen-{eid}").into(),
                                                ))
                                                .variant(ButtonVariant::Light)
                                                .icon_only()
                                                .disabled(missing)
                                                .start_content(
                                                    CompressoIcon::new(CompressoIconName::Redo)
                                                        .size(15.0)
                                                        .color(muted),
                                                )
                                                .on_click(move |_ev, _w, cx| {
                                                    if let Some(cb) = &on_reopen {
                                                        cb(&reopen_entry, cx);
                                                    }
                                                }),
                                            ))
                                        })
                                        .child(Tooltip::new(
                                            ElementId::Name(format!("hist-orig-tip-{eid}").into()),
                                            if replaced {
                                                crate::i18n::t("settings.output.saving.replaceOriginal.trashed")
                                            } else if missing {
                                                crate::i18n::t("settings.history.missingOriginal")
                                            } else {
                                                t_or("settings.history.original", "Original")
                                            },
                                            Button::new(ElementId::Name(
                                                format!("hist-rev-{eid}").into(),
                                            ))
                                            .variant(ButtonVariant::Light)
                                            .disabled(missing)
                                            .icon_only()
                                            .start_content(
                                                CompressoIcon::new(CompressoIconName::FileExplorer)
                                                    .size(15.0)
                                                    .color(muted),
                                            )
                                            .on_click({
                                                let original_path = original_path.clone();
                                                move |_ev, _w, cx| {
                                                    let path = PathBuf::from(&original_path);
                                                    if !path.exists() {
                                                        crate::ui::toast::error(
                                                            cx,
                                                            t_or(
                                                                "settings.history.missing",
                                                                "This file was moved or deleted.",
                                                            ),
                                                        );
                                                        return;
                                                    }
                                                    if let Err(err) = reveal_in_file_manager(&path)
                                                    {
                                                        crate::ui::toast::error(cx, err);
                                                    }
                                                }
                                            }),
                                        ))
                                        .child(Tooltip::new(
                                            ElementId::Name(format!("hist-out-tip-{eid}").into()),
                                            match &output_path {
                                                Some(_) => {
                                                    t_or("settings.history.output", "Output")
                                                }
                                                None => t_or(
                                                    "settings.history.notSaved",
                                                    "This output was not saved.",
                                                ),
                                            },
                                            Button::new(ElementId::Name(
                                                format!("hist-open-{eid}").into(),
                                            ))
                                            .variant(ButtonVariant::Light)
                                            .icon_only()
                                            .disabled(output_path.is_none())
                                            .start_content(
                                                CompressoIcon::new(CompressoIconName::ExternalLink)
                                                    .size(15.0)
                                                    .color(muted),
                                            )
                                            .on_click({
                                                let output_path = output_path.clone();
                                                move |_ev, _w, cx| {
                                                    let Some(out) = &output_path else {
                                                        return;
                                                    };
                                                    let path = PathBuf::from(out);
                                                    if !path.exists() {
                                                        crate::ui::toast::error(
                                                            cx,
                                                            t_or(
                                                                "settings.history.missing",
                                                                "This file was moved or deleted.",
                                                            ),
                                                        );
                                                        return;
                                                    }
                                                    if let Err(err) = reveal_in_file_manager(&path)
                                                    {
                                                        crate::ui::toast::error(cx, err);
                                                    }
                                                }
                                            }),
                                        )),
                                ),
                        );
                        out.push(row_wrap.into_any_element());
                    }
                    out
                })
                .w_full()
                .h_full(),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .child(
                                TextInput::new("set-hist-search", history_search_input)
                                    .start_content(
                                        CompressoIcon::new(CompressoIconName::Search)
                                            .size(16.0)
                                            .color(muted),
                                    ),
                            ),
                    )
                    .child(
                        Button::new("set-hist-clear")
                            .size(ButtonSize::Sm)
                            .font_weight(FontWeight::NORMAL)
                            .variant(ButtonVariant::Solid)
                            .color(if st.confirm_clear_history {
                                ButtonColor::Danger
                            } else {
                                ButtonColor::Default
                            })
                            .custom_text_color(if st.confirm_clear_history {
                                rgb(WHITE1.0, WHITE1.1, WHITE1.2)
                            } else {
                                tokens.danger_flat_text()
                            })
                            .disabled(st.history_entries.is_empty())
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Trash)
                                    .size(14.0)
                                    .color(if st.confirm_clear_history {
                                        rgb(WHITE1.0, WHITE1.1, WHITE1.2)
                                    } else {
                                        tokens.danger_flat_text()
                                    }),
                            )
                            .end_content(AnimatedLabel::new(
                                "set-hist-clear-lbl",
                                if st.confirm_clear_history {
                                    t_or("settings.history.clearConfirm", "Clear all entries")
                                } else {
                                    t_or("settings.history.clear", "Clear history")
                                },
                            ))
                            .on_click(move |_ev, _w, cx| {
                                let was_confirming = s_clr.read(cx).confirm_clear_history;
                                s_clr.update(cx, |s, cx| {
                                    if was_confirming {
                                        let _ = crate::core::history::clear_history();
                                        s.history_entries = Arc::new(Vec::new());
                                        s.confirm_clear_history = false;
                                    } else {
                                        s.confirm_clear_history = true;
                                    }
                                    cx.notify();
                                });
                                if was_confirming {
                                    crate::ui::toast::success(cx, crate::i18n::t("nativeUi.historyCleared"));
                                }
                            }),
                    ),
            )
            .child(stats_strip)
            .child(table)
            .into_any_element()
    }

}
