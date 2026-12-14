//! Single-video compression screen (`PreviewSingleMedia` + `VideoSettings` + `StartCompression`/`Save`).
//!
//! Matched 1:1 to `before-real-video.png` (`MediaConfig.tsx` + `video-settings/-index.tsx`).
//! Timeline player is intentionally omitted for now and will be built separately.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::Duration;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use gpui_kit::{
    bounds, canvas, div, fill, point, px, relative, size, AnimationExt, AnyElement, Context,
    ElementId, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, ScrollDelta, ScrollEvent, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use gpui_kit::prelude::FluentBuilder;

use crate::ui::motion::{anim, spring_to, PANEL_MS, SPRING_CRISP, SPRING_GENTLE};

use crate::core::paths::{format_bytes, reveal_in_file_manager};
use crate::core::probe::{format_duration, MediaKind, ProbedMedia};
use super::video_ui_config::VideoUiConfig;
use crate::i18n::{t_fmt, t_or};
use crate::ui::tokens::{rgb, rgba, ThemeTokens, WHITE1, ZINC_200, ZINC_800};
use crate::ui::{
    Button, ButtonColor, ButtonRadius, ButtonSize, ButtonVariant, CompressoIcon,
    CompressoIconName, Divider, Dropdown, DropdownItem, GlidingToggle, GlidingToggleOption,
    Image, ImageFit, ImageRadius, InfoTooltip, Modal, ModalBody, ModalHeader, ModalMotion, Select,
    Checkbox, NumberInput, SelectOption, Slider, SliderMark, SlidingPanels, StepperInput, HeroSpinner, Switch, TabItem,
    Tabs, TextInput, Tooltip, TooltipPlacement, UnitSwitch,
};

use super::CompressoApp;

/// Middle-truncate a filename to at most `max_chars` chars, keeping
/// the head and the tail (incl. extension) visible:
/// `very-long-file-name-…video.mp4`. Full name stays in the tooltip.
pub(crate) fn middle_truncate(name: &str, max_chars: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max_chars {
        return name.to_string();
    }
    let ext_len = name
        .rfind('.')
        .map(|i| name[i..].chars().count())
        .unwrap_or(0);
    let tail_len = (max_chars / 2).max(ext_len + 2).min(max_chars - 4);
    let head_len = max_chars - tail_len - 1;
    format!(
        "{}…{}",
        chars[..head_len].iter().collect::<String>(),
        chars[chars.len() - tail_len..].iter().collect::<String>()
    )
}

/// Media Info modal height-animation state (SlidingPanels pattern):
/// per-tab measured heights + generation bumped on tab switch.
pub(crate) struct InfoAnimState {
    pub(crate) last_idx: usize,
    pub(crate) from_h: f32,
    pub(crate) gen: usize,
    pub(crate) heights: Vec<Rc<Cell<f32>>>,
}

/// Collapse/expand animation state for the header and timeline bars.
/// Heights are stepped by a short task (not `with_animation`, which
/// freezes when the window is inactive and gets no display-link
/// frames), so the preview area (flex_1) grows/shrinks smoothly.
#[derive(Clone, Copy)]
struct BarsAnimState {
    header_visible: bool,
    header_gen: usize,
    header_h: f32,
    header_animating: bool,
    timeline_visible: bool,
    timeline_gen: usize,
    timeline_h: f32,
    timeline_animating: bool,
}

/// Steps a bar's displayed height from `from` to `to` over ~380ms,
/// updating `BarsAnimState` each tick (forcing redraws even when the
/// window is inactive and gets no display-link frames). Aborts if a
/// newer flip superseded this generation.
fn spawn_bar_height_animator(
    bars_state: Entity<BarsAnimState>,
    is_header: bool,
    gen: usize,
    from: f32,
    to: f32,
    cx: &mut Context<CompressoApp>,
) {
    cx.spawn(async move |this, cx| {
        let mut step: u32 = 0;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            step += 1;
            let t = ((step * 16) as f32 / 380.0).min(1.0);
            let ease = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
            let h = if t >= 1.0 { to } else { from + (to - from) * ease };
            let done = t >= 1.0;
            let alive = this
                .update(cx, |_app, cx| {
                    bars_state.update(cx, |s, cx| {
                        let cur_gen = if is_header { s.header_gen } else { s.timeline_gen };
                        if cur_gen != gen {
                            return false;
                        }
                        if is_header {
                            s.header_h = h;
                            if done {
                                s.header_animating = false;
                            }
                        } else {
                            s.timeline_h = h;
                            if done {
                                s.timeline_animating = false;
                            }
                        }
                        cx.notify();
                        true
                    })
                })
                .unwrap_or(false);
            if done || !alive {
                break;
            }
        }
    })
    .detach();
}

/// Per-row expand/collapse animation state (Tauri slideDown parity):
/// the body height tweens between 0 and its measured natural height.
#[derive(Clone, Copy)]
pub(crate) struct RowAnimState {
    pub(crate) was_enabled: bool,
    pub(crate) gen: usize,
    pub(crate) h: f32,
    pub(crate) natural: f32,
    pub(crate) animating: bool,
}

pub(crate) fn spawn_row_height_animator(
    state: Entity<RowAnimState>,
    gen: usize,
    from: f32,
    to: f32,
    cx: &mut Context<CompressoApp>,
) {
    cx.spawn(async move |this, cx| {
        let mut spring_state = gpui_kit::SpringState {
            position: from,
            velocity: 0.0,
        };
        let mut last = std::time::Instant::now();
        let epsilon = 0.25_f32;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(8))
                .await;
            let now = std::time::Instant::now();
            let dt = now.duration_since(last).as_secs_f32().clamp(0.001, 0.05);
            last = now;
            spring_state = SPRING_GENTLE.step(spring_state, to, dt);
            let done = SPRING_GENTLE.is_settled(spring_state, to, epsilon);
            let h = if done { to } else { spring_state.position.max(0.0) };
            let alive = this
                .update(cx, |_app, cx| {
                    state.update(cx, |s, cx| {
                        if s.gen != gen {
                            return false;
                        }
                        s.h = h;
                        if done {
                            s.animating = false;
                        }
                        cx.notify();
                        true
                    })
                })
                .unwrap_or(false);
            if done || !alive {
                break;
            }
        }
    })
    .detach();
}

/// Shortcut-hint (⌘⇧↵) reveal animation state.
#[derive(Clone, Copy)]
pub(crate) struct ShortcutHintAnim {
    pub(crate) shown: bool,
    pub(crate) gen: u32,
}

