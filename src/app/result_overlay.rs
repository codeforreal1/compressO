//! Single-file result presentation. Saving is independent of dismissal.
use super::CompressoApp;
use crate::ui::components::compression_result::{CompressionResult, SETTLED};
use crate::ui::tokens::rgba;
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, Hsla, MouseButton, Window};

pub(super) struct CompletionOverlay {
    start: std::time::Instant,
    result: CompressionResult,
}

impl CompressoApp {
    pub(super) fn set_completed_output(&mut self, input: u64, output: super::CompressionOutput) {
        self.completion_overlay =
            CompressionResult::new(input, output.output_size_bytes).map(|result| {
                CompletionOverlay {
                    start: std::time::Instant::now(),
                    result,
                }
            });
        self.compression_output = Some(output);
    }

    pub(super) fn result_overlay(
        &self,
        bounds: (f32, f32),
        primary: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let CompletionOverlay { start, result } = self.completion_overlay.as_ref()?;
        let time = start.elapsed().as_secs_f32();
        if time < SETTLED {
            window.request_animation_frame();
        }
        let side = (bounds.0 - 16.).min(bounds.1 - 32.).clamp(48., 440.);
        let layer = div()
            .id("dismiss-compression-result")
            .absolute()
            .inset_0()
            .size_full()
            .flex()
            .rounded(px(12.))
            .overflow_hidden()
            .bg(rgba(8, 10, 15, 0.80))
            .occlude()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.completion_overlay = None;
                cx.notify();
            }))
            .child(result.render(time, side, primary));
        Some(layer.into_any_element())
    }
}
