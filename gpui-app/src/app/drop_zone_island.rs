//! Main-window Drop Zone Dynamic Island (`src/ui/DropZoneIsland/index.tsx`).
//!
//! Renders a floating pill centered at the top of the main window whenever the
//! background `core::drop_queue` has items (from Drop Zone, Watched Folders,
//! Clipboard Watch, or the `compresso` CLI). Clicking the pill expands into the
//! 3-column `112×112` thumbnail grid with live circular progress rings, status
//! badges, hover actions (Show in Finder, Settings, Retry/Compress again, Remove),
//! and Pause/Resume + Stop/Clear controls.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    div, img, point, px, AnimationExt, AnyElement, BoxShadow, Context, Entity, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Render,
    StatefulInteractiveElement, Styled, StyledImage, Task, Window,
};

use crate::app::tray_window::{
    file_name_of, has_replaced_original, is_progress_unknown, queue_item_message, queue_summary,
    retry_unprocessed_items,
};
use crate::core::drop_queue::{self, DropQueueItem, DropQueueItemStatus};
use crate::core::host::AppHandle;
use crate::core::paths::reveal_in_file_manager;
use crate::core::probe::probe_media;
use crate::i18n::{t_fmt, t_or};
use crate::ui::motion::{anim, FAST_MS, NORMAL_MS};
use crate::ui::settings_dialog::{SettingsPageId, SettingsState};
use crate::ui::tokens::{rgba, ThemeTokens, WHITE1, ZINC_100, ZINC_200, ZINC_800, ZINC_900};
use crate::ui::{
    CircularProgress, CircularProgressSize, CompressoIcon, CompressoIconName, ProgressColor,
    Tooltip, TooltipPlacement,
};

const TILE_SIZE: f32 = 112.0;
const TILE_GAP: f32 = 8.0;
const COLUMNS: usize = 3;
const MAX_VISIBLE_ROWS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum IslandMediaKind {
    Video,
    Audio,
    Document,
    Image,
}

fn media_kind_of(path: &str) -> IslandMediaKind {
    let ext = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "aiff" | "aif" => {
            IslandMediaKind::Audio
        }
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "mts" | "m2ts" | "ts" | "flv"
        | "wmv" | "ogv" | "3gp" => IslandMediaKind::Video,
        ext if crate::core::document::EXTENSIONS.contains(&ext) => IslandMediaKind::Document,
        _ => IslandMediaKind::Image,
    }
}

#[derive(PartialEq)]
struct IslandSnapshot {
    sig: Vec<(String, u8, i32, Option<u64>, Option<u64>, Option<String>)>,
    is_paused: bool,
}

fn capture_island_snapshot() -> (IslandSnapshot, Vec<DropQueueItem>) {
    let items = drop_queue::get_drop_queue(AppHandle::default());
    let is_paused = drop_queue::is_drop_queue_paused();
    let sig = items
        .iter()
        .map(|i| {
            let st = match i.status {
                DropQueueItemStatus::Waiting => 0,
                DropQueueItemStatus::Compressing => 1,
                DropQueueItemStatus::Done => 2,
                DropQueueItemStatus::Failed => 3,
                DropQueueItemStatus::Cancelled => 4,
            };
            (
                i.id.clone(),
                st,
                (i.progress * 10.0) as i32,
                i.original_size,
                i.output_size,
                i.saved_path.clone(),
            )
        })
        .collect();
    (IslandSnapshot { sig, is_paused }, items)
}

pub struct DropZoneIslandView {
    settings_state: Entity<SettingsState>,
    items: Vec<DropQueueItem>,
    is_paused: bool,
    is_expanded: bool,
    /// Incremented on every expand/collapse toggle to drive the smooth morph animation.
    morph_gen: u64,
    pill_hovered: bool,
    hovered_tile: Option<usize>,
    /// Cached generated thumbnails keyed by source path (`None` = probed, no thumb).
    thumbnails: HashMap<String, Option<PathBuf>>,
    /// Paths currently being probed on a background thread.
    probing: HashSet<String>,
    _poll_task: Task<()>,
}