pub(crate) fn setting_toggle_row(
    window: &mut Window,
    cx: &mut Context<CompressoApp>,
    id: &'static str,
    label: &'static str,
    enabled: bool,
    disabled: bool,
    tokens: &ThemeTokens,
    on_toggle: impl Fn(bool, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    body: AnyElement,
) -> AnyElement {
    setting_toggle_row_ex(window, cx, id, label, enabled, disabled, tokens, on_toggle, body, None)
}

pub(crate) fn setting_toggle_row_ex(
    window: &mut Window,
    cx: &mut Context<CompressoApp>,
    id: &'static str,
    label: &'static str,
    enabled: bool,
    disabled: bool,
    tokens: &ThemeTokens,
    on_toggle: impl Fn(bool, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    body: AnyElement,
    trailing: Option<AnyElement>,
) -> AnyElement {
    let fg = tokens.foreground();
    let natural_cell = window.use_keyed_state(
        ElementId::Name(format!("{id}-natural-h").into()),
        cx,
        |_w, _cx| Rc::new(Cell::new(0.0_f32)),
    );
    let h_cell = natural_cell.read(cx).clone();

    let mut label_div = div().text_size(px(13.0)).text_color(fg).child(label);
    if trailing.is_some() {
        label_div = label_div.flex_1().min_w(px(0.0));
    }
    let mut header_row = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(
            Switch::new(id)
                .checked(enabled)
                .disabled(disabled)
                .on_change(on_toggle),
        )
        .child(label_div);
    if let Some(tr) = trailing {
        header_row = header_row.child(tr);
    }

    let h_write = h_cell.clone();
    let body_div = div()
        .relative()
        .w_full()
        .pl(px(4.0))
        .pr(px(6.0))
        .pb(px(8.0))
        .child(body)
        .child(
            canvas(
                move |b, _w, _cx| {
                    let h = f32::from(b.size.height);
                    if h > 8.5 {
                        h_write.set(h);
                    }
                },
                |_b, (), _w, _cx| {},
            )
            .absolute()
            .inset_0(),
        );

    let h_read = h_cell.clone();
    let spring_id = ElementId::Name(format!("{id}-spring").into());
    let target = if enabled { 1.0_f32 } else { 0.0_f32 };
    let animated_body = div()
        .relative()
        .w_full()
        .overflow_hidden()
        .child(body_div)
        .with_spring(spring_id, spring_to(SPRING_GENTLE, target), move |el, val| {
            let natural = h_read.get();
            let opacity = val.clamp(0.0, 1.0);
            let gap = (8.0 * val).max(0.0);
            if !enabled && val <= 0.002 {
                // Collapsed and settled: zero height, invisible (no paint/hit-test/focus).
                el.h(px(0.0)).mt(px(0.0)).opacity(0.0).invisible()
            } else if enabled && (val - 1.0).abs() < 0.002 {
                // Expanded and settled: release height constraint so dynamic children never clip.
                el.mt(px(8.0)).opacity(1.0)
            } else if natural > 8.5 {
                el.mt(px(gap))
                    .h(px((natural * val).max(0.0)))
                    .opacity(opacity)
            } else {
                // Fallback before first canvas measurement.
                el.mt(px(gap)).opacity(opacity)
            }
        });

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(header_row)
        .child(animated_body)
        .into_any_element()
}

/// A clip time as shown in Tauri's PreviewClips: hundredths only when
/// they are not zero (e.g. `00:05` or `00:05.25`).
fn format_clip_time(total: f64) -> String {
    let rounded = (total.max(0.0) * 100.0).round() / 100.0;
    let base = format_duration_secs(rounded.floor());
    let hundredths = ((rounded - rounded.floor()) * 100.0).round() as u64;
    if hundredths == 0 {
        base
    } else {
        format!("{base}.{hundredths:02}")
    }
}

fn format_duration_secs(total: f64) -> String {
    let total = total.max(0.0);
    let hours = (total / 3600.0).floor() as u64;
    let minutes = ((total - hours as f64 * 3600.0) / 60.0).floor() as u64;
    let seconds = (total - hours as f64 * 3600.0 - minutes as f64 * 60.0).floor() as u64;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn get_clip_count(duration: f64, length: f64) -> i64 {
    if !(length > 0.0) || length >= duration {
        return 0;
    }
    let mut count = (duration / length).ceil() as i64;
    if count > 2 && duration - (count - 1) as f64 * length < 1.0 {
        count -= 1;
    }
    count
}

const SUBTITLE_LANGUAGES: &[(&str, &str)] = &[("afr", "Afrikaans"), ("sqi", "Albanian"), ("amh", "Amharic"), ("ara", "Arabic"), ("hye", "Armenian"), ("asm", "Assamese"), ("aze", "Azerbaijani"), ("bam", "Bambara"), ("ben", "Bengali"), ("bul", "Bulgarian"), ("bur", "Burmese"), ("cat", "Catalan"), ("ceb", "Cebuano"), ("ces", "Czech"), ("chi", "Chinese"), ("zul", "Zulu"), ("yor", "Yoruba"), ("xho", "Xhosa"), ("wol", "Wolof"), ("wel", "Welsh"), ("uzb", "Uzbek"), ("ukr", "Ukrainian"), ("tur", "Turkish"), ("tmh", "Tamashek"), ("tgl", "Tagalog"), ("taj", "Tajik"), ("tam", "Tamil"), ("tel", "Telugu"), ("tha", "Thai"), ("tir", "Tigrinya"), ("ton", "Tonga"), ("tsn", "Tswana"), ("tso", "Tsonga"), ("tuk", "Turkmen"), ("twi", "Twi"), ("sag", "Sango"), ("san", "Sanskrit"), ("sin", "Sinhala"), ("slk", "Slovak"), ("slv", "Slovenian"), ("sme", "Northern Sami"), ("smo", "Samoan"), ("sna", "Shona"), ("snd", "Sindhi"), ("som", "Somali"), ("sot", "Southern Sotho"), ("spa", "Spanish"), ("srp", "Serbian"), ("swa", "Swahili"), ("swe", "Swedish"), ("rus", "Russian"), ("ron", "Romanian"), ("run", "Rundi"), ("que", "Quechua"), ("pus", "Pashto"), ("pan", "Punjabi"), ("pol", "Polish"), ("por", "Portuguese"), ("pra", "Prakrit"), ("pes", "Persian"), ("oci", "Occitan"), ("ori", "Oriya"), ("nya", "Nyanja"), ("nep", "Nepali"), ("nld", "Dutch"), ("nor", "Norwegian"), ("nno", "Norwegian Nynorsk"), ("mar", "Marathi"), ("mkd", "Macedonian"), ("mal", "Malayalam"), ("mon", "Mongolian"), ("mlt", "Maltese"), ("msa", "Malay"), ("lao", "Lao"), ("lat", "Latin"), ("lav", "Latvian"), ("lin", "Lingala"), ("lit", "Lithuanian"), ("lub", "Luba-Katanga"), ("lug", "Ganda"), ("kur", "Kurdish"), ("kan", "Kannada"), ("kor", "Korean"), ("kau", "Kanuri"), ("kaz", "Kazakh"), ("khm", "Khmer"), ("kik", "Kikuyu"), ("kin", "Kinyarwanda"), ("kir", "Kyrgyz"), ("kom", "Komi"), ("kon", "Kongo"), ("jpn", "Japanese"), ("jav", "Javanese"), ("ibo", "Igbo"), ("ido", "Ido"), ("ind", "Indonesian"), ("ina", "Interlingua"), ("ile", "Interlingue"), ("iku", "Inuktitut"), ("ipk", "Inupiaq"), ("gle", "Irish"), ("ita", "Italian"), ("jpr", "Judeo-Persian"), ("geo", "Georgian"), ("deu", "German"), ("grn", "Guarani"), ("guj", "Gujarati"), ("gla", "Scottish Gaelic"), ("fra", "French"), ("fin", "Finnish"), ("fao", "Faroese"), ("fas", "Persian (Farsi)"), ("fij", "Fijian"), ("est", "Estonian"), ("eus", "Basque"), ("ewe", "Ewe"), ("dzo", "Dzongkha"), ("eng", "English"), ("ell", "Greek"), ("dan", "Danish"), ("dak", "Dakota"), ("cze", "Czech"), ("crh", "Crimean Tatar"), ("hrv", "Croatian"), ("hun", "Hungarian"), ("hat", "Haitian"), ("hau", "Hausa"), ("heb", "Hebrew"), ("her", "Herero"), ("hin", "Hindi"), ("hmo", "Hiri Motu"), ("hil", "Hiligaynon"), ("isl", "Icelandic"), ("iii", "Sichuan Yi"), ("kal", "Kalaallisut"), ("kas", "Kashmiri"), ("kua", "Kuanyama"), ("lim", "Limburgish"), ("ltz", "Luxembourgish"), ("luo", "Luo"), ("und", "Unknown")];

impl CompressoApp {
    pub fn render_video_screen(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        viewport: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();
        let success_fg = tokens.success_flat_text();
        let panel_border = if tokens.dark {
            rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        };
        let app: Entity<CompressoApp> = cx.entity();
        let cfg = &self.video_config;
        let is_audio_file_media = matches!(media.kind, MediaKind::Audio);
        let is_compressing = self.is_compressing;
        let is_audio_out = cfg.is_audio_output();
        // Post-compression the header describes the OUTPUT file:
        // name/ext/dims tokens and the folder button switch to it
        // (size already shows input -> output).
        let output_path = self.compression_output.as_ref().map(|o| {
            o.saved_path.clone().unwrap_or_else(|| o.temp_path.clone())
        });
        // Inside a clip preview the header describes that clip (like a
        // single video): its name, size, duration, and folder/info targets.
        let preview_clip = self.previewing_clip_index.and_then(|idx| {
            self.compression_output
                .as_ref()
                .and_then(|o| o.clips.get(idx))
                .cloned()
        });
        // With clip outputs the header describes the original media
        // (Tauri's clips header), not the first clip's saved name.
        let has_clips_output = self
            .compression_output
            .as_ref()
            .is_some_and(|o| o.clips.len() > 1);
        let in_clips_grid = has_clips_output && self.previewing_clip_index.is_none();
        let reveal_path = preview_clip
            .as_ref()
            .map(|c| c.saved_path.clone().unwrap_or_else(|| c.temp_path.clone()))
            .or_else(|| output_path.clone())
            .unwrap_or_else(|| media.path.clone());
        let display_name = if let Some(ref clip) = preview_clip {
            clip.saved_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| {
                    let stem = media
                        .path
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let ext = self
                        .compression_output
                        .as_ref()
                        .map(|o| o.extension.clone())
                        .unwrap_or_default();
                    format!("{} - Clip {}.{}", stem, clip.index, ext)
                })
        } else if has_clips_output {
            media.file_name.clone()
        } else {
            output_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| media.file_name.clone())
        };
        let display_ext = output_path
            .as_ref()
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_else(|| media.extension.clone());

        // Compact media details, shown inline in the header row (minor
        // details up top in otherwise-empty space; frees the strip
        // below the timeline so the preview gets the height).
        let size_text = if let Some(ref clip) = preview_clip {
            // Single clip: just its own size — a before→after comparison
            // against the whole source doesn't apply here.
            format_bytes(clip.output_size_bytes)
        } else if let Some(ref out) = self.compression_output {
            let out_size = out.output_size_bytes;
            let pct = if media.size_bytes > 0 {
                let diff = media.size_bytes as f64 - out_size as f64;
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
                format_bytes(out_size),
                pct
            )
        } else {
            format_bytes(media.size_bytes)
        };
        let size_col = if preview_clip.is_some() {
            None
        } else {
            self.compression_output.as_ref().map(|out| {
                if out.output_size_bytes <= media.size_bytes {
                    success_fg
                } else {
                    tokens.danger_flat_text()
                }
            })
        };
        let dims_text = match self.output_dims.or(match (media.width, media.height) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => None,
        }) {
            Some((w, h)) => format!("{w} × {h}"),
            _ => "—".to_string(),
        };
        let dur_text = if let Some(ref clip) = preview_clip {
            format_duration(clip.duration_secs)
        } else {
            self.output_duration_secs
                .or(media.duration_secs)
                .map(format_duration)
                .unwrap_or_else(|| "—".to_string())
        };
        let fps_text = self
            .output_fps
            .or(media.fps)
            .map(|f| format!("{f:.0}"))
            .unwrap_or_else(|| "—".to_string());

        // Single-line details: filename | size | ext | duration |
        // dimensions | fps | folder button | View Full Info — values
        // only on one baseline (self-evident units), no stacked labels.
        // Every detail value gets a hover tooltip identifying it
        // ("Size: 81.7 MB", …) — values alone are ambiguous.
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
        let fps_value = if fps_text == "—" {
            fps_text
        } else {
            format!("{fps_text} fps")
        };
        // Small screens: hide filename + details entirely — only the
        // close (✕), folder and info icons remain on the left (the
        // right-side buttons are unaffected). The header needs
        // ~1150px of window width to fit filename + all details.
        let show_details = viewport.0 >= 1150.0;
        let header_meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .ml(px(if show_details { 2.0 } else { 0.0 }))
            .when(show_details, |d| {
                let mut d = d
                    .child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value("vid-meta-size-tip", "Size", size_text.clone(), size_col))
                    .when(
                        self.compression_output
                            .as_ref()
                            .is_some_and(|o| o.target_size_not_reached),
                        |d| {
                            d.child(Tooltip::new(
                                "vid-missed-ts-tip",
                                t_or(
                                    "targetSize.notReached",
                                    "Could not reach the target size",
                                ),
                                CompressoIcon::new(CompressoIconName::Warning)
                                    .size(14.0)
                                    .color(tokens.warning()),
                            ))
                        },
                    )
                    // Clips grid header keeps only filename | size | clips
                    // count — ext/dimensions/fps are redundant there.
                    .when(!in_clips_grid, |d| {
                        d.child(div().h(px(16.0)).child(Divider::vertical()))
                            .child(meta_value(
                                "vid-meta-ext-tip",
                                "Extension",
                                display_ext.clone(),
                                None,
                            ))
                    })
                    .child(div().h(px(16.0)).child(Divider::vertical()))
                    // With clip outputs the probed duration is just the
                    // first clip's — misleading as a whole-video length.
                    // Show the clip count in primary instead.
                    .child(if has_clips_output && preview_clip.is_none() {
                        let n = self
                            .compression_output
                            .as_ref()
                            .map(|o| o.clips.len())
                            .unwrap_or(0);
                        meta_value(
                            "vid-meta-duration-tip",
                            "Clips",
                            format!("{n} clips"),
                            Some(primary),
                        )
                    } else {
                        meta_value("vid-meta-duration-tip", "Duration", dur_text, None)
                    });
                if !in_clips_grid
                    && !is_audio_file_media
                    && !(self.compression_output.is_some() && is_audio_out)
                {
                    d = d
                        .child(div().h(px(16.0)).child(Divider::vertical()))
                        .child(meta_value(
                            "vid-meta-dimensions-tip",
                            "Dimensions",
                            dims_text,
                            None,
                        ))
                        .child(div().h(px(16.0)).child(Divider::vertical()))
                        .child(meta_value("vid-meta-fps-tip", "FPS", fps_value, None));
                }
                if in_clips_grid {
                    d
                } else {
                    d.child(div().h(px(16.0)).child(Divider::vertical()))
                }
            })
            // Small widths hide the details, but after compression the
            // before→after size comparison always stays visible.
            .when(!show_details && self.compression_output.is_some(), |d| {
                d.child(div().h(px(16.0)).child(Divider::vertical()))
                    .child(meta_value(
                        "vid-meta-size-tip",
                        "Size",
                        size_text.clone(),
                        size_col,
                    ))
                    .when(
                        self.compression_output
                            .as_ref()
                            .is_some_and(|o| o.target_size_not_reached),
                        |d| {
                            d.child(Tooltip::new(
                                "vid-missed-ts-tip",
                                t_or(
                                    "targetSize.notReached",
                                    "Could not reach the target size",
                                ),
                                CompressoIcon::new(CompressoIconName::Warning)
                                    .size(14.0)
                                    .color(tokens.warning()),
                            ))
                        },
                    )
            })
            // Folder + info icon buttons grouped tight (small gap).
            // Hidden in clips grid view (each clip card has its own).
            .when(!in_clips_grid, |d| {
                d.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        Tooltip::new(
                            "vid-reveal-tip",
                            t_or("common.showInFileManager", "Show in File Explorer"),
                            Button::new("vid-reveal-btn")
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
                        ),
                    )
                    .child(
                        Tooltip::new(
                            "vid-full-info-tip",
                            t_or("preview.viewFullInfo", "View Full Info"),
                            Button::new("vid-full-info-btn")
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
                        ),
                    )
                    .when(
                        self.batch.selected_media_index.is_none()
                            && self.compression_output.is_none(),
                        |d| {
                            d.child(Tooltip::new(
                                "vid-add-more-tip",
                                t_or(
                                    "batch.addMoreTooltip",
                                    "Add more media. You can also drop or paste files.",
                                ),
                                Button::new("vid-add-more-btn")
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
                )
            });

        // -------------------------------------------------------------------
        // LEFT PANEL: Header (with details) + Video Frame Preview + Timeline
        // -------------------------------------------------------------------
        let left_header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            // Bottom room so button glass shadows aren't clipped by
            // the collapsing header wrapper's overflow_hidden edge.
            .pb(px(6.0))
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(if show_details { 8.0 } else { 4.0 }))
                    .min_w(px(0.0))
                    .when(
                        self.batch.selected_media_index.is_none()
                            && self.previewing_clip_index.is_none(),
                        |d| {
                        d.child(
                            Tooltip::new(
                                "vid-exit-tip",
                                "Close",
                                Button::new("vid-exit-btn")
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
                            ),
                        )
                    })
                    .child(
                        Tooltip::new(
                            "vid-filename-tip",
                                format!("File Name: {}", display_name),
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .max_w(px(if show_details { 260.0 } else { 170.0 }))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(middle_truncate(
                                        &display_name,
                                        if show_details { 32 } else { 22 },
                                    )),
                            ),
                        )
                    .child(header_meta),
            )
            .child(if self.batch.selected_media_index.is_some() {
                self.render_customize_batch_actions(cx)
            } else if self.previewing_clip_index.is_some() {
                let a_back = cx.entity().clone();
                Button::new("vid-back-to-clips")
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Flat)
                    .label(t_or("common.close", "Close"))
                    .on_click(move |_ev, _w, cx| {
                        a_back.update(cx, |this, cx| {
                            this.close_clip_preview(cx);
                        });
                    })
                    .into_any_element()
            } else {
                let has_transform_edits = !is_audio_file_media
                    && self.video_config.enable_transform
                    && self.video_config.has_transform();
                let has_trim_edits = self.video_config.enable_trim
                    && self.timeline_state.read(cx).is_trimmed();
                let has_watermark_edits = !is_audio_file_media
                    && self
                        .video_config
                        .watermark
                        .as_ref()
                        .is_some_and(|w| w.image_path.as_deref().is_some_and(|p| !p.is_empty()));
                let has_vid_edits = !is_compressing
                    && self.compression_output.is_none()
                    && !self.transform_edit_mode
                    && !self.trim_edit_mode
                    && !self.watermark_edit_mode
                    && (has_transform_edits || has_trim_edits || has_watermark_edits);
                let mut right_row = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0));
                let can_video_compare = !is_compressing
                    && self.compression_output.is_some()
                    && !is_audio_file_media
                    && !self.video_config.is_audio_output()
                    && !self
                        .compression_output
                        .as_ref()
                        .is_some_and(|o| !o.clips.is_empty())
                    && self.source_player.is_some()
                    && self.video_player.is_some();
                if can_video_compare {
                    let a_cmp = cx.entity().clone();
                    right_row = right_row.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Switch::new("vid-compare-switch")
                                    .size(crate::ui::SwitchSize::Xs)
                                    .checked(self.video_compare)
                                    .on_change(move |v, _w, cx| {
                                        a_cmp.update(cx, |this, cx| {
                                            this.video_compare = v;
                                            let mut ui = crate::core::settings::load_ui_preferences();
                                            ui.compare_output = v;
                                            let _ = crate::core::settings::save_ui_preferences(&ui);
                                            if let Some(ref src) = this.source_player {
                                                if v {
                                                    src.set_muted(true);
                                                    let cur_t = this
                                                        .video_player
                                                        .as_ref()
                                                        .map(|p| p.current_time_secs())
                                                        .unwrap_or(0.0);
                                                    let playing = this
                                                        .video_player
                                                        .as_ref()
                                                        .is_some_and(|p| p.is_playing());
                                                    if playing {
                                                        src.play_from(cur_t);
                                                    } else {
                                                        src.seek_to(cur_t);
                                                    }
                                                } else {
                                                    src.pause();
                                                }
                                            }
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child(t_or("preview.compare", "Compare")),
                            ),
                    );
                }
                if has_vid_edits {
                    let a_edits = cx.entity().clone();
                    right_row = right_row.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Switch::new("vid-show-edits-switch")
                                    .size(crate::ui::SwitchSize::Xs)
                                    .checked(!self.video_show_original)
                                    .on_change(move |v, _w, cx| {
                                        a_edits.update(cx, |this, cx| {
                                            this.video_show_original = !v;
                                            let mut ui = crate::core::settings::load_ui_preferences();
                                            ui.show_edits = v;
                                            let _ = crate::core::settings::save_ui_preferences(&ui);
                                            this.sync_video_player_transform();
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child(t_or("preview.showEdits", "Show edits")),
                            ),
                    );
                }
                right_row.into_any_element()
            });

        let show_tf_preview = self.transform_preview_shown();
        let showing_video_edits = !is_audio_file_media
            && !self.is_compressing
            && self.compression_output.is_none()
            && !self.transform_edit_mode
            && self.video_config.enable_transform
            && self.video_config.has_transform()
            && show_tf_preview;

        // Centered preview frame (aspect-fitted). After compression the
        // box refits to the probed output dimensions.
        let (src_w, src_h) = match self.output_dims {
            Some((w, h)) => (w as f32, h as f32),
            None if showing_video_edits => {
                if let (Some(w), Some(h)) = (media.width, media.height) {
                    if let Some(crop) = self.video_config.crop {
                        let (cw, ch) = self.video_config.crop_pixel_size((w, h), crop);
                        (cw as f32, ch as f32)
                    } else {
                        let (dw, dh) = self.video_config.displayed_frame_dimensions((w, h));
                        (dw as f32, dh as f32)
                    }
                } else {
                    (1280.0, 720.0)
                }
            }
            None => (
                media.width.unwrap_or(1280) as f32,
                media.height.unwrap_or(720) as f32,
            ),
        };
        let aspect = (src_w / src_h.max(1.0)).clamp(0.1, 10.0);
        // Audio has no picture/dimensions to fit: its preview fills
        // the whole preview area edge-to-edge, aligning with the
        // timeline edges above/below instead of a centered 16:9 box.
        let is_audio_output_preview = self.compression_output.is_some() && is_audio_out;
        let audio_full_area = is_audio_file_media || is_audio_output_preview;
        // Fill the measured preview area (like the Tauri preview, which
        // takes all available space) while preserving aspect. Before
        // the measurer has reported (first frame, paused), estimate
        // from the viewport minus layout chrome: PAD_OUTER*2 + layout
        // px*2 + panel gap + 330px right panel + left-panel px*2
        // horizontally; PAD_OUTER*2 + layout pt/pb + left-panel py*2 +
        // header + gaps + timeline (incl. trim track) vertically (the
        // metadata strip moved into the header, so it is no longer
        // part of the vertical chrome). The measurer refines this.
        let (area_w, area_h) = self.preview_area_cell.get();
        let (max_w, max_h) = if area_w > 1.0 && area_h > 1.0 {
            (area_w, area_h)
        } else {
            (
                (viewport.0 - 466.0).max(200.0),
                (viewport.1 - 366.0).max(200.0),
            )
        };
        let (box_w, box_h) = if audio_full_area {
            (max_w, max_h)
        } else if max_w / aspect <= max_h {
            (max_w, max_w / aspect)
        } else {
            (max_h * aspect, max_h)
        };
        // Display-tied static decode cap for engines created from now on:
        // pane physical long side (logical × backing scale, e.g. Retina
        // 2× or external 1×) via `cap_from_physical` (1.5× headroom,
        // [1280, 1600]). Existing engines keep their creation-time cap —
        // resizing never respawns a stream.
        if box_w > 10.0 && box_h > 10.0 {
            let physical_long = box_w.max(box_h) * window.scale_factor().max(0.5);
            self.preview_cap_cell
                .set(Self::cap_from_physical(physical_long));
        }

        let app_for_player = cx.entity().clone();
        let preview_box: AnyElement = if self.is_compressing {
            // Compression treatment, in place of the player (no decode
            // while the encoder owns the CPU): lazily extracted frames
            // crossfade at the timestamp being encoded, over a dimmed
            // frame, with a giant % whose glyphs fill bottom-to-top in
            // the primary color as progress advances.
            let pct = self.display_progress.clamp(0.0, 1.0);
            let comp_duration = media.duration_secs.unwrap_or(10.0).max(1.0);
            let step = if self.comp_frame_times.len() > 1 {
                (self.comp_frame_times[1] - self.comp_frame_times[0]).max(0.1)
            } else {
                comp_duration
            };
            let want = if self.comp_frame_times.is_empty() {
                0
            } else {
                self.comp_frame_times
                    .iter()
                    .rposition(|ft| *ft <= f64::from(pct) * comp_duration + step * 0.5)
                    .unwrap_or(0)
            };
            let avail = self.comp_frames.iter().rposition(|f| f.is_some());
            let shown = avail.map(|a| a.min(want)).unwrap_or(0);
            let frame_at = |i: usize| -> Option<PathBuf> {
                self.comp_frames.get(i).and_then(|f| f.clone())
            };
            let poster = media.thumbnail_path.clone();
            let base_path = if shown > 0 {
                frame_at(shown - 1).or_else(|| poster.clone())
            } else {
                frame_at(0).or_else(|| poster.clone())
            };
            let top_path = if shown > 0 { frame_at(shown) } else { None };
            let full_img = |path: &PathBuf| {
                Image::file(path.clone())
                    .w(box_w)
                    .h(box_h)
                    .object_fit(ImageFit::Cover)
                    .radius(ImageRadius::Md)
            };
            let mut comp_box = div()
                .relative()
                .w(px(box_w))
                .h(px(box_h))
                .rounded(px(12.0))
                .overflow_hidden()
                .bg(rgb(10, 10, 12));
            if let Some(ref base) = base_path {
                comp_box = comp_box.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(full_img(base)),
                );
            }
            if let Some(ref top) = top_path {
                comp_box = comp_box.child(
                    div()
                        .absolute()
                        .inset_0()
                        .with_animation(
                            ElementId::Name(format!("comp-fade-{shown}").into()),
                            anim(600),
                            |el, delta| el.opacity(delta),
                        )
                        .child(full_img(top)),
                );
            }
            // Dim the whole frame so the white/primary % stays readable.
            comp_box = comp_box.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0, 0, 0, 0.42)),
            );
            // Compression loader: XL HeroUI spinner while progress is
            // unknown (0), crossfading to the giant % once progress
            // arrives. (Main window only; batch cards keep the ring,
            // drop-zone/tray keep linear.)
            let pct_positive = pct > 0.0;
            let loader_state = window.use_keyed_state(
                ElementId::Name("vid-comp-loader-state".into()),
                cx,
                |_w, _cx| (false, None::<std::time::Instant>, self.comp_generation),
            );
            let mut lst = *loader_state.read(cx);
            if lst.2 != self.comp_generation {
                // New compression run: reset latch without replaying a
                // transition (stale has_progress from the previous run
                // used to flash the 0% spinner before progress arrived).
                lst = (false, None, self.comp_generation);
                let new_lst = lst;
                loader_state.update(cx, |v, _cx| *v = new_lst);
            }
            // Latch within the run: once progress arrives it stays known
            // even if a round restart momentarily reports 0.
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
                    .child(crate::ui::HeroSpinner::new("vid-comp-hero").size_px(96.0))
            };
            // Big % in the middle: bottom layer white, top layer primary
            // clipped to the bottom `pct` of the box (liquid fill), with
            // smooth per-digit upward slot transitions whenever a digit changes.
            let pct_font = (box_h * 0.28).clamp(56.0, 120.0);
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
                ElementId::Name("vid-pct-roll-state".into()),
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

            let make_pct = move |layer: &'static str, color: gpui_kit::Hsla| -> AnyElement {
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
                            format!("vid-pct-{layer}-d{idx}-out-{gen}").into(),
                        );
                        let in_id = ElementId::Name(
                            format!("vid-pct-{layer}-d{idx}-in-{gen}").into(),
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
            // Vertical offset from the full `slot_h` box bottom to the glyph
            // cap-height band so the liquid fill maps 1:1 onto the glyph height
            // while `slot_h` gives full ascender/descender room during rolls.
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
            if in_trans {
                let trans_id = ElementId::Name(
                    if has_progress {
                        "vid-comp-trans-det"
                    } else {
                        "vid-comp-trans-ind"
                    }
                    .into(),
                );
                comp_box = comp_box.child(
                    div()
                        .absolute()
                        .inset_0()
                        .with_animation(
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
                comp_box = comp_box.child(make_pct_layer());
            } else {
                comp_box = comp_box.child(make_hero_layer());
            }
            if let Some((pass, on_cpu)) = self.target_size_retry {
                let retry_msg = if on_cpu {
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
                };
                comp_box = comp_box.child(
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
                                .child(retry_msg),
                        ),
                );
            }
            comp_box.into_any_element()
        } else if self.transform_edit_mode && self.video_config.enable_transform {
            self.render_video_transform_canvas(media, (max_w, max_h), cx)
        } else if self
            .compression_output
            .as_ref()
            .is_some_and(|o| o.clips.len() > 1)
            && self.previewing_clip_index.is_none()
        {
            let clips = self
                .compression_output
                .as_ref()
                .map(|o| o.clips.clone())
                .unwrap_or_default();
            let out_ext = self
                .compression_output
                .as_ref()
                .map(|o| o.extension.clone())
                .unwrap_or_default();
            let src_stem = media
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            // Same grid config as the batch grid: auto-fit columns from
            // the available width (~340px card target), fixed-width cards.
            let clip_cols = super::batch_screen::grid_columns((max_w - 16.0).max(160.0));
            let cell_w =
                ((max_w - 16.0 - 12.0 * (clip_cols as f32 - 1.0)) / clip_cols as f32).max(120.0);
            let thumb_h = (cell_w * 9.0 / 16.0).clamp(140.0, 240.0);
            let mut rows = Vec::new();
            for chunk in clips.chunks(clip_cols) {
                let mut row = div().w_full().flex().flex_row().gap(px(12.0));
                for clip in chunk {
                    let clip_idx = (clip.index as usize).saturating_sub(1);
                    let clip_path = clip
                        .saved_path
                        .clone()
                        .unwrap_or_else(|| clip.temp_path.clone());
                    let saved_path = clip.saved_path.clone();
                    let display_name = saved_path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| {
                            format!("{} - Clip {}.{}", src_stem, clip.index, out_ext)
                        });
                    let time_label = format!(
                        "{} \u{2013} {}",
                        format_clip_time(clip.start_seconds),
                        format_clip_time(clip.end_seconds)
                    );
                    let a_play = cx.entity().clone();
                    let a_cmp = a_play.clone();
                    row = row.child(
                        div()
                            .id(SharedString::from(format!("clip-card-{}", clip.index)))
                            .w(px(cell_w))
                            .flex_none()
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(tokens.border())
                            .bg(tokens.surface())
                            .overflow_hidden()
                            .cursor_pointer()
                            .on_click(move |ev: &gpui_kit::ClickEvent, _w, cx| {
                                if ev.click_count() >= 2 {
                                    a_play.update(cx, |this, cx| {
                                        this.preview_clip(clip_idx, cx)
                                    });
                                }
                            })
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(thumb_h))
                                    .overflow_hidden()
                                    .child(
                                        if let Some(ref thumb) = media.thumbnail_path {
                                            let (iw, ih) = (
                                                media.width.unwrap_or(1280) as f32,
                                                media.height.unwrap_or(720) as f32,
                                            );
                                            let cover =
                                                (cell_w / iw).max(thumb_h / ih.max(1.0));
                                            div()
                                                .w_full()
                                                .h_full()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    Image::file(thumb.clone())
                                                        .w((iw * cover).ceil())
                                                        .h((ih * cover).ceil())
                                                        .object_fit(ImageFit::Fill)
                                                        .radius(ImageRadius::None),
                                                )
                                                .into_any_element()
                                        } else {
                                            div()
                                                .w_full()
                                                .h_full()
                                                .bg(if tokens.dark {
                                                    rgba(39, 39, 42, 0.8)
                                                } else {
                                                    rgba(228, 228, 231, 0.7)
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    CompressoIcon::new(CompressoIconName::Video)
                                                        .size(52.0)
                                                        .color(primary),
                                                )
                                                .into_any_element()
                                        },
                                    )
                                    // Same completed-action pills as batch cards:
                                    // Copy, Compare (opens preview), Show in folder.
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(8.0))
                                            .left(px(8.0))
                                            .flex()
                                            .flex_row()
                                            .gap(px(6.0))
                                            .child(
                                                Tooltip::new(
                                                    SharedString::from(format!(
                                                        "clip-copy-tt-{}",
                                                        clip.index
                                                    )),
                                                    t_or("batch.copyOutput", "Copy output"),
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "clip-copy-{}",
                                                            clip.index
                                                        )))
                                                        .w(px(28.0))
                                                        .h(px(28.0))
                                                        .rounded_full()
                                                        .bg(rgb(255, 255, 255))
                                                        .shadow_sm()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .cursor_pointer()
                                                        .on_click(move |_, _, cx| {
                                                            cx.stop_propagation();
                                                            let mut ep =
                                                                gpui_kit::ExternalPaths::default();
                                                            ep.0.push(clip_path.clone());
                                                            cx.write_to_clipboard(
                                                                gpui_kit::ClipboardItem {
                                                                    entries: vec![
                                                                        gpui_kit::ClipboardEntry::ExternalPaths(
                                                                            ep,
                                                                        ),
                                                                    ],
                                                                },
                                                            );
                                                            crate::ui::toast::success(
                                                                cx,
                                                                t_or("common.copied", "Copied to clipboard"),
                                                            );
                                                        })
                                                        .child(
                                                            CompressoIcon::new(
                                                                CompressoIconName::Copy,
                                                            )
                                                            .size(16.0)
                                                            .color(primary),
                                                        ),
                                                )
                                                .placement(TooltipPlacement::Bottom),
                                            )
                                            .child(
                                                Tooltip::new(
                                                    SharedString::from(format!(
                                                        "clip-cmp-tt-{}",
                                                        clip.index
                                                    )),
                                                    t_or("batch.previewOutput", "Preview"),
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "clip-cmp-{}",
                                                            clip.index
                                                        )))
                                                        .w(px(28.0))
                                                        .h(px(28.0))
                                                        .rounded_full()
                                                        .bg(rgb(255, 255, 255))
                                                        .shadow_sm()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .cursor_pointer()
                                                        .on_click(move |_, _, cx| {
                                                            cx.stop_propagation();
                                                            a_cmp.update(cx, |this, cx| {
                                                                this.preview_clip(clip_idx, cx)
                                                            });
                                                        })
                                                        .child(
                                                            CompressoIcon::new(
                                                                CompressoIconName::Compare,
                                                            )
                                                            .size(15.0)
                                                            .color(primary),
                                                        ),
                                                )
                                                .placement(TooltipPlacement::Bottom),
                                            )
                                            .when_some(saved_path, |d, sp| {
                                                d.child(
                                                    Tooltip::new(
                                                        SharedString::from(format!(
                                                            "clip-dir-tt-{}",
                                                            clip.index
                                                        )),
                                                        t_or(
                                                            "common.showInFileManager",
                                                            "Show in folder",
                                                        ),
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "clip-dir-{}",
                                                                clip.index
                                                            )))
                                                            .w(px(28.0))
                                                            .h(px(28.0))
                                                            .rounded_full()
                                                            .bg(rgb(255, 255, 255))
                                                            .shadow_sm()
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .on_click(move |_, _, cx| {
                                                                cx.stop_propagation();
                                                                let _ =
                                                                    reveal_in_file_manager(&sp);
                                                            })
                                                            .child(
                                                                CompressoIcon::new(
                                                                    CompressoIconName::FileExplorer,
                                                                )
                                                                .size(15.0)
                                                                .color(primary),
                                                            ),
                                                    )
                                                    .placement(TooltipPlacement::Bottom),
                                                )
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(fg)
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_ellipsis()
                                                    .child(display_name),
                                            )
                                            .child(
                                                div().flex_shrink_0().child(
                                                    CompressoIcon::new(CompressoIconName::Video)
                                                        .size(16.0)
                                                        .color(muted),
                                                ),
                                            ),
                                    )
                                    .child(div().mt(px(8.0)).child(Divider::horizontal()))
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(40.0))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(fg)
                                                    .child(format_bytes(clip.output_size_bytes)),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(muted)
                                                    .child(time_label),
                                            ),
                                    ),
                            ),
                    );
                }
                rows.push(row.into_any_element());
            }
            div()
                .w_full()
                .h(px(max_h))
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("vid-clips-grid")
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .px(px(8.0))
                        .pb(px(8.0))
                        .children(rows),
                )
                .into_any_element()
        } else if matches!(media.kind, MediaKind::Audio) || is_audio_output_preview {
            self.render_audio_preview(media, tokens, box_w, box_h, cx)
        } else if self.compression_output.is_some()
            && self.video_compare
            && self.source_player.is_some()
            && self.video_player.is_some()
        {
            let src_engine = self.source_player.clone().unwrap();
            let out_engine = self.video_player.clone().unwrap();
            let frac = self.image_compare_frac.clamp(0.0, 1.0);
            let cell = self.transform_box_cell.clone();
            let right_w = box_w * (1.0 - frac);
            let handle_x = box_w * frac;
            let app_play = app_for_player.clone();
            if self.image_compare_drag {
                let a_move = cx.entity().clone();
                let a_up = cx.entity().clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, _w, cx| {
                    let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                    a_move.update(cx, |this, cx| this.update_image_compare(pos, cx));
                });
                window.on_mouse_event(move |_ev: &MouseUpEvent, _phase, _w, cx| {
                    a_up.update(cx, |this, cx| {
                        this.image_compare_drag = false;
                        cx.notify();
                    });
                });
            }
            div()
                .id("vid-compare-box")
                .relative()
                .w(px(box_w))
                .h(px(box_h))
                .rounded(px(12.0))
                .overflow_hidden()
                .bg(rgb(10, 10, 12))
                .cursor_col_resize()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                        let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                        this.image_compare_drag = true;
                        this.update_image_compare(pos, cx);
                    }),
                )
                .child(
                    div().absolute().inset_0().child(
                        super::VideoPlayer::new("vid-compare-src", src_engine, box_w, box_h)
                            .poster(media.thumbnail_path.clone())
                            .rounded_corners(true)
                            .on_play_toggle(move |playing, _w, cx| {
                                app_play.update(cx, |this, cx| {
                                    this.set_video_playing(playing, cx);
                                });
                            }),
                    ),
                )
                .child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .h(px(box_h))
                        .w(px(right_w.max(0.0)))
                        .overflow_hidden()
                        .child(
                            div().absolute().right_0().top_0().child(
                                super::VideoPlayer::new(
                                    "vid-compare-out",
                                    out_engine,
                                    box_w,
                                    box_h,
                                )
                                .poster(media.thumbnail_path.clone())
                                .rounded_corners(true),
                            ),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left(px((handle_x - 1.0).max(0.0)))
                        .top_0()
                        .w(px(2.0))
                        .h(px(box_h))
                        .bg(rgb(255, 255, 255)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px((handle_x - 16.0).clamp(0.0, (box_w - 32.0).max(0.0))))
                        .top(px(((box_h - 32.0) * 0.5).max(0.0)))
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded_full()
                        .bg(rgba(255, 255, 255, 0.92))
                        .border_1()
                        .border_color(rgba(0, 0, 0, 0.15))
                        .shadow_sm()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(24, 24, 27))
                                .child("↔"),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(10.0))
                        .left(px(10.0))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded_full()
                        .bg(rgba(0, 0, 0, 0.55))
                        .text_size(px(11.0))
                        .text_color(rgb(255, 255, 255))
                        .child(t_or("compare.input", "Input")),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(10.0))
                        .right(px(10.0))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded_full()
                        .bg(rgba(0, 0, 0, 0.55))
                        .text_size(px(11.0))
                        .text_color(rgb(255, 255, 255))
                        .child(t_or("compare.output", "Output")),
                )
                .child(
                    canvas(
                        move |b, _w, _cx| {
                            cell.set((
                                f32::from(b.origin.x),
                                f32::from(b.origin.y),
                                f32::from(b.size.width),
                                f32::from(b.size.height),
                            ));
                        },
                        |_b, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element()
        } else if let Some(ref engine) = self.video_player {
            {
                let video_editing =
                    self.transform_edit_mode || self.trim_edit_mode || self.watermark_edit_mode;
                let pv: AnyElement = div()
                    .id("vid-player-frame-copy-wrap")
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _ev, _w, cx| {
                            this.copy_current_video_frame(cx);
                        }),
                    )
                    .child(
                        super::VideoPlayer::new(
                            "app-video-player",
                            engine.clone(),
                            box_w,
                            box_h,
                        )
                        .poster(media.thumbnail_path.clone())
                        .rounded_corners(!video_editing)
                        .on_play_toggle(move |playing, _w, cx| {
                            app_for_player.update(cx, |this, cx| {
                                this.set_video_playing(playing, cx);
                            });
                        }),
                    )
                    .into_any_element();
                // Fade the compressed output in over the compression
                // treatment's rectangle when it first appears.
                if let Some(ref out) = self.compression_output {
                    div()
                        .child(pv)
                        .with_animation(
                            ElementId::Name(
                                format!("out-fade-{}", out.temp_path.display()).into(),
                            ),
                            anim(450),
                            |el, delta| el.opacity(delta),
                        )
                        .into_any_element()
                } else {
                    pv
                }
            }
        } else if let Some(ref thumb) = media.thumbnail_path {
            let video_editing =
                self.transform_edit_mode || self.trim_edit_mode || self.watermark_edit_mode;
            div()
                .w(px(box_w))
                .h(px(box_h))
                .child(
                    Image::file(thumb.clone())
                        .w(box_w)
                        .h(box_h)
                        .object_fit(ImageFit::Contain)
                        .radius(if video_editing {
                            ImageRadius::None
                        } else {
                            ImageRadius::Md
                        }),
                )
                .into_any_element()
        } else {
            div()
                .w(px(box_w))
                .h(px(box_h))
                .rounded(px(12.0))
                .border_1()
                .border_color(panel_border)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    CompressoIcon::new(CompressoIconName::Video)
                        .size(48.0)
                        .color(primary),
                )
                .into_any_element()
        };

        let show_video_wm = !self.is_compressing
            && self.compression_output.is_none()
            // Never draw the watermark inside the transform editor.
            && !(self.transform_edit_mode && self.video_config.enable_transform)
            && (self.watermark_edit_mode
                || (self.video_config.enable_watermark && !self.video_show_original));
        let preview_box: AnyElement = if show_video_wm {
            match self.watermark_overlay(tokens, box_w, box_h, cx) {
                Some(overlay) => div()
                    .relative()
                    .child(preview_box)
                    .child(overlay)
                    .into_any_element(),
                None => preview_box,
            }
        } else {
            preview_box
        };

        if self.watermark_drag.is_some() {
            let app_move = cx.entity().clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, _w, cx| {
                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                app_move.update(cx, |this, cx| this.watermark_drag_move(pos, cx));
            });
            let app_up = cx.entity().clone();
            window.on_mouse_event(move |_ev: &MouseUpEvent, _phase, _w, cx| {
                app_up.update(cx, |this, cx| this.watermark_drag_end(cx));
            });
        }

        if self.crop_drag.is_some() {
            let app_move = cx.entity().clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, _phase, _w, cx| {
                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                app_move.update(cx, |this, cx| this.crop_drag_move(pos, cx));
            });
            let app_up = cx.entity().clone();
            window.on_mouse_event(move |_ev: &MouseUpEvent, _phase, _w, cx| {
                app_up.update(cx, |this, cx| this.crop_drag_end(cx));
            });
        }

        // Watermark time ranges ride the timeline's overlay track;
        // reconcile visibility here so direct `watermark_edit_mode = false`
        // assignments elsewhere also hide it (no-op when already in sync).
        self.sync_watermark_overlay_track(cx);

        let app_for_tl_play = cx.entity().clone();
        let app_for_tl_seek = cx.entity().clone();
        let app_for_tl_mute = cx.entity().clone();
        let mut timeline_el =
            super::VideoTimeline::new("app-video-timeline", self.timeline_state.clone())
                .on_seek(move |t, _w, cx| {
                    app_for_tl_seek.update(cx, |this, cx| {
                        this.seek_video(t, cx);
                    });
                })
                .on_mute_toggle(move |muted, _w, cx| {
                    app_for_tl_mute.update(cx, |this, cx| {
                        if let Some(ref player) = this.video_player {
                            player.set_muted(muted);
                        }
                        cx.notify();
                    });
                })
                .on_play_toggle(move |playing, _w, cx| {
                    app_for_tl_play.update(cx, |this, cx| {
                        this.set_video_playing(playing, cx);
                    });
                });
        if !is_audio_file_media
            && self.trim_edit_mode
            && self.compression_output.is_none()
            && self.video_config.enable_transform
            && self.video_config.has_transform()
        {
            let app_for_tf_toggle = cx.entity().clone();
            timeline_el = timeline_el.right_extra(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().h(px(14.0)).child(Divider::vertical()))
                    .child(
                        Switch::new("trim-show-transform-sw")
                            .size(crate::ui::SwitchSize::Xs)
                            .checked(self.trim_show_transform)
                            .on_change(move |v, _w, cx| {
                                app_for_tf_toggle.update(cx, |this, cx| {
                                    this.trim_show_transform = v;
                                    this.sync_video_player_transform();
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(muted)
                            .child(t_or("transform.showTransformations", "Show transformations")),
                    ),
            );
        }

        // Measure the preview flex area during paint (same canvas
        // pattern as the timeline track bounds) so the player box can
        // fill it on the next frame; refresh only on real size changes.
        let preview_cell = self.preview_area_cell.clone();
        let app_for_measure = cx.entity().clone();
        let preview_measurer = canvas(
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
        .h_full();

        let mut left_panel = div()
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
            .justify_between()
            .gap(px(12.0));
        // Animated bar collapse: header and timeline tween their
        // wrapper heights (measured natural heights) so the preview
        // area grows/shrinks smoothly instead of jumping. The header
        // belongs to the original file only (hidden during compression
        // and while the output is previewed); the timeline hides only
        // during compression and returns with the output preview.
        let header_h_cell = window
            .use_keyed_state(
                ElementId::Name("vid-header-h".into()),
                cx,
                |_w, _cx| Rc::new(Cell::new(36.0f32)),
            )
            .read(cx)
            .clone();
        let timeline_h_cell = window
            .use_keyed_state(
                ElementId::Name("vid-timeline-h".into()),
                cx,
                |_w, _cx| Rc::new(Cell::new(90.0f32)),
            )
            .read(cx)
            .clone();
        let bars_state = window.use_keyed_state(
            ElementId::Name("vid-bars-anim".into()),
            cx,
            |_w, _cx| BarsAnimState {
                header_visible: true,
                header_gen: 0,
                header_h: 36.0,
                header_animating: false,
                timeline_visible: true,
                timeline_gen: 0,
                timeline_h: 90.0,
                timeline_animating: false,
            },
        );
        let bs = *bars_state.read(cx);
        let want_header = !self.is_compressing
            && !self.transform_edit_mode
            && !self.trim_edit_mode
            && !self.watermark_edit_mode;
        // No timeline in the clips grid (it would ambiguously apply to
        // whichever clip); inside a single clip preview the timeline
        // belongs to that clip's player, like a single video.
        let want_timeline = !self.is_compressing
            && !self.transform_edit_mode
            && !(has_clips_output && self.previewing_clip_index.is_none());
        let header_h_nat = header_h_cell.get().max(1.0);
        let timeline_h_nat = timeline_h_cell.get().max(1.0);
        let cur_header_h = if bs.header_animating {
            bs.header_h
        } else if bs.header_visible {
            header_h_nat
        } else {
            0.0
        };
        let cur_timeline_h = if bs.timeline_animating {
            bs.timeline_h
        } else if bs.timeline_visible {
            timeline_h_nat
        } else {
            0.0
        };
        let header_flipped = bs.header_visible != want_header;
        let timeline_flipped = bs.timeline_visible != want_timeline;
        let header_gen = if header_flipped {
            bs.header_gen + 1
        } else {
            bs.header_gen
        };
        let timeline_gen = if timeline_flipped {
            bs.timeline_gen + 1
        } else {
            bs.timeline_gen
        };
        if header_flipped || timeline_flipped {
            bars_state.update(cx, |s, _cx| {
                if header_flipped {
                    s.header_visible = want_header;
                    s.header_gen = header_gen;
                    s.header_h = cur_header_h;
                    s.header_animating = true;
                }
                if timeline_flipped {
                    s.timeline_visible = want_timeline;
                    s.timeline_gen = timeline_gen;
                    if has_clips_output {
                        // Snap (no height animation) on clips grid↔preview
                        // transitions — animating the timeline height made
                        // the grid below it jitter/reflow every frame.
                        s.timeline_h = if want_timeline { timeline_h_nat } else { 0.0 };
                        s.timeline_animating = false;
                    } else {
                        s.timeline_h = cur_timeline_h;
                        s.timeline_animating = true;
                    }
                }
            });
            if header_flipped {
                spawn_bar_height_animator(
                    bars_state.clone(),
                    true,
                    header_gen,
                    cur_header_h,
                    if want_header { header_h_nat } else { 0.0 },
                    cx,
                );
            }
            if timeline_flipped && !has_clips_output {
                spawn_bar_height_animator(
                    bars_state.clone(),
                    false,
                    timeline_gen,
                    cur_timeline_h,
                    if want_timeline { timeline_h_nat } else { 0.0 },
                    cx,
                );
            }
        }
        let header_disp_h = if header_flipped {
            cur_header_h
        } else if bs.header_animating {
            bs.header_h
        } else if want_header {
            header_h_nat
        } else {
            0.0
        };
        let timeline_disp_h = if timeline_flipped && has_clips_output {
            if want_timeline { timeline_h_nat } else { 0.0 }
        } else if timeline_flipped {
            cur_timeline_h
        } else if bs.timeline_animating {
            bs.timeline_h
        } else if want_timeline {
            timeline_h_nat
        } else {
            0.0
        };
        // Measurers only learn the natural height while the bar is
        // fully shown and idle (never a partial mid-animation height).
        let make_bar_measurer = |cell: Rc<Cell<f32>>, active: bool| -> AnyElement {
            let app_ent = app.clone();
            canvas(
                move |b, _w, cx| {
                    let h = f32::from(b.size.height);
                    if active && h > 1.0 && (cell.get() - h).abs() > 0.5 {
                        cell.set(h);
                        app_ent.update(cx, |_this, cx| cx.notify());
                    }
                    b
                },
                |_b, _p, _w, _cx| {},
            )
            .absolute()
            .inset_0()
            .into_any_element()
        };
        // Unmount once fully collapsed (mount again on expand): a bar
        // kept mounted at height 0 can stay unpainted after the clip
        // reopens (gpui-fast paint culling keyed by element path).
        let mount_header = want_header || bs.header_animating || header_flipped;
        let header_resting_open = want_header && !bs.header_animating && !header_flipped;
        let mut header_wrapped = div()
            .relative()
            .flex_shrink_0()
            .w_full()
            .flex()
            .flex_col()
            .when(!header_resting_open, |d| {
                d.h(px(header_disp_h.max(0.0))).overflow_hidden()
            });
        if mount_header {
            header_wrapped = header_wrapped
                .child(left_header)
                .child(make_bar_measurer(
                    header_h_cell.clone(),
                    header_resting_open,
                ));
        }
        left_panel = left_panel.child(header_wrapped);
        left_panel = left_panel.child(
            div()
                .id("vid-preview-area")
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(preview_measurer)
                .child(preview_box),
        );
        let mount_timeline = want_timeline || bs.timeline_animating || timeline_flipped;
        let timeline_resting_open = want_timeline && !bs.timeline_animating && !timeline_flipped;
        let mut timeline_wrapped = div()
            .relative()
            .flex_shrink_0()
            .w_full()
            .flex()
            .flex_col()
            .min_h(px(0.0))
            .when(!timeline_resting_open, |d| {
                d.h(px(timeline_disp_h.max(0.0))).overflow_hidden()
            });
        if mount_timeline {
            timeline_wrapped = timeline_wrapped
                .child(timeline_el)
                .child(make_bar_measurer(
                    timeline_h_cell.clone(),
                    timeline_resting_open,
                ));
        }
        left_panel = left_panel.child(timeline_wrapped);

        // Tauri OutputOptions.tsx parity: target-size multi-attempt radio picker + "Replace saved file"
        if !self.is_compressing {
            if let Some(ref out) = self.compression_output {
                if out.output_options.len() >= 2 && out.clips.is_empty() {
                    let chosen_path = out
                        .preview_option
                        .as_ref()
                        .map(|p| p.file_path.clone())
                        .unwrap_or_else(|| out.temp_path.to_string_lossy().to_string());
                    let target_bytes = out.target_size_bytes;
                    let thumb_opt = media.thumbnail_path.clone();
                    let is_saving = self.is_saving_output;
                    let mut pills = div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.0));
                    for (idx, opt) in out.output_options.iter().enumerate() {
                        let is_chosen = opt.file_path == chosen_path;
                        let is_over = target_bytes.is_some_and(|tb| opt.size > tb);
                        let size_str = crate::core::paths::format_bytes(opt.size);
                        let status_str = if is_over {
                            t_or("outputOptions.overTarget", "Over target")
                        } else {
                            t_or("outputOptions.withinTarget", "Within target")
                        };
                        let opt_click = opt.clone();
                        let pill_bg = if is_chosen {
                            rgba(
                                (primary.to_rgb().r * 255.0) as u8,
                                (primary.to_rgb().g * 255.0) as u8,
                                (primary.to_rgb().b * 255.0) as u8,
                                0.12,
                            )
                        } else if tokens.dark {
                            rgba(255, 255, 255, 0.04)
                        } else {
                            rgba(0, 0, 0, 0.04)
                        };
                        let pill_border = if is_chosen {
                            primary
                        } else {
                            panel_border
                        };
                        let mut btn = div()
                            .id(ElementId::Name(format!("vid-out-opt-{idx}").into()))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .p(px(4.0))
                            .pr(px(12.0))
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(pill_border)
                            .bg(pill_bg)
                            .cursor_pointer();
                        if let Some(ref th) = thumb_opt {
                            btn = btn.child(
                                Image::file(th.clone())
                                    .w(32.0)
                                    .h(32.0)
                                    .object_fit(ImageFit::Cover)
                                    .radius(ImageRadius::Sm),
                            );
                        }
                        btn = btn
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(if is_chosen {
                                                FontWeight::MEDIUM
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if is_chosen { fg } else { muted })
                                            .child(size_str),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(if is_over {
                                                tokens.warning()
                                            } else {
                                                muted
                                            })
                                            .child(status_str),
                                    ),
                            )
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                if !is_saving {
                                    this.preview_output_option(opt_click.clone(), cx);
                                }
                            }));
                        pills = pills.child(btn);
                    }

                    let mut options_block = div()
                        .flex_shrink_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(muted)
                                .child(t_or("outputOptions.title", "Other outputs")),
                        )
                        .child(pills);

                    if out.saved_path.is_some() && out.preview_option.is_some() {
                        options_block = options_block.child(
                            Button::new("vid-out-opt-replace")
                                .size(ButtonSize::Xs)
                                .variant(ButtonVariant::Solid)
                                .color(ButtonColor::Primary)
                                .disabled(is_saving)
                                .label(t_or("outputOptions.replace", "Replace saved file"))
                                .on_click(cx.listener(|this, _ev, _w, cx| {
                                    this.replace_saved_output_with_preview(cx);
                                })),
                        );
                    }
                    left_panel = left_panel.child(options_block);
                }
            }
        }
        if !is_audio_file_media {
            let vid_tf_editing = self.transform_edit_mode && self.video_config.enable_transform;
            let vid_controls_h_cell = window
                .use_keyed_state(
                    ElementId::Name("vid-tf-controls-nat-h".into()),
                    cx,
                    |_w, _cx| Rc::new(Cell::new(0.0_f32)),
                )
                .read(cx)
                .clone();
            let vid_controls_h_write = vid_controls_h_cell.clone();
            let measured_vid_controls = div()
                .relative()
                .w_full()
                .child(self.render_video_transform_controls(tokens, max_w, cx))
                .child(
                    canvas(
                        move |b, _w, _cx| {
                            let h = f32::from(b.size.height);
                            if h > 1.0 {
                                vid_controls_h_write.set(h);
                            }
                        },
                        |_b, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                );
            let vid_controls_h_read = vid_controls_h_cell.clone();
            let vid_controls_wrap = div()
                .w_full()
                .overflow_hidden()
                .child(measured_vid_controls)
                .with_spring(
                    ElementId::Name("vid-tf-controls-slide".into()),
                    spring_to(SPRING_GENTLE, if vid_tf_editing { 1.0 } else { 0.0 }),
                    move |el, val| {
                        let p = val.clamp(0.0, 1.0);
                        let nat_h = vid_controls_h_read.get();
                        let h_ref = if nat_h > 1.0 { nat_h } else { 128.0 };
                        if !vid_tf_editing && p <= 0.002 {
                            el.h(px(0.0)).mt(px(0.0)).opacity(0.0).invisible()
                        } else if vid_tf_editing && (p - 1.0).abs() < 0.002 {
                            el.mt(px(12.0)).opacity(1.0)
                        } else {
                            el.h(px(h_ref * p)).mt(px(12.0 * p)).opacity(p)
                        }
                    },
                );
            left_panel = left_panel.child(vid_controls_wrap);
        }

        // -------------------------------------------------------------------
        // RIGHT PANEL: Output Settings + Tabs + Pinned Bottom Action Bar
        // -------------------------------------------------------------------
        let preset_options: Vec<SelectOption> = {
            let mut opts = vec![SelectOption::new("standard", "Standard")];
            let store = &self.settings_state.read(cx).presets_store;
            for p in &store.presets {
                if p.media_type == if is_audio_file_media { "audio" } else { "video" } {
                    opts.push(SelectOption::new(p.id.clone(), p.name.clone()));
                }
            }
            opts
        };
        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || (is_batch_ctx && self.batch.is_process_completed)
            || self.is_loading_media;
        let can_revert = self.preset_diverged();

        let a_preset = app.clone();
        let a_tabs = app.clone();
        let a_export = app.clone();
        let a_reconfigure = app.clone();
        // Top-right header actions (Tauri MediaConfig parity): export
        // contract dropdown, always available except while compressing;
        // reconfigure (redo) icon only after a completed compression.
        let mut header_actions = div().flex().flex_row().items_center().gap(px(6.0));
        if !self.is_compressing {
            // Tauri ExportContractButton parity: our Dropdown
            // component (bottom-end) with a terminal-icon trigger;
            // Save/Copy dispatch on pick.
            let a_export_save = a_export.clone();
            let a_export_copy = a_export.clone();
            header_actions = header_actions.child(
                Dropdown::new(
                    "vid-export-dd",
                    Tooltip::new(
                        "vid-export-tip",
                        t_or("contract.exportTooltip", "Export JSON contract"),
                        Button::new("vid-export-btn")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Light)
                            .radius(ButtonRadius::Full)
                            .icon_only()
                            .icon(CompressoIconName::Terminal, 18.0),
                    ),
                )
                .items(vec![
                    DropdownItem::new(
                        "save",
                        t_or("contract.saveFile", "Save contract as .json"),
                    )
                    .icon(CompressoIconName::Download),
                    DropdownItem::new(
                        "copy",
                        t_or("contract.copy", "Copy contract JSON"),
                    )
                    .icon(CompressoIconName::Copy),
                ])
                .on_action(move |key, _window, cx| {
                    let is_save: bool = key.as_ref() == "save";
                    let app = if is_save {
                        a_export_save.clone()
                    } else {
                        a_export_copy.clone()
                    };
                    app.update(cx, |this, cx| {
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
                    format!(
                        "{} (⌘⇧R)",
                        t_or("compression.reconfigure", "Reconfigure")
                    )
                };
                header_actions = header_actions.child(Tooltip::new(
                    "vid-reconfigure-tip",
                    redo_tip,
                    Button::new("vid-reconfigure-btn")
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
        let _ = a_reconfigure;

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
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                Select::new("vid-preset-select", preset_options)
                                    .trigger_prefix(t_or("presets.label", "Preset:"))
                                    .selected_value(self.preset_applied_id.clone())
                                    .disabled(inputs_disabled)
                                    .on_change(move |v: SharedString, _w, cx| {
                                        a_preset.update(cx, |this, cx| {
                                            this.apply_video_preset(&v, cx);
                                        });
                                    }),
                            ),
                    )
                    .child({
                        // Physics-based spring width reveal (Tauri PresetSelector
                        // parity): the 6px gap lives inside `actions_row` (`pl(6)`)
                        // so width smoothly springs all the way to 0px with zero
                        // end-of-exit gap snap.
                        let natural_w_cell = window.use_keyed_state(
                            ElementId::Name("vid-preset-actions-w".into()),
                            cx,
                            |_w, _cx| Rc::new(Cell::new(0.0_f32)),
                        );
                        let w_cell = natural_w_cell.read(cx).clone();
                        let fallback_w: f32 = if self.preset_applied_id != "standard" {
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
                        if self.preset_applied_id != "standard" {
                            let upd_tip = crate::i18n::t_fmt(
                                "presets.update",
                                "Update \"{{name}}\"",
                                &[("name", cfg.preset_name.as_str())],
                            );
                            actions_row = actions_row.child(div().flex_none().child(Tooltip::new(
                                "vid-preset-update-tip",
                                upd_tip,
                                Button::new("vid-preset-update")
                                    .size(ButtonSize::Md)
                                    .variant(ButtonVariant::Solid)
                                    .color(ButtonColor::Primary)
                                    .icon_only()
                                    .icon(CompressoIconName::Tick, 18.0)
                                    .disabled(inputs_disabled)
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.update_current_preset(cx);
                                    })),
                            )));
                        }
                        actions_row = actions_row
                            .child(div().flex_none().child(Tooltip::new(
                                "vid-preset-save-tip",
                                t_or("presets.saveAsNew", "Save as New Preset"),
                                Button::new("vid-preset-save")
                                    .size(ButtonSize::Md)
                                    .variant(ButtonVariant::Solid)
                                    .color(ButtonColor::Primary)
                                    .icon_only()
                                    .icon(CompressoIconName::Plus, 18.0)
                                    .disabled(inputs_disabled)
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.preset_save_open = true;
                                        cx.notify();
                                    })),
                            )))
                            .child(div().flex_none().child(Tooltip::new(
                                "vid-preset-revert-tip",
                                t_or("presets.revert", "Revert"),
                                Button::new("vid-preset-revert")
                                    .size(ButtonSize::Md)
                                    .variant(ButtonVariant::Solid)
                                    .color(ButtonColor::Default)
                                    .icon_only()
                                    .icon(CompressoIconName::Redo, 18.0)
                                    .disabled(inputs_disabled)
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.revert_preset(cx);
                                    })),
                            )));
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
                                ElementId::Name("vid-preset-actions-spring".into()),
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
                    "vid-settings-tabs",
                    if is_audio_file_media {
                        vec![
                            TabItem::new("audio", t_or("outputSettings.tabs.audio", "Audio")),
                            TabItem::new("others", t_or("outputSettings.tabs.others", "Others")),
                        ]
                    } else {
                        vec![
                            TabItem::new("video", t_or("outputSettings.tabs.video", "Video")),
                            TabItem::new("audio", t_or("outputSettings.tabs.audio", "Audio")),
                            TabItem::new("others", t_or("outputSettings.tabs.others", "Others")),
                        ]
                    },
                )
                .full_width()
                .selected_key(if is_audio_file_media
                    && self.video_settings_tab.as_ref() == "video"
                {
                    SharedString::from("audio")
                } else {
                    self.video_settings_tab.clone()
                })
                .on_change(move |k: SharedString, _w, cx| {
                    a_tabs.update(cx, |this, cx| {
                        this.video_settings_tab = k;
                        cx.notify();
                    });
                }),
            );

        let effective_tab = if is_audio_file_media
            && self.video_settings_tab.as_ref() == "video"
        {
            "audio"
        } else {
            self.video_settings_tab.as_ref()
        };
        let settings_body = match effective_tab {
            "audio" if is_audio_file_media => {
                self.render_audio_file_tab(cfg, media, tokens, app.clone(), window, cx)
            }
            "audio" => self.render_video_audio_tab(cfg, media, tokens, app.clone(), window, cx),
            "others" => self.render_video_others_tab(cfg, media, tokens, app.clone(), window, cx),
            _ => self.render_video_main_tab(cfg, media, is_audio_out, tokens, app.clone(), window, cx),
        };

        let bottom_actions = self.render_bottom_action_bar(tokens, window, cx);

        let right_panel = div()
            .w(px(if viewport.0 < 1050.0 { 280.0 } else { 330.0 }))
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
                    .id("vid-settings-scroll")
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
            .child(left_panel)
            .child(right_panel);

        if Modal::should_mount("vid-full-info-modal", self.show_full_info, window, cx) {
            layout = layout.child(self.render_full_info_modal(media, tokens, app.clone(), window, cx));
        }
        if Modal::should_mount("vid-save-preset-modal", self.preset_save_open, window, cx) {
            layout = layout.child(self.render_preset_save_modal(tokens, app.clone(), window, cx));
        }

        layout.into_any_element()
    }

    /// Transform editor overlay for the preview area (Tauri
    /// MediaTransformer parity): the transformed still with a
    /// draggable crop rect, aspect-ratio chips, rotate/flip/expand
    /// toolbar, and the straighten slider. The still is rendered by
    /// FFmpeg with the engine's filter order (no crop baked in);
    /// the crop is an overlay in displayed-frame fractions.
    fn render_video_transform_canvas(
        &self,
        media: &ProbedMedia,
        max_size: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use super::video_ui_config::CropFractions;

        let cfg = &self.video_config;
        let src_dims = (
            media.width.unwrap_or(1280),
            media.height.unwrap_or(720),
        );
        let (dw, dh) = super::image_transform::warped_canvas_size(
            src_dims.0 as f32,
            src_dims.1 as f32,
            self.img_tf_anim_rotate,
            cfg.straighten as f32,
        );
        let scale = (max_size.0 / dw.max(1.0))
            .min(max_size.1.max(80.0) / dh.max(1.0))
            .max(0.01);
        let box_w = (dw * scale).max(40.0);
        let box_h = (dh * scale).max(40.0);
        let zoom = self.img_tf_zoom.clamp(1.0, 4.0);
        let view_w = box_w * zoom;
        let view_h = box_h * zoom;
        let crop = cfg.crop.unwrap_or(CropFractions::full());
        // Keep the zoomed frame stationary while dragging crop handles.
        let view_off_x = if zoom > 1.001 {
            ((box_w - view_w) * 0.5 + self.img_tf_pan.0).clamp(box_w - view_w, 0.0)
        } else {
            0.0
        };
        let view_off_y = if zoom > 1.001 {
            ((box_h - view_h) * 0.5 + self.img_tf_pan.1).clamp(box_h - view_h, 0.0)
        } else {
            0.0
        };
        let (cx0, cy0) = (crop.left * view_w as f64, crop.top * view_h as f64);
        let (cw, ch) = (crop.width * view_w as f64, crop.height * view_h as f64);
        let dim_bg = rgba(0, 0, 0, 0.45);

        let sync_render = self
            .img_tf_render
            .clone()
            .or_else(|| self.img_decoded.as_ref().map(|d| d.full_render.clone()))
            .or_else(|| {
                self.video_player
                    .as_ref()
                    .and_then(|p| p.latest_frame())
                    .map(|f| f.image)
            });
        let fallback_path = self
            .transform_still_path
            .clone()
            .or_else(|| media.thumbnail_path.clone());
        let cell = self.transform_box_cell.clone();
        let mut inner = div()
            .relative()
            .left(px(view_off_x))
            .top(px(view_off_y))
            .w(px(view_w))
            .h(px(view_h))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                this.crop_drag_start(pos, cx);
            }));
        if let Some(render_img) = sync_render {
            inner = inner.child(
                Image::render_image(render_img)
                    .w(view_w)
                    .h(view_h)
                    .object_fit(ImageFit::Contain)
                    .radius(ImageRadius::None),
            );
        } else if let Some(ref path) = fallback_path {
            inner = inner.child(
                Image::file(path.clone())
                    .w(view_w)
                    .h(view_h)
                    .object_fit(ImageFit::Contain)
                    .radius(ImageRadius::None),
            );
        }
        // Dimmed area outside the crop.
        inner = inner
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .w(px(view_w))
                    .h(px(cy0 as f32))
                    .bg(dim_bg),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px((cy0 + ch) as f32))
                    .w(px(view_w))
                    .h(px((view_h as f64 - cy0 - ch).max(0.0) as f32))
                    .bg(dim_bg),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(cy0 as f32))
                    .w(px(cx0 as f32))
                    .h(px(ch as f32))
                    .bg(dim_bg),
            )
            .child(
                div()
                    .absolute()
                    .left(px((cx0 + cw) as f32))
                    .top(px(cy0 as f32))
                    .w(px((view_w as f64 - cx0 - cw).max(0.0) as f32))
                    .h(px(ch as f32))
                    .bg(dim_bg),
            )
            // Crop border + thirds grid.
            .child(
                div()
                    .absolute()
                    .left(px(cx0 as f32))
                    .top(px(cy0 as f32))
                    .w(px(cw as f32))
                    .h(px(ch as f32))
                    .border_2()
                    .border_color(rgb(255, 255, 255)),
            )
            .child(
                div()
                    .absolute()
                    .left(px((cx0 + cw / 3.0) as f32))
                    .top(px(cy0 as f32))
                    .w(px(1.0))
                    .h(px(ch as f32))
                    .bg(rgba(255, 255, 255, 0.4)),
            )
            .child(
                div()
                    .absolute()
                    .left(px((cx0 + 2.0 * cw / 3.0) as f32))
                    .top(px(cy0 as f32))
                    .w(px(1.0))
                    .h(px(ch as f32))
                    .bg(rgba(255, 255, 255, 0.4)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(cx0 as f32))
                    .top(px((cy0 + ch / 3.0) as f32))
                    .w(px(cw as f32))
                    .h(px(1.0))
                    .bg(rgba(255, 255, 255, 0.4)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(cx0 as f32))
                    .top(px((cy0 + 2.0 * ch / 3.0) as f32))
                    .w(px(cw as f32))
                    .h(px(1.0))
                    .bg(rgba(255, 255, 255, 0.4)),
            );
        // Handle order: NW, N, NE, E, SE, S, SW, W — directional resize cursor per position.
        for (idx, (hx, hy)) in [
            (cx0, cy0),
            (cx0 + cw / 2.0, cy0),
            (cx0 + cw, cy0),
            (cx0 + cw, cy0 + ch / 2.0),
            (cx0 + cw, cy0 + ch),
            (cx0 + cw / 2.0, cy0 + ch),
            (cx0, cy0 + ch),
            (cx0, cy0 + ch / 2.0),
        ]
        .into_iter()
        .enumerate()
        {
            let mut handle = div()
                .absolute()
                .left(px((hx - 5.0) as f32))
                .top(px((hy - 5.0) as f32))
                .w(px(10.0))
                .h(px(10.0))
                .rounded(px(2.0))
                .bg(rgb(255, 255, 255));
            handle = match idx {
                0 | 4 => handle.cursor_nwse_resize(),
                2 | 6 => handle.cursor_nesw_resize(),
                1 | 5 => handle.cursor_ns_resize(),
                _ => handle.cursor_ew_resize(),
            };
            inner = inner.child(handle);
        }
        inner = inner.child(
            canvas(
                move |b, _w, _cx| {
                    cell.set((
                        f32::from(b.origin.x),
                        f32::from(b.origin.y),
                        f32::from(b.size.width),
                        f32::from(b.size.height),
                    ));
                    b
                },
                |_b, _p, _w, _cx| {},
            )
            .absolute()
            .inset_0(),
        );
        div()
            .id("vid-transform-box")
            .relative()
            .w(px(box_w))
            .h(px(box_h))
            .overflow_hidden()
            .bg(rgb(18, 18, 22))
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollEvent, _w, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(p) => p.y * 24.0,
                };
                if dy.abs() < 0.01 {
                    return;
                }
                let old_zoom = this.img_tf_zoom.clamp(1.0, 4.0);
                let factor = (1.0 + dy * 0.004).clamp(0.85, 1.18);
                let next_zoom = (old_zoom * factor).clamp(1.0, 4.0);
                if (next_zoom - old_zoom).abs() < 0.0005 {
                    return;
                }
                let ratio = (old_zoom / next_zoom) as f64;
                let cur = this.video_config.crop.unwrap_or(CropFractions::full());
                let cx_f = cur.left + cur.width * 0.5;
                let cy_f = cur.top + cur.height * 0.5;
                let new_w = (cur.width * ratio).clamp(0.05, 1.0);
                let new_h = (cur.height * ratio).clamp(0.05, 1.0);
                let new_left = (cx_f - new_w * 0.5).clamp(0.0, (1.0 - new_w).max(0.0));
                let new_top = (cy_f - new_h * 0.5).clamp(0.0, (1.0 - new_h).max(0.0));
                this.video_config.crop = Some(CropFractions {
                    left: new_left,
                    top: new_top,
                    width: new_w,
                    height: new_h,
                });
                if let Some(src) = this.source_dims() {
                    this.video_config.sync_dimensions_from_crop(src);
                }
                this.img_tf_zoom = if next_zoom <= 1.01 { 1.0 } else { next_zoom };
                if this.img_tf_zoom <= 1.0 {
                    this.img_tf_pan = (0.0, 0.0);
                }
                cx.notify();
            }))
            .child(inner)
            .into_any_element()
    }

    fn render_video_transform_controls(
        &self,
        tokens: &ThemeTokens,
        max_w: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use super::video_ui_config::CropFractions;

        let border = tokens.border();
        let cfg = &self.video_config;
        let dis = self.is_compressing || self.compression_output.is_some();

        // Aspect-ratio chips (Free + locked shapes).
        let mut chips_row = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .justify_center()
            .gap(px(8.0));
        for (chip_id, chip_label, ratio) in [
            ("vid-tf-aspect-free", t_or("transform.free", "Free"), None),
            ("vid-tf-aspect-1-1", "1:1", Some("1:1")),
            ("vid-tf-aspect-4-5", "4:5", Some("4:5")),
            ("vid-tf-aspect-9-16", "9:16", Some("9:16")),
            ("vid-tf-aspect-16-9", "16:9", Some("16:9")),
            ("vid-tf-aspect-4-3", "4:3", Some("4:3")),
        ] {
            let is_active = cfg.crop_aspect.as_deref() == ratio;
            let mut chip_btn = Button::new(chip_id)
                .size(ButtonSize::Xs)
                .min_w(0.0)
                .label(chip_label)
                .disabled(dis)
                .on_click(cx.listener(move |this, _ev, _w, cx| {
                    this.video_config.crop_aspect = ratio.map(str::to_string);
                    if let Some(src) = this.source_dims() {
                        let crop = this.video_config.fitted_crop_for_current_state(src);
                        this.video_config.crop = Some(crop);
                        this.video_config.sync_dimensions_from_crop(src);
                    }
                    cx.notify();
                }));
            chip_btn = if is_active {
                chip_btn
                    .variant(ButtonVariant::Solid)
                    .color(ButtonColor::Primary)
            } else {
                chip_btn
                    .variant(ButtonVariant::Flat)
                    .color(ButtonColor::Default)
            };
            chips_row = chips_row.child(chip_btn);
        }

        let sep = || div().w(px(1.0)).h(px(20.0)).bg(border);
        let toolbar = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(Tooltip::new(
                "vid-tf-rotate-tip",
                t_or("transform.rotateLeft", "Rotate Left"),
                Button::new("vid-tf-rotate")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::RotateLeft, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.video_config.rotate_deg =
                            (this.video_config.rotate_deg + 270) % 360;
                        this.animate_video_transform_spring(-90.0, cx);
                        cx.notify();
                    })),
            ))
            .child(sep())
            .child(Tooltip::new(
                "vid-tf-flipv-tip",
                t_or("transform.flipVertical", "Flip Vertical"),
                Button::new("vid-tf-flipv")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::FlipVertical, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.video_config.flip_v = !this.video_config.flip_v;
                        if this.video_config.straighten.abs() > 0.01 {
                            this.video_config.straighten = -this.video_config.straighten;
                        }
                        this.animate_video_transform_spring(0.0, cx);
                        cx.notify();
                    })),
            ))
            .child(sep())
            .child(Tooltip::new(
                "vid-tf-fliph-tip",
                t_or("transform.flipHorizontal", "Flip Horizontal"),
                Button::new("vid-tf-fliph")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::FlipHorizontal, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.video_config.flip_h = !this.video_config.flip_h;
                        if this.video_config.straighten.abs() > 0.01 {
                            this.video_config.straighten = -this.video_config.straighten;
                        }
                        this.animate_video_transform_spring(0.0, cx);
                        cx.notify();
                    })),
            ))
            .child(sep())
            .child(Tooltip::new(
                "vid-tf-reset-zoom-tip",
                t_or("transform.resetZoom", "Reset Zoom"),
                Button::new("vid-tf-reset-zoom")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::Zoom, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        let old_zoom = this.img_tf_zoom.clamp(1.0, 4.0);
                        if old_zoom > 1.001 {
                            let cur = this.video_config.crop.unwrap_or(CropFractions::full());
                            let cx_f = cur.left + cur.width * 0.5;
                            let cy_f = cur.top + cur.height * 0.5;
                            let new_w = (cur.width * old_zoom as f64).clamp(0.05, 1.0);
                            let new_h = (cur.height * old_zoom as f64).clamp(0.05, 1.0);
                            let new_left = (cx_f - new_w * 0.5).clamp(0.0, (1.0 - new_w).max(0.0));
                            let new_top = (cy_f - new_h * 0.5).clamp(0.0, (1.0 - new_h).max(0.0));
                            this.video_config.crop = Some(CropFractions {
                                left: new_left,
                                top: new_top,
                                width: new_w,
                                height: new_h,
                            });
                            if let Some(src) = this.source_dims() {
                                this.video_config.sync_dimensions_from_crop(src);
                            }
                        }
                        this.img_tf_zoom = 1.0;
                        this.img_tf_pan = (0.0, 0.0);
                        cx.notify();
                    })),
            ))
            .child(sep())
            .child(Tooltip::new(
                "vid-tf-expand-tip",
                t_or("transform.expand", "Expand"),
                Button::new("vid-tf-expand")
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::Expand, 20.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        if let Some(src) = this.source_dims() {
                            this.video_config.crop =
                                Some(this.video_config.fitted_crop_for_current_state(src));
                            this.video_config.sync_dimensions_from_crop(src);
                        }
                        cx.notify();
                    })),
            ));

        let straighten = cfg.straighten;
        let straighten_text = if (straighten - straighten.round()).abs() < 0.001 {
            format!("{}\u{00b0}", straighten.round() as i64)
        } else {
            format!("{:.1}\u{00b0}", straighten)
        };
        let a_straighten = cx.entity().clone();
        let mut slider_row = div()
            .w(px(288.0))
            .max_w(px(max_w))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(
                div().flex_1().min_w(px(0.0)).child(
                    Slider::new("vid-tf-straighten")
                        .label(t_or("transform.straighten", "Straighten"))
                        .min(-45.0)
                        .max(45.0)
                        .step(0.1)
                        .origin(0.0)
                        .reset_value(0.0)
                        .value(straighten)
                        .disabled(dis)
                        .value_text(straighten_text)
                        .on_change(move |v, _w, cx| {
                            a_straighten.update(cx, |this, cx| {
                                let clamped = v.clamp(-45.0, 45.0);
                                this.video_config.straighten = clamped;
                                if let Some(src) = this.source_dims() {
                                    this.video_config.crop =
                                        Some(this.video_config.fitted_crop_for_current_state(src));
                                }
                                this.render_transform_preview(cx);
                                cx.notify();
                            });
                        }),
                ),
            );
        if straighten.abs() >= 0.05 {
            slider_row = slider_row.child(Tooltip::new(
                "vid-tf-straighten-reset-tip",
                t_or("common.reset", "Reset"),
                Button::new("vid-tf-straighten-reset")
                    .size(ButtonSize::Xs)
                    .variant(ButtonVariant::Light)
                    .icon_only()
                    .icon(CompressoIconName::Cross, 14.0)
                    .disabled(dis)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.video_config.straighten = 0.0;
                        if let Some(src) = this.source_dims() {
                            this.video_config.crop =
                                Some(this.video_config.fitted_crop_for_current_state(src));
                        }
                        this.render_transform_preview(cx);
                        cx.notify();
                    })),
            ));
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.0))
            .child(chips_row)
            .child(toolbar)
            .child(slider_row)
            .into_any_element()
    }

    fn render_quality_target_card(
        &self,
        cfg: &VideoUiConfig,
        media: &ProbedMedia,
        is_audio_out: bool,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let is_batch_audio = self.media.len() > 1 && self.batch.selected_media_index.is_none() && matches!(media.kind, crate::core::probe::MediaKind::Audio);
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || (is_batch_ctx && self.batch.is_process_completed)
            || self.is_loading_media;
        let a_mode = app.clone();
        let a_lossless = app.clone();
        let a_qual = app.clone();
        let a_target = app.clone();

        // Tauri QualitySettings parity: Lossless ON unmounts the
        // quality slider + Low/Medium/High labels with a slide-down
        // animation (AnimatePresence + slideDownTransition); OFF
        // slides them back in. Same always-mounted/invisible
        // measurer pattern as setting_toggle_row, so the first
        // toggle animates too. The gap above the body is an animated
        // top margin (10px * expansion ratio), zero while collapsed.
        let qual_state = window.use_keyed_state(
            ElementId::Name("vid-quality-lossless-anim".into()),
            cx,
            |_w, _cx| RowAnimState {
                was_enabled: !cfg.lossless,
                gen: 0,
                h: 0.0,
                natural: 0.0,
                animating: false,
            },
        );
        let qst = *qual_state.read(cx);
        let is_gif = cfg.extension.eq_ignore_ascii_case("gif");
        let is_audio_mode =
            is_audio_out || matches!(media.kind, crate::core::probe::MediaKind::Audio);
        let resolved_audio_ext = cfg.resolved_extension(&media.extension);
        let audio_quality_disabled = is_audio_mode
            && (matches!(resolved_audio_ext.as_str(), "wav" | "flac")
                || (cfg.enable_audio_codec
                    && matches!(cfg.audio_codec.as_str(), "alac" | "pcm" | "flac"))
                || cfg.enable_audio_bitrate);
        let qual_expanded = is_audio_mode || !cfg.lossless;
        let qual_flipped = qst.was_enabled != qual_expanded;
        let qual_natural = qst.natural;
        let qual_cur = if qst.animating {
            qst.h
        } else if qst.was_enabled {
            qual_natural
        } else {
            0.0
        };
        if qual_flipped {
            let gen = qst.gen + 1;
            let can_animate = !(qual_expanded && qual_natural <= 0.0);
            qual_state.update(cx, |st, _cx| {
                st.was_enabled = qual_expanded;
                st.gen = gen;
                st.h = qual_cur;
                st.animating = can_animate;
            });
            if can_animate {
                spawn_row_height_animator(
                    qual_state.clone(),
                    gen,
                    qual_cur,
                    if qual_expanded { qual_natural } else { 0.0 },
                    cx,
                );
            }
        }
        let qual_disp = if qual_flipped {
            qual_cur
        } else if qst.animating {
            qst.h
        } else if qual_expanded {
            qual_natural
        } else {
            0.0
        };
        let qual_gap = if qual_natural > 0.5 {
            10.0 * (qual_disp.max(0.0) / qual_natural).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let slider_body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                Slider::new("vid-quality-slider")
                    .label(t_or("quality.title", "Quality"))
                    .min(1.0)
                    .max(100.0)
                    .step(1.0)
                    .ticks(false)
                    .value((cfg.quality.max(1)) as f64)
                    .disabled(inputs_disabled || (!is_audio_mode && cfg.lossless) || audio_quality_disabled)
                    .value_text(format!("{:.0}%", cfg.quality))
                    .value_color(tokens.primary())
                    .on_change(move |v, _w, cx| {
                        a_qual.update(cx, |this, cx| {
                            if is_audio_mode || !this.video_cfg_mut(is_batch_audio).lossless {
                                this.video_cfg_mut(is_batch_audio).quality = v.round().clamp(0.0, 100.0) as u16;
                                cx.notify();
                            }
                        });
                    }),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(muted)
                    .child(t_or("svg.levels.low", "Low"))
                    .child(t_or("svg.levels.medium", "Medium"))
                    .child(t_or("svg.levels.high", "High")),
            );
        let qst_meas = qual_state.clone();
        let app_meas = cx.entity();
        let mut qual_body_div = div()
            .relative()
            .w_full()
            .child(slider_body)
            .child(
                canvas(
                    move |b, _w, cx| {
                        let h = f32::from(b.size.height);
                        if h > 1.0 {
                            let changed = qst_meas.update(cx, |st, _cx| {
                                if (st.natural - h).abs() > 0.5 {
                                    st.natural = h;
                                    true
                                } else {
                                    false
                                }
                            });
                            if changed {
                                app_meas.update(cx, |_app, cx| {
                                    cx.notify();
                                });
                            }
                        }
                        b
                    },
                    |_b, _p, _w, _cx| {},
                )
                .absolute()
                .inset_0(),
            );
        if qual_disp <= 0.0 {
            qual_body_div = qual_body_div.invisible();
        }
        let quality_panel = if is_audio_mode {
            let mut col = div().w_full().flex().flex_col().gap(px(6.0)).child(qual_body_div);
            if audio_quality_disabled {
                col = col.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(217, 119, 6))
                        .child(t_or(
                            "quality.unsupportedAudio",
                            "Quality slider is not used for lossless audio or custom bitrate.",
                        )),
                );
            }
            col.into_any_element()
        } else {
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            Switch::new("vid-lossless")
                                .checked(cfg.lossless)
                                .disabled(inputs_disabled)
                                .on_change(move |v, _w, cx| {
                                    a_lossless.update(cx, |this, cx| {
                                        this.video_cfg_mut(is_batch_audio).lossless = v;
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
                .child(
                    div()
                        .relative()
                        .w_full()
                        .mt(px(qual_gap))
                        .h(px(qual_disp.max(0.0)))
                        .overflow_hidden()
                        .child(qual_body_div),
                )
                .into_any_element()
        };

        // Target Size panel (Tauri TargetSize parity): no field
        // label (the tab says it), an MB/GB unit switch at the
        // field's right end, the minimum the plan can reach as the
        // input floor, and a live plan line ("Lowered to WxH at F
        // fps to fit within X MB.") computed from the pure planner.
        let a_unit = app.clone();
        let src_dims_opt: Option<(u32, u32)> = match (media.width, media.height) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => None,
        };
        let plan_dims_opt = cfg
            .displayed_dimensions(src_dims_opt)
            .map(|(w, h)| (w as f64, h as f64))
            .or_else(|| src_dims_opt.map(|(w, h)| (w as f64, h as f64)));
        let out_dur = {
            let mut d = media.duration_secs.unwrap_or(0.0);
            if cfg.enable_trim && cfg.trim_end_secs > cfg.trim_start_secs {
                d = cfg.trim_end_secs - cfg.trim_start_secs;
            }
            if cfg.enable_speed && cfg.speed > 0.0 {
                d /= cfg.speed.clamp(0.25, 4.0);
            }
            d
        };
        let plan_fps: Option<f64> = if cfg.enable_fps {
            let cf = cfg.fps as f64;
            Some(media.fps.map_or(cf, |sf| cf.min(sf)))
        } else {
            media.fps
        };
        let plan_codec: Option<String> = if cfg.enable_codec && cfg.codec != "default" {
            let public = if cfg.codec == "h265" { "hevc" } else { &cfg.codec };
            crate::core::contract::spec::video_codec_to_internal(public).map(str::to_string)
        } else if cfg.resolved_extension(&media.extension) == "webm" {
            Some("libvpx-vp9".to_string())
        } else {
            None
        };
        let plan_input = |target_mb: f64| crate::core::planning::VideoTargetSizeInput {
            target_size_in_mb: target_mb,
            duration_in_seconds: out_dur,
            width: plan_dims_opt.map(|d| d.0).unwrap_or(0.0),
            height: plan_dims_opt.map(|d| d.1).unwrap_or(0.0),
            fps: plan_fps,
            source_size_in_bytes: Some(media.size_bytes),
            source_duration_in_seconds: media.duration_secs,
            audio_track_count: if cfg.volume_pct == 0.0 || media.audio_codec.is_none() {
                0
            } else {
                1
            },
            audio_bitrate: if cfg.enable_audio_bitrate && cfg.volume_pct != 0.0 {
                Some(cfg.audio_bitrate_kbps)
            } else {
                None
            },
            video_codec: plan_codec.clone(),
            quality_size_in_bytes: None,
        };
        let plan_opt = if plan_dims_opt.is_some() && out_dur > 0.0 {
            Some(crate::core::planning::plan_video_target_size(&plan_input(
                cfg.target_size_mb,
            )))
        } else {
            None
        };
        let minimum_size_mb = plan_dims_opt
            .filter(|_| out_dur > 0.0)
            .map(|_| {
                let mp = crate::core::planning::plan_video_target_size(&plan_input(1.0));
                mp.minimum_size_in_mb.ceil().max(1.0)
            })
            .unwrap_or(1.0);
        if cfg.target_size_mb < minimum_size_mb {
            let app_raise = app.clone();
            cx.spawn(async move |this, cx| {
                let _ = app_raise.update(cx, |this, cx| {
                    if this.video_cfg_mut(is_batch_audio).target_size_mb < minimum_size_mb {
                        this.video_cfg_mut(is_batch_audio).target_size_mb = minimum_size_mb;
                    }
                    cx.notify();
                });
                let _ = this;
            })
            .detach();
        }
        let format_mb = |mb: f64| {
            if (mb - mb.round()).abs() < 0.001 {
                format!("{}", mb.round() as i64)
            } else {
                format!("{mb:.1}")
            }
        };
        let fmt_fps = |fps: f64| {
            if (fps - fps.round()).abs() < 0.001 {
                format!("{}", fps.round() as i64)
            } else {
                format!("{fps:.1}")
            }
        };
        // Audio target-size message (Tauri AudioCompression parity):
        // the planner's bitrate estimate, with lossless/too-small
        // warnings; a locked size cannot be edited until the format
        // or codec changes.
        let (audio_message, audio_size_locked, audio_is_warning): (
            Option<String>,
            bool,
            bool,
        ) = if is_audio_out {
            let ext = if cfg.extension == "same" {
                match media.extension.to_ascii_lowercase().as_str() {
                    "aac" | "m4b" => "m4a".to_string(),
                    "aiff" | "aif" => "wav".to_string(),
                    "oga" => "ogg".to_string(),
                    other
                        if matches!(
                            other,
                            "mp3" | "m4a" | "wav" | "flac" | "ogg" | "opus"
                        ) =>
                    {
                        other.to_string()
                    }
                    _ => "mp3".to_string(),
                }
            } else {
                cfg.extension.to_ascii_lowercase()
            };
            let codec_internal = if cfg.enable_audio_codec && cfg.audio_codec != "default" {
                crate::core::contract::spec::audio_codec_to_internal(&cfg.audio_codec)
                    .map(str::to_string)
            } else {
                None
            };
            let supported = crate::core::planning::supports_audio_target_size(
                &ext,
                codec_internal.as_deref(),
            );
            let channels = media
                .audio_tracks
                .first()
                .and_then(|t| if t.channels > 0 { Some(t.channels) } else { None });
            let plan = crate::core::planning::plan_audio_target_size(
                cfg.target_size_mb,
                out_dur,
                &ext,
                codec_internal.as_deref(),
                None,
                channels,
            );
            if !supported {
                (
                    Some(
                        t_or(
                            "targetSize.audioLossless",
                            "The selected audio format or codec cannot reach an arbitrary target size with bitrate control. Choose another format or codec, or compress by quality. Your selections will not be changed automatically.",
                        )
                        .to_string(),
                    ),
                    true,
                    true,
                )
            } else if plan.as_ref().is_some_and(|pl| pl.is_too_small) {
                (
                    Some(
                        t_or(
                            "targetSize.audioTooSmall",
                            "This target is too small for the selected audio format and duration. Increase the size or trim the recording.",
                        )
                        .to_string(),
                    ),
                    false,
                    true,
                )
            } else {
                (
                    plan.map(|pl| {
                        t_fmt(
                            "targetSize.audioEstimate",
                            "About {{bitrate}} kbps.",
                            &[("bitrate", &pl.bitrate.to_string())],
                        )
                    }),
                    false,
                    false,
                )
            }
        } else {
            (None, false, false)
        };
        let helper_text: String = if is_audio_out {
            audio_message.clone().unwrap_or_default()
        } else if let Some(plan) = &plan_opt {
            let fps_val = plan.fps.or(plan_fps).unwrap_or(30.0);
            if plan.is_resolution_lowered || plan.fps.is_some() {
                crate::i18n::t_fmt(
                    "targetSize.estimateLowered",
                    "Lowered to {{width}}\u{00d7}{{height}} at {{fps}} fps to fit within {{size}} MB.",
                    &[
                        ("width", &plan.dimensions[0].to_string()),
                        ("height", &plan.dimensions[1].to_string()),
                        ("fps", &fmt_fps(fps_val)),
                        ("size", &format_mb(cfg.target_size_mb)),
                    ],
                )
            } else {
                crate::i18n::t_fmt(
                    "targetSize.estimate",
                    "About {{width}}\u{00d7}{{height}} at {{fps}} fps, within {{size}} MB.",
                    &[
                        ("width", &plan.dimensions[0].to_string()),
                        ("height", &plan.dimensions[1].to_string()),
                        ("fps", &fmt_fps(fps_val)),
                        ("size", &format_mb(cfg.target_size_mb)),
                    ],
                )
            }
        } else {
            String::new()
        };
        let target_disabled = inputs_disabled || audio_size_locked || is_gif;
        let target_helper_text = if is_gif {
            t_or("targetSize.notForGif", "Target size is not supported for GIF output.").to_string()
        } else {
            helper_text
        };
        let target_is_warning = audio_is_warning || is_gif;
        let target_panel = if is_audio_mode {
            // Tauri AudioCompression parity: KB / MB unit switch (min 0.05 MB = 50 KB).
            let is_kb = self.target_size_unit_gb;
            let disp_val = if is_kb {
                cfg.target_size_mb * 1000.0
            } else {
                cfg.target_size_mb
            };
            let min_mb = minimum_size_mb.max(0.05);
            let min_disp = if is_kb { min_mb * 1000.0 } else { min_mb };
            let max_disp = if is_kb { 10000.0 * 1000.0 } else { 10000.0 };
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    StepperInput::new("vid-target-mb", disp_val)
                        .disabled(target_disabled)
                        .min_value(min_disp)
                        .max_value(max_disp)
                        .step(if is_kb { 10.0 } else { 0.1 })
                        .decimals(if is_kb { 0 } else { 2 })
                        .unit(
                            UnitSwitch::new("vid-target-unit", "KB", "MB", !is_kb)
                                .disabled(target_disabled)
                                .on_toggle(move |_w, cx| {
                                    a_unit.update(cx, |this, cx| {
                                        this.target_size_unit_gb = !this.target_size_unit_gb;
                                        cx.notify();
                                    });
                                }),
                        )
                        .on_change(move |v, _w, cx| {
                            a_target.update(cx, |this, cx| {
                                let mb = if is_kb { v / 1000.0 } else { v };
                                this.video_cfg_mut(is_batch_audio).target_size_mb =
                                    (mb * 1000.0).round() / 1000.0;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(if target_is_warning {
                            rgb(217, 119, 6)
                        } else {
                            muted
                        })
                        .child(target_helper_text),
                )
                .into_any_element()
        } else {
            let is_gb = self.target_size_unit_gb;
            let unit_scale = if is_gb { 1000.0 } else { 1.0 };
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    StepperInput::new("vid-target-mb", cfg.target_size_mb / unit_scale)
                        .disabled(target_disabled)
                        .min_value(minimum_size_mb / unit_scale)
                        .max_value(10000.0 / unit_scale)
                        .step(if is_gb { 0.1 } else { 1.0 })
                        .decimals(if is_gb { 2 } else { 1 })
                        .unit(
                            UnitSwitch::new("vid-target-unit", "MB", "GB", is_gb)
                                .disabled(target_disabled)
                                .on_toggle(move |_w, cx| {
                                    a_unit.update(cx, |this, cx| {
                                        this.target_size_unit_gb = !this.target_size_unit_gb;
                                        cx.notify();
                                    });
                                }),
                        )
                        .on_change(move |v, _w, cx| {
                            a_target.update(cx, |this, cx| {
                                this.video_cfg_mut(is_batch_audio).target_size_mb =
                                    (v * unit_scale * 10.0).round() / 10.0;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(if target_is_warning {
                            rgb(217, 119, 6)
                        } else {
                            muted
                        })
                        .child(target_helper_text),
                )
                .into_any_element()
        };

        let mode_idx = if cfg.mode == "targetSize" { 1 } else { 0 };
        let quality_card = div()
            .w_full()
            .p(px(12.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(border)
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div().w_full().flex().justify_center().child(
                    GlidingToggle::new(
                        "vid-mode-toggle",
                        vec![
                            GlidingToggleOption::text("quality", "Quality"),
                            GlidingToggleOption::text("targetSize", "Target Size"),
                        ],
                    )
                    .value(cfg.mode.clone())
                            .disabled(inputs_disabled)
                    .on_change(move |v, _w, cx| {
                        a_mode.update(cx, |this, cx| {
                            this.video_cfg_mut(is_batch_audio).mode = v.to_string();
                            cx.notify();
                        });
                    }),
                ),
            )
            .child(SlidingPanels::new(
                "vid-mode-panels",
                mode_idx,
                vec![quality_panel, target_panel],
            ));

        quality_card.into_any_element()
    }

    pub(crate) fn render_video_main_tab(
        &self,
        cfg: &VideoUiConfig,
        media: &ProbedMedia,
        is_audio_out: bool,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        // Tauri shouldDisableInput parity: nothing is editable while
        // compressing or after completion (until Reconfigure).
        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || (is_batch_ctx && self.batch.is_process_completed)
            || self.is_loading_media;
        let is_gif_out = cfg.extension.eq_ignore_ascii_case("gif");
        let dis_video = inputs_disabled || is_audio_out;
        let dis_codec = dis_video || is_gif_out;

        let quality_card =
            self.render_quality_target_card(cfg, media, is_audio_out, tokens, app.clone(), window, cx);

        let video_only_opacity = if is_audio_out { 0.45 } else { 1.0 };

        let a_c1 = app.clone();
        let a_c2 = app.clone();
        let codec_container = cfg.resolved_extension(&media.extension);
        let mut codec_options: Vec<SelectOption> = vec![
            SelectOption::new("default", t_or("codecs.default", "Default"))
                .description(t_or(
                    "codecs.defaultDescription",
                    "Default codec for the selected container",
                )),
        ];
        for (val, name, desc_key, desc_fallback) in [
            ("h264", "H.264 (AVC)", "codecs.video.libx264", "Most compatible, good quality"),
            ("h265", "H.265 (HEVC)", "codecs.video.libx265", "Better compression, newer standard"),
            ("vp9", "VP9", "codecs.video.libvpx_vp9", "Open-source, great for web"),
            ("av1", "AV1", "codecs.video.libaom_av1", "Best compression, slower"),
            ("mpeg4", "MPEG-4", "codecs.video.mpeg4", "Legacy codec, wide support"),
        ] {
            let public = if val == "h265" { "hevc" } else { val };
            if crate::core::contract::spec::is_video_codec_compatible(public, &codec_container) {
                codec_options.push(
                    SelectOption::new(val, name).description(t_or(desc_key, desc_fallback)),
                );
            }
        }
        let codec_selected = if cfg.enable_codec
            && codec_options.iter().any(|o| o.value == cfg.codec.as_str())
        {
            cfg.codec.clone()
        } else {
            "default".to_string()
        };
        let codec_section = setting_toggle_row(
            window,
            cx,
            "vid-sec-codec",
            "Codec",
            cfg.enable_codec,
            dis_codec,
            tokens,
            move |v, _w, cx| {
                a_c1.update(cx, |this, cx| {
                    this.video_config.enable_codec = v;
                    cx.notify();
                });
            },
            Select::new("vid-codec-sel", codec_options)
            .selected_value(codec_selected)
            .disabled(dis_codec)
            .on_change(move |v, _w, cx| {
                a_c2.update(cx, |this, cx| {
                    this.video_config.codec = v.to_string();
                    cx.notify();
                });
            })
            .into_any_element(),
        );

        // HDR Boost / Remove HDR (Tauri DynamicRange parity): shown
        // only when the probe classified the source's dynamic range.
        // SDR sources can be boosted (with an intensity slider),
        // HDR sources converted to SDR; the row is disabled with an
        // explanation when the output cannot hold/never gains HDR.
        let a_hdr = app.clone();
        let a_hdr_intensity = app.clone();
        let hdr_section: Option<AnyElement> = media.dynamic_range_info.as_ref().map(|info| {
            use crate::core::image_dynamic_range::{
                DynamicRange as DrRange, ImageDynamicRangeConfig, ImageDynamicRangeMode,
            };
            let container = cfg.resolved_extension(&media.extension);
            let codec_internal = if cfg.enable_codec {
                let public = if cfg.codec == "h265" { "hevc" } else { &cfg.codec };
                crate::core::contract::spec::video_codec_to_internal(public)
                    .map(str::to_string)
            } else {
                None
            };
            let can_hold_hdr = matches!(container.as_str(), "mp4" | "mov" | "mkv" | "webm" | "ts")
                && match &codec_internal {
                    None => true,
                    Some(c) => crate::core::video_dynamic_range::carries_hdr(c, &container),
                };
            let is_lossless_out = cfg.lossless && cfg.mode != "targetSize";
            let mode_opt = match info.dynamic_range {
                DrRange::Sdr => Some(ImageDynamicRangeMode::Boost),
                DrRange::Hdr => Some(ImageDynamicRangeMode::Sdr),
                DrRange::Unknown => None,
            };
            let is_sdr_only =
                mode_opt == Some(ImageDynamicRangeMode::Sdr) && !can_hold_hdr && !is_lossless_out;
            let boost_limit: Option<&'static str> = if mode_opt == Some(ImageDynamicRangeMode::Boost) && !can_hold_hdr {
                Some("dynamicRange.videoBoostFormats")
            } else if mode_opt == Some(ImageDynamicRangeMode::Boost) && is_lossless_out {
                Some("dynamicRange.videoBoostLossless")
            } else {
                None
            };
            match mode_opt {
                None => div()
                    .w_full()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(t_or(
                        "dynamicRange.videoUnknown",
                        "The video's dynamic range could not be determined.",
                    ))
                    .into_any_element(),
                Some(mode) => {
                    let stored_intensity = cfg
                        .dynamic_range
                        .as_ref()
                        .map(|d| d.intensity)
                        .unwrap_or(2.0)
                        .clamp(1.0, 8.0);
                    let enabled = is_sdr_only
                        || (boost_limit.is_none()
                            && cfg
                                .dynamic_range
                                .as_ref()
                                .map(|d| d.mode)
                                == Some(mode));
                    let switch_disabled = dis_video || is_sdr_only || boost_limit.is_some();
                    let info_text: Option<&'static str> = if is_sdr_only {
                        Some(t_or(
                            "dynamicRange.videoSdrOnly",
                            "This format or codec cannot store HDR, so the video will be converted to SDR.",
                        ))
                    } else if let Some(key) = boost_limit {
                        Some(match key {
                            "dynamicRange.videoBoostLossless" => t_or(
                                "dynamicRange.videoBoostLossless",
                                "HDR Boost is not available with lossless compression.",
                            ),
                            _ => t_or(
                                "dynamicRange.videoBoostFormats",
                                "HDR Boost is only available for MP4, MOV, MKV, WebM, and TS videos that use the H.265, VP9, or AV1 codec.",
                            ),
                        })
                    } else {
                        None
                    };
                    let label = if mode == ImageDynamicRangeMode::Boost {
                        t_or("dynamicRange.boost", "HDR Boost")
                    } else {
                        t_or("dynamicRange.convert", "Remove HDR")
                    };
                    let mut info_tip = InfoTooltip::new("vid-hdr-info");
                    if let Some(text) = info_text {
                        info_tip = info_tip.content(text);
                    }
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
                                    Switch::new("vid-hdr-toggle")
                                        .checked(enabled)
                                        .disabled(switch_disabled)
                                        .on_change(move |v, _w, cx| {
                                            a_hdr.update(cx, |this, cx| {
                                                let intensity = this
                                                    .video_config
                                                    .dynamic_range
                                                    .as_ref()
                                                    .map(|d| d.intensity)
                                                    .unwrap_or(2.0)
                                                    .clamp(1.0, 8.0);
                                                this.video_config.dynamic_range =
                                                    Some(ImageDynamicRangeConfig {
                                                        mode: if v {
                                                            mode
                                                        } else {
                                                            ImageDynamicRangeMode::Original
                                                        },
                                                        intensity,
                                                    });
                                                cx.notify();
                                            });
                                        }),
                                )
                                .child(div().text_size(px(13.0)).text_color(fg).child(label))
                                .when(info_text.is_some(), |row| row.child(info_tip)),
                        );
                    // Intensity slider collapses/expands with the same
                    // animated-height machinery as every other section
                    // (it previously popped in conditionally).
                    let hdr_expanded = enabled && mode == ImageDynamicRangeMode::Boost;
                    let hdr_state = window.use_keyed_state(
                        ElementId::Name("vid-hdr-intensity-anim".into()),
                        cx,
                        |_w, _cx| RowAnimState {
                            was_enabled: hdr_expanded,
                            gen: 0,
                            h: 0.0,
                            natural: 0.0,
                            animating: false,
                        },
                    );
                    let hst = *hdr_state.read(cx);
                    let h_flipped = hst.was_enabled != hdr_expanded;
                    let h_nat = if hst.natural > 8.5 { hst.natural } else { 0.0 };
                    let h_cur = if hst.animating {
                        hst.h
                    } else if hst.was_enabled {
                        h_nat
                    } else {
                        0.0
                    };
                    if h_flipped {
                        let gen = hst.gen + 1;
                        let can_animate = !(hdr_expanded && h_nat <= 0.0);
                        hdr_state.update(cx, |st, _cx| {
                            st.was_enabled = hdr_expanded;
                            st.gen = gen;
                            st.h = h_cur;
                            st.animating = can_animate;
                        });
                        if can_animate {
                            spawn_row_height_animator(
                                hdr_state.clone(),
                                gen,
                                h_cur,
                                if hdr_expanded { h_nat } else { 0.0 },
                                cx,
                            );
                        }
                    }
                    let h_disp = if h_flipped {
                        h_cur
                    } else if hst.animating {
                        hst.h
                    } else if hdr_expanded {
                        h_nat
                    } else {
                        0.0
                    };
                    let h_gap = if h_nat > 0.5 {
                        12.0 * (h_disp.max(0.0) / h_nat).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let hst_meas = hdr_state.clone();
                    let app_meas_hdr = cx.entity();
                    let mut hdr_body = div()
                        .relative()
                        .w_full()
                        .mb(px(8.0))
                        .child(
                            Slider::new("vid-hdr-intensity")
                                .label(t_or("dynamicRange.intensity", "Intensity"))
                                .min(1.0)
                                .max(crate::core::image_dynamic_range::MAX_BOOST_INTENSITY as f64)
                                .step(0.1)
                                .ticks(false)
                                .value(stored_intensity as f64)
                                .disabled(dis_video)
                                .value_text(format!("{stored_intensity:.1}\u{00d7}"))
                                .on_change(move |v, _w, cx| {
                                    a_hdr_intensity.update(cx, |this, cx| {
                                        this.video_config.dynamic_range =
                                            Some(ImageDynamicRangeConfig {
                                                mode: ImageDynamicRangeMode::Boost,
                                                intensity: v.clamp(1.0, 8.0) as f32,
                                            });
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            canvas(
                                move |b, _w, cx| {
                                    let h = f32::from(b.size.height);
                                    if h > 1.0 {
                                        let changed = hst_meas.update(cx, |st, _cx| {
                                            if (st.natural - h).abs() > 0.5 {
                                                st.natural = h;
                                                true
                                            } else {
                                                false
                                            }
                                        });
                                        if changed {
                                            app_meas_hdr.update(cx, |_app, cx| {
                                                cx.notify();
                                            });
                                        }
                                    }
                                    b
                                },
                                |_b, _p, _w, _cx| {},
                            )
                            .absolute()
                            .inset_0(),
                        );
                    if h_disp <= 0.0 {
                        hdr_body = hdr_body.invisible();
                    }
                    col = col.child(
                        div()
                            .relative()
                            .w_full()
                            .mt(px(h_gap))
                            .h(px(h_disp.max(0.0)))
                            .overflow_hidden()
                            .child(hdr_body),
                    );
                    col.into_any_element()
                }
            }
        });
        let hdr_present = hdr_section.is_some();

        let a_r1 = app.clone();

        let source_dims: Option<(u32, u32)> = match (media.width, media.height) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => None,
        };
        let shown_dims = cfg.displayed_dimensions(source_dims);
        let (disp_w, disp_h) = shown_dims.unwrap_or((0, 0));
        let can_revert_dims =
            cfg.enable_dimensions && !cfg.is_original_dimensions(source_dims) && !dis_video;
        // Tauri Dimensions parity: the revert button is always in
        // the layout but fully invisible (and inert) unless custom
        // dimensions are on and differ from the original — a merely
        // disabled button still showed the icon while Resolution was
        // off.
        let revert_btn = Tooltip::new(
            "vid-res-revert-tip",
            t_or("dimensions.revert", "Revert to original resolution"),
            Button::new("vid-res-revert")
                .variant(ButtonVariant::Light)
                .icon_only()
                .icon(CompressoIconName::Redo, 18.0)
                .disabled(!can_revert_dims)
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.video_config.clear_dimensions();
                    cx.notify();
                })),
        );
        let revert_trailing = {
            let wrap = div().child(revert_btn);
            if can_revert_dims {
                wrap.into_any_element()
            } else {
                wrap.invisible().into_any_element()
            }
        };
        let mut chips_row = div().w_full().flex().flex_row().flex_wrap().gap(px(6.0));
        for (chip_id, chip_label, longer) in [
            ("vid-res-chip-480", "480p", 854u32),
            ("vid-res-chip-720", "720p", 1280),
            ("vid-res-chip-1080", "1080p", 1920),
            ("vid-res-chip-2k", "2k", 2560),
            ("vid-res-chip-4k", "4k", 3840),
        ] {
            let is_active = shown_dims.map(|(w, h)| w.max(h)) == Some(longer);
            let a_chip = app.clone();
            let base_dims = shown_dims;
            let mut chip_btn = Button::new(chip_id)
                .size(ButtonSize::Xs)
                .min_w(0.0)
                .label(chip_label)
                .disabled(dis_video)
                .on_click(move |_ev, _w, cx| {
                    a_chip.update(cx, |this, cx| {
                        let base = this
                            .video_config
                            .displayed_dimensions(source_dims)
                            .unwrap_or(base_dims.unwrap_or((0, 0)));
                        if base.0 > 0 && base.1 > 0 {
                            this.video_config.set_longer_side(longer, base);
                        }
                        cx.notify();
                    });
                });
            chip_btn = if is_active {
                chip_btn
                    .variant(ButtonVariant::Solid)
                    .color(ButtonColor::Primary)
            } else {
                chip_btn
                    .variant(ButtonVariant::Flat)
                    .color(ButtonColor::Default)
            };
            chips_row = chips_row.child(chip_btn);
        }
        // Width/Height are typed number inputs (no stepper buttons:
        // GPUI doesn't need Tauri's integrated chevrons — values are
        // typed). External changes (chips/crop/preset) sync back into
        // the inputs while they are not focused; typed values commit
        // into the config via a spawned task (render holds &self).
        let w_input = window.use_keyed_state(
            ElementId::Name("vid-res-w-input".into()),
            cx,
            |w, cx| {
                gpui_kit::component::input::InputState::new(w, cx)
                    .default_value(disp_w.to_string())
            },
        );
        let h_input = window.use_keyed_state(
            ElementId::Name("vid-res-h-input".into()),
            cx,
            |w, cx| {
                gpui_kit::component::input::InputState::new(w, cx)
                    .default_value(disp_h.to_string())
            },
        );
        // Last text synced into each input: distinguishes user
        // typing (commit into the config) from external changes
        // (chips/crop/preset push back into the input). Focus-based
        // sync fought the user, so track edits by value instead.
        let w_synced = window.use_keyed_state(
            ElementId::Name("vid-res-w-synced".into()),
            cx,
            |_w, _cx| Rc::new(std::cell::RefCell::new(disp_w.to_string())),
        );
        let h_synced = window.use_keyed_state(
            ElementId::Name("vid-res-h-synced".into()),
            cx,
            |_w, _cx| Rc::new(std::cell::RefCell::new(disp_h.to_string())),
        );
        let mut typed_w_val: Option<u32> = None;
        let mut typed_h_val: Option<u32> = None;
        for (state, synced, disp, is_width) in [
            (w_input.clone(), w_synced.clone(), disp_w, true),
            (h_input.clone(), h_synced.clone(), disp_h, false),
        ] {
            let synced_cell = synced.read(cx).clone();
            let cur = state.read(cx).value().trim().to_string();
            if cur != *synced_cell.borrow() {
                // Typed (or edited) since last render: remember it and
                // commit below if it parses to a usable dimension.
                *synced_cell.borrow_mut() = cur.clone();
                if let Ok(v) = cur.parse::<f64>() {
                    if v >= 16.0 {
                        let iv = v.round().clamp(16.0, 16384.0) as u32;
                        if iv != disp {
                            if is_width {
                                typed_w_val = Some(iv);
                            } else {
                                typed_h_val = Some(iv);
                            }
                        }
                    }
                }
            } else if cur != disp.to_string() {
                // External change: push the new dimension in.
                let text = disp.to_string();
                *synced_cell.borrow_mut() = text.clone();
                state.update(cx, |st, cx| {
                    st.set_value(text, window, cx);
                });
            }
        }
        if typed_w_val.is_some() || typed_h_val.is_some() {
            let typed_w = typed_w_val;
            let typed_h = typed_h_val;
            let w_in = w_input.clone();
            let h_in = h_input.clone();
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |this, cx| {
                    if let Some(src) = this.source_dims() {
                        if let Some(iv) = typed_w {
                            let base = this
                                .video_config
                                .displayed_dimensions(Some(src))
                                .unwrap_or((disp_w, disp_h));
                            if iv != base.0 {
                                this.video_config.set_dimension(true, iv, base);
                            }
                        }
                        if let Some(iv) = typed_h {
                            let base = this
                                .video_config
                                .displayed_dimensions(Some(src))
                                .unwrap_or((disp_w, disp_h));
                            if iv != base.1 {
                                this.video_config.set_dimension(false, iv, base);
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            let _ = (w_in, h_in);
        }

        let res_body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                NumberInput::new("vid-res-w", w_input.clone())
                                    .label(t_or("dimensions.width", "Width"))
                                    .min(16.0)
                                    .max(16384.0)
                                    .step(1.0)
                                    .steppers(false)
                                    .disabled(dis_video),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                NumberInput::new("vid-res-h", h_input.clone())
                                    .label(t_or("dimensions.height", "Height"))
                                    .min(16.0)
                                    .max(16384.0)
                                    .step(1.0)
                                    .steppers(false)
                                    .disabled(dis_video),
                            ),
                    ),
            )
            .child(chips_row)
            .into_any_element();
        let res_section = setting_toggle_row_ex(
            window,
            cx,
            "vid-sec-res",
            t_or("dimensions.resolution", "Resolution"),
            cfg.enable_dimensions,
            dis_video,
            tokens,
            move |v, _w, cx| {
                a_r1.update(cx, |this, cx| {
                    this.video_config.enable_dimensions = v;
                    if v {
                        // Enabling Resolution with an active crop shows the
                        // crop size, not stale pre-crop dimensions (Tauri
                        // Dimensions follows the crop).
                        if let Some(src) = this.source_dims() {
                            this.video_config.sync_dimensions_from_crop(src);
                        }
                    }
                    cx.notify();
                });
            },
            res_body,
            Some(revert_trailing),
        );

        let a_tr = app.clone();
        let a_tr_save = app.clone();
        let transform_trailing: Option<AnyElement> = if cfg.enable_transform {
            if self.transform_edit_mode {
                Some(
                    // Tauri: small faded-green button (h-unset py-1),
                    // i.e. flat success — not the big solid glass pill.
                    Button::new("vid-transform-save")
                        .size(ButtonSize::Xs)
                        .variant(ButtonVariant::Flat)
                        .color(ButtonColor::Success)
                        .label(t_or("common.save", "Save"))
                        .disabled(dis_video)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.exit_transform_edit(cx);
                        }))
                        .into_any_element(),
                )
            } else {
                Some(
                    Button::new("vid-transform-edit")
                        .size(ButtonSize::Xs)
                        .variant(ButtonVariant::Solid)
                        .color(ButtonColor::Default)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Pencil)
                                .size(16.0)
                                .color(fg),
                        )
                        .label(t_or("common.edit", "Edit"))
                        .disabled(dis_video)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.enter_transform_edit(cx);
                        }))
                        .into_any_element(),
                )
            }
        } else {
            None
        };
        let _ = a_tr_save;
        let mut transform_row = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                Switch::new("vid-sec-transform")
                    .checked(cfg.enable_transform)
                    .disabled(dis_video)
                    .on_change(move |v, _w, cx| {
                        a_tr.update(cx, |this, cx| {
                            this.video_config.enable_transform = v;
                            if v {
                                this.enter_transform_edit(cx);
                            } else {
                                this.video_config.clear_transform();
                                this.transform_edit_mode = false;
                                this.crop_drag = None;
                                this.set_img_tf_render(None, cx);
                                this.set_img_edited_render(None, cx);
                                this.video_show_original = false;
                                this.sync_video_player_transform();
                                this.img_tf_anim_rotate = 0.0;
                                this.img_tf_anim_flip_x = 1.0;
                                this.img_tf_anim_flip_y = 1.0;
                                this.img_tf_zoom = 1.0;
                                this.img_tf_pan = (0.0, 0.0);
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(13.0))
                    .text_color(fg)
                    .child(t_or("transform.title", "Transform")),
            );
        if let Some(tr) = transform_trailing {
            transform_row = transform_row.child(tr);
        }
        let transform_section = transform_row.into_any_element();

        let a_tm1 = app.clone();
        let trim_trailing: Option<AnyElement> = if cfg.enable_trim {
            if self.trim_edit_mode {
                Some(
                    Button::new("vid-trim-save")
                        .size(ButtonSize::Xs)
                        .variant(ButtonVariant::Flat)
                        .color(ButtonColor::Success)
                        .label(t_or("common.save", "Save"))
                        .disabled(inputs_disabled)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.exit_trim_edit(cx);
                        }))
                        .into_any_element(),
                )
            } else {
                Some(
                    Button::new("vid-trim-edit")
                        .size(ButtonSize::Xs)
                        .variant(ButtonVariant::Solid)
                        .color(ButtonColor::Default)
                        .start_content(
                            CompressoIcon::new(CompressoIconName::Pencil)
                                .size(16.0)
                                .color(fg),
                        )
                        .label(t_or("common.edit", "Edit"))
                        .disabled(inputs_disabled)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.enter_trim_edit(cx);
                        }))
                        .into_any_element(),
                )
            }
        } else {
            None
        };
        let mut trim_row = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                Switch::new("vid-sec-trim")
                    .checked(cfg.enable_trim)
                    .disabled(inputs_disabled)
                    .on_change(move |v, _w, cx| {
                        a_tm1.update(cx, |this, cx| {
                            if v {
                                this.enter_trim_edit(cx);
                            } else {
                                this.video_config.enable_trim = false;
                                this.video_config.trim_segments.clear();
                                this.video_config.trim_start_secs = 0.0;
                                this.video_config.trim_end_secs = 0.0;
                                if let Some(ref mut wm) = this.video_config.watermark {
                                    wm.time_ranges = None;
                                }
                                this.trim_edit_mode = false;
                                this.timeline_state.update(cx, |tl, cx| {
                                    tl.show_trim_track = false;
                                    tl.reset_trim();
                                    cx.notify();
                                });
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(13.0))
                    .text_color(fg)
                    .child(t_or("trim.title", "Trim")),
            );
        if let Some(tr) = trim_trailing {
            trim_row = trim_row.child(tr);
        }
        let trim_section = trim_row.into_any_element();

        let a_sp1 = app.clone();
        let a_sp2 = app.clone();
        let speed_section = setting_toggle_row(
            window,
            cx,
            "vid-sec-speed",
            "Speed",
            cfg.enable_speed,
            inputs_disabled,
            tokens,
            move |v, _w, cx| {
                a_sp1.update(cx, |this, cx| {
                    this.video_config.enable_speed = v;
                    cx.notify();
                });
            },
            Slider::new("vid-speed-slider")
                .min(0.25)
                .max(4.0)
                .step(0.01)
                .ticks(false)
                .marks(vec![
                    SliderMark::new(0.25, "0.25x"),
                    SliderMark::new(1.0, "1x"),
                    SliderMark::new(2.0, "2x"),
                    SliderMark::new(3.0, "3x"),
                    SliderMark::new(4.0, "4x"),
                ])
                .value(cfg.speed)
                .disabled(inputs_disabled)
                .value_text({
                    let v = cfg.speed;
                    if (v - v.round()).abs() < 0.001 {
                        format!("{}", v.round() as i64)
                    } else {
                        format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
                    }
                })
                .on_change(move |v, _w, cx| {
                    a_sp2.update(cx, |this, cx| {
                        this.video_config.speed = v;
                        cx.notify();
                    });
                })
                .into_any_element(),
        );

        let a_f1 = app.clone();
        let a_f2 = app.clone();
        let fps_section = setting_toggle_row(
            window,
            cx,
            "vid-sec-fps",
            "FPS",
            cfg.enable_fps,
            dis_video,
            tokens,
            move |v, _w, cx| {
                a_f1.update(cx, |this, cx| {
                    this.video_config.enable_fps = v;
                    cx.notify();
                });
            },
            if is_gif_out {
                Slider::new("vid-gif-fps-slider")
                    .label("FPS")
                    .min(1.0)
                    .max(60.0)
                    .step(1.0)
                    .ticks(false)
                    .value(cfg.fps.clamp(1, 60) as f64)
                    .disabled(dis_video)
                    .value_text(format!("{} fps", cfg.fps.clamp(1, 60)))
                    .value_color(tokens.primary())
                    .on_change(move |v, _w, cx| {
                        a_f2.update(cx, |this, cx| {
                            this.video_config.fps = v.round().clamp(1.0, 60.0) as u32;
                            cx.notify();
                        });
                    })
                    .into_any_element()
            } else {
                Select::new(
                    "vid-fps-sel",
                    vec![
                        SelectOption::new("24", "24 fps"),
                        SelectOption::new("25", "25 fps"),
                        SelectOption::new("30", "30 fps"),
                        SelectOption::new("50", "50 fps"),
                        SelectOption::new("60", "60 fps"),
                    ],
                )
                .selected_value(cfg.fps.to_string())
                .disabled(dis_video)
                .on_change(move |v, _w, cx| {
                    if let Ok(n) = v.parse::<u32>() {
                        a_f2.update(cx, |this, cx| {
                            this.video_config.fps = n;
                            cx.notify();
                        });
                    }
                })
                .into_any_element()
            },
        );

        let a_ext = app.clone();
        let is_audio_file = matches!(media.kind, crate::core::probe::MediaKind::Audio);
        let has_no_audio_ext =
            media.audio_tracks.is_empty() && cfg.external_audio_tracks.is_empty();
        let mut ext_options: Vec<SelectOption> = vec![SelectOption::new(
            "same",
            t_or("extension.sameAsInput", "Same as input"),
        )];
        if is_audio_file {
            for ext in ["mp3", "m4a", "wav", "flac", "ogg", "opus"] {
                ext_options.push(SelectOption::new(ext, ext));
            }
        } else {
            for ext in ["mp4", "mov", "mkv", "webm", "avi", "ts", "gif"] {
                ext_options.push(SelectOption::new(ext, ext));
            }
            let section_title = if has_no_audio_ext {
                t_or("extension.extractAudioNone", "Extract audio (No audio found)")
            } else {
                t_or("extension.extractAudio", "Extract audio")
            };
            for ext in ["mp3", "m4a", "wav", "flac", "ogg", "opus"] {
                ext_options.push(
                    SelectOption::new(ext, ext)
                        .section(section_title)
                        .disabled(has_no_audio_ext),
                );
            }
        }
        let ext_select = Select::new("vid-ext-sel", ext_options)
        .label(t_or("extension.label", "Extension:"))
        .selected_value(cfg.extension.clone())
            .disabled(inputs_disabled)
        .on_change(move |v, _w, cx| {
            a_ext.update(cx, |this, cx| {
                this.video_config.extension = v.to_string();
                cx.notify();
            });
        });

        let batch_res_el: Option<AnyElement> = if is_batch_ctx {
            let a_bres = app.clone();
            let res_options = vec![
                SelectOption::new("original", t_or("dimensions.original", "Original")),
                SelectOption::new("480p", "480p"),
                SelectOption::new("720p", "720p"),
                SelectOption::new("1080p", "1080p"),
                SelectOption::new("2k", "2K"),
                SelectOption::new("4k", "4K"),
            ];
            Some(
                Select::new("batch-vid-resolution", res_options)
                    .label(t_or("dimensions.resolutionLabel", "Resolution:"))
                    .selected_value(self.batch.batch_video_resolution.clone())
                    .disabled(inputs_disabled || is_audio_out)
                    .on_change(move |val, _w, cx| {
                        a_bres.update(cx, |this, cx| {
                            this.batch.batch_video_resolution = val.to_string();
                            this.batch.normalize_to_non_dirty(&this.media);
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            )
        } else {
            None
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(px(12.0))
            .child(quality_card)
            .child(Divider::horizontal())
            .child(div().w_full().opacity(video_only_opacity).child(codec_section))
            .when(hdr_present, |d| {
                d.child(Divider::horizontal()).child(
                    div()
                        .w_full()
                        .opacity(video_only_opacity)
                        .child(hdr_section.unwrap()),
                )
            })
            .child(Divider::horizontal())
            .child(div().w_full().opacity(video_only_opacity).child(
                batch_res_el.unwrap_or(res_section),
            ))
            .when(!is_batch_ctx, |d| {
                d.child(Divider::horizontal())
                    .child(
                        div()
                            .w_full()
                            .opacity(video_only_opacity)
                            .child(transform_section),
                    )
                    .child(Divider::horizontal())
                    .child(trim_section)
            })
            .child(Divider::horizontal())
            .child(speed_section)
            .child(Divider::horizontal())
            .child(div().w_full().opacity(video_only_opacity).child(fps_section))
            .child(Divider::horizontal())
            .child(div().pt(px(4.0)).child(ext_select))
            .into_any_element()
    }

    fn render_volume_block(
        &self,
        cfg: &VideoUiConfig,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        dis_audio: bool,
        is_batch_audio: bool,
    ) -> AnyElement {
        let primary = tokens.primary();
        let a_v2 = app.clone();
        // Volume: HeroUI-style outside label (no duplicate heading),
        // Mute/100%/200% marks below, primary value.
        let volume_block = div().w_full().child(
            Slider::new("vid-vol-slider")
                .label(t_or("audio.volumeLabel", "Volume:"))
                .label_outside(true)
                .min(0.0)
                .max(200.0)
                .step(5.0)
                .ticks(false)
                .marks(vec![
                    SliderMark::new(0.0, t_or("audio.mute", "Mute")),
                    SliderMark::new(100.0, "100%"),
                    SliderMark::new(200.0, "200%"),
                ])
                .value(cfg.volume_pct)
                .disabled(dis_audio)
                .value_color(primary)
                .value_text(format!("{:.0}%", cfg.volume_pct))
                .on_change(move |v, _w, cx| {
                    a_v2.update(cx, |this, cx| {
                        this.video_cfg_mut(is_batch_audio).volume_pct = v;
                        cx.notify();
                    });
                }),
        );

        volume_block.into_any_element()
    }

    pub(crate) fn render_video_audio_tab(
        &self,
        cfg: &VideoUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.render_audio_sections(cfg, media, tokens, app, window, cx, true, true)
    }

    fn render_audio_sections(
        &self,
        cfg: &VideoUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
        include_tracks: bool,
        include_volume: bool,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        let primary = tokens.primary();
        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let is_batch_audio = self.media.len() > 1 && self.batch.selected_media_index.is_none() && matches!(media.kind, crate::core::probe::MediaKind::Audio);
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || (is_batch_ctx && self.batch.is_process_completed)
            || self.is_loading_media;
        // No audio streams: the audio controls have nothing to act on
        // (Tauri AudioVolume/AudioCodec/AudioChannels parity).
        let is_gif_out = cfg.extension.eq_ignore_ascii_case("gif");
        let dis_audio = inputs_disabled
            || is_gif_out
            || (media.audio_tracks.is_empty() && cfg.external_audio_tracks.is_empty());
        let a_v2 = app.clone();
        let a_ac1 = app.clone();
        let a_ac2 = app.clone();
        let a_ch1 = app.clone();
        let a_ch2 = app.clone();
        let a_br1 = app.clone();
        let a_br2 = app.clone();
        let a_at1 = app.clone();
        let a_at2 = app.clone();

        let volume_block = self.render_volume_block(cfg, tokens, app.clone(), dis_audio, is_batch_audio);
        // Audio Mute Gating (Tauri AudioCodec/AudioChannels/AudioBitrate/AudioTracks parity):
        // When Volume is 0% (unless extracting audio or editing an audio file), disable audio
        // encoding controls while keeping the Volume slider interactive so the user can unmute.
        let muted_video = cfg.volume_pct <= 0.0
            && !cfg.is_audio_output()
            && !matches!(media.kind, crate::core::probe::MediaKind::Audio);
        let dis_audio = dis_audio || muted_video;

        // Codec: Default + container-compatible codecs with
        // descriptions (Tauri AudioCodec parity), keeping GPUI's
        // stream-copy option at the end for now.
        let audio_container = cfg.resolved_extension(&media.extension);
        let mut audio_codec_options: Vec<SelectOption> = vec![
            SelectOption::new("default", t_or("codecs.default", "Default"))
                .description(t_or(
                    "codecs.defaultDescription",
                    "Default codec for the selected container",
                )),
        ];
        for (val, name, desc_key, desc_fallback) in [
            ("aac", "AAC", "codecs.audio.aac", "Standard codec, wide compatibility"),
            ("mp3", "MP3", "codecs.audio.libmp3lame", "Universal audio format"),
            ("opus", "Opus", "codecs.audio.libopus", "Modern, high quality"),
            ("vorbis", "Vorbis", "codecs.audio.libvorbis", "Open-source, good quality"),
            ("ac3", "AC3", "codecs.audio.ac3", "Dolby Digital, surround sound"),
            ("alac", "ALAC", "codecs.audio.alac", "Lossless compression optimized for Apple devices"),
            ("flac", "FLAC", "codecs.audio.flac", "Lossless compression"),
            ("pcm", "PCM", "codecs.audio.pcm_s16le", "Uncompressed, best quality"),
        ] {
            if crate::core::contract::spec::is_audio_codec_compatible(val, &audio_container) {
                audio_codec_options
                    .push(SelectOption::new(val, name).description(t_or(desc_key, desc_fallback)));
            }
        }
        audio_codec_options.push(SelectOption::new("copy", "Copy (no re-encode)"));
        let audio_codec_selected = if cfg.enable_audio_codec
            && audio_codec_options
                .iter()
                .any(|o| o.value == cfg.audio_codec.as_str())
        {
            cfg.audio_codec.clone()
        } else {
            "default".to_string()
        };
        let codec_section = setting_toggle_row(
            window,
            cx,
            "vid-sec-acodec",
            t_or("codecs.title", "Codec"),
            cfg.enable_audio_codec,
            dis_audio,
            tokens,
            move |v, _w, cx| {
                a_ac1.update(cx, |this, cx| {
                    this.video_cfg_mut(is_batch_audio).enable_audio_codec = v;
                    cx.notify();
                });
            },
            Select::new("vid-acodec-sel", audio_codec_options)
                .selected_value(audio_codec_selected)
                .disabled(dis_audio)
                .on_change(move |v, _w, cx| {
                    a_ac2.update(cx, |this, cx| {
                        this.video_cfg_mut(is_batch_audio).audio_codec = v.to_string();
                        cx.notify();
                    });
                })
                .into_any_element(),
        );

        // Channels: layout select, then mono-source checkboxes or the
        // stereo swap switch (Tauri AudioChannels parity).
        let a_ch_swap = app.clone();
        let a_ch_ml = app.clone();
        let a_ch_mr = app.clone();
        let is_mono = cfg.audio_channels <= 1;
        let channels_body = if is_mono {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    Select::new(
                        "vid-ach-sel",
                        vec![
                            SelectOption::new("mono", t_or("common.mono", "Mono")),
                            SelectOption::new("stereo", t_or("common.stereo", "Stereo")),
                        ],
                    )
                    .selected_value("mono")
                    .disabled(dis_audio)
                    .on_change(move |v, _w, cx| {
                        a_ch2.update(cx, |this, cx| {
                            let cfg = this.video_cfg_mut(is_batch_audio);
                            if v.as_ref() == "mono" {
                                cfg.audio_channels = 1;
                                cfg.audio_mono_left = true;
                                cfg.audio_mono_right = true;
                            } else {
                                cfg.audio_channels = 2;
                                cfg.audio_swap_channels = false;
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element(),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(muted)
                                .child(t_or("audio.monoSource", "Mono Source:")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(16.0))
                                .child(
                                    Checkbox::new("vid-ach-left", cfg.audio_mono_left)
                                        .label(t_or("audio.left", "Left"))
                                        .disabled(dis_audio)
                                        .on_change(move |v, _w, cx| {
                                            a_ch_ml.update(cx, |this, cx| {
                                                this.video_cfg_mut(is_batch_audio).audio_mono_left = v;
                                                cx.notify();
                                            });
                                        }),
                                )
                                .child(div().w(px(1.0)).h(px(20.0)).bg(border))
                                .child(
                                    Checkbox::new("vid-ach-right", cfg.audio_mono_right)
                                        .label(t_or("audio.right", "Right"))
                                        .disabled(dis_audio)
                                        .on_change(move |v, _w, cx| {
                                            a_ch_mr.update(cx, |this, cx| {
                                                this.video_cfg_mut(is_batch_audio).audio_mono_right = v;
                                                cx.notify();
                                            });
                                        }),
                                ),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    Select::new(
                        "vid-ach-sel",
                        vec![
                            SelectOption::new("mono", t_or("common.mono", "Mono")),
                            SelectOption::new("stereo", t_or("common.stereo", "Stereo")),
                        ],
                    )
                    .selected_value("stereo")
                    .disabled(dis_audio)
                    .on_change(move |v, _w, cx| {
                        a_ch2.update(cx, |this, cx| {
                            let cfg = this.video_cfg_mut(is_batch_audio);
                            if v.as_ref() == "mono" {
                                cfg.audio_channels = 1;
                                cfg.audio_mono_left = true;
                                cfg.audio_mono_right = true;
                            } else {
                                cfg.audio_channels = 2;
                                cfg.audio_swap_channels = false;
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element(),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            Switch::new("vid-ach-swap")
                                .size(crate::ui::SwitchSize::Xs)
                                .checked(cfg.audio_swap_channels)
                                .disabled(dis_audio)
                                .on_change(move |v, _w, cx| {
                                    a_ch_swap.update(cx, |this, cx| {
                                        this.video_cfg_mut(is_batch_audio).audio_swap_channels = v;
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(fg)
                                .child(t_or(
                                    "audio.swapChannels",
                                    "Swap left and right channels",
                                )),
                        ),
                )
                .into_any_element()
        };
        let channels_section = setting_toggle_row(
            window,
            cx,
            "vid-sec-ach",
            t_or("audio.channels", "Channels"),
            cfg.enable_audio_channels,
            dis_audio,
            tokens,
            move |v, _w, cx| {
                a_ch1.update(cx, |this, cx| {
                    this.video_cfg_mut(is_batch_audio).enable_audio_channels = v;
                    if v && this.video_cfg_mut(is_batch_audio).audio_channels == 0 {
                        this.video_cfg_mut(is_batch_audio).audio_channels = 2;
                    }
                    cx.notify();
                });
            },
            channels_body,
        );

        let dis_audio_bitrate = dis_audio
            || ((cfg.is_audio_output() || matches!(media.kind, crate::core::probe::MediaKind::Audio))
                && cfg.mode == "targetSize");
        let bitrate_section = setting_toggle_row(
            window,
            cx,
            "vid-sec-abr",
            t_or("audio.bitrate", "Bitrate"),
            cfg.enable_audio_bitrate,
            dis_audio_bitrate,
            tokens,
            move |v, _w, cx| {
                a_br1.update(cx, |this, cx| {
                    this.video_cfg_mut(is_batch_audio).enable_audio_bitrate = v;
                    cx.notify();
                });
            },
            Select::new(
                "vid-abr-sel",
                vec![
                    SelectOption::new("64", "64 kbps"),
                    SelectOption::new("96", "96 kbps"),
                    SelectOption::new("128", "128 kbps"),
                    SelectOption::new("192", "192 kbps"),
                    SelectOption::new("256", "256 kbps"),
                    SelectOption::new("320", "320 kbps"),
                ],
            )
            .selected_value(cfg.audio_bitrate_kbps.to_string())
            .disabled(dis_audio_bitrate)
            .on_change(move |v, _w, cx| {
                if let Ok(n) = v.parse::<u32>() {
                    a_br2.update(cx, |this, cx| {
                        this.video_cfg_mut(is_batch_audio).audio_bitrate_kbps = n;
                        cx.notify();
                    });
                }
            })
            .into_any_element(),
        );

        // Tracks: checkbox rows for the file's own audio streams.
        let mut tracks_body = div().w_full().flex().flex_col();
        for (i, track) in media.audio_tracks.iter().enumerate() {
            let is_selected = cfg.selected_audio_tracks.contains(&i);
            let lang = track.language.clone().unwrap_or_else(|| "-".to_string());
            let title_text = crate::i18n::t_fmt(
                "audio.track",
                "Track #{{number}}",
                &[("number", &format!("{}", i + 1))],
            );
            let title_text = match &track.title {
                Some(t) => format!("{title_text} - {t}"),
                None => title_text,
            };
            let sub_text = format!(
                "{lang} \u{2022} {} \u{2022} {} channel{}",
                track.codec.to_uppercase(),
                track.channels,
                if track.channels == 1 { "" } else { "s" }
            );
            let a_track = a_at2.clone();
            tracks_body = tracks_body.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .pl(px(16.0))
                    .pr(px(8.0))
                    .py(px(4.0))
                    .my(px(1.0))
                    .rounded(px(12.0))
                    .child(
                        Checkbox::new(
                            ElementId::Name(format!("vid-atrack-{i}").into()),
                            is_selected,
                        )
                        .disabled(dis_audio || (is_selected && cfg.selected_audio_tracks.len() + cfg.external_audio_tracks.len() <= 1))
                        .on_change(move |v, _w, cx| {
                            a_track.update(cx, |this, cx| {
                                let vcfg = this.video_cfg_mut(is_batch_audio);
                                let ext_len = vcfg.external_audio_tracks.len();
                                let sel = &mut vcfg.selected_audio_tracks;
                                if v {
                                    if !sel.contains(&i) {
                                        sel.push(i);
                                        sel.sort_unstable();
                                    }
                                } else if sel.len() + ext_len > 1 {
                                    sel.retain(|x| *x != i);
                                }
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(title_text),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child(sub_text),
                            ),
                    ),
            );
        }
        // External (added) audio files: merged into the video at
        // encode time (Tauri AudioTracks parity; timeline attach
        // comes later).
        for (i, tr) in cfg.external_audio_tracks.iter().enumerate() {
            let a_ext_remove = a_at2.clone();
            let ext_title = tr
                .file_name
                .clone()
                .unwrap_or_else(|| t_or("audio.addedTrack", "Added audio").to_string());
            tracks_body = tracks_body.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .pl(px(16.0))
                    .pr(px(8.0))
                    .py(px(4.0))
                    .my(px(1.0))
                    .rounded(px(12.0))
                    .child(
                        CompressoIcon::new(CompressoIconName::Music)
                            .size(18.0)
                            .color(primary),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(fg)
                                    .child(ext_title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child(t_or("audio.addedTrack", "Added audio")),
                            ),
                    )
                    .child(
                        Button::new(ElementId::Name(
                            format!("vid-atrack-ext-remove-{i}").into(),
                        ))
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Light)
                        .color(ButtonColor::Default)
                        .icon_only()
                        .icon(CompressoIconName::Cross, 16.0)
                        .disabled(inputs_disabled)
                        .on_click(move |_ev, _w, cx| {
                            a_ext_remove.update(cx, |this, cx| {
                                if i < this.video_cfg_mut(is_batch_audio).external_audio_tracks.len() {
                                    this.video_cfg_mut(is_batch_audio).external_audio_tracks.remove(i);
                                }
                                // Removing the last added audio may leave no
                                // selected track: keep the first own track.
                                if this.video_cfg_mut(is_batch_audio).external_audio_tracks.is_empty()
                                    && this.video_cfg_mut(is_batch_audio).enable_audio_tracks
                                    && this.video_cfg_mut(is_batch_audio).selected_audio_tracks.is_empty()
                                {
                                    if let Some(m) = this.active_single_media() {
                                        if !m.audio_tracks.is_empty() {
                                            this.video_cfg_mut(is_batch_audio).selected_audio_tracks = vec![0];
                                        }
                                    }
                                }
                                cx.notify();
                            });
                        }),
                    ),
            );
        }
        tracks_body = tracks_body.child(
            div().w_full().mt(px(8.0)).child(
                Button::new("vid-atrack-add")
                    .size(ButtonSize::Sm)
                    .full_width()
                    .label(t_or("audio.addTrack", "Add audio file"))
                    .end_content(
                        CompressoIcon::new(CompressoIconName::Plus)
                            .size(14.0)
                            .color(fg),
                    )
                    .disabled(inputs_disabled)
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.add_external_audio_track(cx);
                    })),
            ),
        );
        if media.audio_tracks.is_empty() && cfg.external_audio_tracks.is_empty() {
            tracks_body = tracks_body.child(
                div()
                    .w_full()
                    .pt(px(8.0))
                    .flex()
                    .flex_row()
                    .justify_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_center()
                            .text_size(px(12.0))
                            .text_color(muted)
                            .child(t_or(
                                "audio.addTrackHint",
                                "No audio in this video. Add an audio file to attach one.",
                            )),
                    ),
            );
        }
        let tracks_section = setting_toggle_row(
            window,
            cx,
            "vid-sec-atracks",
            t_or("audio.tracks", "Tracks"),
            cfg.enable_audio_tracks,
            inputs_disabled,
            tokens,
            move |v, _w, cx| {
                a_at1.update(cx, |this, cx| {
                    this.video_cfg_mut(is_batch_audio).enable_audio_tracks = v;
                    this.video_cfg_mut(is_batch_audio).selected_audio_tracks = if v {
                        this.media
                            .first()
                            .map(|m| (0..m.audio_tracks.len()).collect())
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    cx.notify();
                });
            },
            tracks_body.into_any_element(),
        );
        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(if include_tracks { px(12.0) } else { px(0.0) });
        if include_volume {
            col = col.child(volume_block).child(Divider::horizontal());
        }
        col = col.child(codec_section)
            .child(Divider::horizontal())
            .child(channels_section)
            .child(Divider::horizontal())
            .child(bitrate_section);
        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        if include_tracks && !is_batch_ctx {
            col = col.child(Divider::horizontal()).child(tracks_section);
        }
        col.into_any_element()
    }

    pub(crate) fn render_audio_file_tab(
        &self,
        cfg: &VideoUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Tauri audio-file tab composition: AudioCompression, Trim,
        // Speed, Volume, Codec, Channels, Bitrate, Extension (no
        // Tracks section for audio files).
        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let is_batch_audio = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || (is_batch_ctx && self.batch.is_process_completed)
            || self.is_loading_media;
        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(px(12.0));
        col = col.child(self.render_quality_target_card(
            cfg,
            media,
            true,
            tokens,
            app.clone(),
            window,
            cx,
        ));
        col = col.child(Divider::horizontal());
        {
            let dis_audio = inputs_disabled
                || (media.audio_tracks.is_empty() && cfg.external_audio_tracks.is_empty());
            col = col
                .child(self.render_volume_block(cfg, tokens, app.clone(), dis_audio, is_batch_audio))
                .child(Divider::horizontal());
        }
        if media.duration_secs.is_some() {
            let fg = tokens.foreground();
            let a_tm1 = app.clone();
            let trim_trailing: Option<AnyElement> = if cfg.enable_trim {
                if self.trim_edit_mode {
                    Some(
                        Button::new("aud-trim-save")
                            .size(ButtonSize::Xs)
                            .variant(ButtonVariant::Flat)
                            .color(ButtonColor::Success)
                            .label(t_or("common.save", "Save"))
                            .disabled(inputs_disabled)
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.exit_trim_edit(cx);
                            }))
                            .into_any_element(),
                    )
                } else {
                    Some(
                        Button::new("aud-trim-edit")
                            .size(ButtonSize::Xs)
                            .variant(ButtonVariant::Solid)
                            .color(ButtonColor::Default)
                            .start_content(
                                CompressoIcon::new(CompressoIconName::Pencil)
                                    .size(16.0)
                                    .color(fg),
                            )
                            .label(t_or("common.edit", "Edit"))
                            .disabled(inputs_disabled)
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.enter_trim_edit(cx);
                            }))
                            .into_any_element(),
                    )
                }
            } else {
                None
            };
            let mut trim_row = div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    Switch::new("aud-sec-trim")
                        .checked(cfg.enable_trim)
                        .disabled(inputs_disabled)
                        .on_change(move |v, _w, cx| {
                            a_tm1.update(cx, |this, cx| {
                                if v {
                                    this.enter_trim_edit(cx);
                                } else {
                                    this.video_cfg_mut(is_batch_audio).enable_trim = false;
                                    this.video_cfg_mut(is_batch_audio).trim_segments.clear();
                                    this.video_cfg_mut(is_batch_audio).trim_start_secs = 0.0;
                                    this.video_cfg_mut(is_batch_audio).trim_end_secs = 0.0;
                                    this.trim_edit_mode = false;
                                    this.timeline_state.update(cx, |tl, cx| {
                                        tl.show_trim_track = false;
                                        tl.reset_trim();
                                        cx.notify();
                                    });
                                }
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
                        .text_color(fg)
                        .child(t_or("trim.title", "Trim")),
                );
            if let Some(tr) = trim_trailing {
                trim_row = trim_row.child(tr);
            }
            let trim_section = trim_row.into_any_element();
            let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
            if !is_batch_ctx {
                col = col.child(trim_section).child(Divider::horizontal());
            }
        }
        let a_sp1 = app.clone();
        let a_sp2 = app.clone();
        let speed_section = setting_toggle_row(
            window,
            cx,
            "vid-sec-speed",
            "Speed",
            cfg.enable_speed,
            inputs_disabled,
            tokens,
            move |v, _w, cx| {
                a_sp1.update(cx, |this, cx| {
                    this.video_cfg_mut(is_batch_audio).enable_speed = v;
                    cx.notify();
                });
            },
            Slider::new("vid-speed-slider")
                .min(0.25)
                .max(4.0)
                .step(0.01)
                .ticks(false)
                .marks(vec![
                    SliderMark::new(0.25, "0.25x"),
                    SliderMark::new(1.0, "1x"),
                    SliderMark::new(2.0, "2x"),
                    SliderMark::new(3.0, "3x"),
                    SliderMark::new(4.0, "4x"),
                ])
                .value(cfg.speed)
                .disabled(inputs_disabled)
                .value_text({
                    let v = cfg.speed;
                    if (v - v.round()).abs() < 0.001 {
                        format!("{}", v.round() as i64)
                    } else {
                        format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
                    }
                })
                .on_change(move |v, _w, cx| {
                    a_sp2.update(cx, |this, cx| {
                        this.video_cfg_mut(is_batch_audio).speed = v;
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        col = col.child(speed_section).child(Divider::horizontal());
        col = col.child(self.render_audio_sections(
            cfg,
            media,
            tokens,
            app.clone(),
            window,
            cx,
            false,
            false,
        ));
        let a_ext = app.clone();
        let mut ext_options: Vec<SelectOption> = vec![SelectOption::new(
            "same",
            t_or("extension.sameAsInput", "Same as input"),
        )];
        for ext in ["mp3", "m4a", "wav", "flac", "ogg", "opus"] {
            ext_options.push(SelectOption::new(ext, ext));
        }
        let ext_select = Select::new("vid-ext-sel", ext_options)
            .label(t_or("extension.label", "Extension:"))
            .selected_value(cfg.extension.clone())
            .disabled(inputs_disabled)
            .on_change(move |v, _w, cx| {
                a_ext.update(cx, |this, cx| {
                    this.video_cfg_mut(is_batch_audio).extension = v.to_string();
                    cx.notify();
                });
            });
        col = col
            .child(Divider::horizontal())
            .child(ext_select);
        col.into_any_element()
    }

    fn render_audio_preview(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        box_w: f32,
        box_h: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Tauri audio-file backdrop: waveform when available, else
        // cover art, else a music icon. Clicking anywhere on the
        // preview toggles play/pause (like the video player; the
        // timeline toolbar already has its own play button).
        let panel_border = if tokens.dark {
            rgb(ZINC_800.0, ZINC_800.1, ZINC_800.2)
        } else {
            rgb(ZINC_200.0, ZINC_200.1, ZINC_200.2)
        };
        let primary = tokens.primary();
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let model = self.timeline_state.read(cx).clone();
        let has_waveform = !model.waveform_chunks.is_empty() && model.duration > 0.0;
        let mut frame = div()
            .relative()
            .w(px(box_w))
            .h(px(box_h))
            .rounded(px(12.0))
            .overflow_hidden()
            .border_1()
            .border_color(panel_border)
            .bg(if tokens.dark {
                rgba(24, 24, 27, 0.65)
            } else {
                rgba(255, 255, 255, 0.6)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    let playing = this
                        .video_player
                        .as_ref()
                        .map(|e| e.is_playing())
                        .unwrap_or(false);
                    this.set_video_playing(!playing, cx);
                }),
            );
        if has_waveform {
            let model_c = model.clone();
            let cur = model.current_time;
            frame = frame.child(
                canvas(
                    move |b, _w, _cx| b,
                    move |b, _pre, window, _cx| {
                        let ox = f32::from(b.origin.x);
                        let oy = f32::from(b.origin.y);
                        let tw = f32::from(b.size.width);
                        let th = f32::from(b.size.height);
                        if tw <= 1.0 || th <= 1.0 {
                            return;
                        }
                        let mid = oy + th * 0.5;
                        let max_h = th * 0.42;
                        let dur = model_c.duration.max(0.1);
                        // Fit the whole file across the box (very
                        // short clips would otherwise bunch at the
                        // left under the timeline's fixed scale).
                        // Silent spans paint as one continuous thin
                        // line, not a row of minimum-height bars.
                        let mut x = 1.0f32;
                        let mut silent_start: Option<f32> = None;
                        while x < tw - 1.0 {
                            let t = (x / tw) as f64 * dur;
                            let amp = model_c.waveform_amp_at(t).filter(|a| *a > 0.02);
                            match amp {
                                Some(amp) => {
                                    if let Some(sx) = silent_start.take() {
                                        if x > sx {
                                            let st = (sx / tw) as f64 * dur;
                                            let color = if st <= cur {
                                                primary.opacity(0.5)
                                            } else {
                                                muted.opacity(0.35)
                                            };
                                            window.paint_quad(fill(
                                                bounds(
                                                    point(px(ox + sx), px(mid - 1.0)),
                                                    size(px(x - sx), px(2.0)),
                                                ),
                                                color,
                                            ));
                                        }
                                    }
                                    let bh = (amp.clamp(0.06, 1.0) * max_h).max(2.0);
                                    let color = if t <= cur {
                                        primary
                                    } else {
                                        muted.opacity(0.35)
                                    };
                                    window.paint_quad(fill(
                                        bounds(
                                            point(px(ox + x), px(mid - bh * 0.5)),
                                            size(px(2.0), px(bh)),
                                        ),
                                        color,
                                    ));
                                }
                                None => {
                                    if silent_start.is_none() {
                                        silent_start = Some(x);
                                    }
                                }
                            }
                            x += 3.0;
                        }
                        if let Some(sx) = silent_start {
                            if tw - 1.0 > sx {
                                let st = (sx / tw) as f64 * dur;
                                let color = if st <= cur {
                                    primary.opacity(0.5)
                                } else {
                                    muted.opacity(0.35)
                                };
                                window.paint_quad(fill(
                                    bounds(
                                        point(px(ox + sx), px(mid - 1.0)),
                                        size(px(tw - 1.0 - sx), px(2.0)),
                                    ),
                                    color,
                                ));
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        } else if let Some(thumb) = media
            .thumbnail_path
            .as_ref()
            .filter(|_| matches!(media.kind, MediaKind::Audio))
        {
            frame = frame.child(
                div()
                    .absolute()
                    .inset_0()
                    .child(
                        Image::file(thumb.clone())
                            .w(box_w)
                            .h(box_h)
                            .object_fit(ImageFit::Contain),
                    ),
            );
        } else {
            frame = frame.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        CompressoIcon::new(CompressoIconName::Music)
                            .size(160.0)
                            .color(primary),
                    ),
            );
        }
        frame.into_any_element()
    }

    pub(crate) fn render_video_others_tab(
        &self,
        cfg: &VideoUiConfig,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let border = tokens.border();
        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let inputs_disabled = self.is_compressing
            || self.compression_output.is_some()
            || (is_batch_ctx && self.batch.is_process_completed)
            || self.is_loading_media;
        let is_audio_out = cfg.is_audio_output();
        let is_audio_file = matches!(
            media.kind,
            crate::core::probe::MediaKind::Audio
        );
        let video_only_opacity = if is_audio_out { 0.45 } else { 1.0 };
        let is_gif_out = cfg.extension.eq_ignore_ascii_case("gif");
        let dis_video = inputs_disabled || is_audio_out;
        let dis_codec = dis_video || is_gif_out;
        let output_container = cfg.resolved_extension(&media.extension);
        let (track_bg, track_border) = crate::ui::glass::glass_track(tokens.dark);

        let is_batch_ctx = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let mut sections: Vec<AnyElement> = Vec::new();
        if !is_audio_file {
            if !is_batch_ctx {
            // ---- Subtitles ----
            let subtitles_unsupported =
                output_container == "avi" || output_container == "ts";
            let dis_sub = inputs_disabled || cfg.extension == "gif";
            let a_sub1 = app.clone();
            let mut sub_cards = div().w_full().flex().flex_col();
            for (i, sub) in cfg.external_subtitles.iter().enumerate() {
                let a_sub_lang = app.clone();
                let a_sub_remove = app.clone();
                let display_code = if sub.language.is_empty() {
                    "und"
                } else {
                    sub.language.as_str()
                };
                let lang_options: Vec<SelectOption> = SUBTITLE_LANGUAGES
                    .iter()
                    .map(|(code, name)| SelectOption::new(*code, *name))
                    .collect();
                let card_title = sub.file_name.clone().unwrap_or_else(|| {
                    crate::i18n::t_fmt(
                        "subtitles.untitled",
                        "Subtitle {{number}}",
                        &[("number", &format!("{}", i + 1))],
                    )
                });
                sub_cards = sub_cards.child(
                    div()
                        .w_full()
                        .mb(px(8.0))
                        .p(px(12.0))
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(border)
                        .bg(track_bg)
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .justify_center()
                                .mb(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(fg)
                                        .child(card_title),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_end()
                                .gap(px(8.0))
                                .child(
                                    div().flex_1().min_w(px(0.0)).child(
                                        Select::new(
                                            ElementId::Name(
                                                format!("vid-sub-lang-{i}").into(),
                                            ),
                                            lang_options,
                                        )
                                        .label(t_or("subtitles.language", "Language"))
                                        .selected_value(display_code)
                                        .disabled(dis_sub || subtitles_unsupported)
                                        .on_change(move |v, _w, cx| {
                                            let code = v.to_string();
                                            let name = SUBTITLE_LANGUAGES
                                                .iter()
                                                .find(|(c, _)| *c == code.as_str())
                                                .map(|(_, n)| n.to_string());
                                            a_sub_lang.update(cx, |this, cx| {
                                                if let Some(s2) = this
                                                    .video_config
                                                    .external_subtitles
                                                    .get_mut(i)
                                                {
                                                    s2.language =
                                                        if code == "und" { String::new() } else { code };
                                                    s2.title = name;
                                                }
                                                cx.notify();
                                            });
                                        }),
                                    ),
                                )
                                .child(
                                    Button::new(ElementId::Name(
                                        format!("vid-sub-remove-{i}").into(),
                                    ))
                                    .size(ButtonSize::Sm)
                                    .variant(ButtonVariant::Solid)
                                    .color(ButtonColor::Danger)
                                    .icon_only()
                                    .icon(CompressoIconName::Cross, 20.0)
                                    .disabled(dis_sub || subtitles_unsupported)
                                    .on_click(move |_ev, _w, cx| {
                                        a_sub_remove.update(cx, |this, cx| {
                                            if i < this.video_config.external_subtitles.len() {
                                                this.video_config
                                                    .external_subtitles
                                                    .remove(i);
                                            }
                                            cx.notify();
                                        });
                                    }),
                                ),
                        ),
                );
            }
            let a_sub_preserve = app.clone();
            let a_sub_add = app.clone();
            let subtitles_section = setting_toggle_row(
                window,
                cx,
                "vid-sec-subs",
                t_or("subtitles.title", "Subtitles"),
                cfg.enable_subtitles,
                dis_sub,
                tokens,
                move |v, _w, cx| {
                    a_sub1.update(cx, |this, cx| {
                        this.video_config.enable_subtitles = v;
                        cx.notify();
                    });
                },
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(border)
                    .rounded(px(12.0))
                    .px(px(8.0))
                    .pt(px(8.0))
                    .pb(px(16.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .mb(px(12.0))
                            .child(
                                Switch::new("vid-sub-preserve")
                                    .size(crate::ui::SwitchSize::Xs)
                                    .checked(cfg.preserve_existing_subtitles)
                                    .disabled(dis_sub)
                                    .on_change(move |v, _w, cx| {
                                        a_sub_preserve.update(cx, |this, cx| {
                                            this.video_config.preserve_existing_subtitles = v;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(fg)
                                    .child(t_or(
                                        "subtitles.preserveExisting",
                                        "Preserve existing subtitles",
                                    )),
                            ),
                    )
                    .child(sub_cards)
                    .child(
                        Button::new("vid-sub-add")
                            .size(ButtonSize::Sm)
                            .full_width()
                            .label(t_or("subtitles.add", "Add Subtitle"))
                            .end_content(
                                CompressoIcon::new(CompressoIconName::FileExplorer)
                                    .size(14.0)
                                    .color(fg),
                            )
                            .disabled(dis_sub || subtitles_unsupported)
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.add_subtitle_file(cx);
                            })),
                    )
                    .when(subtitles_unsupported, |col| {
                        col.child(
                            div()
                                .w_full()
                                .mt(px(8.0))
                                .text_size(px(12.0))
                                .italic()
                                .text_color(rgb(251, 113, 133))
                                .child(crate::i18n::t_fmt(
                                    "subtitles.unsupported",
                                    "{{container}} does not support soft subtitles",
                                    &[(
                                        "container",
                                        &output_container.to_uppercase(),
                                    )],
                                )),
                        )
                    })
                    .into_any_element(),
            );
            let _ = a_sub_add;
            sections.push(
                div()
                    .w_full()
                    .opacity(video_only_opacity)
                    .child(subtitles_section)
                .into_any_element(),
            );
            sections.push(Divider::horizontal().into_any_element());

            // ---- Custom Thumbnail ----
            let thumb_unsupported_container =
                output_container == "webm" || output_container == "ts";
            let dis_thumb = inputs_disabled
                || output_container == "webm"
                || output_container == "ts"
                || output_container == "gif";
            let a_th1 = app.clone();
            let thumb_file_name = cfg.custom_thumbnail_path.as_ref().map(|p| {
                p.rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(p.as_str())
                    .to_string()
            });
            let mut thumb_body = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .w_full()
                        .h(px(32.0))
                        .px(px(10.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(track_border)
                        .bg(track_bg)
                        .flex()
                        .flex_row()
                        .items_center()
                        .text_size(px(12.0))
                        .text_color(fg)
                        .child(
                            thumb_file_name
                                .clone()
                                .unwrap_or_else(|| {
                                    t_or("thumbnail.noneSelected", "No thumbnail selected")
                                        .to_string()
                                }),
                        ),
                );
            if let Some(ref thumb_path) = cfg.custom_thumbnail_path {
                thumb_body = thumb_body.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .justify_center()
                        .child(
                            Image::file(PathBuf::from(thumb_path))
                                .w(200.0)
                                .h(200.0)
                                .object_fit(ImageFit::Contain)
                                .radius(ImageRadius::Md),
                        ),
                );
            }
            if thumb_file_name.is_none() {
                thumb_body = thumb_body.child(
                    Button::new("vid-thumb-choose")
                        .size(ButtonSize::Sm)
                        .full_width()
                        .label(t_or("thumbnail.choose", "Choose"))
                        .end_content(
                            CompressoIcon::new(CompressoIconName::FileExplorer)
                                .size(14.0)
                                .color(fg),
                        )
                        .disabled(dis_thumb || thumb_unsupported_container)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.pick_custom_thumbnail(cx);
                        })),
                );
            } else {
                thumb_body = thumb_body.child(
                    Button::new("vid-thumb-clear")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Solid)
                        .color(ButtonColor::Danger)
                        .full_width()
                        .label(t_or("queue.clear", "Clear"))
                        .disabled(dis_thumb || thumb_unsupported_container)
                        .on_click(cx.listener(|this, _ev, _w, cx| {
                            this.video_config.custom_thumbnail_path = None;
                            cx.notify();
                        })),
                );
            }
            if thumb_unsupported_container {
                thumb_body = thumb_body.child(
                    div()
                        .text_size(px(12.0))
                        .italic()
                        .text_color(rgb(251, 113, 133))
                        .child(crate::i18n::t_fmt(
                            "thumbnail.unsupported",
                            "{{container}} does not support custom thumbnail",
                            &[("container", &output_container.to_uppercase())],
                        )),
                );
            }
            let thumbnail_section = setting_toggle_row(
                window,
                cx,
                "vid-sec-thumb",
                t_or("thumbnail.title", "Thumbnail"),
                cfg.enable_custom_thumbnail,
                dis_thumb,
                tokens,
                move |v, _w, cx| {
                    a_th1.update(cx, |this, cx| {
                        this.video_config.enable_custom_thumbnail = v;
                        cx.notify();
                    });
                },
                thumb_body.into_any_element(),
            );
            sections.push(
                div()
                    .w_full()
                    .opacity(video_only_opacity)
                    .child(thumbnail_section)
                .into_any_element(),
            );
            sections.push(Divider::horizontal().into_any_element());

            }
            // ---- Clips ----
            let a_cl1 = app.clone();
            let a_cl_mode = app.clone();
            let a_cl_count = app.clone();
            let a_cl_len = app.clone();
            let a_cl_unit = app.clone();
            let out_dur = {
                let mut d = media.duration_secs.unwrap_or(0.0);
                if cfg.enable_trim && cfg.trim_end_secs > cfg.trim_start_secs {
                    d = cfg.trim_end_secs - cfg.trim_start_secs;
                }
                if cfg.enable_speed && cfg.speed > 0.0 {
                    d /= cfg.speed.clamp(0.25, 4.0);
                }
                d
            };
            let gif_out = output_container == "gif";
            let clips_warning: Option<String> = if gif_out {
                Some(t_or(
                    "clips.notAvailable",
                    "Clips are not available for GIF or audio output.",
                ).to_string())
            } else if out_dur <= 0.0 {
                Some(t_or(
                    "clips.durationUnknown",
                    "The video's duration is not known yet.",
                ).to_string())
            } else if cfg.clips_mode == "count" {
                if cfg.clip_count < 2 {
                    Some(t_or("clips.invalidCount", "Enter at least 2 clips.").to_string())
                } else if (cfg.clip_count as f64) > out_dur.floor() {
                    Some(t_or(
                        "clips.tooMany",
                        "Too many clips. Each clip must be at least 1 second.",
                    ).to_string())
                } else {
                    None
                }
            } else if cfg.clip_length_secs < 1.0 {
                Some(t_or(
                    "clips.invalidLength",
                    "Enter a clip length above 0.",
                ).to_string())
            } else if cfg.clip_length_secs >= out_dur {
                Some(crate::i18n::t_fmt(
                    "clips.tooLong",
                    "Clip length must be shorter than the video ({{duration}}).",
                    &[("duration", &format_duration_secs(out_dur))],
                ))
            } else {
                None
            };
            let clips_label: Option<String> = if !cfg.enable_clips {
                None
            } else if cfg.clips_mode == "time" {
                let c = get_clip_count(out_dur, cfg.clip_length_secs);
                if c > 0 {
                    Some(if c == 1 {
                        crate::i18n::t_fmt("clips.count_one", "{{count}} clip", &[("count", &c.to_string())])
                    } else {
                        crate::i18n::t_fmt("clips.count_other", "{{count}} clips", &[("count", &c.to_string())])
                    })
                } else {
                    None
                }
            } else if out_dur > 0.0 && cfg.clip_count > 0 {
                Some(crate::i18n::t_fmt(
                    "clips.eachClip",
                    "{{duration}} each",
                    &[(
                        "duration",
                        &format_duration_secs(out_dur / cfg.clip_count as f64),
                    )],
                ))
            } else {
                None
            };
            let max_clips_val: f64 = if out_dur > 0.0 {
                (out_dur.floor() as f64).max(2.0)
            } else {
                1440.0
            };
            let clips_mode_idx = if cfg.clips_mode == "time" { 1 } else { 0 };
            let mut clips_body = div().w_full().flex().flex_col().gap(px(12.0));
            clips_body = clips_body.child(
                GlidingToggle::new(
                    "vid-clips-mode",
                    vec![
                        GlidingToggleOption::text(
                            "count",
                            t_or("clips.modes.count", "Total clips"),
                        ),
                        GlidingToggleOption::text(
                            "time",
                            t_or("clips.modes.time", "Timed clips"),
                        ),
                    ],
                )
                .value(cfg.clips_mode.clone())
                .disabled(inputs_disabled || gif_out)
                .on_change(move |v, _w, cx| {
                    a_cl_mode.update(cx, |this, cx| {
                        this.video_config.clips_mode = v.to_string();
                        cx.notify();
                    });
                }),
            );
            clips_body = clips_body.child(SlidingPanels::new(
                "vid-clips-panels",
                clips_mode_idx,
                vec![
                    StepperInput::new("vid-clips-count", cfg.clip_count as f64)
                        .min_value(2.0)
                        .max_value(max_clips_val)
                        .step(1.0)
                        .decimals(0)
                        .unit(
                            div()
                                .text_size(px(12.0))
                                .text_color(muted)
                                .child(t_or("clips.countUnit", "clips")),
                        )
                        .disabled(inputs_disabled || gif_out)
                        .on_change(move |v, _w, cx| {
                            a_cl_count.update(cx, |this, cx| {
                                this.video_config.clip_count =
                                    (v.round() as i64).max(2) as u32;
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                    StepperInput::new(
                        "vid-clips-length",
                        cfg.clip_length_secs
                            / if self.clips_in_minutes { 60.0 } else { 1.0 },
                    )
                    .min_value(if self.clips_in_minutes { 0.1 } else { 1.0 })
                    .max_value(if self.clips_in_minutes { 1440.0 } else { 86400.0 })
                    .step(1.0)
                    .decimals(if self.clips_in_minutes { 1 } else { 0 })
                    .unit(
                        UnitSwitch::new(
                            "vid-clips-unit",
                            t_or("clips.seconds", "sec"),
                            t_or("clips.minutes", "min"),
                            self.clips_in_minutes,
                        )
                        .disabled(inputs_disabled || gif_out)
                        .on_toggle(move |_w, cx| {
                            a_cl_unit.update(cx, |this, cx| {
                                this.clips_in_minutes = !this.clips_in_minutes;
                                cx.notify();
                            });
                        }),
                    )
                    .disabled(inputs_disabled || gif_out)
                    .on_change(move |v, _w, cx| {
                        a_cl_len.update(cx, |this, cx| {
                            let scale = if this.clips_in_minutes { 60.0 } else { 1.0 };
                            this.video_config.clip_length_secs =
                                (v * scale).round().max(1.0);
                            cx.notify();
                        });
                    })
                    .into_any_element(),
                ],
            ));
            if let Some(warning) = &clips_warning {
                clips_body = clips_body.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(217, 119, 6))
                        .child(warning.clone()),
                );
            }
            let clips_trailing: Option<AnyElement> = clips_label.clone().map(|label| {
                div()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(label)
                    .into_any_element()
            });
            let clips_section = setting_toggle_row_ex(
                window,
                cx,
                "vid-sec-clips",
                t_or("clips.title", "Clips"),
                cfg.enable_clips,
                inputs_disabled,
                tokens,
                move |v, _w, cx| {
                    a_cl1.update(cx, |this, cx| {
                        this.video_config.enable_clips = v;
                        if v {
                            if this.video_config.clip_length_secs <= 0.0 {
                                this.video_config.clip_length_secs = 60.0;
                            }
                            if this.video_config.clips_mode.is_empty() {
                                this.video_config.clips_mode = "count".to_string();
                            }
                            if this.video_config.clip_count == 0 {
                                this.video_config.clip_count = 2;
                            }
                        }
                        cx.notify();
                    });
                },
                clips_body.into_any_element(),
                clips_trailing,
            );
            sections.push(
                div()
                    .w_full()
                    .opacity(video_only_opacity)
                    .child(clips_section)
                .into_any_element(),
            );
            sections.push(Divider::horizontal().into_any_element());
        }

        let is_gif_out = cfg.extension.eq_ignore_ascii_case("gif");
        let resolved_ext = cfg.resolved_extension(&media.extension);
        let app_wm = app.clone();
        let a_strip = app.clone();
        let strip_section = setting_toggle_row(
            window,
            cx,
            "vid-sec-strip",
            t_or("metadata.strip", "Strip Metadata"),
            !cfg.keep_metadata,
            inputs_disabled || is_gif_out,
            tokens,
            move |v, _w, cx| {
                a_strip.update(cx, |this, cx| {
                    let is_ba = is_audio_file && is_batch_ctx;
                    this.video_cfg_mut(is_ba).keep_metadata = !v;
                    cx.notify();
                });
            },
            div().into_any_element(),
        );
        sections.push(strip_section);

        // Custom Metadata editor fields (Tauri Metadata.tsx parity): shown when
        // Strip Metadata is OFF on single media (not GIF, not batch).
        if cfg.keep_metadata && !is_gif_out && !is_batch_ctx {
            let hide_video_fields =
                matches!(resolved_ext.as_str(), "wav" | "flac" | "ogg" | "opus");
            let limited_container = matches!(resolved_ext.as_str(), "mov" | "avi" | "ts");
            let mut fields: Vec<(&'static str, &'static str, Option<String>)> = vec![
                ("title", t_or("metadata.title", "Title"), cfg.custom_metadata.title.clone()),
                ("artist", t_or("metadata.artist", "Artist"), cfg.custom_metadata.artist.clone()),
                ("album", t_or("metadata.album", "Album"), cfg.custom_metadata.album.clone()),
                ("genre", t_or("metadata.genre", "Genre"), cfg.custom_metadata.genre.clone()),
                ("year", t_or("metadata.year", "Year"), cfg.custom_metadata.year.clone()),
            ];
            if !hide_video_fields {
                fields.push((
                    "description",
                    t_or("metadata.description", "Description"),
                    cfg.custom_metadata.description.clone(),
                ));
                fields.push((
                    "synopsis",
                    t_or("metadata.synopsis", "Synopsis"),
                    cfg.custom_metadata.synopsis.clone(),
                ));
            }
            fields.push((
                "comment",
                t_or("metadata.comment", "Comment"),
                cfg.custom_metadata.comment.clone(),
            ));
            fields.push((
                "copyright",
                t_or("metadata.copyright", "Copyright"),
                cfg.custom_metadata.copyright.clone(),
            ));

            let mut meta_col = div().w_full().flex().flex_col().gap(px(8.0));
            if limited_container {
                meta_col = meta_col.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(217, 119, 6))
                        .child(t_or(
                            "metadata.limitedSupport",
                            "Some metadata fields may not be supported by this container format.",
                        )),
                );
            }
            let mut pending_updates: Vec<(&'static str, String)> = Vec::new();
            for (field_key, label, cur_val) in fields {
                let cur_str = cur_val.unwrap_or_default();
                let inp = window.use_keyed_state(
                    ElementId::Name(format!("vid-meta-{field_key}").into()),
                    cx,
                    |w, cx| {
                        gpui_kit::component::input::InputState::new(w, cx)
                            .placeholder(label)
                            .default_value(cur_str.clone())
                    },
                );
                let synced = window.use_keyed_state(
                    ElementId::Name(format!("vid-meta-sync-{field_key}").into()),
                    cx,
                    |_w, _cx| Rc::new(std::cell::RefCell::new(cur_str.clone())),
                );
                let synced_cell = synced.read(cx).clone();
                let typed = inp.read(cx).value().to_string();
                if typed != *synced_cell.borrow() {
                    *synced_cell.borrow_mut() = typed.clone();
                    pending_updates.push((field_key, typed));
                } else if typed != cur_str {
                    *synced_cell.borrow_mut() = cur_str.clone();
                    inp.update(cx, |st, cx| {
                        st.set_value(cur_str, window, cx);
                    });
                }
                meta_col = meta_col.child(
                    crate::ui::TextInput::new(
                        ElementId::Name(format!("vid-meta-ti-{field_key}").into()),
                        inp,
                    )
                    .label(label)
                    .disabled(inputs_disabled),
                );
            }
            if !pending_updates.is_empty() {
                cx.spawn(async move |this, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let m = &mut this.video_config.custom_metadata;
                        for (k, v) in pending_updates {
                            let val = if v.trim().is_empty() { None } else { Some(v) };
                            match k {
                                "title" => m.title = val,
                                "artist" => m.artist = val,
                                "album" => m.album = val,
                                "genre" => m.genre = val,
                                "year" => m.year = val,
                                "description" => m.description = val,
                                "synopsis" => m.synopsis = val,
                                "comment" => m.comment = val,
                                "copyright" => m.copyright = val,
                                _ => {}
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            sections.push(meta_col.into_any_element());
        }

        // Watermark (Tauri 5.0 parity): after Metadata, single-video
        // only (needs preview dimensions), faded for audio outputs.
        if !is_audio_file && !is_batch_ctx && media.width.is_some() && media.height.is_some() {
            sections.push(Divider::horizontal().into_any_element());
            sections.push(
                div()
                    .w_full()
                    .opacity(video_only_opacity)
                    .child(self.render_watermark_section(
                        super::watermark_ui::WatermarkTarget::Video,
                        tokens,
                        app_wm,
                        window,
                        cx,
                        is_audio_out,
                    ))
                    .into_any_element(),
            );
        }

        let mut col = div().w_full().flex().flex_col().gap(px(10.0)).pb(px(12.0));
        for section in sections {
            col = col.child(section);
        }
        col.into_any_element()
    }

    /// ⌘+Shift+Enter kbd hint on Process/Cancel, revealed while
    /// ⌘/Ctrl is held with a smooth width/opacity transition
    /// (Tauri ShortcutHint parity). Always mounted; width animates
    /// 0 <-> full on held toggles only (never on first mount).
    fn shortcut_hint_el(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        state_name: &'static str,
        anim_prefix: &'static str,
    ) -> AnyElement {
        let state = window.use_keyed_state(
            ElementId::Name(state_name.into()),
            cx,
            |_w, _cx| ShortcutHintAnim {
                shown: false,
                gen: 0,
            },
        );
        let (shown, gen) = state.update(cx, |st, _cx| {
            if st.shown != self.command_held {
                st.shown = self.command_held;
                st.gen += 1;
            }
            (st.shown, st.gen)
        });
        let text = if cfg!(target_os = "macos") {
            "⌘ ⇧ ↵".to_string()
        } else {
            format!(
                "{} {} {}",
                t_or("keys.ctrl", "Ctrl"),
                t_or("keys.shift", "Shift"),
                t_or("keys.enter", "Enter")
            )
        };
        let full_w: f32 = if cfg!(target_os = "macos") { 58.0 } else { 104.0 };
        let chip = div()
            .ml(px(4.0))
            .px(px(6.0))
            .py(px(1.0))
            .rounded(px(6.0))
            .bg(rgba(0, 0, 0, 0.15))
            .text_size(px(11.0))
            .whitespace_nowrap()
            .flex_none()
            .child(text);
        // Negative right margin cancels the button's 8px content gap
        // so the label stays centered while the hint is collapsed.
        let wrap = div()
            .flex_none()
            .overflow_hidden()
            .mr(px(-8.0))
            .child(chip);
        if gen == 0 {
            wrap.w(px(if shown { full_w } else { 0.0 }))
                .opacity(if shown { 1.0 } else { 0.0 })
                .into_any_element()
        } else {
            wrap.with_animation(
                ElementId::Name(format!("{anim_prefix}-{gen}").into()),
                anim(150),
                move |el, delta| {
                    let w = if shown {
                        full_w * delta
                    } else {
                        full_w * (1.0 - delta)
                    };
                    el.w(px(w))
                        .opacity(if shown { delta } else { 1.0 - delta })
                },
            )
            .into_any_element()
        }
    }

    pub(crate) fn render_bottom_action_bar(
        &self,
        tokens: &ThemeTokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.batch.selected_media_index.is_some() && self.compression_output.is_none() {
            return div().into_any_element();
        }
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();

        if self.is_compressing {
            // Progress lives in the preview box now (slideshow + big
            // filled %); the bottom bar keeps only Cancel, two-step
            // like Tauri: first click arms "Confirm Cancel" (solid,
            // auto-reverts after 5s), second click cancels and the
            // button shows a disabled "Cancelling…" while it lands.
            let (btn_label, btn_variant) = if self.is_cancelling {
                (
                    t_or("compression.cancelling", "Cancelling..."),
                    ButtonVariant::Solid,
                )
            } else if self.cancel_confirm_pending {
                (
                    t_or("compression.confirmCancel", "Confirm Cancel"),
                    ButtonVariant::Solid,
                )
            } else {
                (t_or("common.cancel", "Cancel"), ButtonVariant::Flat)
            };
            let mut cancel_btn = Button::new("vid-cancel-btn")
                .size(ButtonSize::Md)
                .variant(btn_variant)
                .color(ButtonColor::Danger)
                .full_width()
                .label(btn_label)
                .loading(self.is_cancelling)
                .disabled(self.is_cancelling)
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    if this.is_cancelling {
                        return;
                    }
                    if !this.cancel_confirm_pending {
                        this.set_cancel_confirm(true, cx);
                    } else {
                        this.confirm_cancel_compression(cx);
                    }
                }));
            cancel_btn = cancel_btn
                .end_content(self.shortcut_hint_el(window, cx, "vid-cancel-hint-anim", "vid-cancel-hint"));
            return div()
                .w_full()
                .opacity(self.cancel_btn_opacity)
                .child(cancel_btn)
                .into_any_element();
        }

        if let Some(ref out) = self.compression_output {
            // Tauri SaveMedia parity: one primary button whose state
            // follows the output settings:
            // - not yet saved (save location = Ask): "Save Media"
            //   (download icon) — click prompts for the destination;
            // - saving: disabled "Saving..." with spinner;
            // - already saved (auto-saved to same/fixed folder, or
            //   just saved manually): disabled "Saved" with tick.
            // Side icon buttons: reveal-in-finder once saved, and copy
            // output file to clipboard (available right after a
            // successful compression, saved or not).
            let is_saved = out.saved_path.is_some();
            let is_saving = self.is_saving_output;
            let (save_label, end_icon) = if is_saving {
                (t_or("save.saving", "Saving..."), None)
            } else if is_saved {
                (t_or("save.saved", "Saved"), Some(CompressoIconName::Tick))
            } else {
                (
                    t_or("save.saveMedia", "Save Media"),
                    Some(CompressoIconName::Download),
                )
            };
            let mut main_btn = Button::new("vid-save-btn")
                .size(ButtonSize::Md)
                .full_width()
                .variant(ButtonVariant::Solid)
                .color(ButtonColor::Primary)
                .label(save_label)
                .loading(is_saving)
                .disabled(is_saving || is_saved)
                .on_click(cx.listener(|this, _ev, _w, cx| {
                    this.save_current_output(cx);
                }));
            if let Some(icon) = end_icon {
                main_btn = main_btn.end_content(
                    CompressoIcon::new(icon)
                        .size(16.0)
                        .color(rgb(WHITE1.0, WHITE1.1, WHITE1.2)),
                );
            }
            // Local 40px glass squares matching the Md CTA height
            // (the shared Button's icon-only box is 32px; adjusted
            // here only, per user direction).
            let glass = crate::ui::glass::glass_surface(tokens.dark);
            let mut row = div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w(px(0.0)).child(main_btn));
            if let Some(ref dest) = out.saved_path {
                let dest = dest.clone();
                row = row.child(div().flex_none().child(Tooltip::new(
                    "vid-show-saved-tip",
                    t_or("common.showInFileManager", "Show in File Explorer"),
                    div()
                        .id("vid-show-saved-btn")
                        .w(px(40.0))
                        .h(px(40.0))
                        .min_w(px(40.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(glass.border)
                        .bg(glass.background.clone())
                        .shadow(glass.shadows.clone())
                        .cursor_pointer()
                        .hover({
                            let hov = crate::ui::glass::glass_surface_hover(tokens.dark);
                            move |mut st| {
                                st = st.bg(hov.background.clone());
                                st = st.border_color(hov.border);
                                if !hov.shadows.is_empty() {
                                    st = st.shadow(hov.shadows.clone());
                                }
                                st
                            }
                        })
                        .on_click(move |_ev, _w, cx| {
                            if let Err(err) = reveal_in_file_manager(&dest) {
                                crate::ui::toast::error(cx, err);
                            }
                        })
                        .child(
                            CompressoIcon::new(CompressoIconName::FileExplorer)
                                .size(18.0)
                                .color(fg),
                        ),
                )));
            }
            row = row.child(div().flex_none().child(Tooltip::new(
                "vid-copy-output-tip",
                t_or("batch.copyOutput", "Copy output to clipboard"),
                div()
                    .id("vid-copy-output-btn")
                    .w(px(40.0))
                    .h(px(40.0))
                    .min_w(px(40.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(glass.border)
                    .bg(glass.background.clone())
                    .shadow(glass.shadows.clone())
                    .cursor_pointer()
                    .hover({
                        let hov = crate::ui::glass::glass_surface_hover(tokens.dark);
                        move |mut st| {
                            st = st.bg(hov.background.clone());
                            st = st.border_color(hov.border);
                            if !hov.shadows.is_empty() {
                                st = st.shadow(hov.shadows.clone());
                            }
                            st
                        }
                    })
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        this.copy_output_to_clipboard(cx);
                    }))
                    .child(
                        CompressoIcon::new(CompressoIconName::Copy)
                            .size(24.0)
                            .color(fg),
                    ),
            )));
            return row.into_any_element();
        }

        let invalid_target_size = match self.active_single_media() {
            Some(m) if m.kind == crate::core::probe::MediaKind::Image => {
                self.image_config.mode == "targetSize"
                    && !self.image_config.supports_target_size(&m.extension)
            }
            Some(_) => {
                self.video_config.mode == "targetSize"
                    && self.video_config.extension.eq_ignore_ascii_case("gif")
            }
            None => false,
        };
        let mut process_btn = Button::new("vid-process-btn")
            .size(ButtonSize::Md)
            .variant(ButtonVariant::Solid)
            .color(ButtonColor::Primary)
            .full_width()
            .disabled(self.is_loading_media || self.image_preview_loading || invalid_target_size)
            .label(t_or("compression.process", "Process"))
            .on_click(cx.listener(|this, _ev, _w, cx| {
                if matches!(
                    this.active_single_media().map(|m| m.kind),
                    Some(crate::core::probe::MediaKind::Image)
                ) {
                    this.start_image_compression(cx);
                } else {
                    this.start_video_compression(cx);
                }
            }));
        process_btn = process_btn.end_content(
            self.shortcut_hint_el(window, cx, "vid-process-hint-anim", "vid-process-hint"),
        );
        process_btn.into_any_element()
    }

    /// One tab's content column (sections joined with spacing), built
    /// from already-fetched ffprobe data. Mirrors Tauri's per-tab
    /// displays in VideoInfo.tsx (Container/Video/Audio/Subtitles/
    /// Chapters/Metadata), field order included.
    fn info_tab_content(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        tab: &str,
        app: Entity<CompressoApp>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let primary = tokens.primary();

        let info_row = |k: &str, v: String| {
            div()
                .w_full()
                .py(px(9.0))
                .flex()
                .flex_row()
                .justify_between()
                .gap(px(12.0))
                .child(div().text_size(px(12.5)).text_color(muted).child(k.to_string()))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .max_w(px(340.0))
                        .overflow_hidden()
                        .child(v),
                )
        };

        let rows_col = |items: Vec<(String, String)>| {
            let mut col = div().w_full().flex().flex_col();
            for (i, (k, v)) in items.into_iter().enumerate() {
                if i > 0 {
                    col = col.child(Divider::horizontal());
                }
                col = col.child(info_row(&k, v));
            }
            col.into_any_element()
        };

        let start_case = |k: &str| -> String {
            k.split(|c| c == '_' || c == '-')
                .filter(|w| !w.is_empty())
                .map(|w| {
                    let mut cs = w.chars();
                    match cs.next() {
                        Some(f) => f.to_uppercase().collect::<String>() + cs.as_str(),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        };

        let empty_state = |text: String| {
            div()
                .w_full()
                .py(px(36.0))
                .flex()
                .justify_center()
                .child(div().text_size(px(12.5)).text_color(muted).child(text))
                .into_any_element()
        };
        let heading = |text: String| {
            div()
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(primary)
                .child(text)
                .into_any_element()
        };

        let mut sections: Vec<AnyElement> = Vec::new();
        match tab {
            "video" => {
                if self.info_video_streams.is_empty() {
                    sections.push(empty_state("No video streams found".to_string()));
                }
                let n = self.info_video_streams.len();
                for (i, s) in self.info_video_streams.iter().enumerate() {
                    sections.push(heading(format!(
                        "{}{}",
                        t_or("mediaInfo.videoStream", "Video Stream"),
                        if n > 1 { format!(" {}", i + 1) } else { String::new() }
                    )));
                    let mut items: Vec<(String, String)> = Vec::new();
                    items.push((
                        "Codec".to_string(),
                        format!(
                            "{} ({})",
                            s.codec,
                            if s.codec_long_name.is_empty() {
                                "Not Available"
                            } else {
                                &s.codec_long_name
                            }
                        ),
                    ));
                    if !s.profile.is_empty() {
                        items.push(("Profile".to_string(), s.profile.clone()));
                    }
                    items.push((
                        "Width".to_string(),
                        if s.width > 0 { format!("{}px", s.width) } else { "—".to_string() },
                    ));
                    items.push((
                        "Height".to_string(),
                        if s.height > 0 { format!("{}px", s.height) } else { "—".to_string() },
                    ));
                    if s.coded_width > 0
                        && s.coded_height > 0
                        && (s.coded_width != s.width || s.coded_height != s.height)
                    {
                        items.push(("Coded Width".to_string(), format!("{}px", s.coded_width)));
                        items.push(("Coded Height".to_string(), format!("{}px", s.coded_height)));
                    }
                    if !s.r_frame_rate.is_empty() {
                        items.push(("Frame Rate".to_string(), s.r_frame_rate.clone()));
                    }
                    if !s.avg_frame_rate.is_empty() {
                        items.push(("Avg Frame Rate".to_string(), s.avg_frame_rate.clone()));
                    }
                    if !s.pix_fmt.is_empty() {
                        items.push(("Pixel Format".to_string(), s.pix_fmt.clone()));
                    }
                    if let Some(v) = &s.color_space {
                        items.push(("Color Space".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.color_range {
                        items.push(("Color Range".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.color_primaries {
                        items.push(("Color Primaries".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.color_transfer {
                        items.push(("Color Transfer".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.chroma_location {
                        items.push(("Chroma Location".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.bit_rate {
                        items.push(("Bitrate".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.duration {
                        let shown = v
                            .parse::<f64>()
                            .map(format_duration)
                            .unwrap_or_else(|_| v.clone());
                        items.push(("Duration".to_string(), shown));
                    }
                    if let Some(v) = &s.nb_frames {
                        items.push(("Total Frames".to_string(), v.clone()));
                    }
                    if let Some(v) = s.refs {
                        items.push(("Reference Frames".to_string(), v.to_string()));
                    }
                    if let Some(v) = s.gop_size {
                        items.push(("GOP Size".to_string(), v.to_string()));
                    }
                    if let Some(v) = s.level {
                        items.push(("Codec Level".to_string(), v.to_string()));
                    }
                    if !s.field_order.is_empty() && s.field_order != "progressive" {
                        items.push(("Field Order".to_string(), s.field_order.clone()));
                    }
                    if !s.time_base.is_empty() && s.time_base != "0/0" {
                        items.push(("Time Base".to_string(), s.time_base.clone()));
                    }
                    if let Some(r) = s.rotation {
                        if r != 0.0 {
                            items.push(("Rotation".to_string(), format!("{r}°")));
                        }
                    }
                    sections.push(rows_col(items));
                }
            }
            "audio" => {
                if self.info_audio_streams.is_empty() {
                    sections.push(empty_state("No audio streams found".to_string()));
                }
                let n = self.info_audio_streams.len();
                for (i, s) in self.info_audio_streams.iter().enumerate() {
                    sections.push(heading(format!(
                        "{}{}",
                        t_or("mediaInfo.audioStream", "Audio Stream"),
                        if n > 1 { format!(" {}", i + 1) } else { String::new() }
                    )));
                    let mut items: Vec<(String, String)> = Vec::new();
                    items.push((
                        "Codec".to_string(),
                        format!(
                            "{} / {}",
                            if s.codec.is_empty() {
                                "Not Available".to_string()
                            } else {
                                s.codec.to_uppercase()
                            },
                            if s.codec_long_name.is_empty() {
                                "Not Available"
                            } else {
                                &s.codec_long_name
                            }
                        ),
                    ));
                    if let Some(v) = &s.profile {
                        items.push(("Profile".to_string(), v.clone()));
                    }
                    items.push((
                        "Channels".to_string(),
                        if s.channels.is_empty() { "—".to_string() } else { s.channels.clone() },
                    ));
                    if !s.channel_layout.is_empty() {
                        items.push(("Channel Layout".to_string(), s.channel_layout.clone()));
                    }
                    if !s.sample_rate.is_empty() {
                        items.push(("Sample Rate".to_string(), format!("{} Hz", s.sample_rate)));
                    }
                    if let Some(v) = &s.sample_fmt {
                        items.push(("Sample Format".to_string(), v.clone()));
                    }
                    if let Some(v) = s.bits_per_sample {
                        items.push(("Bits Per Sample".to_string(), v.to_string()));
                    }
                    if let Some(v) = &s.bit_rate {
                        let shown = v
                            .parse::<u64>()
                            .map(|b| format!("{} kbps", b / 1000))
                            .unwrap_or_else(|_| v.clone());
                        items.push(("Bitrate".to_string(), shown));
                    }
                    if let Some(v) = &s.duration {
                        let shown = v
                            .parse::<f64>()
                            .map(format_duration)
                            .unwrap_or_else(|_| v.clone());
                        items.push(("Duration".to_string(), shown));
                    }
                    if let Some(v) = &s.language {
                        items.push(("Language".to_string(), v.clone()));
                    }
                    if let Some(tags) = &s.tags {
                        if !tags.is_empty() {
                            items.push(("Metadata Tags".to_string(), " ".to_string()));
                            for (k, v) in tags {
                                items.push((start_case(k), v.clone()));
                            }
                        }
                    }
                    sections.push(rows_col(items));
                }
            }
            "subtitles" => {
                if self.info_subtitle_streams.is_empty() {
                    sections.push(empty_state("No subtitle streams found".to_string()));
                }
                for (i, s) in self.info_subtitle_streams.iter().enumerate() {
                    // Tauri always interpolates the number (the locale
                    // string is "Subtitle Stream {{number}}").
                    let num = (i + 1).to_string();
                    let is_bitmap = matches!(
                        s.codec.to_ascii_lowercase().as_str(),
                        "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" | "xsub" | "pgssub"
                    );
                    let mut head_row = div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(heading(t_fmt(
                            "mediaInfo.subtitleStream",
                            "Subtitle Stream {{number}}",
                            &[("number", num.as_str())],
                        )));
                    if !is_bitmap {
                        let stream_idx = s.index as i64;
                        let lang_tag = s.language.clone().unwrap_or_else(|| format!("track{}", i + 1));
                        let video_path = media.path.clone();
                        let video_path_vtt = video_path.clone();
                        let lang_vtt = lang_tag.clone();
                        let app_srt = app.clone();
                        let app_vtt = app.clone();
                        head_row = head_row.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    Button::new(ElementId::Name(
                                        format!("vid-info-sub-srt-{i}").into(),
                                    ))
                                    .size(ButtonSize::Xs)
                                    .variant(ButtonVariant::Flat)
                                    .label("SRT")
                                    .on_click(move |_ev, _w, cx| {
                                        let vp = video_path.clone();
                                        let lt = lang_tag.clone();
                                        app_srt.update(cx, |this, cx| {
                                            this.extract_subtitle_stream(
                                                vp,
                                                stream_idx,
                                                &lt,
                                                "srt",
                                                cx,
                                            );
                                        });
                                    }),
                                )
                                .child(
                                    Button::new(ElementId::Name(
                                        format!("vid-info-sub-vtt-{i}").into(),
                                    ))
                                    .size(ButtonSize::Xs)
                                    .variant(ButtonVariant::Flat)
                                    .label("VTT")
                                    .on_click(move |_ev, _w, cx| {
                                        let vp = video_path_vtt.clone();
                                        let lt = lang_vtt.clone();
                                        app_vtt.update(cx, |this, cx| {
                                            this.extract_subtitle_stream(
                                                vp,
                                                stream_idx,
                                                &lt,
                                                "vtt",
                                                cx,
                                            );
                                        });
                                    }),
                                ),
                        );
                    }
                    sections.push(head_row.into_any_element());
                    let mut items: Vec<(String, String)> = Vec::new();
                    items.push((
                        "Codec".to_string(),
                        format!("{} ({})", s.codec, s.codec_long_name),
                    ));
                    if let Some(v) = &s.language {
                        items.push(("Language".to_string(), v.clone()));
                    }
                    if let Some(v) = &s.title {
                        items.push(("Title".to_string(), v.clone()));
                    }
                    let d = &s.disposition;
                    let mut flags: Vec<&str> = Vec::new();
                    if d.default {
                        flags.push("Default");
                    }
                    if d.forced {
                        flags.push("Forced");
                    }
                    if d.attached_pic {
                        flags.push("Attached Picture");
                    }
                    if d.comment {
                        flags.push("Comment");
                    }
                    if d.karaoke {
                        flags.push("Karaoke");
                    }
                    if d.lyrics {
                        flags.push("Lyrics");
                    }
                    if !flags.is_empty() {
                        items.push(("Disposition".to_string(), flags.join(", ")));
                    }
                    sections.push(rows_col(items));
                }
            }
            "chapters" => {
                if self.info_chapters.is_empty() {
                    sections.push(empty_state("No chapters found".to_string()));
                }
                for (i, ch) in self.info_chapters.iter().enumerate() {
                    let mut head = div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_baseline()
                        .justify_between()
                        .gap(px(12.0))
                        .child(heading(format!(
                            "{}{}",
                            t_fmt(
                                "mediaInfo.chapter",
                                "Chapter {{number}}",
                                &[("number", (i + 1).to_string().as_str())],
                            ),
                            if ch.id != 0 {
                                format!(" (#{})", ch.id)
                            } else {
                                String::new()
                            }
                        )));
                    if let Some(title) = &ch.title {
                        head = head.child(
                            div()
                                .text_size(px(12.5))
                                .text_color(muted)
                                .max_w(px(260.0))
                                .overflow_hidden()
                                .child(title.clone()),
                        );
                    }
                    sections.push(head.into_any_element());
                    let mut items: Vec<(String, String)> = Vec::new();
                    items.push(("Start".to_string(), format!("{:.2}s", ch.start)));
                    items.push(("End".to_string(), format!("{:.2}s", ch.end)));
                    items.push((
                        "Duration".to_string(),
                        format_duration(ch.end - ch.start),
                    ));
                    if !ch.time_base.is_empty() && ch.time_base != "0/0" {
                        items.push(("Time Base".to_string(), ch.time_base.clone()));
                    }
                    sections.push(rows_col(items));
                }
            }
            "metadata" => {
                let tags: Vec<(String, String)> = self
                    .info_container
                    .as_ref()
                    .and_then(|c| c.tags.clone())
                    .unwrap_or_default();
                if tags.is_empty() {
                    sections.push(empty_state("No metadata found".to_string()));
                } else {
                    let items: Vec<(String, String)> = tags
                        .into_iter()
                        .map(|(k, v)| (start_case(&k), v))
                        .collect();
                    sections.push(rows_col(items));
                }
            }
            _ => {
                // Container tab (default). Falls back to the probed
                // basics until/if container ffprobe data is unavailable.
                if let Some(info) = &self.info_container {
                    let mut items: Vec<(String, String)> = Vec::new();
                    if !info.filename.is_empty() {
                        items.push(("Full Path".to_string(), info.filename.clone()));
                    }
                    if !info.format_name.is_empty() {
                        items.push(("Format Name".to_string(), info.format_name.clone()));
                    }
                    if !info.format_long_name.is_empty() {
                        items.push(("Format".to_string(), info.format_long_name.clone()));
                    }
                    if let Some(d) = info.duration {
                        items.push(("Duration".to_string(), format_duration(d)));
                    }
                    if info.size > 0 {
                        items.push(("Size".to_string(), format_bytes(info.size)));
                    }
                    if let Some(br) = info.bit_rate {
                        items.push(("Bitrate".to_string(), format!("{} kbps", br / 1000)));
                    }
                    if info.nb_streams > 0 {
                        items.push(("Total Streams".to_string(), info.nb_streams.to_string()));
                    }
                    sections.push(rows_col(items));
                } else {
                    sections.push(rows_col(vec![
                        (
                            "File name".to_string(),
                            self.info_path
                                .as_ref()
                                .and_then(|p| p.file_name())
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| media.file_name.clone()),
                        ),
                        (
                            "Path".to_string(),
                            self.info_path
                                .clone()
                                .unwrap_or_else(|| media.path.clone())
                                .to_string_lossy()
                                .to_string(),
                        ),
                        ("Size".to_string(), format_bytes(media.size_bytes)),
                        (
                            "Dimensions".to_string(),
                            match (media.width, media.height) {
                                (Some(w), Some(h)) => format!("{w} × {h}"),
                                _ => "Unknown".to_string(),
                            },
                        ),
                        (
                            "Duration".to_string(),
                            media
                                .duration_secs
                                .map(format_duration)
                                .unwrap_or_else(|| "Unknown".to_string()),
                        ),
                        (
                            "Frame rate".to_string(),
                            media
                                .fps
                                .map(|f| format!("{f:.2} fps"))
                                .unwrap_or_else(|| "Unknown".to_string()),
                        ),
                        (
                            "Video codec".to_string(),
                            media
                                .video_codec
                                .clone()
                                .unwrap_or_else(|| "None".to_string()),
                        ),
                        (
                            "Audio codec".to_string(),
                            media
                                .audio_codec
                                .clone()
                                .unwrap_or_else(|| "None".to_string()),
                        ),
                        (
                            "Bitrate".to_string(),
                            media
                                .bitrate_bps
                                .map(|b| format!("{} kbps", b / 1000))
                                .unwrap_or_else(|| "Unknown".to_string()),
                        ),
                    ]));
                }
            }
        }

        let mut col = div().w_full().flex().flex_col().gap(px(18.0));
        for section in sections {
            col = col.child(section);
        }
        col.into_any_element()
    }

    pub(crate) fn render_preset_save_modal(
        &self,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();
        let danger = tokens.danger();
        let media_type = if self
            .active_single_media()
            .is_some_and(|m| matches!(m.kind, MediaKind::Audio))
        {
            "audio"
        } else {
            "video"
        };
        let name_input = window.use_keyed_state(
            ElementId::Name("vid-save-preset-name".into()),
            cx,
            |window, cx| {
                gpui_kit::component::input::InputState::new(window, cx)
                    .placeholder("Preset name")
                    .default_value("")
            },
        );
        let save_loc_state = window.use_keyed_state(
            ElementId::Name("vid-save-preset-loc".into()),
            cx,
            |_w, _cx| String::from("standard"),
        );
        let save_folder_state = window.use_keyed_state(
            ElementId::Name("vid-save-preset-folder".into()),
            cx,
            |_w, _cx| None::<String>,
        );
        let tpl_input = window.use_keyed_state(
            ElementId::Name("vid-save-preset-tpl".into()),
            cx,
            |window, cx| {
                gpui_kit::component::input::InputState::new(window, cx)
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
                    .any(|p| p.media_type == media_type && p.name.eq_ignore_ascii_case(&cur_name)));
        let save_loc = save_loc_state.read(cx).clone();
        let save_folder = save_folder_state.read(cx).clone();

        let a_close = app.clone();
        let name_for_save = name_input.clone();
        let loc_for_save = save_loc_state.clone();
        let folder_for_save = save_folder_state.clone();
        let tpl_for_save = tpl_input.clone();
        let loc_sel = save_loc_state.clone();
        let folder_pick = save_folder_state.clone();

        let mut body = ModalBody::new()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(fg)
                            .child(t_or("presets.save.name", "Preset name")),
                    )
                    .child(TextInput::new("vid-save-preset-input", name_input.clone())),
            );
        if is_duplicate {
            body = body.child(
                div()
                    .text_size(px(11.5))
                    .text_color(danger)
                    .child(t_or(
                        "presets.duplicateName",
                        "A preset with this name already exists.",
                    )),
            );
        }
        body = body.child(
            Select::new(
                "vid-save-preset-loc-sel",
                vec![
                    SelectOption::new("standard", "Same as the Standard preset"),
                    SelectOption::new("sameFolder", "Same folder as original"),
                    SelectOption::new("fixedFolder", "Fixed folder"),
                    SelectOption::new("ask", "Ask every time"),
                ],
            )
            .label(t_or("presets.output.location", "Save location"))
            .selected_value(save_loc.clone())
            .on_change(move |v, _w, cx| {
                loc_sel.update(cx, |s, cx| {
                    *s = v.to_string();
                    cx.notify();
                });
            }),
        );
        if save_loc == "fixedFolder" {
            let folder_label = save_folder
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name().and_then(|n| n.to_str()))
                .unwrap_or("Choose folder…")
                .to_string();
            body = body.child(
                Button::new("vid-save-preset-folder-btn")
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
                TextInput::new("vid-save-preset-tpl-in", tpl_input.clone())
                    .label(t_or("presets.output.template", "File name")),
            );
        }

        Modal::new("vid-save-preset-modal", self.preset_save_open)
            .max_width(440.0)
            .motion(ModalMotion::ZoomIn)
            .on_close(move |_w, cx| {
                a_close.update(cx, |this, cx| {
                    this.preset_save_open = false;
                    cx.notify();
                });
            })
            .child(
                ModalHeader::new().child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(t_or("presets.saveAsNew", "Save as New Preset")),
                ),
            )
            .child(body)
            .child(
                crate::ui::ModalFooter::new()
                    .child(
                        Button::new("vid-preset-save-cancel")
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Flat)
                            .label(t_or("common.cancel", "Cancel"))
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.preset_save_open = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("vid-preset-save-confirm")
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
                                    this.save_current_as_preset(name, cx);
                                    let pid = this.preset_applied_id.clone();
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

    fn render_full_info_modal(
        &self,
        media: &ProbedMedia,
        tokens: &ThemeTokens,
        app: Entity<CompressoApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = tokens.foreground();
        let muted = tokens.muted_foreground();

        const INFO_TABS: [&str; 6] =
            ["container", "video", "audio", "subtitles", "chapters", "metadata"];
        // Audio files have no picture or subtitles (chapters kept) —
        // Tauri VideoInfo's tab filter.
        let info_tabs: Vec<&str> = if matches!(media.kind, MediaKind::Audio) {
            vec!["container", "audio", "chapters", "metadata"]
        } else {
            INFO_TABS.to_vec()
        };
        let tab = self.info_tab.to_string();
        let idx = info_tabs.iter().position(|t| *t == tab.as_str()).unwrap_or(0);

        // Height-animation state (SlidingPanels pattern): per-tab
        // measured heights + a generation counter bumped on tab switch
        // so the body height tweens instead of jumping.
        let state_id = ElementId::NamedChild(
            Arc::new(ElementId::Name("vid-full-info-modal".into())),
            "info-anim-state".into(),
        );
        let state = window.use_keyed_state(state_id, cx, |_w, _cx| InfoAnimState {
            last_idx: idx,
            from_h: 0.0,
            gen: 0,
            heights: (0..info_tabs.len()).map(|_| Rc::new(Cell::new(0.0))).collect(),
        });
        let (from_h, gen, heights) = state.update(cx, |st, _cx| {
            while st.heights.len() < info_tabs.len() {
                st.heights.push(Rc::new(Cell::new(0.0)));
            }
            if st.last_idx != idx {
                st.from_h = st.heights.get(st.last_idx).map(|c| c.get()).unwrap_or(0.0);
                st.last_idx = idx;
                st.gen = st.gen.wrapping_add(1);
            }
            (st.from_h, st.gen, st.heights.clone())
        });

        // Wrap a panel with a canvas measurer recording its height.
        let measured = |panel: AnyElement, panel_idx: usize| {
            let h_cell = heights[panel_idx].clone();
            div()
                .relative()
                .w_full()
                .child(panel)
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            let h = f32::from(bounds.size.height);
                            if h > 1.0 {
                                h_cell.set(h);
                            }
                        },
                        |_b, (), _w, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element()
        };

        let active_content: AnyElement = if self.info_loading {
            div()
                .w_full()
                .py(px(36.0))
                .flex()
                .justify_center()
                .child(HeroSpinner::new("vid-info-spinner").size_px(20.0))
                .into_any_element()
        } else if let Some(err) = &self.info_error {
            div()
                .w_full()
                .py(px(36.0))
                .flex()
                .justify_center()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(muted)
                        .child(err.clone()),
                )
                .into_any_element()
        } else {
            self.info_tab_content(media, tokens, &tab, app.clone())
        };
        let active_el = measured(active_content, idx);

        // Pre-measure ALL inactive tabs off-canvas so their heights
        // are known before the first switch (SlidingPanels pattern);
        // unfetched tabs re-measure automatically once their
        // prefetched data lands and this view re-renders.
        let mut hidden_measurers: Vec<AnyElement> = Vec::new();
        for (i, t) in info_tabs.iter().enumerate() {
            if i == idx {
                continue;
            }
            hidden_measurers.push(
                div()
                    .absolute()
                    .top_0()
                    .left(px(10000.0))
                    .w_full()
                    .opacity(0.0)
                    .child(measured(self.info_tab_content(media, tokens, t, app.clone()), i))
                    .into_any_element(),
            );
        }

        let animated_body: AnyElement = if gen > 0 {
            let h_target_cell = heights[idx].clone();
            let fade_child = div()
                .w_full()
                .child(active_el)
                .with_animation(
                    ElementId::NamedChild(
                        Arc::new(ElementId::Name("vid-full-info-modal".into())),
                        format!("info-panel-x-{gen}").into(),
                    ),
                    anim(PANEL_MS),
                    move |el, delta| el.opacity(delta),
                );
            div()
                .relative()
                .w_full()
                .overflow_hidden()
                .child(fade_child)
                .children(hidden_measurers)
                .with_animation(
                    ElementId::NamedChild(
                        Arc::new(ElementId::Name("vid-full-info-modal".into())),
                        format!("info-panel-{gen}").into(),
                    ),
                    anim(PANEL_MS),
                    move |el, delta| {
                        // Hold at from_h until the target panel has
                        // been measured (first switch to a tab whose
                        // pre-measure raced its data arrival) instead
                        // of jumping to natural height for a frame.
                        let measured = h_target_cell.get();
                        let live_to = if measured > 1.0 {
                            measured.min(420.0)
                        } else {
                            from_h
                        };
                        if from_h > 1.0 && delta < 0.999 {
                            let h = from_h + (live_to - from_h) * delta;
                            el.h(px(h))
                        } else {
                            el
                        }
                    },
                )
                .into_any_element()
        } else {
            div()
                .relative()
                .w_full()
                .overflow_hidden()
                .child(active_el)
                .children(hidden_measurers)
                .into_any_element()
        };

        let body: AnyElement = div()
            .id("vid-info-scroll")
            .w_full()
            .max_h(px(420.0))
            .overflow_y_scroll()
            .child(animated_body)
            .into_any_element();

        let app_for_info_tabs = cx.entity().clone();
        let tabs = Tabs::new(
            "vid-info-tabs",
            info_tabs
                .iter()
                .map(|t| {
                    TabItem::new(
                        *t,
                        match *t {
                            "video" => t_or("mediaInfo.tabs.video", "Video"),
                            "audio" => t_or("mediaInfo.tabs.audio", "Audio"),
                            "subtitles" => t_or("mediaInfo.tabs.subtitles", "Subtitles"),
                            "chapters" => t_or("mediaInfo.tabs.chapters", "Chapters"),
                            "metadata" => t_or("mediaInfo.tabs.metadata", "Metadata"),
                            _ => t_or("mediaInfo.tabs.container", "Container"),
                        },
                    )
                })
                .collect(),
        )
        .selected_key(self.info_tab.clone())
        .on_change(move |key: SharedString, _w, cx| {
            app_for_info_tabs.update(cx, |this, cx| {
                this.info_tab = key;
                this.fetch_info_tab(cx);
            });
        });

        Modal::new("vid-full-info-modal", self.show_full_info)
            .max_width(560.0)
            .motion(ModalMotion::ZoomIn)
            .on_close(move |_w, cx| {
                app.update(cx, |this, cx| {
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
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .mt(px(14.0))
                            .child(tabs),
                    )
                    .child(ModalBody::new().child(body)),
            )
            .into_any_element()
    }

    /// Tauri VideoPlayer right-click "Copy current frame" parity: extracts the
    /// frame at the current playhead via bundled `compresso_ffmpeg` and copies it
    /// to the system clipboard as a PNG image.
    pub fn copy_current_video_frame(&mut self, cx: &mut Context<Self>) {
        let Some(media) = self.active_single_media().cloned() else {
            return;
        };
        let video_path = if let Some(ref out) = self.compression_output {
            if !self.video_show_original {
                out.temp_path.clone()
            } else {
                media.path.clone()
            }
        } else {
            media.path.clone()
        };
        let ts = self
            .video_player
            .as_ref()
            .map(|p| p.current_time_secs().max(0.0))
            .unwrap_or(0.0);

        cx.spawn(async move |_this, cx| {
            let res: Result<(), String> = cx
                .background_executor()
                .spawn(async move {
                    let mut cmd = crate::core::tools::tool_command(
                        crate::core::tools::BundledTool::Ffmpeg,
                    )?;
                    let output = cmd
                        .args([
                            "-v",
                            "error",
                            "-ss",
                            &format!("{ts:.3}"),
                            "-i",
                        ])
                        .arg(&video_path)
                        .args([
                            "-map",
                            "0:V:0",
                            "-frames:v",
                            "1",
                            "-f",
                            "image2pipe",
                            "-vcodec",
                            "png",
                            "-",
                        ])
                        .output()
                        .map_err(|e| format!("Could not capture frame: {e}"))?;
                    if !output.status.success() || output.stdout.is_empty() {
                        return Err("Could not capture current video frame.".to_string());
                    }
                    use clipboard_rs::common::RustImage;
                    use clipboard_rs::{Clipboard, ClipboardContext, RustImageData};
                    let img = RustImageData::from_bytes(&output.stdout)
                        .map_err(|e| format!("Could not decode captured frame: {e}"))?;
                    let clip = ClipboardContext::new()
                        .map_err(|e| format!("Clipboard unavailable: {e}"))?;
                    clip.set_image(img)
                        .map_err(|e| format!("Could not copy frame to clipboard: {e}"))?;
                    crate::sys::clipboard_watch::ignore_current_change();
                    Ok(())
                })
                .await;
            let _ = cx.update(|cx| match res {
                Ok(()) => crate::ui::toast::success(
                    cx,
                    t_or("videoPlayer.frameCopied", "Frame copied to clipboard."),
                ),
                Err(err) => crate::ui::toast::error(cx, err),
            });
        })
        .detach();
    }

    /// Tauri VideoInfo subtitle stream extraction ("Download as SRT / VTT").
    pub fn extract_subtitle_stream(
        &mut self,
        video_path: PathBuf,
        stream_index: i64,
        lang_tag: &str,
        format: &'static str,
        cx: &mut Context<Self>,
    ) {
        let default_dir = video_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = video_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "subtitle".to_string());
        let suggested = format!("{stem}_{lang_tag}.{format}");
        let rx = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        let codec = if format == "vtt" { "webvtt" } else { "srt" };
        cx.spawn(async move |_this, cx| {
            let Ok(Ok(Some(dest))) = rx.await else {
                return;
            };
            let dest_for_msg = dest.clone();
            let res: Result<(), String> = cx
                .background_executor()
                .spawn(async move {
                    let mut cmd = crate::core::tools::tool_command(
                        crate::core::tools::BundledTool::Ffmpeg,
                    )?;
                    let status = cmd
                        .args(["-y", "-v", "error", "-i"])
                        .arg(&video_path)
                        .args(["-map", &format!("0:{stream_index}"), "-c:s", codec])
                        .arg(&dest)
                        .status()
                        .map_err(|e| format!("Could not extract subtitle: {e}"))?;
                    if !status.success() {
                        return Err("Failed to extract subtitle stream.".to_string());
                    }
                    Ok(())
                })
                .await;
            let _ = cx.update(|cx| match res {
                Ok(()) => crate::ui::toast::success(
                    cx,
                    format!("Saved {}", dest_for_msg.display()),
                ),
                Err(err) => crate::ui::toast::error(cx, err),
            });
        })
        .detach();
    }
}
