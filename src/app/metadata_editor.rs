use super::CompressoApp;
use crate::core::{
    domain::MediaMetadataConfig,
    metadata::{supported, utc},
};
use crate::i18n::t;
use crate::ui::{tokens::ThemeTokens, Button, CompressoIconName, Modal, TextInput, Tooltip};
use gpui_kit::component::{
    date_picker::{DatePicker, DatePickerState, DateTime},
    input::{InputEvent, InputState},
    time_field::TimePrecision,
    Sizable, Size,
};
use gpui_kit::{
    div, px, AnyElement, App, AppContext, Context, Entity, Focusable, InteractiveElement,
    IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window,
};

pub(super) struct Editor {
    media_id: String,
    ext: String,
    rows: Vec<Row>,
}

enum Field {
    Text(Entity<InputState>),
    Date(Entity<DatePickerState>),
}

struct Row {
    key: &'static str,
    original: String,
    field: Field,
}

fn date_value(value: &str) -> String {
    utc(value)
        .map(|d| d.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_else(|| value.to_owned())
}

impl Row {
    fn value(&self, cx: &App) -> String {
        match &self.field {
            Field::Text(input) => input.read(cx).value().to_string(),
            Field::Date(input) => input
                .read(cx)
                .date_time()
                .start()
                .map(|d| format!("{d}Z"))
                .unwrap_or_default(),
        }
    }
    fn set(&self, value: &str, w: &mut Window, cx: &mut App) {
        match &self.field {
            Field::Text(input) => input.update(cx, |s, cx| s.set_value(value.to_owned(), w, cx)),
            Field::Date(input) => input.update(cx, |s, cx| {
                s.set_date_time(DateTime::Single(utc(value)), w, cx)
            }),
        }
    }
    fn edit(&self, cx: &App) -> Option<String> {
        let value = self.value(cx);
        if value == self.original || value.trim() == self.original {
            return None;
        }
        Some(value.trim().to_owned())
    }
}

pub(super) fn summary(edits: &MediaMetadataConfig) -> String {
    let mut changed = 0;
    let mut removed = 0;
    for (_, value) in edits.fields() {
        match value {
            Some("") => removed += 1,
            Some(_) => changed += 1,
            None => {}
        }
    }
    let mut parts = Vec::new();
    if changed > 0 {
        parts.push(format!("{} {changed}", t("metadata.modified")));
    }
    if removed > 0 {
        parts.push(format!("{} {removed}", t("metadata.removed")));
    }
    if parts.is_empty() {
        t("metadata.kept").to_owned()
    } else {
        parts.join(" · ")
    }
}

impl CompressoApp {
    pub(super) fn open_metadata_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(media) = self.active_single_media() else {
            return;
        };
        let ext = self.video_config.resolved_extension(&media.extension);
        let mut rows = Vec::new();
        for ((key, original), (_, edit)) in media
            .metadata
            .fields()
            .into_iter()
            .zip(self.video_config.custom_metadata.fields())
        {
            if !supported(&ext, key) {
                continue;
            }
            let original = original.unwrap_or_default();
            let value = edit.unwrap_or(original);
            let date = key == "creationTime" && (original.is_empty() || utc(original).is_some());
            let field = if date {
                let input = cx.new(|cx| {
                    let mut state = DatePickerState::new(w, cx)
                        .time_precision(TimePrecision::Second)
                        .date_format("%Y-%m-%d %H:%M:%S");
                    if matches!(ext.as_str(), "mp4" | "mov" | "m4a") {
                        state = state.disabled_matcher(|d: &jiff::civil::Date| d.year() < 1970);
                    }
                    state.set_date_time(DateTime::Single(utc(value)), w, cx);
                    state
                });
                cx.observe(&input, |_, _, cx| cx.notify()).detach();
                Field::Date(input)
            } else {
                let input = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder("—")
                        .default_value(value.to_owned())
                });
                cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify()
                    }
                })
                .detach();
                Field::Text(input)
            };
            rows.push(Row {
                key,
                original: if date {
                    date_value(original)
                } else {
                    original.to_owned()
                },
                field,
            });
        }
        self.metadata_editor = Some(Editor {
            media_id: media.id.clone(),
            ext,
            rows,
        });
        self.metadata_open = true;
        cx.notify();
    }

    pub(super) fn render_metadata_editor(
        &self,
        editor: &Editor,
        open: bool,
        tokens: &ThemeTokens,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut list = div()
            .id("metadata-list")
            .w_full()
            .max_h((w.viewport_size().height - px(176.)).max(px(100.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.));
        let mut valid = true;
        for (i, row) in editor.rows.iter().enumerate() {
            let edit = row.edit(cx);
            let removed = edit.as_deref() == Some("");
            let dirty = edit.is_some();
            let mut label = t(&format!("metadata.{}.label", row.key)).to_owned();
            if row.key == "creationTime" {
                label.push_str(" (UTC)");
                if edit.as_deref().is_some_and(|v| {
                    !v.is_empty() && crate::core::metadata::creation_time(v, &editor.ext).is_err()
                }) {
                    valid = false;
                }
            }
            let input = match &row.field {
                Field::Text(input) => {
                    TextInput::new(("metadata-input", i), input.clone()).into_any_element()
                }
                Field::Date(input) => {
                    let (bg, border) = crate::ui::glass::glass_track(tokens.dark);
                    let hover = crate::ui::glass::glass_track_hover(tokens.dark);
                    let focused = input.read(cx).focus_handle(cx).contains_focused(w, cx);
                    div()
                        .id("metadata-date-field")
                        .w_full()
                        .pl(px(8.))
                        .h(px(32.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(border)
                        .bg(if focused { hover } else { bg })
                        .hover(move |style| style.bg(hover))
                        .child(
                            DatePicker::new(input)
                                .with_size(Size::Medium)
                                .appearance(false)
                                .cleanable(false)
                                .placeholder("—"),
                        )
                        .into_any_element()
                }
            };
            let color = if removed {
                tokens.danger_flat_text()
            } else if dirty {
                tokens.primary()
            } else {
                tokens.foreground()
            };
            let button = |reset: bool| {
                let (id, icon, hint) = if reset {
                    ("meta-reset", CompressoIconName::Undo, t("common.reset"))
                } else {
                    ("meta-clear", CompressoIconName::Trash, t("common.delete"))
                };
                Tooltip::new(
                    (
                        if reset {
                            "meta-reset-tip"
                        } else {
                            "meta-clear-tip"
                        },
                        i,
                    ),
                    hint,
                    Button::new((id, i))
                        .xs()
                        .light()
                        .icon_only()
                        .icon(icon, 14.)
                        .disabled(if reset {
                            !dirty
                        } else {
                            row.value(cx).is_empty()
                        })
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if let Some(row) =
                                this.metadata_editor.as_ref().and_then(|e| e.rows.get(i))
                            {
                                row.set(if reset { &row.original } else { "" }, w, cx);
                                cx.notify();
                            }
                        })),
                )
            };
            list = list.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .w(px(148.))
                            .text_size(px(12.))
                            .text_color(color)
                            .child(label),
                    )
                    .child(div().flex_1().min_w_0().child(input))
                    .child(button(false))
                    .child(button(true)),
            );
        }
        Modal::new("metadata-editor", open)
            .max_width(568.)
            .on_close({
                let app = cx.entity();
                move |_, cx| {
                    app.update(cx, |this, cx| {
                        this.metadata_open = false;
                        cx.notify();
                    })
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(20.))
                    .gap(px(16.))
                    .child(div().text_size(px(18.)).child(t("metadata.edit")))
                    .child(list)
                    .children((!valid).then(|| {
                        div()
                            .text_size(px(12.))
                            .text_color(tokens.danger_flat_text())
                            .child(t("metadata.invalidTime"))
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Button::new("metadata-reset")
                                    .sm()
                                    .flat()
                                    .danger()
                                    .label(t("metadata.resetAll"))
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        if let Some(editor) = &this.metadata_editor {
                                            for row in &editor.rows {
                                                row.set(&row.original, w, cx);
                                            }
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("metadata-cancel")
                                    .sm()
                                    .flat()
                                    .label(t("common.cancel"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.metadata_open = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("metadata-apply")
                                    .sm()
                                    .solid()
                                    .primary()
                                    .label(t("common.apply"))
                                    .disabled(!valid)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(editor) = &this.metadata_editor {
                                            if this
                                                .active_single_media()
                                                .is_some_and(|m| m.id == editor.media_id)
                                            {
                                                for row in &editor.rows {
                                                    this.video_config
                                                        .custom_metadata
                                                        .set(row.key, row.edit(cx));
                                                }
                                            }
                                        }
                                        this.metadata_open = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}
