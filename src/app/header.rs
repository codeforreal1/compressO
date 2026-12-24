//! Resolve the file behind the preview once for the header and its actions.
use super::{CompressionOutput, CompressoApp, MediaKind, ProbedMedia};
use crate::core::paths::reveal_in_file_manager;
use crate::i18n::t;
use crate::ui::tokens::ThemeTokens;
use crate::ui::{
    Button, ButtonVariant, CompressoIcon, CompressoIconName, Dropdown, DropdownItem, Modal, Tooltip,
};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, Window};
use std::path::Path;

pub(super) fn target(
    out: &CompressionOutput,
    clip: Option<usize>,
    page: Option<usize>,
) -> (&Path, u64) {
    if let Some(c) = clip.and_then(|i| out.clips.get(i)) {
        return (
            c.saved_path.as_deref().unwrap_or(&c.temp_path),
            c.output_size_bytes,
        );
    }
    if let Some(p) = out.page_outputs.get(page.unwrap_or(0)) {
        return (p.saved_path.as_deref().unwrap_or(&p.path), p.size_bytes);
    }
    if let Some(option) = &out.preview_option {
        return (Path::new(&option.file_path), option.size);
    }
    (
        out.saved_path.as_deref().unwrap_or(&out.temp_path),
        out.output_size_bytes,
    )
}

fn size_text(before: Option<u64>, bytes: u64) -> String {
    use crate::core::paths::format_bytes;
    let Some(input) = before else {
        return format_bytes(bytes);
    };
    let mut text = format!("{} → {}", format_bytes(input), format_bytes(bytes));
    if input != 0 && input != bytes {
        let delta = (bytes as f64 - input as f64) * 100. / input as f64;
        text.push_str(&format!(" ({delta:+.0}%)"));
    }
    text
}

impl CompressoApp {
    pub(super) fn header_size(&self, media: &ProbedMedia, tokens: &ThemeTokens) -> AnyElement {
        let current = self.header_media(media);
        let before = self
            .compression_output
            .as_ref()
            .filter(|_| self.previewing_clip_index.is_none())
            .map(|_| media.size_bytes);
        // A grid compares the whole collection. A clip compares against no other file.
        let bytes = match &self.compression_output {
            Some(out)
                if self.previewing_clip_index.is_none()
                    && (out.clips.len() > 1 || out.page_outputs.len() > 1) =>
            {
                out.output_size_bytes
            }
            _ => current.size_bytes,
        };
        let color = match before {
            Some(input) if bytes > input => tokens.danger_flat_text(),
            Some(input) if bytes < input => tokens.success_flat_text(),
            _ => tokens.foreground(),
        };
        let label = size_text(before, bytes);
        let number = crate::ui::AnimatedNumber::new(
            format!("header-bytes-{}-{:?}", media.id, self.previewing_clip_index),
            bytes as f64,
            move |v| size_text(before, v.round() as u64),
        )
        .font_size(12.)
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .color(color);
        // Reserve the final width so rolling digits never push neighbouring controls.
        Tooltip::new(
            "header-size-tip",
            format!("{}: {label}", t("mediaInfo.size")),
            div()
                .relative()
                .whitespace_nowrap()
                .text_size(px(12.))
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .child(div().opacity(0.).child(label))
                .child(div().absolute().inset_0().overflow_hidden().child(number)),
        )
        .into_any_element()
    }

    /// Single video/image completion already starts a preview probe. Reuse it.
    pub(super) fn begin_preview_probe(&mut self, path: &Path, size: u64, kind: MediaKind) -> u64 {
        self.header_generation = self.header_generation.wrapping_add(1);
        self.header_output = Some(ProbedMedia::output_stub(path.to_owned(), size, kind));
        self.header_generation
    }

    pub(super) fn header_media<'a>(&'a self, source: &'a ProbedMedia) -> &'a ProbedMedia {
        self.header_output.as_ref().unwrap_or(source)
    }

