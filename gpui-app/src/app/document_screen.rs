//! Single-document compression screen (PDF) — GPUI parity with Tauri's
//! `PreviewSingleMedia` document branch, `PdfViewer`, `DocumentInfo`,
//! `document-settings/*`, `PreviewDocumentPages`, and `Save` flows.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::Sizable;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    canvas, div, px, AnimationExt, AnyElement, AppContext, Context, ElementId, Entity, Focusable,
    FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::document_ui_config::{
    estimate_default_target_size_kb, format_page_ranges, DocumentUiConfig,
    DEFAULT_TARGET_SIZE_KB,
};
use super::{CompressoApp, DocumentPageDrag};
use crate::core::contract::spec::is_document_image_format;
use crate::core::domain::{
    BatchMediaCompressionProgress, CustomEvents, DocumentCompressionResult,
    DocumentMetadataConfig, DocumentTargetSize, MediaCompressionProgress,
    MediaCompressionResult, MediaItemConfig,
};
use crate::core::paths::{format_bytes, reveal_in_file_manager};
use crate::core::probe::{MediaKind, ProbedMedia};
use crate::core::settings::{load_domain_settings, SaveLocation};
use crate::core::video_compress::{
    available_output_path, move_output_file, move_output_file_with_replace, render_output_stem,
    resolve_effective_save_config, CompressionOutput, DocumentPageOutputUi,
};
use crate::i18n::{t_fmt, t_or};
use crate::ui::motion::{spring_to, SPRING_CRISP, SPRING_GENTLE};
use crate::ui::pdf_viewer::{PdfView, PdfStyle};
use crate::ui::tokens::{rgb, rgba, ThemeTokens, ZINC_200, ZINC_800};
use crate::ui::{
    Button, ButtonColor, ButtonRadius, ButtonSize, ButtonVariant, CompressoIcon,
    CompressoIconName, Divider, Dropdown, DropdownItem, GlidingToggle, GlidingToggleOption,
    HeroSpinner, Image, ImageFit, ImageRadius, InfoTooltip, Modal, ModalBody, ModalFooter,
    ModalHeader, ModalMotion, Select, SelectOption, Slider, SliderMark, StepperInput, Switch,
    UnitSwitch, Tabs, TextInput, Tooltip, TabItem,
};

pub(crate) fn compression_output_from_document_result(
    result: &DocumentCompressionResult,
    original_name: Option<&str>,
    target_size_bytes: Option<u64>,
) -> CompressionOutput {
    let meta = result.file_metadata.as_ref();
    let temp_path = meta
        .map(|m| PathBuf::from(&m.path))
        .unwrap_or_else(|| PathBuf::from(&result.file_path));
    let extension = meta
        .map(|m| m.extension.clone())
        .or_else(|| {
            temp_path
                .extension()
                .map(|e| e.to_string_lossy().to_string())
        })
        .or_else(|| {
            PathBuf::from(&result.file_name)
                .extension()
                .map(|e| e.to_string_lossy().to_string())
        })
        .unwrap_or_else(|| "pdf".to_string());

    let base_stem = original_name.map(|n| {
        n.rsplit_once('.')
            .map(|(stem, _)| stem.to_string())
            .unwrap_or_else(|| n.to_string())
    });

    let page_outputs: Vec<DocumentPageOutputUi> = result
        .page_outputs
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|page| {
            let pmeta = page.file_metadata.as_ref();
            let path = pmeta
                .map(|m| PathBuf::from(&m.path))
                .unwrap_or_else(|| PathBuf::from(&page.file_path));
            let pext = pmeta
                .map(|m| m.extension.clone())
                .or_else(|| {
                    path.extension()
                        .map(|e| e.to_string_lossy().to_string())
                })
                .unwrap_or_else(|| extension.clone());
            let display_name = if let Some(ref stem) = base_stem {
                format!("{stem}_page_{}.{}", page.original_page, pext)
            } else {
                page.file_name.clone()
            };
            DocumentPageOutputUi {
                index: page.index,
                original_page: page.original_page,
                path,
                file_name: display_name,
                extension: pext,
                size_bytes: pmeta.map(|m| m.size).unwrap_or(0),
                saved_path: None,
                thumbnail_path: page.thumbnail_path.map(PathBuf::from),
                is_saving: false,
            }
        })
        .collect();

    let output_size_bytes = if !page_outputs.is_empty() {
        page_outputs.iter().map(|p| p.size_bytes).sum()
    } else {
        meta.map(|m| m.size).unwrap_or(0)
    };
    let target_size_not_reached =
        target_size_bytes.is_some_and(|target| output_size_bytes > target);

    CompressionOutput {
        temp_path,
        output_size_bytes,
        extension,
        saved_path: None,
        clips: Vec::new(),
        page_outputs,
        target_size_not_reached,
        output_options: Vec::new(),
        target_size_bytes,
        preview_option: None,
    }
}

fn pdf_style_for(dark: bool) -> PdfStyle {
    if dark {
        PdfStyle {
            bg: rgba(24, 24, 27, 0.0),
            border: rgba(255, 255, 255, 0.10),
            placeholder_bg: rgba(255, 255, 255, 0.04),
            placeholder_fg: rgba(255, 255, 255, 0.45),
            header_fg: rgba(255, 255, 255, 0.72),
            header_muted: rgba(255, 255, 255, 0.42),
            scrollbar_thumb: rgba(161, 161, 170, 0.55),
        }
    } else {
        PdfStyle {
            bg: rgba(244, 244, 245, 0.0),
            border: rgba(0, 0, 0, 0.10),
            placeholder_bg: rgba(0, 0, 0, 0.04),
            placeholder_fg: rgba(0, 0, 0, 0.42),
            header_fg: rgba(0, 0, 0, 0.72),
            header_muted: rgba(0, 0, 0, 0.42),
            scrollbar_thumb: rgba(161, 161, 170, 0.45),
        }
    }
}

/// Save exported page files into `target_dir`; returns `(saved, failed, first_saved, last_saved)`.
pub(crate) fn save_document_pages_to_dir(
    out: &mut CompressionOutput,
    target_dir: &std::path::Path,
    template: &str,
    preset_name: &str,
) -> (usize, usize, Option<PathBuf>, Option<PathBuf>) {
    let mut saved_count = 0usize;
    let mut failed_count = 0usize;
    let mut first_saved: Option<PathBuf> = None;
    let mut last_saved: Option<PathBuf> = None;
    for page in &mut out.page_outputs {
        if page.saved_path.is_some() {
            if first_saved.is_none() {
                first_saved = page.saved_path.clone();
            }
            last_saved = page.saved_path.clone().or(last_saved);
            continue;
        }
        page.is_saving = true;
        let dest_name = crate::core::planning::apply_file_name_template(
            &page.file_name,
            Some(template),
            Some(preset_name),
        );
        let (stem, ext) = crate::core::planning::split_file_name(&dest_name);
        let ext = if ext.is_empty() {
            page.extension.clone()
        } else {
            ext
        };
        let dest = available_output_path(target_dir, &stem, &ext);
        match move_output_file(&page.path, &dest) {
            Ok(()) => {
                page.path = dest.clone();
                page.saved_path = Some(dest.clone());
                page.is_saving = false;
                if first_saved.is_none() {
                    first_saved = Some(dest.clone());
                }
                last_saved = Some(dest);
                saved_count += 1;
            }
            Err(_) => {
                page.is_saving = false;
                failed_count += 1;
            }
        }
    }
    if !out.page_outputs.is_empty() && out.page_outputs.iter().all(|p| p.saved_path.is_some()) {
        if let Some(first) = first_saved.clone() {
            out.saved_path = Some(first);
            out.temp_path = out
                .page_outputs
                .first()
                .map(|p| p.path.clone())
                .unwrap_or_else(|| out.temp_path.clone());
        }
    }
    (saved_count, failed_count, first_saved, last_saved)
}

impl CompressoApp {
    pub(crate) fn queue_document_viewer_release(&mut self) {
        if let Some(v) = self.document_viewer.take() {
            self.pending_release_document_viewers.push(v);
        }
        if let Some(v) = self.document_preview_viewer.take() {
            self.pending_release_document_viewers.push(v);
        }
        self.document_viewer_path = None;
        self.document_preview_viewer_path = None;
    }

    pub(crate) fn release_pending_document_viewers(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = std::mem::take(&mut self.pending_release_document_viewers);
        for viewer in pending {
            viewer.update(cx, |v, cx| v.release(window, cx));
        }
    }

    pub(crate) fn reset_document_state(&mut self, _cx: &mut Context<Self>) {
        self.queue_document_viewer_release();
        self.document_config = DocumentUiConfig::default();
        self.document_settings_tab = "document".into();
        self.document_preset_applied_id = "standard".to_string();
        self.document_preset_snapshot = None;
        self.document_preset_save_open = false;
        self.document_info_tab = "container".into();
        self.document_metadata = None;
        self.document_metadata_loading = false;
        self.document_metadata_for = None;
        self.document_view_width = 560.0;
        self.document_view_width_auto = true;
        self.document_resize_drag = None;
        self.document_current_page = 1;
        self.document_page_anchor = None;
        self.document_page_drag = None;
        self.document_page_suppress_click = false;
        self.document_page_tile_bounds.borrow_mut().clear();
        self.document_preview_page = None;
        self.document_target_in_mb = false;
        self.document_page_input_reset = Some("1".to_string());
        self.document_page_range_reset = Some(String::new());
    }

    pub(crate) fn reset_document_for_media(
        &mut self,
        media: &ProbedMedia,
        cx: &mut Context<Self>,
    ) {
        self.reset_document_state(cx);
        self.document_config = DocumentUiConfig::default();
        self.document_preset_snapshot = Some(self.document_config.snapshot());
        self.info_path = Some(media.path.clone());
        self.sync_document_viewer(cx);
    }