impl DropZoneIslandView {
    pub fn new(settings_state: Entity<SettingsState>, cx: &mut Context<Self>) -> Self {
        let (initial_snap, initial_items) = capture_island_snapshot();

        let poll_task = cx.spawn(async move |this, cx| {
            let mut prev = initial_snap;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(160))
                    .await;
                let keep_going = cx.update(|cx| {
                    let (next_snap, next_items) = capture_island_snapshot();
                    if next_snap == prev {
                        return this.upgrade().is_some();
                    }
                    prev = next_snap;
                    this.update(cx, |view, cx| {
                        view.sync_items(next_items, prev.is_paused, cx);
                    })
                    .is_ok()
                });
                if !keep_going {
                    break;
                }
            }
        });

        let mut view = Self {
            settings_state,
            items: Vec::new(),
            is_paused: false,
            is_expanded: false,
            morph_gen: 0,
            pill_hovered: false,
            hovered_tile: None,
            thumbnails: HashMap::new(),
            probing: HashSet::new(),
            _poll_task: poll_task,
        };
        view.sync_items(initial_items, drop_queue::is_drop_queue_paused(), cx);
        view
    }

    pub fn is_expanded(&self) -> bool {
        self.is_expanded
    }

    pub fn collapse(&mut self, cx: &mut Context<Self>) {
        if self.is_expanded {
            self.is_expanded = false;
            self.morph_gen = self.morph_gen.wrapping_add(1);
            self.hovered_tile = None;
            cx.notify();
        }
    }

    fn expand(&mut self, cx: &mut Context<Self>) {
        if !self.is_expanded {
            self.is_expanded = true;
            self.morph_gen = self.morph_gen.wrapping_add(1);
            self.ensure_thumbnails(cx);
            cx.notify();
        }
    }

    fn sync_items(
        &mut self,
        next_items: Vec<DropQueueItem>,
        is_paused: bool,
        cx: &mut Context<Self>,
    ) {
        self.items = next_items;
        self.is_paused = is_paused;
        if self.items.is_empty() {
            self.is_expanded = false;
            self.morph_gen = 0;
            self.hovered_tile = None;
        }

        // Prune thumbnails for items no longer in the queue.
        let active_paths: HashSet<&str> = self.items.iter().map(|i| i.path.as_str()).collect();
        self.thumbnails.retain(|k, _| active_paths.contains(k.as_str()));
        self.probing.retain(|k| active_paths.contains(k.as_str()));

        // Kick off background thumbnail generation only when expanded.
        if self.is_expanded {
            self.ensure_thumbnails(cx);
        }
        cx.notify();
    }

    fn ensure_thumbnails(&mut self, cx: &mut Context<Self>) {
        let to_probe: Vec<String> = self
            .items
            .iter()
            .map(|i| i.path.clone())
            .filter(|p| !self.thumbnails.contains_key(p) && !self.probing.contains(p))
            .collect();
        if to_probe.is_empty() {
            return;
        }
        for p in &to_probe {
            self.probing.insert(p.clone());
        }
        cx.spawn(async move |this, cx| {
            let results: Vec<(String, Option<PathBuf>)> = cx
                .background_executor()
                .spawn(async move {
                    to_probe
                        .into_iter()
                        .map(|p| {
                            let thumb = probe_media(PathBuf::from(&p), None)
                                .ok()
                                .and_then(|m| m.thumbnail_path);
                            (p, thumb)
                        })
                        .collect()
                })
                .await;
            let _ = cx.update(|cx| {
                let _ = this.update(cx, |view, cx| {
                    for (p, thumb) in results {
                        view.probing.remove(&p);
                        view.thumbnails.insert(p, thumb);
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn refresh_now(&mut self, cx: &mut Context<Self>) {
        let (snap, items) = capture_island_snapshot();
        self.sync_items(items, snap.is_paused, cx);
    }

    fn render_tile(
        &self,
        idx: usize,
        item: &DropQueueItem,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let kind = media_kind_of(&item.path);
        let thumb = self.thumbnails.get(&item.path).and_then(|t| t.clone());
        let is_hovered = self.hovered_tile == Some(idx);
        let tile_bg = if tokens.dark {
            rgba(255, 255, 255, 0.10)
        } else {
            rgba(ZINC_100.0, ZINC_100.1, ZINC_100.2, 1.0)
        };
        let placeholder_fg = if tokens.dark {
            rgba(255, 255, 255, 0.50)
        } else {
            rgba(161, 161, 170, 1.0)
        };
        let white = rgba(WHITE1.0, WHITE1.1, WHITE1.2, 1.0);
        let dark_pill = rgba(0, 0, 0, 0.65);
        let primary = tokens.primary();
        let success = tokens.success();
        let danger = tokens.danger();
        let unknown_prog = is_progress_unknown(item);
        let display_msg = queue_item_message(item);
        let reduction = match (item.original_size, item.output_size) {
            (Some(orig), Some(out)) if orig > 0 => {
                Some((((orig as i64 - out as i64) * 100) as f64 / orig as f64).round() as i64)
            }
            _ => None,
        };

        let mut tile = div()
            .id(("island-tile", idx))
            .relative()
            .w(px(TILE_SIZE))
            .h(px(TILE_SIZE))
            .rounded(px(12.0))
            .overflow_hidden()
            .bg(tile_bg)
            .on_hover(cx.listener(move |this, hovered: &bool, _w, cx| {
                let next = if *hovered { Some(idx) } else if this.hovered_tile == Some(idx) { None } else { this.hovered_tile };
                if this.hovered_tile != next {
                    this.hovered_tile = next;
                    cx.notify();
                }
            }));

        // Thumbnail or media-kind placeholder
        if let Some(thumb_path) = thumb {
            let dimmed = matches!(
                item.status,
                DropQueueItemStatus::Waiting | DropQueueItemStatus::Cancelled
            );
            tile = tile.child(
                img(thumb_path)
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Cover)
                    .when(dimmed, |el| el.opacity(0.40)),
            );
        } else if item.status != DropQueueItemStatus::Failed {
            let icon_name = match kind {
                IslandMediaKind::Video => CompressoIconName::Video,
                IslandMediaKind::Audio => CompressoIconName::Music,
                IslandMediaKind::Document => CompressoIconName::Document,
                IslandMediaKind::Image => CompressoIconName::Image,
            };
            tile = tile.child(
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(CompressoIcon::new(icon_name).size(22.0).color(placeholder_fg)),
            );
        }

        // Status overlay
        match item.status {
            DropQueueItemStatus::Compressing => {
                tile = tile.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0, 0, 0, 0.50))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            CircularProgress::new(("island-tile-cprog", idx))
                                .size(CircularProgressSize::Lg)
                                .color(ProgressColor::Primary)
                                .stroke_width(5.0)
                                .value(item.progress as f32)
                                .indeterminate(unknown_prog)
                                .show_value_label(!unknown_prog)
                                .on_dark(true),
                        ),
                );
            }
            DropQueueItemStatus::Waiting | DropQueueItemStatus::Cancelled => {
                let label = if item.status == DropQueueItemStatus::Waiting {
                    t_or("queue.status.waiting", "Waiting...")
                } else {
                    t_or("queue.status.cancelled", "Cancelled")
                };
                tile = tile.child(
                    div()
                        .absolute()
                        .bottom(px(4.0))
                        .left(px(5.0))
                        .right(px(5.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(10.0))
                        .text_color(if tokens.dark {
                            rgba(255, 255, 255, 0.75)
                        } else {
                            rgba(39, 39, 42, 0.90)
                        })
                        .child(label),
                );
            }
            DropQueueItemStatus::Done => {
                let mut badge = div()
                    .absolute()
                    .bottom(px(4.0))
                    .left(px(4.0))
                    .max_w(px(TILE_SIZE - 8.0))
                    .rounded_full()
                    .bg(dark_pill)
                    .px(px(6.0))
                    .py(px(2.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(3.0))
                    .text_size(px(10.0))
                    .text_color(white)
                    .child(CompressoIcon::new(CompressoIconName::Tick).size(10.0).color(success))
                    .child(if let Some(red) = reduction.filter(|&r| r > 0) {
                        t_fmt("queue.status.smaller", "{{value}}% smaller", &[("value", &red.to_string())])
                    } else {
                        t_or("queue.status.done", "Done").to_string()
                    });
                if item.clip_count > 1 {
                    badge = badge.child(
                        div()
                            .text_color(rgba(255, 255, 255, 0.80))
                            .child(format!(
                                "· {}",
                                t_fmt("clips.count", "{{count}} clips", &[("count", &item.clip_count.to_string())])
                            )),
                    );
                }
                tile = tile.child(badge);
            }
            DropQueueItemStatus::Failed => {
                let scrim = if tokens.dark {
                    danger.opacity(0.45)
                } else {
                    danger.opacity(0.82)
                };
                tile = tile.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(scrim)
                        .px(px(6.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(3.0))
                        .text_color(white)
                        .child(CompressoIcon::new(CompressoIconName::Warning).size(18.0).color(white))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_center()
                                .child(
                                    display_msg
                                        .clone()
                                        .unwrap_or_else(|| t_or("queue.status.failed", "Failed").to_string()),
                                ),
                        ),
                );
            }
        }

        // Source tag (CLI or Watched Folder) — hidden while hovered so actions take the top edge
        if !is_hovered && (item.cli_job.is_some() || item.watch_folder_name.is_some()) {
            let is_cli = item.cli_job.is_some();
            let tag_label = if is_cli {
                t_or("queue.commandLine", "CLI").to_string()
            } else {
                item.watch_folder_name.clone().unwrap_or_default()
            };
            tile = tile.child(
                div()
                    .absolute()
                    .top(px(4.0))
                    .left(px(4.0))
                    .max_w(px(TILE_SIZE - 12.0))
                    .rounded_full()
                    .bg(dark_pill)
                    .px(px(6.0))
                    .py(px(2.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(3.0))
                    .text_size(px(9.5))
                    .text_color(white)
                    .child(
                        CompressoIcon::new(if is_cli {
                            CompressoIconName::Terminal
                        } else {
                            CompressoIconName::FileExplorer
                        })
                        .size(10.0)
                        .color(rgba(255, 255, 255, 0.85)),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(tag_label),
                    ),
            );
        }

        // Hover actions at top-right
        if is_hovered {
            let mut actions = div()
                .absolute()
                .top(px(4.0))
                .right(px(4.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(3.0));

            if item.status == DropQueueItemStatus::Done {
                if let Some(saved_path) = item.saved_path.clone() {
                    actions = actions.child(
                        Tooltip::new(
                            ("island-reveal-tip", idx),
                            t_or("common.showInFileManager", "Show in Finder"),
                            div()
                                .id(("island-reveal", idx))
                                .w(px(22.0))
                                .h(px(22.0))
                                .rounded_full()
                                .bg(dark_pill)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(0, 0, 0, 0.85)))
                                .on_mouse_down(MouseButton::Left, move |_, _, _| {
                                    let _ = reveal_in_file_manager(Path::new(&saved_path));
                                })
                                .child(
                                    CompressoIcon::new(CompressoIconName::FileExplorer)
                                        .size(11.0)
                                        .color(white),
                                ),
                        )
                        .placement(TooltipPlacement::Top),
                    );
                }
            }

            if item.status == DropQueueItemStatus::Failed && item.is_access_denied {
                actions = actions.child(
                    Tooltip::new(
                        ("island-access-tip", idx),
                        t_or("media.openSettings", "Open Files & Folders settings"),
                        div()
                            .id(("island-access-btn", idx))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .bg(dark_pill)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0, 0, 0, 0.85)))
                            .on_mouse_down(MouseButton::Left, |_ev, _w, _cx| {
                                let _ = crate::core::paths::open_files_access_settings();
                            })
                            .child(
                                CompressoIcon::new(CompressoIconName::Setting)
                                    .size(12.0)
                                    .color(white),
                            ),
                    )
                    .placement(TooltipPlacement::Top),
                );
            }

            if item.status == DropQueueItemStatus::Failed && item.needs_save_location {
                let settings_ent = self.settings_state.clone();
                actions = actions.child(
                    Tooltip::new(
                        ("island-save-loc-tip", idx),
                        t_or("queue.chooseSaveLocation", "Choose save location"),
                        div()
                            .id(("island-save-loc", idx))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .bg(dark_pill)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0, 0, 0, 0.85)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    this.is_expanded = false;
                                    settings_ent.update(cx, |s, cx| {
                                        s.is_open = true;
                                        s.page = SettingsPageId::Output;
                                        cx.notify();
                                    });
                                    cx.notify();
                                }),
                            )
                            .child(
                                CompressoIcon::new(CompressoIconName::Setting)
                                    .size(12.0)
                                    .color(white),
                            ),
                    )
                    .placement(TooltipPlacement::Top),
                );
            }

            let can_retry = matches!(
                item.status,
                DropQueueItemStatus::Failed | DropQueueItemStatus::Cancelled
            ) || (item.status == DropQueueItemStatus::Done && !has_replaced_original(item));
            if can_retry {
                let id_retry = item.id.clone();
                let tip = if item.status == DropQueueItemStatus::Done {
                    t_or("queue.compressAgain", "Compress again")
                } else {
                    t_or("queue.tryAgain", "Try again")
                };
                actions = actions.child(
                    Tooltip::new(
                        ("island-retry-tip", idx),
                        tip,
                        div()
                            .id(("island-retry", idx))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .bg(dark_pill)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0, 0, 0, 0.85)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    drop_queue::retry_drop_queue_item(
                                        AppHandle::default(),
                                        id_retry.clone(),
                                    );
                                    this.refresh_now(cx);
                                }),
                            )
                            .child(
                                CompressoIcon::new(CompressoIconName::Redo)
                                    .size(12.0)
                                    .color(white),
                            ),
                    )
                    .placement(TooltipPlacement::Top),
                );
            }

            if item.status != DropQueueItemStatus::Compressing {
                let id_rm = item.id.clone();
                actions = actions.child(
                    Tooltip::new(
                        ("island-rm-tip", idx),
                        file_name_of(&item.path),
                        div()
                            .id(("island-rm", idx))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .bg(dark_pill)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0, 0, 0, 0.85)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    drop_queue::remove_drop_queue_item(
                                        AppHandle::default(),
                                        id_rm.clone(),
                                    );
                                    this.refresh_now(cx);
                                }),
                            )
                            .child(
                                CompressoIcon::new(CompressoIconName::Cross)
                                    .size(11.0)
                                    .color(white),
                            ),
                    )
                    .placement(TooltipPlacement::Top),
                );
            }

            tile = tile.child(actions);
        }

        let _ = primary;
        tile.into_any_element()
    }
}