    pub(super) fn sync_header_output(&mut self, cx: &mut Context<Self>) {
        let Some(out) = self.compression_output.as_ref() else {
            self.header_output = None;
            return;
        };
        let (path, size) = target(out, self.previewing_clip_index, self.document_preview_page);
        if self
            .header_output
            .as_ref()
            .is_some_and(|m| m.path == path && m.size_bytes == size)
        {
            return;
        }
        let Some(source) = self.active_single_media() else {
            return;
        };
        let path = path.to_owned();
        let mut pending = ProbedMedia::output_stub(path.clone(), size, source.kind);
        if let Some(clip) = self.previewing_clip_index.and_then(|i| out.clips.get(i)) {
            pending.duration_secs = Some(clip.duration_secs);
        }
        self.header_output = Some(pending);
        self.header_generation = self.header_generation.wrapping_add(1);
        let generation = self.header_generation;
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let probe = bg
                .spawn(async move { crate::core::probe::probe_details(path) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if generation != app.header_generation || app.header_output.is_none() {
                    return;
                }
                match probe {
                    Ok(mut details) => {
                        details.size_bytes = size;
                        app.header_output = Some(details);
                        cx.notify();
                    }
                    Err(err) => log::warn!("Output metadata unavailable: {err}"),
                }
            });
        })
        .detach();
    }

    pub(super) fn info_media(&self) -> Option<&ProbedMedia> {
        let media = self.active_single_media()?;
        Some(if self.info_original {
            media
        } else {
            self.header_media(media)
        })
    }

    fn header_action(&mut self, info: bool, original: bool, cx: &mut Context<Self>) {
        let Some(source) = self.active_single_media() else {
            return;
        };
        let file = if original {
            source
        } else {
            self.header_media(source)
        };
        if original && (self.output_replaced_original() || !file.path.is_file()) {
            crate::ui::toast::error(cx, t("settings.history.missingOriginal"));
            return;
        }
        if !info {
            if let Err(err) = reveal_in_file_manager(&file.path) {
                crate::ui::toast::error(cx, err);
            }
            return;
        }
        self.reset_info_state();
        self.reset_image_info_state();
        self.info_original = original;
        self.open_full_info(cx);
    }

    pub(super) fn header_actions(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = div().flex().items_center().gap(px(4.));
        let can_compare = self.compression_output.is_some()
            && !self.output_replaced_original()
            && self.batch.merge_sources.is_none();
        for (info, id, icon, tip) in [
            (
                false,
                "header-folder",
                CompressoIconName::FileExplorer,
                "common.showInFileManager",
            ),
            (
                true,
                "header-info",
                CompressoIconName::Info,
                "preview.viewFullInfo",
            ),
        ] {
            let button = Button::new(id)
                .variant(ButtonVariant::Light)
                .icon_only()
                .start_content(
                    CompressoIcon::new(icon)
                        .size(16.)
                        .color(tokens.muted_foreground()),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.header_action(info, false, cx)));
            let trigger = Tooltip::new(format!("{id}-tip"), t(tip), button);
            if can_compare {
                let view = cx.entity().downgrade();
                row = row.child(
                    Dropdown::new(format!("{id}-menu"), trigger)
                        .context_menu()
                        .items(vec![
                            DropdownItem::new("output", t("settings.history.output")).icon(icon),
                            DropdownItem::new("original", t("settings.history.original"))
                                .icon(icon),
                        ])
                        .on_action(move |key, _, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.header_action(info, key.as_ref() == "original", cx)
                            });
                        }),
                );
            } else {
                row = row.child(trigger);
            }
        }
        row.into_any_element()
    }

    pub(super) fn header_info_modal(
        &self,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let file = self.info_media()?;
        let id = match file.kind {
            MediaKind::Document => "doc-full-info-modal",
            MediaKind::Image => "img-full-info-modal",
            _ => "vid-full-info-modal",
        };
        if !Modal::should_mount(id, self.show_full_info, window, cx) {
            return None;
        }
        let app = cx.entity();
        Some(match file.kind {
            MediaKind::Document => self.render_document_info_modal(file, tokens, app, window, cx),
            MediaKind::Image => self.render_image_info_modal(file, tokens, app, window, cx),
            _ => self.render_full_info_modal(file, tokens, app, window, cx),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        domain::OutputOption,
        video_compress::{ClipOutput, DocumentPageOutputUi},
    };

    fn result() -> CompressionOutput {
        CompressionOutput {
            temp_path: "cache/main.mp4".into(),
            output_size_bytes: 80,
            extension: "mp4".into(),
            saved_path: None,
            clips: vec![],
            page_outputs: vec![],
            target_size_not_reached: false,
            output_options: vec![],
            target_size_bytes: None,
            original_trashed: false,
            file_dates: None,
            preview_option: None,
        }
    }

    #[test]
    fn selected_attempt_overrides_saved_and_temporary_paths() {
        let mut out = result();
        assert_eq!(target(&out, None, None), (Path::new("cache/main.mp4"), 80));
        out.saved_path = Some("saved/main.mp4".into());
        assert_eq!(target(&out, None, None), (Path::new("saved/main.mp4"), 80));
        out.preview_option = Some(OutputOption {
            file_path: "cache/other.mp4".into(),
            size: 72,
        });
        assert_eq!(target(&out, None, None), (Path::new("cache/other.mp4"), 72));
    }

    #[test]
    fn clip_selection_uses_individual_size_and_save_location() {
        let mut out = result();
        out.clips.push(ClipOutput {
            index: 1,
            temp_path: "cache/clip.mp4".into(),
            output_size_bytes: 24,
            duration_secs: 1.,
            start_seconds: 0.,
            end_seconds: 1.,
            saved_path: None,
        });
        assert_eq!(
            target(&out, Some(0), None),
            (Path::new("cache/clip.mp4"), 24)
        );
        out.clips[0].saved_path = Some("saved/clip.mp4".into());
        assert_eq!(
            target(&out, Some(0), None),
            (Path::new("saved/clip.mp4"), 24)
        );
        assert_eq!(target(&out, None, None).1, 80);
    }

    #[test]
    fn partially_saved_pages_resolve_independently() {
        let mut out = result();
        for index in 1..=2 {
            out.page_outputs.push(DocumentPageOutputUi {
                index,
                original_page: index,
                path: format!("cache/{index}.png").into(),
                file_name: format!("{index}.png"),
                extension: "png".into(),
                size_bytes: index as u64,
                saved_path: None,
                thumbnail_path: None,
                is_saving: false,
            });
        }
        out.page_outputs[0].saved_path = Some("saved/1.png".into());
        assert_eq!(target(&out, None, None), (Path::new("saved/1.png"), 1));
        let (path, size) = target(&out, None, Some(1));
        assert_eq!((path, size), (Path::new("cache/2.png"), 2));
        assert_eq!(
            ProbedMedia::output_stub(path.into(), size, MediaKind::Document).kind,
            MediaKind::Image
        );
    }

    #[test]
    fn comparison_handles_growth_and_zero_input() {
        assert!(size_text(Some(100), 120).ends_with("(+20%)"));
        assert!(size_text(Some(100), 80).ends_with("(-20%)"));
        assert!(!size_text(Some(0), 80).contains('%'));
        assert!(!size_text(Some(80), 80).contains('%'));
    }
}