    pub(crate) fn sync_document_viewer(&mut self, cx: &mut Context<Self>) {
        let Some(media) = self.active_single_media().cloned() else {
            self.queue_document_viewer_release();
            return;
        };
        if media.kind != MediaKind::Document {
            self.queue_document_viewer_release();
            return;
        }
        if self.media.len() > 1 && self.batch.selected_media_index.is_none() {
            self.queue_document_viewer_release();
            return;
        }
        let (preview_path, preview_ext, is_grid) = self.document_preview_target(&media);
        let show_viewer = preview_path.is_some()
            && preview_ext.as_deref().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false)
            && !is_grid;
        if !show_viewer {
            if let Some(v) = self.document_viewer.take() {
                self.pending_release_document_viewers.push(v);
            }
            self.document_viewer_path = None;
            return;
        }
        let path = preview_path.unwrap();
        if self.document_viewer_path.as_ref() != Some(&path) || self.document_viewer.is_none() {
            if let Some(old) = self.document_viewer.take() {
                self.pending_release_document_viewers.push(old);
            }
            let dark_cell = self.document_dark_cell.clone();
            let style: Rc<dyn Fn() -> PdfStyle> = Rc::new(move || pdf_style_for(dark_cell.get()));
            let quality: Rc<dyn Fn() -> f32> = Rc::new(|| 1.0);
            let viewer = cx.new(|cx| PdfView::new(path.clone(), style, quality, cx));
            cx.observe(&viewer, |this, viewer, cx| {
                let page = viewer.read(cx).current_page() as u32 + 1;
                if this.document_current_page != page {
                    this.document_current_page = page;
                    this.scroll_document_pages_to_current();
                    cx.notify();
                }
            })
            .detach();
            self.document_viewer = Some(viewer);
            self.document_viewer_path = Some(path);
            self.document_current_page = 1;
        }
        // Per-page rotations apply to the source preview while page selection is active.
        let rotations: Vec<i32> = if self.compression_output.is_none()
            && self.document_config.should_select_pages
        {
            let count = self
                .document_viewer
                .as_ref()
                .map(|v| v.read(cx).page_count())
                .filter(|n| *n > 0)
                .or_else(|| {
                    media
                        .document_info
                        .as_ref()
                        .map(|i| i.page_count as usize)
                })
                .unwrap_or(0);
            (1..=count)
                .map(|p| self.document_config.page_rotation(p as u32))
                .collect()
        } else {
            Vec::new()
        };
        if let Some(viewer) = &self.document_viewer {
            viewer.update(cx, |v, cx| v.set_page_rotations(&rotations, cx));
        }
    }

    /// Preview path/extension for the active document and whether to show the page grid.
    fn document_preview_target(&self, media: &ProbedMedia) -> (Option<PathBuf>, Option<String>, bool) {
        if let Some(out) = &self.compression_output {
            if !out.page_outputs.is_empty() {
                if out.page_outputs.len() > 1 {
                    return (None, None, true);
                }
                let page = &out.page_outputs[0];
                return (
                    Some(page.path.clone()),
                    Some(page.extension.clone()),
                    false,
                );
            }
            let path = out
                .saved_path
                .clone()
                .unwrap_or_else(|| out.temp_path.clone());
            return (Some(path), Some(out.extension.clone()), false);
        }
        (
            Some(media.path.clone()),
            Some(media.extension.clone()),
            false,
        )
    }

    pub(crate) fn document_jump_to_page(&mut self, page_1based: u32, cx: &mut Context<Self>) {
        let count = self
            .document_viewer
            .as_ref()
            .map(|v| v.read(cx).page_count())
            .filter(|n| *n > 0)
            .or_else(|| {
                self.active_single_media()
                    .and_then(|m| m.document_info.as_ref())
                    .map(|i| i.page_count as usize)
            })
            .unwrap_or(1) as u32;
        let page = page_1based.clamp(1, count.max(1));
        self.document_current_page = page;
        if let Some(viewer) = &self.document_viewer {
            viewer.update(cx, |v, cx| v.go_to_page(page.saturating_sub(1) as usize, cx));
        }
        self.scroll_document_pages_to_current();
        cx.notify();
    }

    /// Effective original page number for the current preview page. When a
    /// compressed PDF is previewed, its page k maps to the k-th ordered
    /// selected original page (Tauri `currentPreviewPage`).
    fn current_original_preview_page(&self, page_count: u32) -> u32 {
        let raw = self.document_current_page;
        if self.compression_output.is_some() && self.document_config.should_select_pages {
            let selected = self.document_config.selected_set(page_count);
            let ordered: Vec<u32> = self
                .document_config
                .display_order(page_count)
                .into_iter()
                .filter(|p| selected.contains(p))
                .collect();
            if !ordered.is_empty() {
                return ordered
                    .get(raw.saturating_sub(1) as usize)
                    .copied()
                    .unwrap_or(raw);
            }
        }
        raw
    }

    /// Scroll the page tile grid to the currently previewed page (Tauri
    /// `tileRefs.current.get(currentPreviewPage)?.scrollIntoView`).
    fn scroll_document_pages_to_current(&self) {
        if !self.document_config.should_select_pages {
            return;
        }
        let Some(page_count) = self
            .active_single_media()
            .and_then(|m| m.document_info.as_ref())
            .map(|i| i.page_count)
        else {
            return;
        };
        if page_count <= 1 {
            return;
        }
        let page = self.current_original_preview_page(page_count);
        let order = self.document_config.display_order(page_count);
        if let Some(idx) = order.iter().position(|p| *p == page) {
            self.document_pages_scroll.scroll_to_item(idx / 4);
        }
    }

    pub(crate) fn document_preset_diverged(&self) -> bool {
        match &self.document_preset_snapshot {
            Some(s) => *s != self.document_config.snapshot(),
            None => false,
        }
    }

    /// Tauri `hasChangesOutsidePreset` for documents: page selection, merge
    /// mode, or metadata values (revert-only changes).
    fn document_has_outside_preset_changes(&self) -> bool {
        let meta = &self.document_config.metadata;
        let has_meta = [&meta.title, &meta.author, &meta.subject, &meta.keywords]
            .iter()
            .any(|v| v.as_deref().is_some_and(|s| !s.trim().is_empty()));
        self.document_config.should_select_pages
            || self.document_config.merge_pdfs
            || has_meta
    }

    pub(crate) fn apply_document_preset(&mut self, id_or_name: &str, cx: &mut Context<Self>) {
        let resolved = {
            let store = &self.settings_state.read(cx).presets_store;
            if id_or_name.eq_ignore_ascii_case("standard") {
                let p = crate::core::contract::translate::standard_preset("document");
                Some(("standard".to_string(), p.name, p.settings))
            } else {
                store
                    .presets
                    .iter()
                    .find(|p| {
                        p.media_type == "document"
                            && (p.id == id_or_name || p.name.eq_ignore_ascii_case(id_or_name))
                    })
                    .map(|p| (p.id.clone(), p.name.clone(), p.settings.clone()))
            }
        };
        let Some((id, name, settings)) = resolved else {
            return;
        };
        self.document_config.apply_preset_settings(&settings);
        self.document_config.preset_name = name;
        self.document_preset_applied_id = id;
        self.document_preset_snapshot = Some(self.document_config.snapshot());
        self.document_target_in_mb = self.document_config.target_size_kb >= 1000.0;
        self.after_document_config_change(cx);
    }

    pub(crate) fn save_document_as_preset(&mut self, name: String, cx: &mut Context<Self>) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let settings = self.document_config.to_preset_settings();
        let applied = self.document_preset_applied_id.clone();
        let new_id = self.settings_state.update(cx, |s, cx| {
            let created = s.presets_store.duplicate(&applied, "document");
            if let Some(p) = s
                .presets_store
                .presets
                .iter_mut()
                .find(|p| p.id == created.id)
            {
                p.name = name.clone();
                p.settings = settings.clone();
            }
            s.persist_presets();
            cx.notify();
            created.id
        });
        self.document_preset_applied_id = new_id;
        self.document_config.preset_name = name;
        self.document_preset_snapshot = Some(self.document_config.snapshot());
        self.document_preset_save_open = false;
        cx.notify();
    }

    pub(crate) fn update_document_preset(&mut self, cx: &mut Context<Self>) {
        if self.document_preset_applied_id == "standard" {
            return;
        }
        let settings = self.document_config.to_preset_settings();
        let id = self.document_preset_applied_id.clone();
        self.settings_state.update(cx, |s, cx| {
            if let Some(p) = s.presets_store.presets.iter_mut().find(|p| p.id == id) {
                p.settings = settings;
                p.revision = Some(p.revision.unwrap_or(1) + 1);
            }
            s.persist_presets();
            cx.notify();
        });
        self.document_preset_snapshot = Some(self.document_config.snapshot());
        crate::ui::toast::success(cx, t_or("presets.updated", "Preset updated"));
        cx.notify();
    }

    pub(crate) fn revert_document_preset(&mut self, cx: &mut Context<Self>) {
        self.document_config.should_select_pages = false;
        self.document_config.selected_pages = None;
        self.document_config.page_order = None;
        self.document_config.page_rotations = None;
        self.document_config.split_pages = false;
        self.document_config.merge_pdfs = false;
        self.document_config.metadata = DocumentMetadataConfig::default();
        self.document_page_anchor = None;
        self.document_page_drag = None;
        let id = self.document_preset_applied_id.clone();
        self.apply_document_preset(&id, cx);
    }

    /// Batch grid edits propagate to `common_document_config`; single edits sync the viewer.
    pub(crate) fn after_document_config_change(&mut self, cx: &mut Context<Self>) {
        if self.media.len() > 1 && self.batch.selected_media_index.is_none() {
            self.batch.common_document_config = self.document_config.clone();
            self.batch.normalize_to_non_dirty(&self.media);
        } else {
            self.sync_document_viewer(cx);
        }
    }

    pub(crate) fn fetch_document_metadata(&mut self, cx: &mut Context<Self>) {
        if self.document_metadata_loading {
            return;
        }
        let Some(media) = self.active_single_media().cloned() else {
            return;
        };
        let path = media.path.clone();
        if self.document_metadata.is_some() && self.document_metadata_for.as_ref() == Some(&path) {
            return;
        }
        self.document_metadata_loading = true;
        self.document_metadata_for = Some(path.clone());
        cx.notify();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let p = path.clone();
            let res = bg
                .spawn(async move {
                    let ext = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if crate::core::ooxml::is_ooxml_extension(&ext) {
                        crate::core::ooxml::get_ooxml_metadata(&p)
                    } else {
                        crate::core::document::read_pdf_metadata(&p)
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.document_metadata_loading = false;
                app.document_metadata = Some(res.unwrap_or_default());
                app.document_metadata_for = Some(path.clone());
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn start_document_compression(&mut self, cx: &mut Context<Self>) {
        if self.is_compressing || self.is_loading_media {
            return;
        }
        let Some(media) = self.active_single_media().cloned() else {
            return;
        };
        if media.kind != MediaKind::Document {
            return;
        }
        let cfg = self.document_config.clone();
        if cfg.should_select_pages {
            let page_count = media
                .document_info
                .as_ref()
                .map(|i| i.page_count)
                .unwrap_or(0);
            if page_count > 0 && cfg.selected_set(page_count).is_empty() {
                crate::ui::toast::error(
                    cx,
                    t_or(
                        "documentSettings.pageSelection.selectAtLeastOne",
                        "Select at least one page.",
                    ),
                );
                return;
            }
        }
        let domain = load_domain_settings();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));

        self.is_compressing = true;
        self.comp_generation = self.comp_generation.wrapping_add(1);
        self.compression_progress = 0.0;
        self.display_progress = 0.0;
        self.compression_output = None;
        self.last_history_id = None;
        self.document_preview_page = None;
        self.document_current_page = 1;
        self.document_page_anchor = None;
        self.document_page_drag = None;
        self.cancel_confirm_pending = false;
        self.is_cancelling = false;
        self.cancel_confirm_gen = self.cancel_confirm_gen.wrapping_add(1);
        self.cancel_btn_opacity = 1.0;
        self.cancel_flag = Some(cancel.clone());
        self.compression_batch_id = Some(media.id.clone());
        self.sync_document_viewer(cx);
        cx.notify();

        let prog_read = progress_bits.clone();
        let cancel_poll = cancel.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                let p = f32::from_bits(prog_read.load(Ordering::Relaxed));
                let keep_going = this
                    .update(cx, |app, cx| {
                        if !app.is_compressing {
                            return false;
                        }
                        let mut changed = false;
                        if (app.compression_progress - p).abs() > 0.002 {
                            app.compression_progress = p;
                            changed = true;
                        }
                        let d = app.display_progress;
                        let nd = if (p - d).abs() < 0.003 {
                            p
                        } else {
                            d + (p - d) * 0.18
                        };
                        if (nd - d).abs() > 0.0015 {
                            app.display_progress = nd;
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_going || cancel_poll.load(Ordering::SeqCst) {
                    break;
                }
            }
        })
        .detach();

        let prog_write = progress_bits.clone();
        cx.spawn(async move |this, cx| {
            let media_bg = media.clone();
            let cfg_bg = cfg.clone();
            let domain_bg = domain.clone();
            let app_handle = crate::core::host::AppHandle::new();
            let domain_cfg = cfg_bg.to_domain_config(&media_bg, false);
            let target_bytes = domain_cfg.target_size.as_ref().map(|t| t.size_in_bytes);
            let mut rx = crate::core::host::subscribe_events();
            let prog_fwd = prog_write.clone();
            let media_id_fwd = media_bg.id.clone();
            let forwarder = crate::core::host::spawn(async move {
                while let Ok(evt) = rx.recv().await {
                    if evt.name
                        != CustomEvents::BatchMediaCompressionProgress.as_ref()
                    {
                        continue;
                    }
                    let Ok(batch_prog) = serde_json::from_value::<BatchMediaCompressionProgress>(
                        evt.payload.clone(),
                    ) else {
                        continue;
                    };
                    if let MediaCompressionProgress::Document(dp) = batch_prog.media_progress {
                        if dp.document_id == media_id_fwd {
                            let p = (dp.progress / 100.0).clamp(0.0, 1.0);
                            prog_fwd.store(p.to_bits(), Ordering::Relaxed);
                        }
                    }
                }
            });
            let (tx, rx_res) = tokio::sync::oneshot::channel();
            let app2 = app_handle.clone();
            let media2 = media_bg.clone();
            let _encode_task = crate::core::host::spawn(async move {
                let items = vec![MediaItemConfig {
                    video_config: None,
                    image_config: None,
                    document_config: Some(domain_cfg),
                }];
                let res: Result<CompressionOutput, String> =
                    match crate::core::batch::compress_media_batch(
                        app2.clone(),
                        media2.id.clone(),
                        items,
                    )
                    .await
                    {
                        Ok(batch_result) => match batch_result.results.get(&media2.id) {
                            Some(MediaCompressionResult::Document(result)) => {
                                Ok(compression_output_from_document_result(
                                    result,
                                    Some(&media2.file_name),
                                    target_bytes,
                                ))
                            }
                            Some(_) => Err("Unexpected compression result type.".to_string()),
                            None => Err("Compression produced no output.".to_string()),
                        },
                        Err(e) => Err(e),
                    };
                let _ = tx.send(res);
            });
            let res: Result<CompressionOutput, String> = rx_res
                .await
                .unwrap_or_else(|_| Err("Compression task ended unexpectedly".to_string()));
            forwarder.abort();

            let _ = this.update(cx, |app, cx| {
                app.is_compressing = false;
                app.cancel_flag = None;
                app.compression_batch_id = None;
                match res {
                    Ok(mut out) => {
                        app.compression_progress = 1.0;
                        let presets_store = app.settings_state.read(cx).presets_store.clone();
                        let eff = resolve_effective_save_config(
                            &domain_bg,
                            &presets_store,
                            &app.document_preset_applied_id,
                        );
                        let is_larger = out.output_size_bytes > media.size_bytes;
                        let pasted_same_folder = eff.save_location == SaveLocation::SameFolder
                            && crate::core::video_compress::is_in_app_data_dir(&media.path);
                        let auto_save_location_ok =
                            eff.save_location != SaveLocation::Ask && !pasted_same_folder;
                        let should_auto_save =
                            auto_save_location_ok && (!is_larger || eff.save_larger_outputs);
                        if auto_save_location_ok && is_larger && !eff.save_larger_outputs {
                            crate::ui::toast::info(
                                cx,
                                t_or(
                                    "save.largerSkipped_one",
                                    "Output was larger than the original, so it wasn't saved automatically.",
                                ),
                            );
                        }
                        if should_auto_save {
                            let target_dir = match eff.save_location {
                                SaveLocation::FixedFolder => eff
                                    .save_folder
                                    .as_deref()
                                    .map(PathBuf::from)
                                    .filter(|p| p.is_dir())
                                    .or_else(|| media.path.parent().map(PathBuf::from)),
                                _ => media.path.parent().map(PathBuf::from),
                            };
                            if let Some(dir) = target_dir {
                                if !out.page_outputs.is_empty() {
                                    let (saved, failed, first, _) = save_document_pages_to_dir(
                                        &mut out,
                                        &dir,
                                        &eff.file_name_template,
                                        &cfg_bg.preset_name,
                                    );
                                    if failed > 0 && saved == 0 {
                                        log::warn!("[document] failed to save exported pages");
                                    }
                                    if first.is_some() {
                                        out.saved_path = first;
                                    }
                                } else {
                                    let stem = render_output_stem(
                                        &media.path,
                                        &eff.file_name_template,
                                        &cfg_bg.preset_name,
                                    );
                                    let replace_orig = if eff.replace_original {
                                        Some(media.path.as_path())
                                    } else {
                                        None
                                    };
                                    let dest = if replace_orig.is_some()
                                        && dir
                                            == media
                                                .path
                                                .parent()
                                                .unwrap_or_else(|| std::path::Path::new(""))
                                        && media.path.file_stem().and_then(|s| s.to_str())
                                            == Some(stem.as_str())
                                        && media
                                            .path
                                            .extension()
                                            .and_then(|e| e.to_str())
                                            .map(|e| e.eq_ignore_ascii_case(&out.extension))
                                            .unwrap_or(false)
                                    {
                                        media.path.clone()
                                    } else {
                                        available_output_path(&dir, &stem, &out.extension)
                                    };
                                    if move_output_file_with_replace(
                                        &out.temp_path,
                                        &dest,
                                        replace_orig,
                                    )
                                    .is_ok()
                                    {
                                        out.saved_path = Some(dest);
                                    }
                                }
                            }
                        }
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        let history_id = format!("hist-{now_ms}");
                        app.last_history_id = Some(history_id.clone());
                        let entry = crate::core::history::HistoryEntry {
                            id: history_id,
                            completed_at: now_ms,
                            media_type: "document".to_string(),
                            source: "main".to_string(),
                            watch_folder_name: None,
                            group_id: None,
                            folder_name: None,
                            relative_dir: media.relative_dir.clone(),
                            original_path: media.path.to_string_lossy().to_string(),
                            original_size: Some(media.size_bytes),
                            output_path: out
                                .saved_path
                                .as_ref()
                                .map(|p| p.to_string_lossy().to_string()),
                            output_size: Some(out.output_size_bytes),
                            preset_name: Some(cfg_bg.preset_name.clone()),
                            contract: Some(
                                crate::core::contract::translate::preset_to_contract(
                                    &app.current_contract_preset(cx),
                                ),
                            ),
                        };
                        if let Ok(updated) = crate::core::history::append_history(entry) {
                            app.settings_state.update(cx, |s, cx| {
                                s.history_entries = Arc::new(updated);
                                cx.notify();
                            });
                        }
                        if domain_bg.copy_output_to_clipboard {
                            let clip_paths =
                                crate::core::video_compress::output_files_for_clipboard(&out);
                            Self::copy_paths_to_clipboard(&clip_paths, cx);
                        }
                        app.compression_output = Some(out);
                        app.document_preview_page = None;
                        app.reset_info_state();
                        app.reset_image_info_state();
                        app.info_path = app.compression_output.as_ref().map(|o| {
                            o.saved_path.clone().unwrap_or_else(|| o.temp_path.clone())
                        });
                        if domain_bg.play_completion_sound {
                            crate::sys::sound::play_completion_sound();
                        }
                        app.display_progress = 1.0;
                        app.is_cancelling = false;
                        app.cancel_confirm_pending = false;
                        app.cancel_confirm_gen = app.cancel_confirm_gen.wrapping_add(1);
                        app.cancel_btn_opacity = 1.0;
                        app.sync_document_viewer(cx);
                    }
                    Err(err) => {
                        app.compression_progress = 0.0;
                        app.display_progress = 0.0;
                        app.is_cancelling = false;
                        app.cancel_confirm_pending = false;
                        app.cancel_confirm_gen = app.cancel_confirm_gen.wrapping_add(1);
                        app.cancel_btn_opacity = 1.0;
                        if !err.contains("cancelled") {
                            crate::ui::toast::error(cx, err);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Merge compressed PDFs after a batch when Batch Settings -> Merge PDFs is on.
    pub(crate) fn merge_batch_pdfs(
        &mut self,
        batch_id: &str,
        domain: &crate::core::settings::DomainSettings,
        presets_store: &crate::core::presets::PresetsStoreData,
        now_ms: i64,
    ) {
        let mut mergeable: Vec<(usize, PathBuf)> = Vec::new();
        for (i, m) in self.media.iter().enumerate() {
            let Some(item) = self.batch.items.get(&m.id) else {
                continue;
            };
            let Some(out) = item.output.as_ref() else {
                continue;
            };
            if !out.extension.eq_ignore_ascii_case("pdf") || !out.page_outputs.is_empty() {
                continue;
            }
            let path = out
                .saved_path
                .clone()
                .unwrap_or_else(|| out.temp_path.clone());
            if path.is_file() {
                mergeable.push((i, path));
            }
        }
        if mergeable.len() < 2 {
            return;
        }
        let target_size = if self.document_config.is_target_size_mode()
            && !self.document_config.lossless
        {
            Some(DocumentTargetSize {
                size_in_bytes: (self.document_config.target_size_kb * 1000.0).round() as u64,
            })
        } else {
            None
        };
        let Some(cache_dir) = crate::core::paths::app_cache_dir() else {
            return;
        };
        let assets_dir = cache_dir.join("assets");
        let _ = std::fs::create_dir_all(&assets_dir);
        let mut merged_path = assets_dir.join(format!("{batch_id}_merged.pdf"));
        if merged_path.exists() {
            merged_path = available_output_path(&assets_dir, &format!("{batch_id}_merged"), "pdf");
        }
        let paths: Vec<PathBuf> = mergeable.iter().map(|(_, p)| p.clone()).collect();
        let target_bytes = target_size.as_ref().map(|t| t.size_in_bytes);
        let reached = crate::core::document::merge_pdf_files_to_target(
            &paths,
            &merged_path,
            target_size,
            &|| false,
        );
        if let Err(err) = reached {
            log::warn!("[batch] PDF merge failed: {err}");
            return;
        }
        let size = std::fs::metadata(&merged_path)
            .map(|m| m.len())
            .unwrap_or(0);
        let mut merged_out = CompressionOutput {
            temp_path: merged_path.clone(),
            output_size_bytes: size,
            extension: "pdf".to_string(),
            saved_path: None,
            clips: Vec::new(),
            page_outputs: Vec::new(),
            target_size_not_reached: target_bytes.is_some_and(|t| size > t),
            output_options: Vec::new(),
            target_size_bytes: target_bytes,
            preview_option: None,
        };
        let first_idx = mergeable[0].0;
        let Some(first_media) = self.media.get(first_idx).cloned() else {
            return;
        };
        let preset_name = self.document_config.preset_name.clone();
        let eff = resolve_effective_save_config(
            domain,
            presets_store,
            &self.document_preset_applied_id,
        );
        let mut auto_saved = false;
        if eff.save_location != SaveLocation::Ask
            && (size <= first_media.size_bytes || eff.save_larger_outputs)
        {
            let target_dir = match eff.save_location {
                SaveLocation::FixedFolder => eff
                    .save_folder
                    .as_deref()
                    .map(PathBuf::from)
                    .filter(|p| p.is_dir())
                    .or_else(|| first_media.path.parent().map(PathBuf::from)),
                _ => first_media.path.parent().map(PathBuf::from),
            };
            if let Some(dir) = target_dir {
                let stem = format!(
                    "{}_merged",
                    render_output_stem(&first_media.path, &eff.file_name_template, &preset_name)
                );
                let dest = available_output_path(&dir, &stem, "pdf");
                if move_output_file(&merged_path, &dest).is_ok() {
                    merged_out.temp_path = dest.clone();
                    merged_out.saved_path = Some(dest);
                    auto_saved = true;
                }
            }
        }
        let _ = auto_saved;
        let total_input: u64 = mergeable
            .iter()
            .filter_map(|(i, _)| self.media.get(*i).map(|m| m.size_bytes))
            .sum();
        let total_pages: u32 = mergeable
            .iter()
            .filter_map(|(i, _)| {
                self.media
                    .get(*i)
                    .and_then(|m| m.document_info.as_ref())
                    .map(|d| d.page_count)
            })
            .sum();
        let base_name = first_media
            .file_name
            .rsplit_once('.')
            .map(|(stem, _)| stem.to_string())
            .unwrap_or_else(|| first_media.file_name.clone());
        let merged_name = format!("{base_name}_merged.pdf");
        let first_id = first_media.id.clone();
        if let Some(m) = self.media.get_mut(first_idx) {
            m.file_name = merged_name.clone();
            m.size_bytes = total_input;
            if let Some(info) = m.document_info.as_mut() {
                info.page_count = total_pages;
            }
            let missed_ts = merged_out.target_size_not_reached;
            if let Some(item) = self.batch.items.get_mut(&first_id) {
                item.output = Some(merged_out);
                item.is_failed = false;
                item.is_completed = true;
                item.is_compressing = false;
                item.progress = 100.0;
                item.clips_count = 0;
                item.missed_target_size = missed_ts;
            }
        }
        let merged_saved_path = self
            .batch
            .items
            .get(&first_id)
            .and_then(|it| it.output.as_ref())
            .and_then(|o| o.saved_path.clone());
        let history_id = format!("hist-{batch_id}-merged-{now_ms}");
        if let Some(item) = self.batch.items.get_mut(&first_id) {
            item.history_id = Some(history_id.clone());
        }
        let entry = crate::core::history::HistoryEntry {
            id: history_id,
            completed_at: now_ms,
            media_type: "document".to_string(),
            source: "main".to_string(),
            watch_folder_name: None,
            group_id: None,
            folder_name: None,
            relative_dir: first_media.relative_dir.clone(),
            original_path: first_media.path.to_string_lossy().to_string(),
            original_size: Some(total_input),
            output_path: merged_saved_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            output_size: Some(size),
            preset_name: Some(preset_name),
            contract: None,
        };
        let _ = crate::core::history::append_history(entry);
        // Remove the merged-away media (descending indices).
        let remove_ids: Vec<String> = mergeable
            .iter()
            .skip(1)
            .filter_map(|(i, _)| self.media.get(*i).map(|m| m.id.clone()))
            .collect();
        let mut idxs: Vec<usize> = mergeable.iter().skip(1).map(|(i, _)| *i).collect();
        idxs.sort_unstable_by(|a, b| b.cmp(a));
        for idx in idxs {
            if idx < self.media.len() {
                self.media.remove(idx);
            }
        }
        for id in remove_ids {
            self.batch.items.remove(&id);
        }
        self.batch.sync_items(&self.media);
        self.batch.selected_media_index = None;

        // Tauri replaces the batch with the merged document when every PDF was
        // merged; the single-media screen then previews/saves the merged result.
        // Hand its output to the single-screen state and clear the page edits
        // that were already baked into the merge (mergedItem.config in Tauri).
        if self.media.len() == 1 && self.media[0].id == first_id {
            if let Some(merged_output) = self
                .batch
                .items
                .get(&first_id)
                .and_then(|it| it.output.clone())
            {
                self.compression_output = Some(merged_output);
                self.info_path = self.compression_output.as_ref().map(|o| {
                    o.saved_path.clone().unwrap_or_else(|| o.temp_path.clone())
                });
                self.document_config.should_select_pages = false;
                self.document_config.selected_pages = None;
                self.document_config.page_order = None;
                self.document_config.page_rotations = None;
                self.document_config.split_pages = false;
                self.document_config.merge_pdfs = false;
                self.document_page_anchor = None;
                self.document_page_drag = None;
                self.document_page_suppress_click = false;
                self.document_current_page = 1;
                self.document_preview_page = None;
                self.document_page_range_reset = Some(String::new());
                self.document_page_input_reset = Some("1".to_string());
                self.batch.common_document_config = self.document_config.clone();
            }
        }
    }

    pub(crate) fn render_document_screen(
        &mut self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        viewport: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.document_dark_cell.set(tokens.dark);
        self.sync_document_viewer(cx);
        // Sync page/range inputs from state.
        if let Some(v) = self.document_page_input_reset.take() {
            self.document_page_input
                .update(cx, |st, cx| st.set_value(v, window, cx));
        }
        {
            let focused = self
                .document_page_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window);
            let want = self.document_current_page.to_string();
            let cur = self.document_page_input.read(cx).value().to_string();
            if !focused && cur != want {
                self.document_page_input
                    .update(cx, |st, cx| st.set_value(want, window, cx));
            }
        }
        if self.document_config.should_select_pages {
            let page_count = media
                .document_info
                .as_ref()
                .map(|i| i.page_count)
                .unwrap_or(0);
            let want = format_page_ranges(
                &self
                    .document_config
                    .selected_pages
                    .clone()
                    .unwrap_or_else(|| (1..=page_count).collect()),
            );
            if let Some(v) = self.document_page_range_reset.take() {
                self.document_page_range_input
                    .update(cx, |st, cx| st.set_value(v, window, cx));
            }
            let focused = self
                .document_page_range_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window);
            let cur = self.document_page_range_input.read(cx).value().to_string();
            if !focused && cur != want {
                self.document_page_range_input
                    .update(cx, |st, cx| st.set_value(want, window, cx));
            }
        }

        // Single page preview overlay (PreviewDocumentPages early return): no right panel.
        if let Some(idx) = self.document_preview_page {
            if let Some(out) = &self.compression_output {
                if let Some(page) = out.page_outputs.get(idx) {
                    return self.render_document_page_preview(media, page.clone(), idx, tokens, window, cx);
                }
            }
        }

        let is_grid = self
            .compression_output
            .as_ref()
            .is_some_and(|o| o.page_outputs.len() > 1);
        let app: Entity<CompressoApp> = cx.entity();
        let cfg = self.document_config.clone();
        let is_compressing = self.is_compressing;
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media;
        let panel_border = if tokens.dark {
            rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        };
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let success_fg = tokens.success_flat_text();

        let output_path = self.compression_output.as_ref().map(|o| {
            o.saved_path.clone().unwrap_or_else(|| o.temp_path.clone())
        });
        let reveal_path = output_path.clone().unwrap_or_else(|| media.path.clone());
        let display_ext = output_path
            .as_ref()
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_else(|| media.extension.clone());
        let size_text = if let Some(ref out) = self.compression_output {
            let pct = if media.size_bytes > 0 {
                let diff = media.size_bytes as f64 - out.output_size_bytes as f64;
                let p = (diff / media.size_bytes as f64) * 100.0;
                if p >= 0.0 {
                    format!(" (-{p:.0}%)")
                } else {
                    format!(" (+{:.0}%)", -p)
                }
            } else {
                String::new()
            };
            format!(
                "{} → {}{}",
                format_bytes(media.size_bytes),
                format_bytes(out.output_size_bytes),
                pct
            )
        } else {
            format_bytes(media.size_bytes)
        };
        let size_col = self.compression_output.as_ref().map(|out| {
            if out.output_size_bytes <= media.size_bytes {
                success_fg
            } else {
                tokens.danger_flat_text()
            }
        });
        let pages_count = self
            .compression_output
            .as_ref()
            .and_then(|o| {
                if !o.page_outputs.is_empty() {
                    Some(o.page_outputs.len() as u32)
                } else {
                    None
                }
            })
            .or_else(|| media.document_info.as_ref().map(|i| i.page_count));
        let pages_text = match pages_count {
            Some(n) => {
                let count = n.to_string();
                if n == 1 {
                    t_fmt(
                        "documentInfo.pageCount_one",
                        "{{count}} page",
                        &[("count", &count)],
                    )
                } else {
                    t_fmt(
                        "documentInfo.pageCount_other",
                        "{{count}} pages",
                        &[("count", &count)],
                    )
                }
            }
            None => "—".to_string(),
        };
        // Mirrors Tauri `fileNameToDisplay = getOutputFileName(item.fileName,
        // item.extension, result.fileMetadata.extension)`: the cache file keeps
        // the media id as its name, but the header shows the original stem with
        // the new extension. Split/page outputs keep the source name like
        // `PreviewDocumentPages`.
        let display_name = match &self.compression_output {
            Some(out) if out.page_outputs.is_empty() => {
                let stem = media
                    .file_name
                    .rsplit_once('.')
                    .map(|(s, _)| s)
                    .unwrap_or(media.file_name.as_str());
                format!("{stem}.{}", out.extension)
            }
            _ => media.file_name.clone(),
        };
        let show_details = viewport.0 >= 1150.0;
        let meta_value = |tip_id: &'static str,
                          label: &'static str,
                          value: String,
                          value_color: Option<gpui_kit::Hsla>| {
            Tooltip::new(
                tip_id,
                format!("{label}: {value}"),
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(value_color.unwrap_or(fg))
                    .child(value),
            )
        };
        let header_meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .when(show_details, |d| {
                d.child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value("doc-meta-size-tip", "Size", size_text.clone(), size_col))
                    .when(
                        self.compression_output
                            .as_ref()
                            .is_some_and(|o| o.target_size_not_reached),
                        |d| {
                            d.child(Tooltip::new(
                                "doc-missed-ts-tip",
                                t_or("targetSize.notReached", "Could not reach the target size"),
                                CompressoIcon::new(CompressoIconName::Warning)
                                    .size(14.0)
                                    .color(tokens.warning()),
                            ))
                        },
                    )
                    .child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value(
                        "doc-meta-ext-tip",
                        "Extension",
                        display_ext.clone(),
                        None,
                    ))
                    .child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value(
                        "doc-meta-pages-tip",
                        "Pages",
                        pages_text.clone(),
                        None,
                    ))
                    .child(div().h(px(16.0)).child(Divider::vertical()))
            })
            .when(!show_details && self.compression_output.is_some(), |d| {
                d.child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value("doc-meta-size-tip", "Size", size_text.clone(), size_col))
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(Tooltip::new(
                        "doc-reveal-tip",
                        t_or("common.showInFileManager", "Show in File Explorer"),
                        Button::new("doc-reveal-btn")
                            .variant(ButtonVariant::Light)
                            .icon_only()
                            .start_content(
                                CompressoIcon::new(CompressoIconName::FileExplorer)
                                    .size(16.0)
                                    .color(muted),
                            )
                            .on_click(move |_ev, _w, cx| {
                                if let Err(err) = reveal_in_file_manager(&reveal_path) {
                                    crate::ui::toast::error(cx, err);
                                }
                            }),
                    ))
                    .child(Tooltip::new(
                        "doc-full-info-tip",
                        t_or("preview.viewFullInfo", "View Full Info"),
                        Button::new("doc-full-info-btn")
                            .variant(ButtonVariant::Light)
                            .icon_only()
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Info)
                                    .size(16.0)
                                    .color(muted),
                            )
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.open_full_info(cx);
                            })),
                    ))
                    .when(
                        self.batch.selected_media_index.is_none()
                            && self.compression_output.is_none(),
                        |d| {
                            d.child(Tooltip::new(
                                "doc-add-more-tip",
                                t_or(
                                    "batch.addMoreTooltip",
                                    "Add more media. You can also drop or paste files.",
                                ),
                                Button::new("doc-add-more-btn")
                                    .variant(ButtonVariant::Light)
                                    .icon_only()
                                    .disabled(is_compressing)
                                    .start_content(
                                        CompressoIcon::new(CompressoIconName::AddMedia)
                                            .size(16.0)
                                            .color(muted),
                                    )
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.pick_media(cx);
                                    })),
                            ))
                        },
                    ),
            );
        let mut header_right = div().flex().flex_row().items_center().gap(px(12.0));
        if self.batch.selected_media_index.is_some() {
            header_right = header_right.child(self.render_customize_batch_actions(cx));
        }
        let left_header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .pb(px(6.0))
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(if show_details { 8.0 } else { 4.0 }))
                    .min_w(px(0.0))
                    .when(self.batch.selected_media_index.is_none(), |d| {
                        d.child(Tooltip::new(
                            "doc-exit-tip",
                            t_or("common.close", "Close"),
                            Button::new("doc-exit-btn")
                                .variant(ButtonVariant::Light)
                                .icon_only()
                                .disabled(is_compressing || self.is_loading_media)
                                .start_content(
                                    CompressoIcon::new(CompressoIconName::Cross)
                                        .size(16.0)
                                        .color(fg),
                                )
                                .on_click(cx.listener(|this, _ev, _w, cx| {
                                    this.request_exit_media(cx);
                                })),
                        ))
                    })
                    .child(Tooltip::new(
                        "doc-filename-tip",
                        format!("File Name: {display_name}"),
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg)
                            .max_w(px(if show_details { 260.0 } else { 170.0 }))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(super::video_screen::middle_truncate(
                                &display_name,
                                if show_details { 32 } else { 22 },
                            )),
                    ))
                    .child(header_meta),
            )
            .child(header_right);

        let (area_w, area_h) = self.preview_area_cell.get();
        let panel_w = if viewport.0 < 1050.0 { 280.0 } else { 330.0 };
        let max_avail_w = if area_w > 1.0 {
            area_w
        } else {
            (viewport.0 - panel_w - 90.0).max(200.0)
        };
        let max_avail_h = if area_h > 1.0 {
            area_h
        } else {
            (viewport.1 - 280.0).max(200.0)
        };

        // Resize drag events.
        if self.document_resize_drag.is_some() {
            let app_move = cx.entity().clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, _w, cx| {
                let pos_x = f32::from(ev.position.x);
                app_move.update(cx, |this, cx| {
                    if let Some((is_left, start_x, start_w)) = this.document_resize_drag {
                        let delta = if is_left {
                            (start_x - pos_x) * 2.0
                        } else {
                            (pos_x - start_x) * 2.0
                        };
                        let (aw, _ah) = this.preview_area_cell.get();
                        let max_w = if aw > 1.0 { aw } else { 1400.0 };
                        this.document_view_width =
                            (start_w + delta).clamp(340.0, max_w.max(340.0));
                        cx.notify();
                    }
                });
            });
            let app_up = cx.entity().clone();
            window.on_mouse_event(move |_ev: &MouseUpEvent, _phase, _w, cx| {
                app_up.update(cx, |this, cx| {
                    this.document_resize_drag = None;
                    cx.notify();
                });
            });
        }

        // Page tile drag-reorder (Tauri PageSelection pointer gesture).
        if self.document_page_drag.is_some() {
            let page_count = media
                .document_info
                .as_ref()
                .map(|i| i.page_count)
                .unwrap_or(0);
            let app_move = cx.entity().clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, _w, cx| {
                let x = f32::from(ev.position.x);
                let y = f32::from(ev.position.y);
                app_move.update(cx, |this, cx| {
                    let mut changed = false;
                    let bounds = this.document_page_tile_bounds.borrow();
                    if let Some(drag) = this.document_page_drag.as_mut() {
                        if !drag.active {
                            let dx = x - drag.start_x;
                            let dy = y - drag.start_y;
                            if (dx * dx + dy * dy).sqrt() >= 6.0 {
                                drag.active = true;
                                changed = true;
                            }
                        }
                        if drag.active {
                            let mut next_over: Option<(u32, bool)> = None;
                            for (&page, &(bx, by, bw, bh)) in bounds.iter() {
                                if page != drag.page
                                    && x >= bx
                                    && x <= bx + bw
                                    && y >= by
                                    && y <= by + bh
                                {
                                    next_over = Some((page, x >= bx + bw * 0.5));
                                    break;
                                }
                            }
                            if drag.over != next_over {
                                drag.over = next_over;
                                changed = true;
                            }
                        }
                    }
                    drop(bounds);
                    if changed {
                        cx.notify();
                    }
                });
            });
            let app_up = cx.entity().clone();
            window.on_mouse_event(move |_ev: &MouseUpEvent, _phase, _w, cx| {
                app_up.update(cx, |this, cx| {
                    let Some(drag) = this.document_page_drag.take() else {
                        return;
                    };
                    if drag.active {
                        this.document_page_suppress_click = true;
                        if let Some((target, after)) = drag.over {
                            if this.document_config.reorder_pages(
                                page_count,
                                drag.page,
                                target,
                                after,
                            ) {
                                this.after_document_config_change(cx);
                            }
                        }
                        cx.notify();
                    }
                });
            });
        }

        let preview_col: AnyElement = if is_grid {
            self.render_document_pages_grid(media, tokens, (max_avail_w, max_avail_h), cx)
        } else {
            self.render_document_preview_area(media, &cfg, tokens, (max_avail_w, max_avail_h), window, cx)
        };

        let preview_measurer = {
            let preview_cell = self.preview_area_cell.clone();
            let app_for_measure = cx.entity().clone();
            canvas(
                move |b, w, cx| {
                    let (pw, ph) = preview_cell.get();
                    let nw = f32::from(b.size.width);
                    let nh = f32::from(b.size.height);
                    if (nw - pw).abs() > 0.5 || (nh - ph).abs() > 0.5 {
                        preview_cell.set((nw, nh));
                        let app_defer = app_for_measure.clone();
                        w.defer(cx, move |_w, cx| {
                            app_defer.update(cx, |_this, cx| cx.notify());
                        });
                    }
                    b
                },
                |_b, _pre, _w, _cx| {},
            )
            .absolute()
            .inset_0()
            .w_full()
            .h_full()
        };

        let left_panel = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .px(px(16.0))
            .py(px(18.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(panel_border)
            .flex()
            .flex_col()
            .child(left_header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(preview_measurer)
                    .child(preview_col),
            );

        // Right settings panel (single screen).
        let preset_options: Vec<SelectOption> = {
            let mut opts = vec![SelectOption::new("standard", "Standard")];
            let store = &self.settings_state.read(cx).presets_store;
            for p in &store.presets {
                if p.media_type == "document" {
                    opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
                }
            }
            opts
        };
        let preset_modified = self.document_preset_diverged();
        let can_save_changes = preset_modified && !inputs_disabled;
        let can_revert = (preset_modified || self.document_has_outside_preset_changes())
            && !inputs_disabled;
        let a_preset = app.clone();
        let a_tabs = app.clone();
        let a_export = app.clone();
        let mut header_actions = div().flex().flex_row().items_center().gap(px(6.0));
        if !self.is_compressing {
            let a_export_save = a_export.clone();
            let a_export_copy = a_export.clone();
            header_actions = header_actions.child(
                Dropdown::new(
                    "doc-export-dd",
                    Tooltip::new(
                        "doc-export-tip",
                        t_or("contract.exportTooltip", "Export JSON contract"),
                        Button::new("doc-export-btn")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Light)
                            .radius(ButtonRadius::Full)
                            .icon_only()
                            .icon(CompressoIconName::Terminal, 18.0),
                    ),
                )
                .items(vec![
                    DropdownItem::new("save", t_or("contract.saveFile", "Save contract as .json"))
                        .icon(CompressoIconName::Download),
                    DropdownItem::new("copy", t_or("contract.copy", "Copy contract JSON"))
                        .icon(CompressoIconName::Copy),
                ])
                .on_action(move |key, _window, cx| {
                    let is_save: bool = key.as_ref() == "save";
                    let app_e = if is_save {
                        a_export_save.clone()
                    } else {
                        a_export_copy.clone()
                    };
                    app_e.update(cx, |this, cx| {
                        if is_save {
                            this.save_export_contract_json(cx);
                        } else {
                            this.copy_export_contract_json(cx);
                        }
                    });
                }),
            );
            if self.compression_output.is_some() {
                let replaced = self.output_replaced_original();
                let redo_tip = if replaced {
                    t_or(
                        "compression.reconfigureOriginalReplaced_one",
                        "The original was replaced, so it cannot be compressed again.",
                    )
                    .to_string()
                } else {
                    format!("{} (⌘⇧R)", t_or("compression.reconfigure", "Reconfigure"))
                };
                header_actions = header_actions.child(Tooltip::new(
                    "doc-reconfigure-tip",
                    redo_tip,
                    Button::new("doc-reconfigure-btn")
                        .variant(ButtonVariant::Light)
                        .icon_only()
                        .icon(CompressoIconName::Redo, 20.0)
                        .disabled(replaced)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.reconfigure_to_source(cx);
                        })),
                ));
            }
        }
        let right_header = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(19.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(fg)
                            .child(t_or("mediaConfig.outputSettings", "Output Settings")),
                    )
                    .child(header_actions),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_end()
                    .child(
                        div().flex_1().min_w(px(0.0)).child(
                            Select::new("doc-preset-select", preset_options)
                                .trigger_prefix(t_or("presets.label", "Preset:"))
                                .selected_value(self.document_preset_applied_id.clone())
                                .disabled(inputs_disabled)
                                .on_change(move |v: SharedString, _w, cx| {
                                    a_preset.update(cx, |this, cx| {
                                        this.apply_document_preset(&v, cx);
                                    });
                                }),
                        ),
                    )
                    .child({
                        // Same spring width reveal as video/image PresetSelector
                        // (Tauri slides the action buttons in from the right,
                        // keeping the dropdown full width until a change).
                        let natural_w_cell = window.use_keyed_state(
                            ElementId::Name("doc-preset-actions-w".into()),
                            cx,
                            |_w, _cx| Rc::new(Cell::new(0.0_f32)),
                        );
                        let w_cell = natural_w_cell.read(cx).clone();
                        let fallback_w: f32 = if !can_save_changes {
                            38.0
                        } else if self.document_preset_applied_id != "standard" {
                            114.0
                        } else {
                            76.0
                        };
                        let mut actions_row = div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .pl(px(6.0))
                            .gap(px(6.0));
                        if can_save_changes {
                            if self.document_preset_applied_id != "standard" {
                                let upd_tip = t_fmt(
                                    "presets.update",
                                    "Update \"{{name}}\"",
                                    &[("name", cfg.preset_name.as_str())],
                                );
                                actions_row = actions_row.child(div().flex_none().child(
                                    Tooltip::new(
                                        "doc-preset-update-tip",
                                        upd_tip,
                                        Button::new("doc-preset-update")
                                            .size(ButtonSize::Md)
                                            .variant(ButtonVariant::Solid)
                                            .color(ButtonColor::Primary)
                                            .icon_only()
                                            .icon(CompressoIconName::Tick, 18.0)
                                            .disabled(inputs_disabled)
                                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                                this.update_document_preset(cx);
                                            })),
                                    ),
                                ));
                            }
                            actions_row = actions_row.child(div().flex_none().child(
                                Tooltip::new(
                                    "doc-preset-save-tip",
                                    t_or("presets.saveAsNew", "Save as New Preset"),
                                    Button::new("doc-preset-save")
                                        .size(ButtonSize::Md)
                                        .variant(ButtonVariant::Solid)
                                        .color(ButtonColor::Primary)
                                        .icon_only()
                                        .icon(CompressoIconName::Plus, 18.0)
                                        .disabled(inputs_disabled)
                                        .on_click(cx.listener(|this, _ev, _w, cx| {
                                            this.document_preset_save_open = true;
                                            cx.notify();
                                        })),
                                ),
                            ));
                        }
                        actions_row = actions_row.child(div().flex_none().child(
                            Tooltip::new(
                                "doc-preset-revert-tip",
                                t_or("presets.revert", "Revert"),
                                Button::new("doc-preset-revert")
                                    .size(ButtonSize::Md)
                                    .variant(ButtonVariant::Solid)
                                    .color(ButtonColor::Default)
                                    .icon_only()
                                    .icon(CompressoIconName::Redo, 18.0)
                                    .disabled(inputs_disabled)
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.revert_document_preset(cx);
                                    })),
                            ),
                        ));
                        let w_write = w_cell.clone();
                        actions_row = actions_row
                            .child(
                                canvas(
                                    move |b, _w, _cx| {
                                        let w = f32::from(b.size.width);
                                        if w > 1.0 {
                                            w_write.set(w);
                                        }
                                    },
                                    |_b, (), _w, _cx| {},
                                )
                                .absolute()
                                .inset_0(),
                            )
                            .absolute()
                            .left(px(0.0))
                            .top(px(8.0));

                        let w_read = w_cell.clone();
                        let target = if can_revert { 1.0_f32 } else { 0.0_f32 };
                        div()
                            .relative()
                            .flex_shrink_0()
                            .overflow_hidden()
                            .child(actions_row)
                            .with_spring(
                                ElementId::Name("doc-preset-actions-spring".into()),
                                spring_to(SPRING_CRISP, target),
                                move |el, val| {
                                    let nat = w_read.get();
                                    let natural_w = if nat > 1.0 { nat } else { fallback_w };
                                    if !can_revert && val <= 0.002 {
                                        return el
                                            .w(px(0.0))
                                            .h(px(32.0))
                                            .mt(px(0.0))
                                            .mb(px(0.0))
                                            .mr(px(0.0))
                                            .opacity(0.0)
                                            .invisible();
                                    }
                                    let opacity = val.clamp(0.0, 1.0);
                                    let disp_w = (natural_w * val).max(0.0);
                                    let shadow_pad = 8.0_f32;
                                    el.w(px(disp_w + shadow_pad))
                                        .h(px(32.0 + shadow_pad * 2.0))
                                        .mt(px(-shadow_pad))
                                        .mb(px(-shadow_pad))
                                        .mr(px(-shadow_pad))
                                        .opacity(opacity)
                                },
                            )
                    }),
            )
            .child(
                Tabs::new(
                    "doc-settings-tabs",
                    vec![
                        TabItem::new(
                            "document",
                            t_or("outputSettings.tabs.document", "Document"),
                        ),
                        TabItem::new("others", t_or("outputSettings.tabs.others", "Others")),
                    ],
                )
                .full_width()
                .selected_key(self.document_settings_tab.clone())
                .on_change(move |k: SharedString, _w, cx| {
                    a_tabs.update(cx, |this, cx| {
                        this.document_settings_tab = k;
                        cx.notify();
                    });
                }),
            );

        let settings_body = self.render_document_settings_body(
            self.document_settings_tab.as_ref(),
            &cfg,
            media,
            tokens,
            &app,
            window,
            cx,
        );
        let bottom_actions = self.render_bottom_action_bar(tokens, window, cx);
        let right_panel = div()
            .w(px(panel_w))
            .flex_shrink_0()
            .h_full()
            .p(px(16.0))
            .rounded(px(12.0))
            .border_2()
            .border_color(panel_border)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(right_header)
            .child(
                div()
                    .id("doc-settings-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .pr(px(2.0))
                    .child(settings_body),
            )
            .child(bottom_actions);

        let mut layout = div()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .pt(px(34.0))
            .px(px(20.0))
            .pb(px(20.0))
            .flex()
            .flex_row()
            .gap(px(16.0))
            .child(left_panel);
        layout = layout.child(right_panel);
        if Modal::should_mount("doc-full-info-modal", self.show_full_info, window, cx) {
            layout = layout.child(self.render_document_info_modal(media, tokens, app.clone(), window, cx));
        }
        if Modal::should_mount("doc-save-preset-modal", self.document_preset_save_open, window, cx) {
            layout = layout.child(self.render_document_preset_save_modal(tokens, app, window, cx));
        }
        layout.into_any_element()
    }

    fn render_document_preview_area(
        &mut self,
        media: &ProbedMedia,
        cfg: &DocumentUiConfig,
        tokens: &ThemeTokens,
        max_size: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel_border = if tokens.dark {
            rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        };
        let (area_w, area_h) = max_size;
        let (preview_path, preview_ext, _) = self.document_preview_target(media);
        let ext = preview_ext.unwrap_or_else(|| "pdf".to_string());
        let is_pdf = ext.eq_ignore_ascii_case("pdf");

        if !is_pdf {
            let Some(path) = preview_path else {
                return div().into_any_element();
            };
            return div()
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Image::file(path)
                        .w(area_w.min(1200.0))
                        .h(area_h)
                        .object_fit(ImageFit::Contain)
                        .radius(ImageRadius::Lg),
                )
                .into_any_element();
        }

        let viewer_entity = self.document_viewer.clone();
        let viewer_state = viewer_entity.as_ref().map(|v| {
            let v = v.read(cx);
            (
                v.is_loaded(),
                v.load_error().is_some() || v.is_locked(),
                v.page_count(),
                v.current_page() as u32 + 1,
                v.zoom(),
                v.page_aspect(),
            )
        });
        let Some((loaded, failed, page_count, current_page, zoom, aspect)) = viewer_state else {
            return div().into_any_element();
        };
        let page_count_u32 = page_count as u32;
        if failed {
            return self.render_document_fallback(media, tokens, max_size);
        }
        let aspect = aspect
            .or_else(|| {
                media
                    .document_info
                    .as_ref()
                    .and_then(|i| {
                        if i.width_pt > 0.0 && i.height_pt > 0.0 {
                            Some((i.width_pt / i.height_pt) as f32)
                        } else {
                            None
                        }
                    })
            })
            .unwrap_or(8.5 / 11.0);
        let top_mt = 24.0_f32;
        let controls_h = 32.0_f32;
        let controls_gap = 10.0_f32;
        let viewer_h = (max_size.1 - top_mt - controls_gap - controls_h).max(200.0);
        let ideal_w = ((viewer_h - 32.0).max(160.0) * aspect + 32.0)
            .clamp(340.0, max_size.0.max(340.0));
        let box_w = if self.document_view_width_auto {
            ideal_w
        } else {
            self.document_view_width.clamp(340.0, max_size.0.max(340.0))
        };

        if !loaded {
            let mut loading_box = div()
                .w(px(box_w))
                .h(px(viewer_h))
                .relative()
                .rounded(px(24.0))
                .border_1()
                .border_color(panel_border)
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center();
            if self.is_compressing {
                loading_box = loading_box
                    .bg(rgb(10, 10, 12))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(rgba(0, 0, 0, 0.42)),
                    )
                    .child(crate::ui::compression_progress_overlay(
                        "doc",
                        self.display_progress,
                        self.comp_generation,
                        viewer_h,
                        tokens.primary(),
                        self.target_size_retry,
                        window,
                        cx,
                    ));
            } else {
                loading_box = loading_box
                    .child(HeroSpinner::new("doc-preview-loading").size_px(32.0));
            }
            return div()
                .w_full()
                .h_full()
                .pt(px(top_mt))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(loading_box)
                .into_any_element();
        }

        let page_width = (box_w - 32.0).max(240.0);
        if let Some(viewer) = &viewer_entity {
            viewer.update(cx, |v, cx| v.set_base_width(page_width, cx));
        }

        let mut viewer_box = div()
            .relative()
            .w(px(box_w))
            .h(px(viewer_h))
            .rounded(px(24.0))
            .border_1()
            .border_color(panel_border)
            .bg(if tokens.dark {
                rgba(24, 24, 27, 0.60)
            } else {
                rgba(244, 244, 245, 0.80)
            })
            .overflow_hidden()
            .when_some(viewer_entity.clone(), |d, viewer| {
                d.child(div().size_full().child(viewer))
            });
        if self.is_compressing {
            viewer_box = viewer_box
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0, 0, 0, 0.45)),
                )
                .child(crate::ui::compression_progress_overlay(
                    "doc",
                    self.display_progress,
                    self.comp_generation,
                    viewer_h,
                    tokens.primary(),
                    self.target_size_retry,
                    window,
                    cx,
                ));
        }

        // Left / right resize handles (Tauri PdfViewer parity).
        let handle = |id: &'static str, is_left: bool| {
            let app_down = cx.entity().clone();
            let start_w = box_w;
            let side_pos = if is_left {
                div().absolute().top(px(16.0)).bottom(px(16.0)).left(px(-4.0))
            } else {
                div().absolute().top(px(16.0)).bottom(px(16.0)).right(px(-4.0))
            };
            side_pos
                .w(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_ew_resize()
                .on_mouse_down(
                    MouseButton::Left,
                    move |ev: &MouseDownEvent, _w, cx| {
                        let x = f32::from(ev.position.x);
                        app_down.update(cx, |this, cx| {
                            this.document_resize_drag = Some((is_left, x, start_w));
                            this.document_view_width_auto = false;
                            this.document_view_width = start_w;
                            cx.notify();
                        });
                        cx.stop_propagation();
                    },
                )
                .child(
                    div()
                        .h(px(40.0))
                        .w(px(4.0))
                        .rounded(px(9999.0))
                        .bg(if tokens.dark {
                            rgba(161, 161, 170, 0.0)
                        } else {
                            rgba(113, 113, 122, 0.0)
                        })
                        .hover(|s| {
                            s.bg(if tokens.dark {
                                rgba(161, 161, 170, 0.70)
                            } else {
                                rgba(113, 113, 122, 0.55)
                            })
                        }),
                )
                .into_any_element()
        };
        let viewer_box = div()
            .relative()
            .max_w(px(max_size.0.max(box_w)))
            .child(viewer_box)
            .child(handle("doc-resize-left", true))
            .child(handle("doc-resize-right", false));

        // Compact floating pill matching Tauri PdfViewer (px-3 py-1 text-xs).
        let mut controls = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .rounded(px(9999.0))
            .border_1()
            .border_color(panel_border)
            .bg(tokens.surface())
            .px(px(12.0))
            .py(px(4.0))
            .text_size(px(12.0))
            .text_color(tokens.foreground());
        if page_count > 1 {
            let prev_disabled = current_page <= 1;
            let a_prev = cx.entity().clone();
            controls = controls
                .child(
                    div()
                        .id("doc-prev-btn")
                        .size(px(20.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .opacity(if prev_disabled { 0.35 } else { 1.0 })
                        .hover(|s| s.bg(tokens.default_light_hover_bg()))
                        .child(
                            CompressoIcon::new(CompressoIconName::Chevron)
                                .size(14.0)
                                .color(tokens.muted_foreground())
                                .rotate_rad(std::f32::consts::FRAC_PI_2),
                        )
                        .on_click(move |_ev, _w, cx| {
                            if prev_disabled {
                                return;
                            }
                            a_prev.update(cx, |this, cx| {
                                this.document_jump_to_page(
                                    this.document_current_page.saturating_sub(1).max(1),
                                    cx,
                                );
                            });
                        }),
                )
                .child({
                    let page_focused = self
                        .document_page_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window);
                    let digits = page_count_u32.max(1).to_string().len().max(2) as f32;
                    let input_w = ((digits + 1.0) * 7.0 + 4.0).clamp(22.0, 52.0);
                    div()
                        .w(px(input_w))
                        .h(px(20.0))
                        .px(px(2.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(if page_focused {
                            tokens.primary()
                        } else {
                            rgba(0, 0, 0, 0.0)
                        })
                        .bg(if page_focused {
                            tokens.primary_alpha(0.10)
                        } else {
                            rgba(0, 0, 0, 0.0)
                        })
                        .hover(|s| s.bg(tokens.default_light_hover_bg()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Input::new(&self.document_page_input)
                                .small()
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .h_full()
                                .w_full()
                                .text_center()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .aria_label(t_or("pdfViewer.currentPage", "Current page")),
                        )
                })
                .child(format!("/ {page_count_u32}"))
                .child({
                    let next_disabled = current_page >= page_count_u32;
                    let a_next = cx.entity().clone();
                    div()
                        .id("doc-next-btn")
                        .size(px(20.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .opacity(if next_disabled { 0.35 } else { 1.0 })
                        .hover(|s| s.bg(tokens.default_light_hover_bg()))
                        .child(
                            CompressoIcon::new(CompressoIconName::Chevron)
                                .size(14.0)
                                .color(tokens.muted_foreground())
                                .rotate_rad(-std::f32::consts::FRAC_PI_2),
                        )
                        .on_click(move |_ev, _w, cx| {
                            if next_disabled {
                                return;
                            }
                            a_next.update(cx, |this, cx| {
                                this.document_jump_to_page(this.document_current_page + 1, cx);
                            });
                        })
                })
                .child(
                    div()
                        .w(px(1.0))
                        .h(px(14.0))
                        .mx(px(2.0))
                        .bg(tokens.border()),
                );
        }
        // Zoom controls (50% – 250%, 25% steps).
        let zoom_pct = (zoom * 100.0).round() as i32;
        let a_zout = cx.entity().clone();
        let a_zreset = cx.entity().clone();
        let a_zin = cx.entity().clone();
        controls = controls
            .child(
                div()
                    .id("doc-zoom-out")
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded_full()
                    .cursor_pointer()
                    .font_weight(FontWeight::SEMIBOLD)
                    .opacity(if zoom <= 0.5 { 0.35 } else { 1.0 })
                    .hover(|s| s.bg(tokens.default_light_hover_bg()))
                    .child("−")
                    .on_click(move |_ev, _w, cx| {
                        a_zout.update(cx, |this, cx| {
                            if let Some(v) = &this.document_viewer {
                                let z = v.read(cx).zoom();
                                v.update(cx, |view, cx| {
                                    view.set_zoom((z - 0.25).max(0.5), cx)
                                });
                            }
                        });
                    }),
            )
            .child(
                div()
                    .id("doc-zoom-reset")
                    .min_w(px(40.0))
                    .text_center()
                    .cursor_pointer()
                    .hover(|s| s.text_color(tokens.primary()))
                    .child(format!("{zoom_pct}%"))
                    .on_click(move |_ev, _w, cx| {
                        a_zreset.update(cx, |this, cx| {
                            if let Some(v) = &this.document_viewer {
                                v.update(cx, |view, cx| view.set_zoom(1.0, cx));
                            }
                        });
                    }),
            )
            .child(
                div()
                    .id("doc-zoom-in")
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded_full()
                    .cursor_pointer()
                    .font_weight(FontWeight::SEMIBOLD)
                    .opacity(if zoom >= 2.5 { 0.35 } else { 1.0 })
                    .hover(|s| s.bg(tokens.default_light_hover_bg()))
                    .child("+")
                    .on_click(move |_ev, _w, cx| {
                        a_zin.update(cx, |this, cx| {
                            if let Some(v) = &this.document_viewer {
                                let z = v.read(cx).zoom();
                                v.update(cx, |view, cx| {
                                    view.set_zoom((z + 0.25).min(2.5), cx)
                                });
                            }
                        });
                    }),
            );

        div()
            .w_full()
            .h_full()
            .pt(px(top_mt))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(controls_gap))
            .child(viewer_box)
            .when(!self.is_compressing, |d| d.child(controls))
            .into_any_element()
    }

    fn render_document_fallback(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        max_size: (f32, f32),
    ) -> AnyElement {
        let primary = tokens.primary();
        if let Some(thumb) = &media.thumbnail_path {
            return div()
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Image::file(thumb.clone())
                        .w(max_size.0.min(900.0))
                        .h(max_size.1)
                        .object_fit(ImageFit::Contain)
                        .radius(ImageRadius::Lg),
                )
                .into_any_element();
        }
        div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(12.0))
                    .w(px(260.0))
                    .h(px(340.0))
                    .rounded(px(24.0))
                    .border_1()
                    .border_color(tokens.border())
                    .bg(tokens.surface())
                    .child(CompressoIcon::new(CompressoIconName::Document).size(104.0).color(primary)),
            )
            .into_any_element()
    }

    fn render_document_pages_grid(
        &mut self,
        _media: &ProbedMedia,
        tokens: &ThemeTokens,
        max_size: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(inp) = self.compression_output.clone() else {
            return div().into_any_element();
        };
        let pages = inp.page_outputs.clone();
        let primary = tokens.primary();
        let muted = tokens.muted_foreground();
        let fg = tokens.foreground();
        let app = cx.entity().clone();
        // Same auto-fit grid as the batch layout: ~340px target cards, 16px
        // gaps, flex columns so cards stay in the same size band at any width.
        let avail_w = max_size.0.max(160.0);
        let cols = super::batch_screen::grid_columns(avail_w);
        let cols_safe = cols.max(1);
        let card_w = ((avail_w - 16.0 * (cols.saturating_sub(1) as f32)) / cols as f32)
            .max(160.0);
        let thumb_h = (card_w * 9.0 / 16.0).clamp(140.0, 240.0);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (row_idx, chunk) in pages.chunks(cols_safe).enumerate() {
            let mut row = div().w_full().flex().flex_row().gap(px(16.0));
            for (col_idx, page) in chunk.iter().enumerate() {
                let idx = row_idx * cols_safe + col_idx;
                let is_pdf = page.extension.eq_ignore_ascii_case("pdf");
                let img_path = if is_pdf {
                    page.thumbnail_path.clone()
                } else {
                    Some(page.path.clone())
                };
                let thumb: AnyElement = if let Some(path) = img_path {
                    div()
                        .w_full()
                        .h(px(thumb_h))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Image::file(path)
                                .w(card_w - 16.0)
                                .h(thumb_h - 8.0)
                                .object_fit(ImageFit::Contain)
                                .radius(ImageRadius::Lg),
                        )
                        .into_any_element()
                } else {
                    div()
                        .w_full()
                        .h(px(thumb_h))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            CompressoIcon::new(CompressoIconName::Document)
                                .size(56.0)
                                .color(primary),
                        )
                        .into_any_element()
                };
                let copy_path = page.saved_path.clone().unwrap_or_else(|| page.path.clone());
                let copy_path2 = copy_path.clone();
                let app_open = app.clone();
                let card = div()
                    .id(SharedString::from(format!("doc-page-card-{idx}")))
                    .flex_1()
                    .min_w(px(0.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(tokens.border())
                    .bg(tokens.surface())
                    .shadow_sm()
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(move |ev: &gpui_kit::ClickEvent, _w, cx| {
                        if ev.click_count() >= 2 {
                            app_open.update(cx, |this, cx| {
                                this.document_preview_page = Some(idx);
                                cx.notify();
                            });
                        }
                    })
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(thumb_h))
                            .bg(if tokens.dark {
                                rgba(24, 24, 27, 0.65)
                            } else {
                                rgba(244, 244, 245, 0.65)
                            })
                            .child(thumb)
                            .child(
                                div()
                                    .absolute()
                                    .top(px(8.0))
                                    .left(px(8.0))
                                    .flex()
                                    .flex_row()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("doc-page-copy-{idx}")))
                                            .size(px(28.0))
                                            .rounded_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .on_click(move |_ev, _w, cx| {
                                                cx.stop_propagation();
                                                CompressoApp::copy_paths_to_clipboard(
                                                    std::slice::from_ref(&copy_path),
                                                    cx,
                                                );
                                                crate::ui::toast::success(
                                                    cx,
                                                    t_or("common.copied", "Copied"),
                                                );
                                            })
                                            .child(
                                                CompressoIcon::new(CompressoIconName::Copy)
                                                    .size(22.0)
                                                    .color(primary),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("doc-page-reveal-{idx}")))
                                            .size(px(28.0))
                                            .rounded_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .on_click(move |_ev, _w, cx| {
                                                cx.stop_propagation();
                                                if let Err(err) =
                                                    reveal_in_file_manager(&copy_path2)
                                                {
                                                    crate::ui::toast::error(cx, err);
                                                }
                                            })
                                            .child(
                                                CompressoIcon::new(CompressoIconName::FileExplorer)
                                                    .size(18.0)
                                                    .color(primary),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(px(12.0))
                            .py(px(10.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(format!("#{}", page.original_page)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(muted)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(page.file_name.clone()),
                            )
                            .child(Divider::horizontal())
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(fg)
                                            .child(format_bytes(page.size_bytes)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(muted)
                                            .child(page.extension.to_ascii_uppercase()),
                                    ),
                            ),
                    );
                row = row.child(card);
            }
            for _ in chunk.len()..cols_safe {
                row = row.child(div().flex_1().min_w(px(0.0)));
            }
            rows.push(row.into_any_element());
        }
        div()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .id("doc-pages-grid-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .pb(px(12.0))
                    .children(rows),
            )
            .into_any_element()
    }

    fn render_document_page_preview(
        &mut self,
        media: &ProbedMedia,
        page: DocumentPageOutputUi,
        idx: usize,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let is_pdf = page.extension.eq_ignore_ascii_case("pdf");
        let current_path = page
            .saved_path
            .clone()
            .unwrap_or_else(|| page.path.clone());

        if is_pdf {
            // Dedicated single-page viewer for the preview overlay.
            let need_new = self.document_preview_viewer_path.as_ref() != Some(&current_path)
                || self.document_preview_viewer.is_none();
            if need_new {
                if let Some(old) = self.document_preview_viewer.take() {
                    self.pending_release_document_viewers.push(old);
                }
                let dark_cell = self.document_dark_cell.clone();
                let style: Rc<dyn Fn() -> PdfStyle> =
                    Rc::new(move || pdf_style_for(dark_cell.get()));
                let quality: Rc<dyn Fn() -> f32> = Rc::new(|| 1.0);
                let viewer = cx.new(|cx| PdfView::new(current_path.clone(), style, quality, cx));
                self.document_preview_viewer = Some(viewer);
                self.document_preview_viewer_path = Some(current_path.clone());
            }
            if let Some(viewer) = &self.document_preview_viewer {
                viewer.update(cx, |v, cx| v.go_to_page(0, cx));
            }
        }

        let app = cx.entity().clone();
        let copy_path = current_path.clone();
        let reveal_path = current_path.clone();
        let body: AnyElement = if is_pdf {
            if let Some(viewer) = &self.document_preview_viewer {
                let st = {
                    let v = viewer.read(cx);
                    (
                        v.is_loaded(),
                        v.load_error().is_some() || v.is_locked(),
                    )
                };
                if st.1 {
                    self.render_document_fallback(media, tokens, (800.0, 560.0))
                } else if !st.0 {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(HeroSpinner::new("doc-page-preview-loading").size_px(32.0))
                        .into_any_element()
                } else {
                    div()
                        .size_full()
                        .p(px(8.0))
                        .child(viewer.clone())
                        .into_any_element()
                }
            } else {
                div().into_any_element()
            }
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child({
                    let (aw, ah) = self.preview_area_cell.get();
                    let iw = if aw > 1.0 { aw } else { 900.0 };
                    let ih = if ah > 1.0 { ah } else { 560.0 };
                    Image::file(current_path)
                        .w(iw)
                        .h(ih)
                        .object_fit(ImageFit::Contain)
                        .radius(ImageRadius::Lg)
                })
                .into_any_element()
        };

        div()
            .relative()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .justify_center()
            .pt(px(34.0))
            .px(px(20.0))
            .pb(px(20.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .pb(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .min_w(px(0.0))
                            .child(Tooltip::new(
                                "doc-page-preview-name-tip",
                                format!("File Name: {}", page.file_name),
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .max_w(px(340.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(super::video_screen::middle_truncate(
                                        &page.file_name,
                                        36,
                                    )),
                            ))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.primary())
                                    .child(format!("#{}", page.original_page)),
                            )
                            .child(div().h(px(16.0)).child(Divider::vertical()))
                            .child(Tooltip::new(
                                "doc-page-preview-size-tip",
                                format!("Size: {}", format_bytes(page.size_bytes)),
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(format_bytes(page.size_bytes)),
                            ))
                            .child(div().h(px(16.0)).child(Divider::vertical()))
                            .child(Tooltip::new(
                                "doc-page-preview-reveal-tip",
                                t_or("common.showInFileManager", "Show in File Manager"),
                                Button::new("doc-page-preview-reveal")
                                    .variant(ButtonVariant::Light)
                                    .icon_only()
                                    .start_content(
                                        CompressoIcon::new(CompressoIconName::FileExplorer)
                                            .size(16.0)
                                            .color(muted),
                                    )
                                    .on_click(move |_ev, _w, cx| {
                                        if let Err(err) = reveal_in_file_manager(&reveal_path) {
                                            crate::ui::toast::error(cx, err);
                                        }
                                    }),
                            ))
                            .child(Tooltip::new(
                                "doc-page-preview-copy-tip",
                                t_or("batch.copyOutput", "Copy output to clipboard"),
                                Button::new("doc-page-preview-copy")
                                    .variant(ButtonVariant::Light)
                                    .icon_only()
                                    .start_content(
                                        CompressoIcon::new(CompressoIconName::Copy)
                                            .size(16.0)
                                            .color(muted),
                                    )
                                    .on_click(move |_ev, _w, cx| {
                                        CompressoApp::copy_paths_to_clipboard(
                                            std::slice::from_ref(&copy_path),
                                            cx,
                                        );
                                        crate::ui::toast::success(
                                            cx,
                                            t_or("common.copied", "Copied"),
                                        );
                                    }),
                            )),
                    )
                    .child(
                        Button::new("doc-page-preview-close")
                            .size(ButtonSize::Sm)
                            .height_px(28.0)
                            .variant(ButtonVariant::Flat)
                            .label(t_or("common.close", "Close"))
                            .on_click(move |_ev, _w, cx| {
                                app.update(cx, |this, cx| {
                                    this.document_preview_page = None;
                                    if let Some(v) = this.document_preview_viewer.take() {
                                        this.pending_release_document_viewers.push(v);
                                    }
                                    this.document_preview_viewer_path = None;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(body),
            )
            .into_any_element()
    }

    pub(crate) fn render_document_settings_body(
        &self,
        tab: &str,
        cfg: &DocumentUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: &Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match tab {
            "others" => self.render_document_others_tab(cfg, media, tokens, app.clone(), window, cx),
            _ => self.render_document_main_tab(cfg, media, tokens, app.clone(), window, cx),
        }
    }

    fn render_document_quality_card(
        &self,
        cfg: &DocumentUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let border = tokens.border();
        let source_ext = media.extension.as_str();
        let image_out = cfg.is_image_output(source_ext);
        let split_out = cfg.is_split_output(source_ext, false);
        let force_quality_only = image_out || split_out;
        let a_mode = app.clone();
        let a_lossless = app.clone();
        let a_qual = app.clone();
        let a_target = app.clone();
        let a_unit = app.clone();

        let mut slider_block = div().w_full().flex().flex_col().gap(px(10.0));
        if !cfg.lossless {
            slider_block = slider_block.child(
                Slider::new("doc-quality-slider")
                    .label(t_or("quality.title", "Quality"))
                    .min(1.0)
                    .max(100.0)
                    .step(1.0)
                    .ticks(false)
                    .marks(vec![
                        SliderMark::new(1.0, t_or("svg.levels.low", "Low")),
                        SliderMark::new(50.0, t_or("svg.levels.medium", "Medium")),
                        SliderMark::new(100.0, t_or("svg.levels.high", "High")),
                    ])
                    .value(cfg.quality.max(1) as f64)
                    .disabled(disabled || cfg.lossless)
                    .value_text(format!("{:.0}%", cfg.quality))
                    .value_color(tokens.primary())
                    .on_change(move |v, _w, cx| {
                        a_qual.update(cx, |this, cx| {
                            this.document_config.quality = v.round().clamp(1.0, 100.0) as u16;
                            this.after_document_config_change(cx);
                            cx.notify();
                        });
                    }),
            );
        }

        let quality_panel = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("doc-lossless")
                            .checked(cfg.lossless)
                            .disabled(disabled)
                            .on_change(move |v, _w, cx| {
                                a_lossless.update(cx, |this, cx| {
                                    this.document_config.lossless = v;
                                    this.after_document_config_change(cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child(t_or("quality.lossless", "Lossless Compression")),
                    ),
            )
            .child(slider_block);

        let is_in_mb = self.document_target_in_mb;
        let unit_scale = if is_in_mb { 1000.0 } else { 1.0 };
        let target_panel = div().w_full().flex().flex_col().child(
            StepperInput::new("doc-target-kb", cfg.target_size_kb / unit_scale)
                .disabled(disabled)
                .min_value(10.0 / unit_scale)
                .max_value(1000.0 * 1000.0 / unit_scale)
                .step(if is_in_mb { 0.5 } else { 50.0 })
                .decimals(if is_in_mb { 2 } else { 0 })
                .unit(
                    UnitSwitch::new("doc-target-unit", "KB", "MB", is_in_mb)
                        .disabled(disabled)
                        .on_toggle(move |_w, cx| {
                            a_unit.update(cx, |this, cx| {
                                this.document_target_in_mb = !this.document_target_in_mb;
                                cx.notify();
                            });
                        }),
                )
                .on_change(move |v, _w, cx| {
                    a_target.update(cx, |this, cx| {
                        let scale = if this.document_target_in_mb { 1000.0 } else { 1.0 };
                        this.document_config.target_size_kb = (v * scale).round().max(1.0);
                        this.after_document_config_change(cx);
                        cx.notify();
                    });
                }),
        );

        let mut card = div()
            .w_full()
            .p(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(border)
            .flex()
            .flex_col()
            .gap(px(12.0));
        if !force_quality_only {
            let mode_idx = if cfg.is_target_size_mode() { 1 } else { 0 };
            card = card.child(
                div().w_full().flex().justify_center().child(
                    GlidingToggle::new(
                        "doc-mode-toggle",
                        vec![
                            GlidingToggleOption::text(
                                "quality",
                                t_or("targetSize.modes.quality", "Quality"),
                            ),
                            GlidingToggleOption::text(
                                "targetSize",
                                t_or("targetSize.modes.size", "Target Size"),
                            ),
                        ],
                    )
                    .value(cfg.mode.clone())
                    .disabled(disabled)
                    .on_change(move |v, _w, cx| {
                        a_mode.update(cx, |this, cx| {
                            this.document_config.mode = v.to_string();
                            if v.as_ref() == "targetSize" {
                                if let Some(m) = this.active_single_media() {
                                    let target = estimate_default_target_size_kb(
                                        Some(m.size_bytes),
                                        m.document_info.as_ref().map(|i| i.image_count),
                                    );
                                    if (this.document_config.target_size_kb
                                        - DEFAULT_TARGET_SIZE_KB)
                                        .abs()
                                        < 0.01
                                    {
                                        this.document_config.target_size_kb = target;
                                    }
                                }
                            }
                            this.after_document_config_change(cx);
                            cx.notify();
                        });
                    }),
                ),
            );
            card = card.child(crate::ui::SlidingPanels::new(
                "doc-mode-panels",
                mode_idx,
                vec![quality_panel.into_any_element(), target_panel.into_any_element()],
            ));
        } else {
            card = card.child(quality_panel);
        }
        card.into_any_element()
    }

    fn render_document_main_tab(
        &self,
        cfg: &DocumentUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || (is_batch_ctx && self.batch.is_process_completed)
            || self.is_loading_media;
        let source_ext = media.extension.as_str();
        let image_out = cfg.is_image_output(source_ext);
        let page_count = media
            .document_info
            .as_ref()
            .map(|i| i.page_count)
            .unwrap_or(0);

        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(px(12.0))
            .child(self.render_document_quality_card(
                cfg,
                media,
                tokens,
                app.clone(),
                inputs_disabled,
                cx,
            ));

        // Image DPI.
        let a_dpi = app.clone();
        let dpi_options = vec![
            SelectOption::new(
                "original",
                t_or("documentSettings.imageDpi.options.original", "Original (Keep Resolution)"),
            ),
            SelectOption::new(
                "300",
                t_or("documentSettings.imageDpi.options.printer", "Printer (300 DPI)"),
            ),
            SelectOption::new(
                "150",
                t_or("documentSettings.imageDpi.options.ebook", "Ebook (150 DPI)"),
            ),
            SelectOption::new(
                "72",
                t_or("documentSettings.imageDpi.options.screen", "Screen (72 DPI)"),
            ),
        ];
        let dpi_selected = cfg
            .image_dpi
            .map(|v| v.to_string())
            .unwrap_or_else(|| "original".to_string());
        col = col
            .child(Divider::horizontal())
            .child(
                Select::new("doc-dpi-select", dpi_options)
                    .label(t_or("documentSettings.imageDpi.label", "Image DPI:"))
                    .selected_value(dpi_selected)
                    .disabled(inputs_disabled || cfg.is_target_size_mode())
                    .on_change(move |v, _w, cx| {
                        a_dpi.update(cx, |this, cx| {
                            this.document_config.image_dpi = if v.as_ref() == "original" {
                                None
                            } else {
                                v.parse::<u32>().ok()
                            };
                            this.after_document_config_change(cx);
                            cx.notify();
                        });
                    }),
            );

        // Grayscale.
        let a_gray = app.clone();
        col = col.child(Divider::horizontal()).child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    Switch::new("doc-grayscale")
                        .checked(cfg.grayscale)
                        .disabled(inputs_disabled)
                        .on_change(move |v, _w, cx| {
                            a_gray.update(cx, |this, cx| {
                                this.document_config.grayscale = v;
                                this.after_document_config_change(cx);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(fg)
                        .child(t_or("documentSettings.grayscale.label", "Grayscale")),
                ),
        );

        if media.extension.eq_ignore_ascii_case("pdf") && page_count > 1 {
            col = col.child(Divider::horizontal());
            col = col.child(self.render_document_page_selection(
                cfg,
                media,
                page_count,
                tokens,
                app.clone(),
                window,
                cx,
            ));
        }

        // Merge PDFs (batch all PDFs, 2+, PDF output only).
        let all_pdfs = self.media.len() >= 2
            && self
                .media
                .iter()
                .all(|m| m.kind == MediaKind::Document && m.extension.eq_ignore_ascii_case("pdf"));
        if is_batch_ctx && all_pdfs && !image_out {
            let a_merge = app.clone();
            col = col.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("doc-merge-pdfs")
                            .checked(cfg.merge_pdfs)
                            .disabled(inputs_disabled)
                            .on_change(move |v, _w, cx| {
                                a_merge.update(cx, |this, cx| {
                                    this.document_config.merge_pdfs = v;
                                    if v {
                                        this.document_config.split_pages = false;
                                    }
                                    for m in &this.media {
                                        if let Some(item) = this.batch.items.get_mut(&m.id) {
                                            if v {
                                                item.document_config.split_pages = false;
                                            }
                                        }
                                    }
                                    this.after_document_config_change(cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child(t_or("documentSettings.mergePdfs.label", "Merge PDFs")),
                    ),
            );
            col = col.child(Divider::horizontal());
        }

        // Extension (always last).
        let a_ext = app.clone();
        // Always expose PDF + image outputs (Tauri Extension.tsx keeps the full
        // list even when an image output is selected, so the trigger shows it).
        let mut ext_options = vec![SelectOption::new(
            "-",
            t_or("extension.sameAsInput", "Same as input"),
        )];
        ext_options.push(
            SelectOption::new("pdf", "PDF")
                .section(t_or("outputSettings.tabs.document", "Document")),
        );
        for ext in ["png", "jpg", "jpeg", "webp", "avif"] {
            ext_options.push(
                SelectOption::new(ext, ext.to_uppercase())
                    .section(t_or("outputSettings.tabs.image", "Image")),
            );
        }
        // Tauri's Extension menu is disabled for Office docs; PDF is active.
        col = col
            .child(Divider::horizontal())
            .child(
                div().pt(px(4.0)).child(
                    Select::new("doc-ext-sel", ext_options)
                        .label(t_or("extension.label", "Extension:"))
                        .selected_value(cfg.convert_to_extension.clone())
                        .disabled(inputs_disabled)
                        .on_change(move |v, _w, cx| {
                            a_ext.update(cx, |this, cx| {
                                let is_image = is_document_image_format(v.as_ref());
                                this.document_config.convert_to_extension = v.to_string();
                                if is_image {
                                    this.document_config.mode = "quality".to_string();
                                    this.document_config.merge_pdfs = false;
                                }
                                if this.media.len() > 1
                                    && this.batch.selected_media_index.is_none()
                                {
                                    for m in &this.media {
                                        if m.kind != MediaKind::Document {
                                            continue;
                                        }
                                        if let Some(item) = this.batch.items.get_mut(&m.id) {
                                            item.document_config.convert_to_extension =
                                                v.to_string();
                                            if is_image {
                                                item.document_config.mode =
                                                    "quality".to_string();
                                                item.document_config.merge_pdfs = false;
                                                item.document_config.split_pages = false;
                                            }
                                        }
                                    }
                                }
                                this.after_document_config_change(cx);
                                cx.notify();
                            });
                        }),
                ),
            );
        col.into_any_element()
    }

    fn render_document_page_selection(
        &self,
        cfg: &DocumentUiConfig,
        media: &ProbedMedia,
        page_count: u32,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || self.is_loading_media;
        let a_toggle = app.clone();
        let selected_set = cfg.selected_set(page_count);
        let ordered_selected: Vec<u32> = cfg
            .display_order(page_count)
            .into_iter()
            .filter(|p| selected_set.contains(p))
            .collect();
        let selected_count = selected_set.len();
        let is_image_out = cfg.is_image_output(media.extension.as_str());
        let is_merge_batch = self.media.len() >= 2
            && self
                .media
                .iter()
                .all(|m| m.kind == MediaKind::Document && m.extension.eq_ignore_ascii_case("pdf"))
            && cfg.merge_pdfs;
        let is_modified = cfg.is_page_selection_modified(page_count);

        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("doc-select-pages")
                            .checked(cfg.should_select_pages)
                            .disabled(inputs_disabled)
                            .on_change(move |v, _w, cx| {
                                a_toggle.update(cx, |this, cx| {
                                    this.document_config.should_select_pages = v;
                                    this.document_page_anchor = None;
                                    if v && this.document_config.selected_pages.is_none() {
                                        this.document_config.selected_pages =
                                            Some((1..=page_count).collect());
                                    }
                                    this.after_document_config_change(cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child(t_or(
                                "documentSettings.pageSelection.label",
                                "Select Pages",
                            )),
                    ),
            );

        let display_order = cfg.display_order(page_count);
        let a_all = app.clone();
        let a_none = app.clone();
        let a_rot_l = app.clone();
        let a_rot_r = app.clone();
        let a_reset = app.clone();
        let mut card = div()
            .w_full()
            .p(px(10.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(tokens.border())
            .bg(if tokens.dark {
                rgba(255, 255, 255, 0.025)
            } else {
                rgba(0, 0, 0, 0.015)
            })
            .flex()
            .flex_col()
            .gap(px(10.0));
            card = card.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                Button::new("doc-pages-select-all")
                                    .size(ButtonSize::Xs)
                                    .height_px(24.0)
                                    .min_w(0.0)
                                    .font_weight(FontWeight::NORMAL)
                                    .variant(ButtonVariant::Flat)
                                    .label(t_or(
                                        "documentSettings.pageSelection.selectAll",
                                        "Select all",
                                    ))
                                    .disabled(inputs_disabled || selected_count as u32 == page_count)
                                    .on_click(move |_ev, _w, cx| {
                                        a_all.update(cx, |this, cx| {
                                            this.document_page_anchor = None;
                                            this.document_config.selected_pages =
                                                Some((1..=page_count).collect());
                                            this.after_document_config_change(cx);
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Button::new("doc-pages-unselect-all")
                                    .size(ButtonSize::Xs)
                                    .height_px(24.0)
                                    .min_w(0.0)
                                    .font_weight(FontWeight::NORMAL)
                                    .variant(ButtonVariant::Flat)
                                    .label(t_or(
                                        "documentSettings.pageSelection.unselectAll",
                                        "Unselect all",
                                    ))
                                    .disabled(inputs_disabled || selected_count == 0)
                                    .on_click(move |_ev, _w, cx| {
                                        a_none.update(cx, |this, cx| {
                                            this.document_page_anchor = None;
                                            this.document_config.selected_pages = Some(Vec::new());
                                            this.after_document_config_change(cx);
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Tooltip::new(
                                    "doc-pages-rotate-l-tip",
                                    t_or("documentSettings.pageSelection.rotateLeft", "Rotate Left"),
                                    Button::new("doc-pages-rotate-l")
                                        .size(ButtonSize::Xs)
                                        .variant(ButtonVariant::Flat)
                                        .icon_only()
                                        .icon(CompressoIconName::RotateLeft, 14.0)
                                        .disabled(inputs_disabled || selected_count == 0)
                                        .on_click(move |_ev, _w, cx| {
                                            a_rot_l.update(cx, |this, cx| {
                                                let pages: Vec<u32> = this
                                                    .document_config
                                                    .selected_set(page_count)
                                                    .into_iter()
                                                    .collect();
                                                this.document_config.rotate_pages(&pages, -90);
                                                this.after_document_config_change(cx);
                                                cx.notify();
                                            });
                                        }),
                                ),
                            )
                            .child(
                                Tooltip::new(
                                    "doc-pages-rotate-r-tip",
                                    t_or("documentSettings.pageSelection.rotateRight", "Rotate Right"),
                                    Button::new("doc-pages-rotate-r")
                                        .size(ButtonSize::Xs)
                                        .variant(ButtonVariant::Flat)
                                        .icon_only()
                                        .icon(CompressoIconName::RotateRight, 14.0)
                                        .disabled(inputs_disabled || selected_count == 0)
                                        .on_click(move |_ev, _w, cx| {
                                            a_rot_r.update(cx, |this, cx| {
                                                let pages: Vec<u32> = this
                                                    .document_config
                                                    .selected_set(page_count)
                                                    .into_iter()
                                                    .collect();
                                                this.document_config.rotate_pages(&pages, 90);
                                                this.after_document_config_change(cx);
                                                cx.notify();
                                            });
                                        }),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(muted)
                            .child(format!("{selected_count} / {page_count}")),
                    ),
            );
            let range_hint = t_or(
                "documentSettings.pageSelection.rangeHint",
                "Enter page numbers or ranges separated by commas (e.g. 1-5, 8, 12-20). Press Enter to apply.",
            );
            card = card.child(
                TextInput::new("doc-page-range-ti", self.document_page_range_input.clone())
                    .end_content(
                        div().flex().items_center().justify_center().child(
                            Tooltip::new(
                                "doc-page-range-info-tip",
                                range_hint,
                                CompressoIcon::new(CompressoIconName::Info)
                                    .size(14.0)
                                    .color(muted),
                            ),
                        ),
                    ),
            );
            // Numbered tile grid (4 columns): click toggles, shift-click selects a
            // range, double-click jumps, hover rotates, drag reorders (Tauri parity).
            self.document_page_tile_bounds.borrow_mut().clear();
            let current_preview_page = self.current_original_preview_page(page_count);
            let dragged_page = self
                .document_page_drag
                .as_ref()
                .filter(|d| d.active)
                .map(|d| d.page);
            let drag_over = self
                .document_page_drag
                .as_ref()
                .filter(|d| d.active)
                .and_then(|d| d.over);
            let any_dragging = dragged_page.is_some();
            let cols = 4usize;
            let mut rows = div().w_full().flex().flex_col().gap(px(6.0));
            for chunk in display_order.chunks(cols) {
                let mut row = div().w_full().flex().flex_row().gap(px(6.0));
                for &page_num in chunk {
                    let is_selected = selected_set.contains(&page_num);
                    let is_current = page_num == current_preview_page;
                    let rotation = cfg.page_rotation(page_num);
                    let is_dragging = dragged_page == Some(page_num);
                    let drop_after = drag_over
                        .filter(|(target, _)| *target == page_num && dragged_page != Some(page_num))
                        .map(|(_, after)| after);
                    let group_name = SharedString::from(format!("doc-page-group-{page_num}"));
                    let a_click = app.clone();
                    let a_dbl = app.clone();
                    let a_down = app.clone();
                    let ordered_selected_for_jump = ordered_selected.clone();

                    let tile = div()
                        .id(SharedString::from(format!("doc-page-tile-{page_num}")))
                        .relative()
                        .size_full()
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(if is_selected {
                            tokens.primary()
                        } else {
                            tokens.border()
                        })
                        .bg(if is_selected {
                            tokens.primary_alpha(0.16)
                        } else {
                            rgba(0, 0, 0, 0.0)
                        })
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .when(!inputs_disabled, |d| {
                            if any_dragging {
                                d.cursor_grabbing()
                            } else {
                                d.cursor_grab()
                            }
                        })
                        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _w, cx| {
                            if inputs_disabled {
                                return;
                            }
                            let x = f32::from(ev.position.x);
                            let y = f32::from(ev.position.y);
                            a_down.update(cx, |this, cx| {
                                this.document_page_suppress_click = false;
                                this.document_page_drag = Some(DocumentPageDrag {
                                    page: page_num,
                                    start_x: x,
                                    start_y: y,
                                    active: false,
                                    over: None,
                                });
                                cx.notify();
                            });
                        })
                        .on_click(move |ev: &gpui_kit::ClickEvent, _w, cx| {
                            if ev.click_count() >= 2 {
                                a_dbl.update(cx, |this, cx| {
                                    if this.document_page_suppress_click {
                                        this.document_page_suppress_click = false;
                                        return;
                                    }
                                    let target = if this
                                        .compression_output
                                        .as_ref()
                                        .is_some_and(|o| o.page_outputs.is_empty())
                                        && this.document_config.should_select_pages
                                    {
                                        match ordered_selected_for_jump
                                            .iter()
                                            .position(|p| *p == page_num)
                                        {
                                            Some(idx) => idx as u32 + 1,
                                            None => return,
                                        }
                                    } else {
                                        page_num
                                    };
                                    this.document_jump_to_page(target, cx);
                                });
                                return;
                            }
                            if inputs_disabled {
                                return;
                            }
                            let shift = ev.modifiers().shift;
                            a_click.update(cx, |this, cx| {
                                let skip = this.document_page_suppress_click
                                    || this
                                        .document_page_drag
                                        .as_ref()
                                        .is_some_and(|d| d.active);
                                if skip {
                                    this.document_page_suppress_click = false;
                                    return;
                                }
                                if !this.document_config.should_select_pages {
                                    return;
                                }
                                let mut next: std::collections::HashSet<u32> = this
                                    .document_config
                                    .selected_set(page_count);
                                if shift {
                                    let anchor = this.document_page_anchor.unwrap_or(1);
                                    let start = anchor.min(page_num).max(1);
                                    let end = anchor.max(page_num).min(page_count);
                                    for p in start..=end {
                                        next.insert(p);
                                    }
                                } else if next.contains(&page_num) {
                                    next.remove(&page_num);
                                } else {
                                    next.insert(page_num);
                                }
                                this.document_page_anchor = Some(page_num);
                                let mut list: Vec<u32> = next.into_iter().collect();
                                list.sort_unstable();
                                this.document_config.selected_pages = Some(list);
                                this.after_document_config_change(cx);
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(if is_current {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_selected || is_current {
                                    tokens.primary()
                                } else {
                                    fg
                                })
                                .child(page_num.to_string()),
                        )
                        .when(rotation != 0, |d| {
                            d.child(
                                div()
                                    .text_size(px(9.0))
                                    .text_color(muted)
                                    .child(format!("{rotation}°")),
                            )
                        })
                        .when(is_current, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .bottom(px(4.0))
                                    .left(px(0.0))
                                    .right(px(0.0))
                                    .flex()
                                    .justify_center()
                                    .child(
                                        div()
                                            .size(px(4.0))
                                            .rounded_full()
                                            .bg(tokens.primary()),
                                    ),
                            )
                        });

                    let mut wrapper = div()
                        .id(SharedString::from(format!("doc-page-tile-wrap-{page_num}")))
                        .relative()
                        .flex_1()
                        .h(px(44.0))
                        .group(group_name.clone())
                        .when(is_dragging, |d| d.opacity(0.4));
                    let bounds_cell = self.document_page_tile_bounds.clone();
                    wrapper = wrapper.child(
                        canvas(
                            move |b, _w, _cx| {
                                bounds_cell.borrow_mut().insert(
                                    page_num,
                                    (
                                        f32::from(b.origin.x),
                                        f32::from(b.origin.y),
                                        f32::from(b.size.width),
                                        f32::from(b.size.height),
                                    ),
                                );
                            },
                            |_b, _state: (), _w, _cx| {},
                        )
                        .absolute()
                        .inset_0()
                        .w_full()
                        .h_full(),
                    );
                    wrapper = wrapper.child(tile);
                    if let Some(after) = drop_after {
                        let indicator = if after {
                            div().absolute().right(px(-4.0))
                        } else {
                            div().absolute().left(px(-4.0))
                        };
                        wrapper = wrapper.child(
                            indicator
                                .top(px(4.0))
                                .bottom(px(4.0))
                                .w(px(2.0))
                                .rounded_full()
                                .bg(tokens.primary()),
                        );
                    }
                    if !inputs_disabled {
                        let icon_color = if is_selected {
                            tokens.primary()
                        } else {
                            muted
                        };
                        let a_rot_l = app.clone();
                        let a_rot_r = app.clone();
                        let hover_bg = if tokens.dark {
                            rgba(255, 255, 255, 0.10)
                        } else {
                            rgba(0, 0, 0, 0.10)
                        };
                        wrapper = wrapper
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "doc-page-rot-l-{page_num}"
                                    )))
                                    .absolute()
                                    .left(px(2.0))
                                    .top(px(10.0))
                                    .w(px(16.0))
                                    .h(px(24.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover(group_name.clone(), |s| s.opacity(1.0))
                                    .hover(|s| s.bg(hover_bg))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(move |_ev, _w, cx| {
                                        cx.stop_propagation();
                                        a_rot_l.update(cx, |this, cx| {
                                            this.document_config.rotate_page(page_num, -90);
                                            this.after_document_config_change(cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(
                                        CompressoIcon::new(CompressoIconName::RotateLeft)
                                            .size(11.0)
                                            .color(icon_color),
                                    ),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "doc-page-rot-r-{page_num}"
                                    )))
                                    .absolute()
                                    .right(px(2.0))
                                    .top(px(10.0))
                                    .w(px(16.0))
                                    .h(px(24.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover(group_name.clone(), |s| s.opacity(1.0))
                                    .hover(|s| s.bg(hover_bg))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(move |_ev, _w, cx| {
                                        cx.stop_propagation();
                                        a_rot_r.update(cx, |this, cx| {
                                            this.document_config.rotate_page(page_num, 90);
                                            this.after_document_config_change(cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(
                                        CompressoIcon::new(CompressoIconName::RotateRight)
                                            .size(11.0)
                                            .color(icon_color),
                                    ),
                            );
                    }
                    row = row.child(wrapper);
                }
                for _ in chunk.len()..cols {
                    row = row.child(div().flex_1());
                }
                rows = rows.child(row);
            }
            card = card.child(
                div()
                    .id("doc-pages-tile-scroll")
                    .w_full()
                    .max_h(px(210.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.document_pages_scroll)
                    .child(rows),
            );
            if !is_image_out {
                let a_split = app.clone();
                card = card.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            Switch::new("doc-split-pages")
                                .size(crate::ui::SwitchSize::Xs)
                                .checked(cfg.split_pages)
                                .disabled(inputs_disabled || is_merge_batch)
                                .on_change(move |v, _w, cx| {
                                    a_split.update(cx, |this, cx| {
                                        this.document_config.split_pages = v;
                                        if v {
                                            this.document_config.mode =
                                                "quality".to_string();
                                        }
                                        this.after_document_config_change(cx);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(muted)
                                .child(t_or(
                                    "documentSettings.pageSelection.splitPages",
                                    "Split pages",
                                )),
                        )
                        .when(is_merge_batch, |d| {
                            d.child(InfoTooltip::new("doc-split-merge-info").content(
                                t_or(
                                    "documentSettings.pageSelection.splitDisabledByMerge",
                                    "Disabled because Merge PDFs is enabled.",
                                ),
                            ))
                        }),
                );
            }
            card = card.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(if selected_count == 0 {
                                tokens.danger_flat_text()
                            } else {
                                muted
                            })
                            .child(if selected_count == 0 {
                                t_or(
                                    "documentSettings.pageSelection.selectAtLeastOne",
                                    "Select at least one page.",
                                )
                                .to_string()
                            } else {
                                t_or(
                                    "documentSettings.pageSelection.shiftHint",
                                    "Shift + click to select a range.",
                                )
                                .to_string()
                            }),
                    )
                    .child(
                        Button::new("doc-pages-reset")
                            .size(ButtonSize::Xs)
                            .height_px(24.0)
                            .min_w(0.0)
                            .font_weight(FontWeight::NORMAL)
                            .variant(ButtonVariant::Flat)
                            .color(ButtonColor::Danger)
                            .label(t_or("documentSettings.pageSelection.resetAll", "Reset all"))
                            .disabled(inputs_disabled || !is_modified)
                            .on_click(move |_ev, _w, cx| {
                                a_reset.update(cx, |this, cx| {
                                    this.document_page_anchor = None;
                                    this.document_config.reset_page_edits(page_count);
                                    this.after_document_config_change(cx);
                                    cx.notify();
                                });
                            }),
                    ),
            );

            // Smooth slide-down expand/collapse (Tauri PageSelection AnimatePresence).
            let natural_cell = window.use_keyed_state(
                ElementId::Name("doc-page-selection-natural-h".into()),
                cx,
                |_w, _cx| Rc::new(Cell::new(0.0_f32)),
            );
            let h_cell = natural_cell.read(cx).clone();
            let h_write = h_cell.clone();
            let body_div = div()
                .relative()
                .w_full()
                .child(card)
                .child(
                    canvas(
                        move |b, _w, _cx| {
                            let h = f32::from(b.size.height);
                            if h > 1.0 {
                                h_write.set(h);
                            }
                        },
                        |_b, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                );
            let h_read = h_cell.clone();
            let enabled = cfg.should_select_pages;
            let target = if enabled { 1.0_f32 } else { 0.0_f32 };
            let animated = div()
                .relative()
                .w_full()
                .overflow_hidden()
                .child(body_div)
                .with_spring(
                    ElementId::Name("doc-page-selection-spring".into()),
                    spring_to(SPRING_GENTLE, target),
                    move |el, val| {
                        let natural = h_read.get();
                        let opacity = val.clamp(0.0, 1.0);
                        let gap = (10.0 * val).max(0.0);
                        if !enabled && val <= 0.002 {
                            el.h(px(0.0))
                                .mt(px(0.0))
                                .opacity(0.0)
                                .invisible()
                        } else if enabled && (val - 1.0).abs() < 0.002 {
                            el.mt(px(10.0)).opacity(1.0)
                        } else if natural > 1.0 {
                            el.mt(px(gap))
                                .h(px((natural * val).max(0.0)))
                                .opacity(opacity)
                        } else {
                            el.mt(px(gap)).opacity(opacity)
                        }
                    },
                );
            col = col.child(animated);
        col.into_any_element()
    }

    fn render_document_others_tab(
        &self,
        cfg: &DocumentUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || (is_batch_ctx && self.batch.is_process_completed)
            || self.is_loading_media;
        let image_out = cfg.is_image_output(media.extension.as_str());
        let strip_disabled = inputs_disabled || image_out;

        let a_thumb = app.clone();
        let a_anno = app.clone();
        let a_book = app.clone();
        let a_strip = app.clone();
        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("doc-strip-thumbnails")
                            .checked(cfg.strip_thumbnails)
                            .disabled(strip_disabled)
                            .on_change(move |v, _w, cx| {
                                a_thumb.update(cx, |this, cx| {
                                    this.document_config.strip_thumbnails = v;
                                    this.after_document_config_change(cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child(t_or(
                                "documentSettings.stripExtras.thumbnails",
                                "Strip Thumbnails",
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("doc-strip-annotations")
                            .checked(cfg.strip_annotations)
                            .disabled(strip_disabled)
                            .on_change(move |v, _w, cx| {
                                a_anno.update(cx, |this, cx| {
                                    this.document_config.strip_annotations = v;
                                    this.after_document_config_change(cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child(t_or(
                                "documentSettings.stripExtras.annotations",
                                "Strip Annotations",
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("doc-strip-bookmarks")
                            .checked(cfg.strip_bookmarks)
                            .disabled(strip_disabled)
                            .on_change(move |v, _w, cx| {
                                a_book.update(cx, |this, cx| {
                                    this.document_config.strip_bookmarks = v;
                                    this.after_document_config_change(cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child(t_or(
                                "documentSettings.stripExtras.bookmarks",
                                "Strip Bookmarks",
                            )),
                    ),
            )
            .child(Divider::horizontal())
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        Switch::new("doc-strip-metadata")
                            .checked(cfg.strip_metadata)
                            .disabled(strip_disabled)
                            .on_change(move |v, _w, cx| {
                                a_strip.update(cx, |this, cx| {
                                    this.document_config.strip_metadata = v;
                                    this.after_document_config_change(cx);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg)
                            .child(t_or("metadata.strip", "Strip Metadata")),
                    ),
            );

        if !cfg.strip_metadata && !image_out && !inputs_disabled {
            let fields: [(&str, &str, &str, &str, Option<String>); 4] = [
                (
                    "title",
                    "documentSettings.metadata.fields.title",
                    "Title",
                    "documentSettings.metadata.placeholders.title",
                    cfg.metadata.title.clone(),
                ),
                (
                    "author",
                    "documentSettings.metadata.fields.author",
                    "Author",
                    "documentSettings.metadata.placeholders.author",
                    cfg.metadata.author.clone(),
                ),
                (
                    "subject",
                    "documentSettings.metadata.fields.subject",
                    "Subject",
                    "documentSettings.metadata.placeholders.subject",
                    cfg.metadata.subject.clone(),
                ),
                (
                    "keywords",
                    "documentSettings.metadata.fields.keywords",
                    "Keywords",
                    "documentSettings.metadata.placeholders.keywords",
                    cfg.metadata.keywords.clone(),
                ),
            ];
            let mut pending: Vec<(&'static str, String)> = Vec::new();
            let mut meta_col = div().w_full().flex().flex_col().gap(px(8.0)).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .italic()
                            .text_color(muted)
                            .child(format!(
                                "- {}",
                                t_or(
                                    "metadata.keepHint",
                                    "Keep existing metadata when left empty."
                                )
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .italic()
                            .text_color(muted)
                            .child(format!(
                                "- {}",
                                t_or(
                                    "metadata.removeHint",
                                    "Enable Strip Metadata to remove all metadata."
                                )
                            )),
                    ),
            );
            for (key, label_key, label_fallback, placeholder_key, cur_val) in fields {
                let cur_str = cur_val.unwrap_or_default();
                let inp = window.use_keyed_state(
                    ElementId::Name(format!("doc-meta-{key}").into()),
                    cx,
                    |w, cx| {
                        InputState::new(w, cx)
                            .placeholder(t_or(placeholder_key, label_fallback))
                            .default_value(cur_str.clone())
                    },
                );
                let synced = window.use_keyed_state(
                    ElementId::Name(format!("doc-meta-sync-{key}").into()),
                    cx,
                    |_w, _cx| Rc::new(std::cell::RefCell::new(cur_str.clone())),
                );
                let synced_cell = synced.read(cx).clone();
                let typed = inp.read(cx).value().to_string();
                if typed != *synced_cell.borrow() {
                    *synced_cell.borrow_mut() = typed.clone();
                    pending.push((key, typed));
                } else if typed != cur_str {
                    *synced_cell.borrow_mut() = cur_str.clone();
                    inp.update(cx, |st, cx| st.set_value(cur_str.clone(), window, cx));
                }
                meta_col = meta_col.child(
                    TextInput::new(ElementId::Name(format!("doc-meta-ti-{key}").into()), inp)
                        .label(t_or(label_key, label_fallback))
                        .disabled(inputs_disabled),
                );
            }
            if !pending.is_empty() {
                cx.spawn(async move |this, cx| {
                    let _ = this.update(cx, |this, cx| {
                        for (k, v) in pending {
                            let val = if v.trim().is_empty() {
                                None
                            } else {
                                Some(v)
                            };
                            match k {
                                "title" => this.document_config.metadata.title = val,
                                "author" => this.document_config.metadata.author = val,
                                "subject" => this.document_config.metadata.subject = val,
                                "keywords" => this.document_config.metadata.keywords = val,
                                _ => {}
                            }
                        }
                        this.after_document_config_change(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            col = col.child(meta_col);
        }
        col.into_any_element()
    }

    fn render_document_preset_save_modal(
        &self,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let danger = tokens.danger();
        let name_input = window.use_keyed_state(
            ElementId::Name("doc-save-preset-name".into()),
            cx,
            |window, cx| {
                InputState::new(window, cx)
                    .placeholder(t_or(
                        "presets.save.placeholder_document",
                        "e.g. Ebook 150 DPI",
                    ))
                    .default_value("")
            },
        );
        let save_loc_state = window.use_keyed_state(
            ElementId::Name("doc-save-preset-loc".into()),
            cx,
            |_w, _cx| String::from("standard"),
        );
        let save_folder_state = window.use_keyed_state(
            ElementId::Name("doc-save-preset-folder".into()),
            cx,
            |_w, _cx| None::<String>,
        );
        let tpl_input = window.use_keyed_state(
            ElementId::Name("doc-save-preset-tpl".into()),
            cx,
            |window, cx| {
                InputState::new(window, cx)
                    .placeholder(t_or(
                        "presets.output.templatePlaceholder",
                        "Inherit global template",
                    ))
                    .default_value("")
            },
        );
        let cur_name = name_input.read(cx).value().trim().to_string();
        let is_duplicate = !cur_name.is_empty()
            && (cur_name.eq_ignore_ascii_case("standard")
                || self
                    .settings_state
                    .read(cx)
                    .presets_store
                    .presets
                    .iter()
                    .any(|p| p.media_type == "document" && p.name.eq_ignore_ascii_case(&cur_name)));
        let save_loc = save_loc_state.read(cx).clone();
        let save_folder = save_folder_state.read(cx).clone();
        let a_close = app.clone();
        let name_for_save = name_input.clone();
        let loc_for_save = save_loc_state.clone();
        let folder_for_save = save_folder_state.clone();
        let tpl_for_save = tpl_input.clone();
        let loc_sel = save_loc_state.clone();
        let folder_pick = save_folder_state.clone();

        let mut name_field = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(TextInput::new("doc-save-preset-input", name_input.clone())
                .label(t_or("presets.save.name", "Name")));
        if is_duplicate {
            name_field = name_field.child(
                div()
                    .text_size(px(11.5))
                    .text_color(danger)
                    .child(t_or(
                        "presets.save.nameTaken",
                        "A preset with this name already exists.",
                    )),
            );
        }
        let hint_text = t_or(
            "presets.save.hint",
            "Presets can be renamed, reordered and deleted in Settings, under <setting>Presets</setting>.",
        )
        .replace("<setting>", "")
        .replace("</setting>", "");
        let mut body = ModalBody::new()
            .child(name_field)
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(hint_text),
            );
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(fg)
                        .child(t_or("presets.output.location", "Save location")),
                )
                .child(
                    Select::new(
                        "doc-save-preset-loc-sel",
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
                    .selected_value(save_loc.clone())
                    .on_change(move |v, _w, cx| {
                        loc_sel.update(cx, |s, cx| {
                            *s = v.to_string();
                            cx.notify();
                        });
                    }),
                ),
        );
        if save_loc == "fixedFolder" {
            let folder_label = save_folder
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name().and_then(|n| n.to_str()))
                .unwrap_or("Choose folder…")
                .to_string();
            body = body.child(
                Button::new("doc-save-preset-folder-btn")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Flat)
                    .label(folder_label)
                    .start_content(
                        CompressoIcon::new(CompressoIconName::WatchedFolder)
                            .size(14.0)
                            .color(muted),
                    )
                    .on_click(move |_ev, _w, cx| {
                        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: false,
                            prompt: Some("Choose preset output folder".into()),
                        });
                        let fp = folder_pick.clone();
                        cx.spawn(async move |cx| {
                            if let Ok(Ok(Some(mut paths))) = rx.await {
                                if let Some(dir) = paths.pop() {
                                    let _ = cx.update(|cx| {
                                        fp.update(cx, |f, cx| {
                                            *f = Some(dir.to_string_lossy().to_string());
                                            cx.notify();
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
            body = body.child(
                TextInput::new("doc-save-preset-tpl-in", tpl_input.clone())
                    .label(t_or("presets.output.template", "File name")),
            );
        }

        Modal::new("doc-save-preset-modal", self.document_preset_save_open)
            .max_width(440.0)
            .motion(ModalMotion::ZoomIn)
            .on_close(move |_w, cx| {
                a_close.update(cx, |this, cx| {
                    this.document_preset_save_open = false;
                    cx.notify();
                });
            })
            .child(ModalHeader::new().child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child(t_or("presets.save.title_document", "Save Document Preset")),
            ))
            .child(body)
            .child(
                ModalFooter::new()
                    .child(
                        Button::new("doc-preset-save-cancel")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label(t_or("common.cancel", "Cancel"))
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.document_preset_save_open = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("doc-preset-save-confirm")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Solid)
                            .color(ButtonColor::Primary)
                            .disabled(cur_name.is_empty() || is_duplicate)
                            .label(t_or("common.save", "Save"))
                            .on_click(move |_ev, _w, cx| {
                                let name = name_for_save.read(cx).value().to_string();
                                let loc = loc_for_save.read(cx).clone();
                                let folder = folder_for_save.read(cx).clone();
                                let tpl = tpl_for_save.read(cx).value().trim().to_string();
                                app.update(cx, |this, cx| {
                                    this.save_document_as_preset(name, cx);
                                    let pid = this.document_preset_applied_id.clone();
                                    if pid != "standard" && loc != "standard" {
                                        this.settings_state.update(cx, |s, cx| {
                                            s.presets_store.set_save_location(&pid, &loc);
                                            if loc == "fixedFolder" {
                                                s.presets_store.set_save_folder(&pid, folder);
                                            }
                                            if !tpl.is_empty() {
                                                s.presets_store
                                                    .set_file_name_template(&pid, Some(tpl));
                                            }
                                            s.persist_presets();
                                            cx.notify();
                                        });
                                    }
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_document_info_modal(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let tab = self.document_info_tab.to_string();
        let info = media.document_info.as_ref();
        let info_row = |label: &str, value: String| {
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(muted)
                        .child(format!("{label}:")),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(fg)
                        .max_w(px(340.0))
                        .overflow_hidden()
                        .child(if value.is_empty() {
                            t_or("mediaInfo.notAvailable", "N/A").to_string()
                        } else {
                            value
                        }),
                )
        };
        let body: AnyElement = if tab == "metadata" {
            if self.document_metadata_loading {
                div()
                    .w_full()
                    .py(px(36.0))
                    .flex()
                    .justify_center()
                    .child(HeroSpinner::new("doc-info-spinner").size_px(20.0))
                    .into_any_element()
            } else {
                let entries: Vec<(String, String)> = self
                    .document_metadata
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .collect();
                if entries.is_empty() {
                    div()
                        .w_full()
                        .py(px(24.0))
                        .text_size(px(13.0))
                        .text_color(muted)
                        .child(t_or("mediaInfo.notAvailable", "N/A"))
                        .into_any_element()
                } else {
                    let mut col = div().w_full().flex().flex_col().gap(px(12.0));
                    for (key, value) in entries {
                        let label = key
                            .split(|c| c == '_' || c == '-')
                            .filter(|w| !w.is_empty())
                            .map(|w| {
                                let mut cs = w.chars();
                                match cs.next() {
                                    Some(first) => {
                                        first.to_uppercase().collect::<String>() + cs.as_str()
                                    }
                                    None => String::new(),
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        col = col.child(info_row(&label, value));
                    }
                    col.into_any_element()
                }
            }
        } else {
            let mut rows: Vec<AnyElement> = Vec::new();
            let push = |rows: &mut Vec<AnyElement>, label: &str, value: String| {
                if !value.is_empty() {
                    rows.push(info_row(label, value).into_any_element());
                    rows.push(Divider::horizontal().into_any_element());
                }
            };
            push(
                &mut rows,
                t_or("mediaInfo.fullPath", "Full Path"),
                media.path.to_string_lossy().to_string(),
            );
            push(
                &mut rows,
                t_or("mediaInfo.fileName", "File Name"),
                media.file_name.clone(),
            );
            push(
                &mut rows,
                t_or("mediaInfo.format", "Format"),
                media.extension.to_ascii_uppercase(),
            );
            if !media.mime_type.is_empty() {
                push(
                    &mut rows,
                    t_or("mediaInfo.mimeType", "MIME Type"),
                    media.mime_type.clone(),
                );
            }
            push(
                &mut rows,
                t_or("mediaInfo.size", "Size"),
                format_bytes(media.size_bytes),
            );
            if let Some(info) = info {
                let page_size = if info.width_pt > 0.0 && info.height_pt > 0.0 {
                    format!(
                        "{} × {} pt",
                        info.width_pt.round() as i64,
                        info.height_pt.round() as i64
                    )
                } else {
                    String::new()
                };
                let mut stats = div()
                    .w_full()
                    .grid()
                    .grid_cols(2)
                    .gap(px(12.0));
                stats = stats
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child(t_or("documentInfo.pages", "Pages")),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(info.page_count.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child(t_or("documentInfo.pageSize", "Page Size")),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(page_size),
                            ),
                    );
                if info.image_count > 0 {
                    stats = stats.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child(t_or(
                                        "documentInfo.embeddedImages",
                                        "Embedded Images",
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(info.image_count.to_string()),
                            ),
                    );
                }
                if media.extension.eq_ignore_ascii_case("pdf") {
                    stats = stats.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child(t_or("documentInfo.pdfVersion", "PDF Version")),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(if info.pdf_version.is_empty() {
                                        t_or("mediaInfo.notAvailable", "N/A").to_string()
                                    } else {
                                        format!("PDF {}", info.pdf_version)
                                    }),
                            ),
                    );
                }
                rows.push(stats.into_any_element());
            }
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(rows)
                .into_any_element()
        };
        let app_tabs = app.clone();
        let tabs = Tabs::new(
            "doc-info-tabs",
            vec![
                TabItem::new("container", t_or("mediaInfo.tabs.container", "Container")),
                TabItem::new("metadata", t_or("mediaInfo.tabs.metadata", "Metadata")),
            ],
        )
        .selected_key(self.document_info_tab.clone())
        .on_change(move |key: SharedString, _w, cx| {
            app_tabs.update(cx, |this, cx| {
                this.document_info_tab = key.clone();
                if key.as_ref() == "metadata" {
                    this.fetch_document_metadata(cx);
                }
                cx.notify();
            });
        });
        let a_close = app;
        Modal::new("doc-full-info-modal", self.show_full_info)
            .max_width(560.0)
            .motion(ModalMotion::ZoomIn)
            .on_close(move |_w, cx| {
                a_close.update(cx, |this, cx| {
                    this.show_full_info = false;
                    cx.notify();
                });
            })
            .child(
                div()
                    .w_full()
                    .px(px(6.0))
                    .py(px(4.0))
                    .flex()
                    .flex_col()
                    .child(div().w_full().flex().justify_center().child(tabs))
                    .child(
                        ModalBody::new().child(
                            div()
                                .id("doc-info-scroll")
                                .w_full()
                                .max_h(px(420.0))
                                .overflow_y_scroll()
                                .child(body),
                        ),
                    ),
            )
            .into_any_element()
    }
}
