//! Queue / history list screen skeleton (v2 item 3).
//!
//! Dummy rows shaped like `DropQueueItem` / `HistoryEntry` from
//! `src/tauri/commands/{dropQueue,history}.ts` (read-only), rendered with a
//! virtualized `uniform_list`. Pause/Resume toggles local dummy state and
//! calls the stub adapter (`set_drop_queue_paused` name mirrored).

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::adapter::CompressoAdapter;
use crate::i18n::t;
use crate::AppView;

pub fn queue_screen(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    // Source rows: live bridge rows when the background probe
    // succeeded (v8), otherwise DummyAdapter shapes (fallback).
    let bridge_live = view.bridge_queue_rows.is_some() && view.bridge_history_rows.is_some();
    let queue_labels: Vec<String>;
    let history_labels: Vec<String>;
    if bridge_live {
        queue_labels = view.bridge_queue_rows.clone().unwrap_or_default();
        history_labels = view.bridge_history_rows.clone().unwrap_or_default();
    } else {
        let queue = view.adapter.get_drop_queue().unwrap_or_default();
        queue_labels = queue
            .iter()
            .map(|item| {
                format!(
                    "queue: {} — {} [{}] preset={}",
                    item.path,
                    item.status,
                    item.id,
                    item.preset_name.clone().unwrap_or_else(|| "Standard".into())
                )
            })
            .collect();
        let history = view.adapter.get_history().unwrap_or_default();
        history_labels = history
            .iter()
            .map(|h| {
                format!(
                    "history: {} ({}) {} → {}",
                    h.original_path,
                    h.media_type,
                    h.original_size.map(|s| s.to_string()).unwrap_or_default(),
                    h.output_path.clone().unwrap_or_else(|| "(not saved)".into())
                )
            })
            .collect();
    }
    let mut all_labels: Vec<String> = queue_labels.clone();
    all_labels.extend(history_labels.iter().cloned());
    let total = all_labels.len();
    let source_tag = if bridge_live { "bridge: live" } else { "bridge: fallback (dummy)" };

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(Label::new(format!(
            "{} — {} ({} queue + {} history, {}{})",
            t("settings.pages.history"),
            if view.queue_paused { t("batch.paused") } else { t("queue.status.waiting") },
            queue_labels.len(),
            history_labels.len(),
            source_tag,
            if view.queue_action_status.is_empty() {
                String::new()
            } else {
                format!("; {}", view.queue_action_status)
            }
        )))
        .child(
            Button::new("queue-pause-toggle")
                .label(if view.queue_paused { t("queue.resume") } else { t("queue.pause") })
                .on_click(cx.listener(|this, _e, _w, cx| {
                    if this.bridge_queue_rows.is_some() {
                        // Live write op on a background thread (v10);
                        // result applied by the render poll.
                        let action = if this.queue_paused { "resume" } else { "pause" };
                        // v29: queue channel (works during a live compress op).
                        crate::bridge::spawn_queue_op(
                            this,
                            crate::bridge::BridgeOpKind::QueuePause,
                            move || crate::bridge::queue_action_via_bridge(action),
                        );
                        this.queue_action_status = "bridge queue action… (background)".into();
                    } else {
                        this.queue_paused = !this.queue_paused;
                        let _ = this.adapter.set_drop_queue_paused(this.queue_paused);
                        this.queue_action_status = "queue paused toggled (dummy fallback)".into();
                    }
                    cx.notify();
                })),
        )
        .child(Button::new("queue-refresh").label("Refresh via bridge (live)").on_click(cx.listener(|this, _e, _w, cx| {
            // v29 item 4: re-fetch queue+history rows live, on the
            // parallel queue channel (works mid-compress).
            crate::bridge::spawn_queue_op(
                this,
                crate::bridge::BridgeOpKind::QueueRefresh,
                crate::bridge::fetch_queue_via_bridge,
            );
            this.queue_action_status = "bridge queue refresh… (background)".into();
            cx.notify();
        })))
        .child(Button::new("queue-clear").danger().label(t("queue.clearFinished")).on_click(cx.listener(|this, _e, _w, cx| {
            if this.bridge_queue_rows.is_some() {
                crate::bridge::spawn_queue_op(
                    this,
                    crate::bridge::BridgeOpKind::QueueClear,
                    || crate::bridge::queue_action_via_bridge("clear"),
                );
                this.queue_action_status = "bridge queue clear… (background)".into();
            } else {
                let _ = this.adapter.clear_finished_drop_queue();
                this.queue_action_status = "queue cleared (dummy fallback)".into();
            }
            cx.notify();
        })));

    let list = div()
        .flex_none()
        .overflow_hidden()
        .border_1()
        .border_color(gpui_kit::hsla(0.0, 0.0, 0.25, 1.0))
        // D1 fix: explicit height on the uniform_list itself (see components.rs).
        .child(uniform_list("queue-rows", total, move |range, _w, _cx| {
            // Rows are the pre-formatted labels (bridge or dummy),
            // captured by clone into the 'static closure.
            let labels = all_labels.clone();
            range
                .map(|i| {
                    div()
                        .h(px(30.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .px(px(8.0))
                        .child(Label::new(labels.get(i).cloned().unwrap_or_default()))
                        .into_any_element()
                })
                .collect()
        }).h(px(420.0)));

    // Detailed rows (non-virtualized, small N) under the virtual list
    // so the real shapes are visible in screenshots/source.
    let mut detail = div().flex().flex_col().gap_1().mt(px(12.0));
    for line in &queue_labels {
        detail = detail.child(Label::new(line.clone()));
    }
    for line in &history_labels {
        detail = detail.child(Label::new(line.clone()));
    }

    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(header)
        .child(list)
        .child(detail)
        .into_any_element()
}
