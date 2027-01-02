use crate::core::ffmpeg::{EncoderEvent, EncoderMode, ENCODER_EVENT};
use crate::core::host::{AppHandle, EventListenerGuard};
use crate::i18n::t_or;
use crate::ui::tokens::{rgb, rgba};
use gpui_kit::{div, px, App, Div, ParentElement, Styled};
use std::sync::mpsc::{channel, Receiver};

/// One listener per foreground job. A batch can change encoders per file
/// or pass, but only the first unexpected fallback needs a toast.
pub(super) struct EncoderStatus {
    _listener: EventListenerGuard,
    events: Receiver<EncoderEvent>,
    notified: bool,
}

impl EncoderStatus {
    pub fn watch(batch_id: String) -> Self {
        let app = AppHandle::new();
        let (tx, events) = channel();
        let id = app.listen_any(ENCODER_EVENT, move |payload| {
            if let Ok(event) = serde_json::from_str::<EncoderEvent>(payload.payload()) {
                if event.batch_id == batch_id {
                    let _ = tx.send(event);
                }
            }
        });
        Self {
            _listener: EventListenerGuard::for_app(app, id),
            events,
            notified: false,
        }
    }

    pub fn poll(&mut self, cx: &mut App, mut update: impl FnMut(String, EncoderMode)) {
        for event in self.events.try_iter() {
            update(event.video_id, event.mode);
            if self.notified {
                continue;
            }
            let message = match event.mode {
                EncoderMode::SizeFallback => t_or(
                    "compression.encoderSizeFallback",
                    "Hardware encoding is unavailable at this resolution. Using CPU encoding.",
                ),
                EncoderMode::CpuFallback => t_or(
                    "compression.encoderFallback",
                    "Hardware encoding is unavailable for this video. Using CPU encoding.",
                ),
                _ => continue,
            };
            self.notified = true;
            crate::ui::toast::info(cx, message);
        }
    }
}

pub(super) fn badge(mode: EncoderMode) -> Div {
    let label = match mode {
        EncoderMode::Hardware => t_or("compression.gpuEncoder", "GPU"),
        _ => t_or("compression.cpuEncoder", "CPU"),
    };
    div()
        .absolute()
        .top(px(8.))
        .left(px(8.))
        .rounded_full()
        .bg(rgba(0, 0, 0, 0.6))
        .px(px(8.))
        .py(px(2.))
        .text_size(px(11.))
        .text_color(rgb(255, 255, 255))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_only_receives_its_own_batch_and_tracks_encoder_changes() {
        let status = EncoderStatus::watch("encoder-test".into());
        for (batch, mode) in [
            ("other", EncoderMode::Cpu),
            ("encoder-test", EncoderMode::Hardware),
            ("encoder-test", EncoderMode::CpuFallback),
        ] {
            crate::core::host::emit_opt(
                None,
                ENCODER_EVENT,
                EncoderEvent {
                    batch_id: batch.into(),
                    video_id: "item".into(),
                    mode,
                },
            );
        }
        let modes: Vec<_> = status.events.try_iter().map(|event| event.mode).collect();
        assert_eq!(modes, [EncoderMode::Hardware, EncoderMode::CpuFallback]);
    }
}