impl Render for DropZoneIslandView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.items.is_empty() {
            return div().into_any_element();
        }

        let tokens = ThemeTokens::from_cx(cx);
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let danger = tokens.danger();
        let success = tokens.success();
        let surface_bg = if tokens.dark {
            rgba(ZINC_900.0, ZINC_900.1, ZINC_900.2, 0.96)
        } else {
            rgba(WHITE1.0, WHITE1.1, WHITE1.2, 0.98)
        };
        let border_col = if tokens.dark {
            rgba(255, 255, 255, 0.12)
        } else {
            rgba(ZINC_200.0, ZINC_200.1, ZINC_200.2, 1.0)
        };
        let hover_bg = if tokens.dark {
            rgba(255, 255, 255, 0.10)
        } else {
            rgba(0, 0, 0, 0.06)
        };

        let pending_count = self
            .items
            .iter()
            .filter(|i| {
                matches!(
                    i.status,
                    DropQueueItemStatus::Waiting | DropQueueItemStatus::Compressing
                )
            })
            .count();
        let finished_count = self.items.len().saturating_sub(pending_count);
        let compressing_progress: f64 = self
            .items
            .iter()
            .filter(|i| i.status == DropQueueItemStatus::Compressing)
            .map(|i| i.progress.clamp(0.0, 100.0))
            .sum();
        let total_progress = if self.items.is_empty() {
            0.0
        } else {
            ((finished_count as f64 * 100.0) + compressing_progress) / self.items.len() as f64
        };

        let summary = queue_summary(&self.items, self.is_paused);
        let paused_now = self.is_paused;

        let shadow = vec![BoxShadow {
            color: rgba(0, 0, 0, if tokens.dark { 0.45 } else { 0.14 }),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(24.0),
            spread_radius: px(-4.0),
            inset: false,
        }];

        // Compute exact pill & panel dimensions so the island shell morphs smoothly
        // between them (width, height, border-radius) on every expand/collapse.
        let pill_label = if pending_count > 0 {
            summary.clone()
        } else {
            t_fmt(
                "queue.filesCompressed",
                "{{count}} compressed",
                &[("count", &finished_count.to_string())],
            )
        };
        let pill_w: f32 = if pending_count > 0 {
            (96.0 + pill_label.len() as f32 * 6.4).clamp(176.0, 260.0)
        } else {
            (74.0 + pill_label.len() as f32 * 6.4).clamp(150.0, 236.0)
        };
        let pill_h: f32 = 32.0;
        let pill_r: f32 = 16.0;

        let row_count = (self.items.len() + COLUMNS - 1) / COLUMNS;
        let visible_rows = row_count.min(MAX_VISIBLE_ROWS).max(1);
        let grid_h = visible_rows as f32 * TILE_SIZE
            + (visible_rows.saturating_sub(1)) as f32 * TILE_GAP;
        let panel_w: f32 = 376.0;
        let panel_h: f32 = 56.0 + grid_h;
        let panel_r: f32 = 24.0;
        let morph_gen = self.morph_gen;

        let has_unprocessed = pending_count == 0
            && self.items.iter().any(|i| {
                matches!(
                    i.status,
                    DropQueueItemStatus::Cancelled | DropQueueItemStatus::Failed
                )
            });

        if self.is_expanded {
            let mut grid = div()
                .id("island-grid-scroll")
                .w_full()
                .h(px(grid_h))
                .overflow_y_scroll()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(TILE_GAP));

            for (idx, item) in self.items.iter().enumerate() {
                grid = grid.child(self.render_tile(idx, item, &tokens, cx));
            }

            let panel_inner = div()
                .w(px(panel_w))
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                // Panel header
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            CompressoIcon::new(CompressoIconName::AddMedia)
                                .size(18.0)
                                .color(primary),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(11.5))
                                .text_color(muted)
                                .child(summary),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                                .when(pending_count > 0, |d| {
                                    d.child(
                                        Tooltip::new(
                                            "island-pause-tip",
                                            if paused_now {
                                                t_or("queue.resume", "Resume")
                                            } else {
                                                t_or("queue.pauseAfterCurrent", "Pause after current")
                                            },
                                            div()
                                                .id("island-pause-btn")
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded_full()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(hover_bg))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _ev, _w, cx| {
                                                        drop_queue::set_drop_queue_paused(
                                                            AppHandle::default(),
                                                            !paused_now,
                                                        );
                                                        this.refresh_now(cx);
                                                    }),
                                                )
                                                .child(
                                                    CompressoIcon::new(if paused_now {
                                                        CompressoIconName::Play
                                                    } else {
                                                        CompressoIconName::Pause
                                                    })
                                                    .size(13.0)
                                                    .color(fg),
                                                ),
                                        )
                                        .placement(TooltipPlacement::Bottom),
                                    )
                                })
                                .when(has_unprocessed, |d| {
                                    d.child(
                                        Tooltip::new(
                                            "island-retry-all-tip",
                                            t_or("queue.retryUnprocessed", "Retry unprocessed"),
                                            div()
                                                .id("island-retry-all-btn")
                                                .w(px(24.0))
                                                .h(px(24.0))
                                                .rounded_full()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(hover_bg))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _ev, _w, cx| {
                                                        retry_unprocessed_items(&this.items);
                                                        this.refresh_now(cx);
                                                    }),
                                                )
                                                .child(
                                                    CompressoIcon::new(CompressoIconName::Redo)
                                                        .size(13.0)
                                                        .color(primary),
                                                ),
                                        )
                                        .placement(TooltipPlacement::Bottom),
                                    )
                                })
                                .child(
                                    Tooltip::new(
                                        "island-stop-clear-tip",
                                        if pending_count > 0 {
                                            t_or("queue.stopCompression", "Stop compression")
                                        } else {
                                            t_or("queue.clearAll", "Clear all")
                                        },
                                        div()
                                            .id("island-stop-clear-btn")
                                            .w(px(24.0))
                                            .h(px(24.0))
                                            .rounded_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(hover_bg))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _ev, _w, cx| {
                                                    let host = AppHandle::default();
                                                    if pending_count > 0 {
                                                        drop_queue::cancel_drop_queue(host);
                                                    } else {
                                                        drop_queue::clear_finished_drop_queue(host);
                                                    }
                                                    this.refresh_now(cx);
                                                }),
                                            )
                                            .child(
                                                CompressoIcon::new(if pending_count > 0 {
                                                    CompressoIconName::Stop
                                                } else {
                                                    CompressoIconName::Cross
                                                })
                                                .size(if pending_count > 0 { 15.0 } else { 13.0 })
                                                .color(if pending_count > 0 { danger } else { muted }),
                                            ),
                                    )
                                    .placement(TooltipPlacement::Bottom),
                                )
                                .child(
                                    Tooltip::new(
                                        "island-collapse-tip",
                                        t_or("queue.collapse", "Collapse"),
                                        div()
                                            .id("island-collapse-btn")
                                            .w(px(24.0))
                                            .h(px(24.0))
                                            .rounded_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(hover_bg))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _ev, _w, cx| {
                                                    this.collapse(cx);
                                                }),
                                            )
                                            .child(
                                                CompressoIcon::new(CompressoIconName::Chevron)
                                                    .size(13.0)
                                                    .color(muted),
                                            ),
                                    )
                                    .placement(TooltipPlacement::Bottom),
                                ),
                        ),
                )
                .child(grid)
                .with_animation(("island-panel-fade", morph_gen), anim(NORMAL_MS), |el, d| {
                    let op = ((d - 0.18) / 0.82).clamp(0.0, 1.0);
                    el.opacity(op)
                });

            let panel = div()
                .id("drop-zone-island-panel")
                .overflow_hidden()
                .bg(surface_bg)
                .border_1()
                .border_color(border_col)
                .shadow(shadow)
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(panel_inner)
                .with_animation(("island-morph", morph_gen), anim(NORMAL_MS), move |el, d| {
                    let w = pill_w + (panel_w - pill_w) * d;
                    let h = pill_h + (panel_h - pill_h) * d;
                    let r = pill_r + (panel_r - pill_r) * d;
                    el.w(px(w)).h(px(h)).rounded(px(r))
                });

            // Click-outside overlay behind the expanded island so clicking anywhere collapses it.
            return div()
                .id("island-backdrop")
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _w, cx| {
                        this.collapse(cx);
                    }),
                )
                .child(
                    div()
                        .w_full()
                        .pt(px(7.0))
                        .flex()
                        .justify_center()
                        .child(panel),
                )
                .into_any_element();
        }

        // Collapsed Pill
        let track_bg = if tokens.dark {
            rgba(255, 255, 255, 0.20)
        } else {
            rgba(ZINC_200.0, ZINC_200.1, ZINC_200.2, 1.0)
        };
        let fill_w = (40.0 * (total_progress.max(4.0) / 100.0) as f32).clamp(2.0, 40.0);
        let pill_hovered = self.pill_hovered;

        let pill_inner = div()
            .w_full()
            .h(px(pill_h))
            .px(px(12.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(
                CompressoIcon::new(CompressoIconName::AddMedia)
                    .size(16.0)
                    .color(primary),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .whitespace_nowrap()
                    .child(pill_label),
            )
            .child(if pending_count > 0 {
                div()
                    .w(px(40.0))
                    .h(px(4.0))
                    .rounded_full()
                    .bg(track_bg)
                    .overflow_hidden()
                    .child(div().h_full().w(px(fill_w)).rounded_full().bg(primary))
                    .into_any_element()
            } else if pill_hovered {
                div()
                    .id("island-pill-clear")
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _w, cx| {
                            cx.stop_propagation();
                            drop_queue::clear_finished_drop_queue(AppHandle::default());
                            this.refresh_now(cx);
                        }),
                    )
                    .child(CompressoIcon::new(CompressoIconName::Cross).size(11.0).color(muted))
                    .into_any_element()
            } else {
                div()
                    .w(px(20.0))
                    .h(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(CompressoIcon::new(CompressoIconName::Tick).size(14.0).color(success))
                    .into_any_element()
            })
            .with_animation(("island-pill-fade", morph_gen), anim(NORMAL_MS), move |el, d| {
                let op = if morph_gen == 0 {
                    d
                } else {
                    ((d - 0.25) / 0.75).clamp(0.0, 1.0)
                };
                el.opacity(op)
            });

        let pill = div()
            .id("drop-zone-island-pill")
            .overflow_hidden()
            .bg(surface_bg)
            .border_1()
            .border_color(border_col)
            .shadow(shadow)
            .cursor_pointer()
            .on_hover(cx.listener(|this, hovered: &bool, _w, cx| {
                if this.pill_hovered != *hovered {
                    this.pill_hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    this.expand(cx);
                }),
            )
            .child(pill_inner)
            .with_animation(
                ("island-morph", morph_gen),
                anim(if morph_gen == 0 { FAST_MS } else { NORMAL_MS }),
                move |el, d| {
                    if morph_gen == 0 {
                        // First appearance: gentle fade + subtle slide down into place
                        el.w(px(pill_w))
                            .h(px(pill_h))
                            .rounded(px(pill_r))
                            .mt(px(-6.0 * (1.0 - d)))
                            .opacity(d)
                    } else {
                        // Smooth collapse morph from panel back into pill
                        let w = panel_w + (pill_w - panel_w) * d;
                        let h = panel_h + (pill_h - panel_h) * d;
                        let r = panel_r + (pill_r - panel_r) * d;
                        el.w(px(w)).h(px(h)).rounded(px(r))
                    }
                },
            );

        let _ = ZINC_800;
        div()
            .absolute()
            .top(px(7.0))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(pill)
            .into_any_element()
    }
}
