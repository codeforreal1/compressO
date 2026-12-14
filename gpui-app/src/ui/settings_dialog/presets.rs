use super::*;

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
                        TabItem::new("video", "Video"),
                        TabItem::new("image", "Image"),
                        TabItem::new("audio", "Audio"),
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
                let mt_new = media_type.clone();
                Button::new("set-new-contract")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .start_content(CompressoIcon::new(CompressoIconName::Plus).size(15.0).color(fg))
                    .label(t_or("presets.newFromContract", "New from contract"))
                    .on_click(move |_ev, _w, cx| {
                        s_new.update(cx, |s, cx| {
                            s.presets_store.duplicate(STANDARD_PRESET_ID, &mt_new);
                            s.persist_presets();
                            cx.notify();
                        });
                        crate::ui::toast::success(cx, "Preset created");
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
                        crate::ui::toast::success(cx, "Default preset set to Standard");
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
                        crate::ui::toast::success(cx, "Preset duplicated");
                    }),
            );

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
                    .child("Same format as input · Quality 50% · Metadata removed"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child("Its save location and file naming are set in")
                    .child(
                        SettingLink::new("set-preset-go-out", "Output.").on_click(move |_w, cx| {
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
                    ),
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
                    .placeholder("Preset name")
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
                            crate::ui::toast::success(cx, "Preset duplicated");
                        }),
                )
                .child(
                    Button::new(ElementId::Name(format!("set-preset-del-{pid}").into()))
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .start_content(CompressoIcon::new(CompressoIconName::Trash).size(15.0).color(danger))
                        .on_click(move |_ev, _w, cx| {
                            s_del.update(cx, |s, cx| {
                                if s.presets_store.delete(&pid_del) {
                                    s.persist_presets();
                                    cx.notify();
                                }
                            });
                            crate::ui::toast::success(cx, "Preset deleted");
                        }),
                );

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
                .child(
                    div().w(px(240.0)).child(
                        Select::new(
                            ElementId::Name(format!("set-preset-loc-{pid}").into()),
                            vec![
                                SelectOption::new("standard", "Same as the Standard preset"),
                                SelectOption::new("sameFolder", "Same folder as original"),
                                SelectOption::new("ask", "Ask every time"),
                            ],
                        )
                        .label(t_or("presets.output.location", "Save location"))
                        .selected_value(preset.save_location())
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

            list = list.child(Divider::horizontal()).child(row);
        }

        list.into_any_element()
    }

}
