//! Shared single-media compression progress overlay (video + PDF parity).
//!
//! Shows an XL HeroUI spinner while progress is still unknown (0), then
//! crossfades to the giant liquid-fill `%` with rolling digits once progress
//! arrives. Also renders the target-size retry pill when present.

use gpui_kit::{
    div, px, AnimationExt, AnyElement, ElementId, FontWeight, Hsla, IntoElement, ParentElement,
    Styled, Window,
};

use crate::i18n::t_fmt;
use crate::ui::components::HeroSpinner;
use crate::ui::motion::anim;
use crate::ui::tokens::{rgb, rgba};

/// Builds the absolute-inset progress layer for a dimmed compression preview.
///
/// `id_prefix` keeps keyed animation state separate between screens.
pub fn compression_progress_overlay(
    id_prefix: &'static str,
    pct: f32,
    generation: u64,
    overlay_h: f32,
    primary: Hsla,
    target_size_retry: Option<(u32, bool)>,
    estimate: Option<String>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> AnyElement {
    let pct = pct.clamp(0.0, 1.0);
    // Compression loader: XL HeroUI spinner while progress is unknown (0),
    // crossfading to the giant % once progress arrives.
    let pct_positive = pct > 0.0;
    let loader_state = window.use_keyed_state(
        ElementId::Name(format!("{id_prefix}-comp-loader-state").into()),
        cx,
        |_w, _cx| (false, None::<std::time::Instant>, generation),
    );
    let mut lst = *loader_state.read(cx);
    if lst.2 != generation {
        // New compression run: reset latch without replaying a transition
        // (stale has_progress from the previous run would flash the 0% spinner).
        lst = (false, None, generation);
        let new_lst = lst;
        loader_state.update(cx, |v, _cx| *v = new_lst);
    }
    // Latch within the run: once progress arrives it stays known even if a
    // round restart momentarily reports 0.
    let has_progress = pct_positive || lst.0;
    if lst.0 != has_progress {
        lst.0 = has_progress;
        lst.1 = Some(std::time::Instant::now());
        let new_lst = lst;
        loader_state.update(cx, |v, _cx| *v = new_lst);
    }
    let in_trans = lst
        .1
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(500));
    let make_hero_layer = move || {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                HeroSpinner::new(ElementId::Name(format!("{id_prefix}-comp-hero").into()))
                    .size_px(96.0),
            )
    };
    // Big % in the middle: bottom layer white, top layer primary clipped to
    // the bottom `pct` of the box (liquid fill), with smooth per-digit upward
    // slot transitions whenever a digit changes.
    let pct_font = (overlay_h * 0.28).clamp(56.0, 120.0);
    let pct_int = (pct * 100.0).round().clamp(0.0, 100.0) as u32;
    let cap_h = pct_font * 0.72;
    let slot_h = pct_font * 1.12;
    let digit_w = pct_font * 0.64;

    #[derive(Clone, Copy)]
    struct PctRollState {
        last_pct: u32,
        // Indexed right-to-left: [0] = ones, [1] = tens, [2] = hundreds.
        // Each tuple: (prev_digit, curr_digit, anim_gen).
        slots: [(char, char, u64); 3],
    }
    let roll_state = window.use_keyed_state(
        ElementId::Name(format!("{id_prefix}-pct-roll-state").into()),
        cx,
        |_w, _cx| {
            let s = format!("{pct_int}");
            let chars: Vec<char> = s.chars().rev().collect();
            let ch = |i: usize| chars.get(i).copied().unwrap_or(' ');
            PctRollState {
                last_pct: pct_int,
                slots: [
                    (ch(0), ch(0), 0),
                    (ch(1), ch(1), 0),
                    (ch(2), ch(2), 0),
                ],
            }
        },
    );
    let roll_snap = roll_state.update(cx, |st, _cx| {
        if st.last_pct != pct_int {
            let s = format!("{pct_int}");
            let chars: Vec<char> = s.chars().rev().collect();
            let reset = pct_int < st.last_pct;
            for i in 0..3 {
                let next_c = chars.get(i).copied().unwrap_or(' ');
                let (_, curr_c, gen) = st.slots[i];
                if reset {
                    st.slots[i] = (next_c, next_c, 0);
                } else if next_c != curr_c {
                    st.slots[i] = (curr_c, next_c, gen.wrapping_add(1));
                }
            }
            st.last_pct = pct_int;
        }
        *st
    });

    let make_pct = move |layer: &'static str, color: Hsla| -> AnyElement {
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .h(px(slot_h))
            .font_family("Poppins")
            .font_weight(FontWeight::BOLD)
            .text_size(px(pct_font))
            .text_color(color);
        // Render visible digit slots left-to-right (hundreds -> tens -> ones).
        for idx in (0..3).rev() {
            let (prev_c, curr_c, gen) = roll_snap.slots[idx];
            if curr_c == ' ' {
                continue;
            }
            let slot_cell = |ch: char| {
                div()
                    .w(px(digit_w))
                    .h(px(slot_h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ch.to_string())
            };
            if gen > 0 && prev_c != curr_c {
                let out_id = ElementId::Name(
                    format!("{id_prefix}-pct-{layer}-d{idx}-out-{gen}").into(),
                );
                let in_id = ElementId::Name(
                    format!("{id_prefix}-pct-{layer}-d{idx}-in-{gen}").into(),
                );
                let travel = cap_h * 0.85;
                let mut slot_box = div()
                    .relative()
                    .w(px(digit_w))
                    .h(px(slot_h))
                    .overflow_hidden();
                if prev_c != ' ' {
                    slot_box = slot_box.child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .child(slot_cell(prev_c))
                            .with_animation(out_id, anim(200), move |el, delta| {
                                el.top(px(-travel * delta)).opacity(1.0 - delta)
                            }),
                    );
                }
                slot_box = slot_box.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .child(slot_cell(curr_c))
                        .with_animation(in_id, anim(200), move |el, delta| {
                            el.top(px(travel * (1.0 - delta))).opacity(delta)
                        }),
                );
                row = row.child(slot_box);
            } else {
                row = row.child(slot_cell(curr_c));
            }
        }
        row.child(
            div()
                .h(px(slot_h))
                .flex()
                .items_center()
                .justify_center()
                .child("%"),
        )
        .into_any_element()
    };
    // Vertical offset from the full `slot_h` box bottom to the glyph cap-height
    // band so the liquid fill maps 1:1 onto the glyph height while `slot_h`
    // gives full ascender/descender room during rolls.
    let fill_bottom_pad = (slot_h - cap_h) * 0.5;
    let fill_h = fill_bottom_pad + cap_h * pct;
    let make_pct_layer = move || {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .relative()
                    .h(px(slot_h))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .child(make_pct("w", rgb(255, 255, 255)))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .h(px(fill_h))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .right_0()
                                            .bottom_0()
                                            .h(px(slot_h))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_center()
                                            .child(make_pct("p", primary)),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    };

    let mut overlay = div().absolute().inset_0();
    if in_trans {
        let trans_id = ElementId::Name(
            format!(
                "{id_prefix}-comp-trans-{}",
                if has_progress { "det" } else { "ind" }
            )
            .into(),
        );
        overlay = overlay.child(
            div().absolute().inset_0().with_animation(
                trans_id,
                gpui_kit::Animation::new(std::time::Duration::from_millis(500)),
                move |el, delta| {
                    let e = delta * delta * (3.0 - 2.0 * delta);
                    let (hero_a, pct_a) = if has_progress {
                        (1.0 - e, e)
                    } else {
                        (e, 1.0 - e)
                    };
                    el.child(make_hero_layer().opacity(hero_a))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .opacity(pct_a)
                                .child(make_pct_layer()),
                        )
                },
            ),
        );
    } else if has_progress {
        overlay = overlay.child(make_pct_layer());
    } else {
        overlay = overlay.child(make_hero_layer());
    }
    let caption = target_size_retry.map(|(pass, on_cpu)| {
        if on_cpu {
            t_fmt(
                "compression.retryingOnCpu",
                "Retrying on CPU (pass {{pass}})…",
                &[("pass", &pass.to_string())],
            )
        } else {
            t_fmt(
                "compression.retryingTargetSize",
                "Adjusting for target size (pass {{pass}})…",
                &[("pass", &pass.to_string())],
            )
        }
    }).or(estimate);
    if let Some(caption) = caption {
        overlay = overlay.child(
            div()
                .absolute()
                .bottom(px(14.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded_full()
                        .bg(rgba(0, 0, 0, 0.55))
                        .border_1()
                        .border_color(rgba(255, 255, 255, 0.14))
                        .text_size(px(11.5))
                        .text_color(rgba(255, 255, 255, 0.90))
                        .child(caption),
                ),
        );
    }
    overlay.into_any_element()
}
