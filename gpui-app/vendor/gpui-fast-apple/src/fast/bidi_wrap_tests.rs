// Modified by Longbridge for gpui-fast.
//! Wrapping right-to-left and mixed-direction text shaped by CoreText
//! (gpui-kit#3442). See gpui's `fast::bidi_wrap`.

use std::sync::Arc;

use gpui::{TextRun, TextSystem, WindowTextSystem, WrappedLineLayout, black, font, px};

use crate::AppleTextSystem;

/// The logical byte range of each wrapped row of `line`.
fn row_ranges(line: &WrappedLineLayout) -> Vec<(usize, usize)> {
    let mut boundaries = line.wrap_boundaries.iter().peekable();
    let mut rows = vec![(usize::MAX, 0)];
    for (run_ix, run) in line.unwrapped_layout.runs.iter().enumerate() {
        for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
            if boundaries
                .peek()
                .is_some_and(|b| b.run_ix == run_ix && b.glyph_ix == glyph_ix)
            {
                boundaries.next();
                rows.push((usize::MAX, 0));
            }
            let row = rows.last_mut().unwrap();
            row.0 = row.0.min(glyph.index);
            row.1 = row.1.max(glyph.index);
        }
    }
    rows
}

/// A paragraph that opens with Arabic keeps its opening on the first row and
/// its closing on the last, and every row holds one contiguous stretch of the
/// text, as it would read before being reordered for display.
#[test]
fn rtl_paragraph_wraps_in_reading_order() {
    let system = WindowTextSystem::new(Arc::new(TextSystem::new(Arc::new(AppleTextSystem::new()))));
    for text in [
        "مرحبا — keep this mixed-direction text readable.",
        "مرحبا بالعالم، هذا نص عربي طويل يجب أن يلتف بشكل صحيح.",
        "Keep this English paragraph with مرحبا بالعالم inside readable when it wraps.",
        "Keep this English paragraph readable when it wraps.",
    ] {
        for width in [200., 300., 400., 500.] {
            let run = TextRun {
                len: text.len(),
                font: font("Helvetica"),
                color: black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let lines = system
                .shape_text(text.into(), px(30.), &[run], Some(px(width)), None)
                .unwrap();
            let line = &lines[0];
            let rows = row_ranges(line);
            assert!(rows.len() > 1, "{width}px: {text:?} should wrap");
            assert_eq!(rows[0].0, 0, "{width}px: {text:?} opens on {rows:?}");
            for pair in rows.windows(2) {
                assert!(
                    pair[0].1 < pair[1].0,
                    "{width}px: {text:?} rows are out of reading order: {rows:?}"
                );
            }
            // Every row but the last fits.
            for (row_ix, boundary) in line.wrap_boundaries.iter().enumerate() {
                let start_x = if row_ix == 0 {
                    px(0.)
                } else {
                    let b = line.wrap_boundaries[row_ix - 1];
                    line.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix]
                        .position
                        .x
                };
                let end_x = line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix]
                    .position
                    .x;
                assert!(
                    end_x - start_x <= px(width) + px(30.),
                    "{width}px: {text:?} row {row_ix} is {:?} wide",
                    end_x - start_x
                );
            }
        }
    }
}
