use super::CompressoApp;
use crate::core::planning::{
    apply_file_name_template, get_legacy_prefix_from_template, sanitize_file_name_part,
};
use crate::i18n::{t_fmt, t_or};
use crate::ui::settings_dialog::SettingsPageId;
use crate::ui::tokens::ThemeTokens;
use crate::ui::{
    Button, ButtonColor, ButtonSize, ButtonVariant, Modal, ModalMotion, Select, SelectOption,
    SettingLink, TextInput,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, px, AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Subscription, Window,
};
use serde_json::json;

pub(super) struct SavePreset {
    kind: &'static str,
    name: Entity<InputState>,
    location: String,
    folder: Option<String>,
    template: Entity<InputState>,
    _listeners: Vec<Subscription>,
}

impl SavePreset {
    fn name(&self, cx: &gpui_kit::App) -> String {
        self.name.read(cx).value().trim().to_string()
    }

    fn duplicate(&self, app: &CompressoApp, cx: &gpui_kit::App) -> bool {
        let name = self.name(cx).to_lowercase();
        name == "standard"
            || app
                .settings_state
                .read(cx)
                .presets_store
                .presets
                .iter()
                .any(|p| p.media_type == self.kind && p.name.to_lowercase() == name)
    }
}

impl CompressoApp {
    pub(super) fn open_save_preset(
        &mut self,
        kind: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = t_or(&format!("presets.save.placeholder_{kind}"), "");
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .validate(|text, _| text.encode_utf16().count() <= 40)
        });
        let settings = self.settings_state.read(cx);
        let folder = settings.save_folder.clone();
        let initial = settings.output_file_name_template.clone();
        let template = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t_or(
                    "settings.output.saving.prefix.placeholder",
                    "Keep original name",
                ))
                .default_value(initial)
        });
        let listeners = vec![
            cx.subscribe(&name, |this, _, event, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.confirm_save_preset(cx);
                }
                cx.notify();
            }),
            cx.subscribe(&template, |_, _, _: &InputEvent, cx| cx.notify()),
        ];
        name.update(cx, |s, cx| s.focus(window, cx));
        self.save_preset = Some(SavePreset {
            kind,
            name,
            location: "standard".into(),
            folder,
            template,
            _listeners: listeners,
        });
        self.preset_save_open = true;
        cx.notify();
    }

    fn confirm_save_preset(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &self.save_preset else {
            return;
        };
        let name = draft.name(cx);
        if !self.preset_save_open
            || self.settings_state.read(cx).is_open
            || name.is_empty()
            || draft.duplicate(self, cx)
        {
            return;
        }
        let kind = draft.kind;
        let batch = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let (applied, settings) = match kind {
            "document" => (
                if batch {
                    &self.batch.document_preset_id
                } else {
                    &self.document_preset_applied_id
                },
                self.document_config.to_preset_settings(),
            ),
            "image" => (
                if batch {
                    &self.batch.image_preset_id
                } else {
                    &self.image_preset_applied_id
                },
                self.image_config.to_preset_settings(),
            ),
            "audio" if batch => (
                &self.batch.audio_preset_id,
                Self::cfg_to_audio_preset_settings(&self.batch.common_audio_config),
            ),
            "audio" => (
                &self.preset_applied_id,
                Self::cfg_to_audio_preset_settings(&self.video_config),
            ),
            _ => (
                if batch {
                    &self.batch.video_preset_id
                } else {
                    &self.preset_applied_id
                },
                Self::cfg_to_preset_settings(&self.video_config),
            ),
        };
        let output = (draft.location != "standard").then(|| {
            let template = sanitize_file_name_part(&draft.template.read(cx).value());
            json!({
                "saveLocation": draft.location,
                "saveFolder": draft.folder,
                "fileNameTemplate": template,
                "filePrefix": get_legacy_prefix_from_template(&template),
            })
        });
        let id = self.settings_state.update(cx, |s, cx| {
            let id = s.presets_store.duplicate(applied, kind).id;
            if let Some(p) = s.presets_store.presets.iter_mut().find(|p| p.id == id) {
                p.name = name.clone();
                p.settings = settings;
                p.output = output;
            }
            s.persist_presets();
            cx.notify();
            id
        });
        match kind {
            "document" => {
                self.document_config.preset_name = name;
                if batch {
                    self.batch.document_preset_id = id;
                    self.batch.document_preset_snapshot =
                        Some(self.document_config.snapshot());
                } else {
                    self.document_preset_applied_id = id;
                    self.document_preset_snapshot = Some(self.document_config.snapshot());
                }
            }
            "image" => {
                self.image_config.preset_name = name;
                if batch {
                    self.batch.image_preset_id = id;
                    self.batch.image_preset_snapshot = Some(format!("{:?}", self.image_config));
                } else {
                    self.image_preset_applied_id = id;
                    self.image_preset_snapshot = Some(self.image_cfg_snapshot());
                }
            }
            "audio" if batch => {
                self.batch.common_audio_config.preset_name = name;
                self.batch.audio_preset_id = id;
                self.batch.audio_preset_snapshot =
                    Some(format!("{:?}", self.batch.common_audio_config));
            }
            _ => {
                self.video_config.preset_name = name;
                if batch {
                    self.batch.video_preset_id = id;
                    self.batch.video_preset_snapshot = Some(format!("{:?}", self.video_config));
                } else {
                    self.preset_applied_id = id;
                    self.preset_snapshot = Some(self.cfg_snapshot());
                }
            }
        }
        if batch {
            self.sync_batch_common_from_live();
        }
        self.preset_save_open = false;
        cx.notify();
    }

    fn choose_preset_folder(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &self.save_preset else {
            return;
        };
        let name = draft.name.clone();
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                t_or(
                    "settings.output.saving.folder.dialogTitle",
                    "Choose a folder",
                )
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = rx.await {
                if let Some(path) = paths.pop() {
                    let _ = this.update(cx, |app, cx| {
                        if let Some(d) = app.save_preset.as_mut().filter(|d| d.name == name) {
                            d.folder = Some(path.to_string_lossy().into_owned());
                            d.location = "fixedFolder".into();
                            cx.notify();
                        }
                    });
                }
            }
        })
        .detach();
    }

    pub(super) fn render_save_preset(
        &self,
        draft: &SavePreset,
        open: bool,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let kind = draft.kind;
        let name = draft.name(cx);
        let duplicate = draft.duplicate(self, cx);
        let mut field = TextInput::new("save-preset-name", draft.name.clone())
            .padding_x(0.)
            .label(t_or("presets.save.name", "Name"));
        if duplicate {
            field = field.error_message(t_or(
                "presets.save.nameTaken",
                "A preset with this name already exists.",
            ));
        }

        let hint = t_or("presets.save.hint", "<setting>Presets</setting>");
        let (before, marked) = hint.split_once("<setting>").unwrap_or(("", hint));
        let (label, after) = marked.split_once("</setting>").unwrap_or((marked, ""));
        let state = self.settings_state.clone();
        let focus = self.focus_handle.clone();
        let help = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .text_size(px(12.))
            .text_color(tokens.muted_foreground())
            .child(div().child(before.trim_end()))
            .child(
                div()
                    .ml(px(if before.ends_with(char::is_whitespace) {
                        3.
                    } else {
                        0.
                    }))
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(SettingLink::new("save-preset-settings", label).on_click(
                        move |window, cx| {
                            window.focus(&focus, cx);
                            state.update(cx, |s, cx| {
                                s.page = SettingsPageId::Presets;
                                s.presets_tab = kind.into();
                                s.is_open = true;
                                cx.notify();
                            });
                            cx.stop_propagation();
                        },
                    ))
                    .child(after),
            );

        let owner = cx.entity();
        let mut location = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(12.))
                    .child(t_or("presets.output.location", "Save location")),
            )
            .child(
                Select::new(
                    "save-preset-location",
                    vec![
                        SelectOption::new(
                            "standard",
                            t_or(
                                "presets.output.followStandard",
                                "Same as the Standard preset",
                            ),
                        ),
                        SelectOption::new(
                            "sameFolder",
                            t_or(
                                "settings.output.saving.location.option_sameFolder",
                                "Same folder as original",
                            ),
                        ),
                        SelectOption::new(
                            "fixedFolder",
                            t_or(
                                "settings.output.saving.location.option_fixedFolder",
                                "Fixed folder",
                            ),
                        ),
                        SelectOption::new(
                            "ask",
                            t_or(
                                "settings.output.saving.location.option_ask",
                                "Ask every time",
                            ),
                        ),
                    ],
                )
                .trigger_text_size(14.)
                .selected_value(draft.location.clone())
                .on_change(move |value, _, cx| {
                    owner.update(cx, |this, cx| {
                        let Some(draft) = &mut this.save_preset else {
                            return;
                        };
                        if value.as_ref() == "fixedFolder"
                            && draft.folder.as_deref().is_none_or(str::is_empty)
                        {
                            this.choose_preset_folder(cx);
                        } else {
                            draft.location = value.to_string();
                            cx.notify();
                        }
                    });
                }),
            );
        if draft.location == "fixedFolder" {
            location = location.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(12.))
                            .text_color(tokens.muted_foreground())
                            .child(draft.folder.clone().unwrap_or_default()),
                    )
                    .child(
                        Button::new("save-preset-folder")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label(t_or("settings.output.saving.folder.change", "Change"))
                            .on_click(cx.listener(|this, _, _, cx| this.choose_preset_folder(cx))),
                    ),
            );
        }
        let mut naming = div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(6.));
        if draft.location != "standard" {
            let mut chips = div().flex().flex_row().flex_wrap().gap(px(4.));
            for token in ["{name}", "{date}", "{time}", "{preset}"] {
                let input = draft.template.clone();
                chips = chips.child(
                    div()
                        .id(token)
                        .rounded(px(6.))
                        .border_1()
                        .border_color(tokens.border())
                        .px(px(6.))
                        .py(px(2.))
                        .text_size(px(10.))
                        .cursor_pointer()
                        .hover(|s| s.bg(tokens.default_light_hover_bg()))
                        .on_click(move |_, window, cx| {
                            input.update(cx, |s, cx| {
                                s.focus(window, cx);
                                s.insert(token, window, cx);
                            })
                        })
                        .child(token),
                );
            }
            let template = sanitize_file_name_part(&draft.template.read(cx).value());
            let example = apply_file_name_template(
                "video.mp4",
                Some(&template),
                Some(if name.is_empty() { "Standard" } else { &name }),
            );
            naming = naming
                .child(
                    TextInput::new("save-preset-template", draft.template.clone())
                        .padding_x(0.)
                        .label(t_or("settings.output.saving.prefix.title", "File naming")),
                )
                .child(chips)
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(tokens.muted_foreground())
                        .truncate()
                        .child(t_fmt(
                            "settings.output.saving.prefix.preview",
                            "Example: {{example}}",
                            &[("example", &example)],
                        )),
                );
        }
        Modal::new("save-preset", open)
            .max_width(576.)
            .motion(ModalMotion::ZoomIn)
            .on_close({
                let app = cx.entity();
                move |_, cx| {
                    app.update(cx, |this, cx| {
                        this.preset_save_open = false;
                        cx.notify();
                    })
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px(px(23.))
                    .py(px(15.))
                    .gap(px(9.))
                    .font_weight(FontWeight::NORMAL)
                    .child(
                        div()
                            .text_size(px(18.))
                            .line_height(px(28.))
                            .child(t_or(&format!("presets.save.title_{kind}"), "Save Preset")),
                    )
                    .child(field)
                    .child(help)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap(px(12.))
                            .child(location)
                            .child(naming),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .mt(px(15.))
                            .child(
                                Button::new("save-preset-cancel")
                                    .size(ButtonSize::Sm)
                                    .font_weight(FontWeight::NORMAL)
                                    .variant(ButtonVariant::Flat)
                                    .label(t_or("common.cancel", "Cancel"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.preset_save_open = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("save-preset-confirm")
                                    .size(ButtonSize::Sm)
                                    .font_weight(FontWeight::NORMAL)
                                    .variant(ButtonVariant::Solid)
                                    .color(ButtonColor::Primary)
                                    .label(t_or("common.save", "Save"))
                                    .disabled(name.is_empty() || duplicate)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.confirm_save_preset(cx)),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}
