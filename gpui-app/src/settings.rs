//! Settings screen skeleton + presets strip (v2 item 2).
//!
//! Rows mirror `src/i18n/locales/en.json` settings keys (General/Output
//! groups) read-only. Uses gpui-component Switch/Button primitives. The
//! real app's Settings is a search-indexed dialog (`SETTINGS_INDEX`);
//! this spike keeps a single scrollable page — documented default.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::label::Label;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::t;
use crate::screens::{kv_row, stat_block};
use crate::{AppView, PRESETS};

/// v53 item 2: write a snippet to the platform clipboard via the
/// gpui-fast clipboard API (App::write_to_clipboard), then read
/// it back synchronously and log whether it matches exactly.
fn copy_snippet(cx: &mut Context<AppView>, text: &str) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
    let readback = cx.read_from_clipboard().and_then(|item| {
        item.entries.into_iter().find_map(|e| match e {
            ClipboardEntry::String(s) => Some(s.text),
            _ => None,
        })
    });
    eprintln!(
        "clipboard: written {} bytes, readback {}",
        text.len(),
        match &readback {
            Some(t) if t == text => "MATCH".to_string(),
            Some(t) => format!("MISMATCH ({:?})", &t[..t.len().min(60)]),
            None => "NONE".to_string(),
        }
    );
}

fn row(
    _view: &mut AppView,
    cx: &mut Context<AppView>,
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    value: bool,
    set: fn(&mut AppView, bool),
) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_col()
                .child(Label::new(title))
                .child(Label::new(desc)),
        )
        .child(
            Switch::new(id).checked(value).on_click(cx.listener(
                move |this, checked: &bool, _w, cx| {
                    set(this, *checked);
                    this.queue_settings_write();
                    cx.notify();
                },
            )),
        )
        .into_any_element()
}


fn nav_btn(view: &AppView, cx: &mut Context<AppView>, page: usize, label: &str) -> AnyElement {
    let mut b = Button::new(format!("set-nav-{page}")).label(label.to_string());
    if view.settings_page == page {
        b = b.primary();
    }
    b.on_click(cx.listener(move |this, _e, _w, cx| {
        this.settings_page = page;
        cx.notify();
    }))
    .into_any_element()
}

fn section(title: &str) -> AnyElement {
    Label::new(title.to_string()).into_any_element()
}

fn vis(q: &str, hay: &str) -> bool {
    q.is_empty() || hay.to_lowercase().contains(q)
}

fn fmt_hist_date(ms: i64) -> String {
    // Civil-from-days (Hinnant), UTC.
    let days = ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!("{y}-{m:02}-{d:02}")
}

pub fn settings_screen(view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    // v35 dialog parity: search + sidebar pages over the live
    // bridge settings surface (v29/v12 wired switches).
    let query = view.text_input.read(cx).value().to_lowercase();
    // Load history lazily on first visit to the History page.
    if view.settings_page == 5
        && !view.hist_loaded
        && view.bridge_op_rx.is_none()
        && view.queue_op_rx.is_none()
    {
        crate::bridge::spawn_bridge_op(
            view,
            crate::bridge::BridgeOpKind::HistoryLoad,
            || {
                crate::bridge::get_history_entries_via_bridge().map(|list| {
                    serde_json::to_value(list).unwrap_or(serde_json::Value::Null)
                })
            },
        );
    }
    let pages = [
        t("settings.pages.general"),
        t("settings.pages.output"),
        t("settings.pages.presets"),
        t("settings.pages.watchedFolders"),
        t("settings.pages.commandLine"),
        t("settings.pages.history"),
    ];
    let mut sidebar = div()
        .w(px(220.0))
        .flex_none()
        .flex()
        .flex_col()
        .gap_1()
        .p(px(12.0))
        .border_r_1()
        .border_color(gpui_kit::hsla(0.0, 0.0, 0.85, 1.0))
        .child(Input::new(&view.text_input).w(px(190.0)))
        .child(Label::new("Settings"))
        .child(Label::new("Search filters rows on the current page.").text_size(px(11.0)));
    for (i, name) in pages.iter().enumerate() {
        sidebar = sidebar.child(nav_btn(view, cx, i, name));
    }
    sidebar = sidebar
        .child(Label::new("CompressO"))
        .child(nav_btn(view, cx, 6, t("settings.pages.about")))
        .child(nav_btn(view, cx, 7, t("settings.pages.credits")));

    let mut content = div().flex().flex_col().gap_3();
    // Live status strip (honest fallback text when backend is down).
    content = content
        .child(Label::new(format!(
            "Backend bridge: {} · read: {} · write: {}",
            view.backend_status,
            if view.settings_read_status.is_empty() {
                "(none yet)"
            } else {
                &view.settings_read_status
            },
            if view.settings_write_status.is_empty() {
                "(none yet)"
            } else {
                &view.settings_write_status
            }
        )))
        .child(
            div().flex().flex_row().gap_2()
                .child(
                    Button::new("settings-write-sound")
                        .label("Write completionSound via bridge (async)")
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            let target = this.completion_sound;
                            crate::bridge::spawn_bridge_op(
                                this,
                                crate::bridge::BridgeOpKind::SettingsSound,
                                move || {
                                    crate::bridge::update_settings_via_bridge(
                                        serde_json::json!({ "playCompletionSound": target }),
                                    )
                                },
                            );
                            this.settings_write_status =
                                "bridge settings write… (background)".into();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("settings-read")
                        .label("Refresh settings via bridge (async)")
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            crate::bridge::spawn_bridge_op(
                                this,
                                crate::bridge::BridgeOpKind::SettingsRead,
                                crate::bridge::fetch_domain_settings_via_bridge,
                            );
                            this.settings_read_status =
                                "reading via bridge… (background)".into();
                            cx.notify();
                        })),
                ),
        );

    match view.settings_page {
        0 => {
            // ---- General ----
            content = content.child(section(t("settings.general.appearance.title")));
            if vis(&query, "language") {
                content = content.child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Language"))
                            .child(Label::new("The language of the app.")))
                        .child(
                            Button::new("set-lang")
                                .label(format!(
                                    "{} ▾",
                                    crate::i18n::language_names()
                                        .get(view.lang_idx)
                                        .map(|(_, n)| *n)
                                        .unwrap_or("English")
                                ))
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    // v37 D: cycle all 16 embedded locales
                                    // (registry order = languages.ts).
                                    let langs = crate::i18n::language_names();
                                    this.lang_idx = (this.lang_idx + 1) % langs.len();
                                    let (code, name) = langs[this.lang_idx];
                                    crate::i18n::set_language(code);
                                    this.settings_write_status = format!(
                                        "language switched: {name} ({code}; {} locales embedded, lookup lang->en->static)",
                                        langs.len()
                                    );
                                    cx.notify();
                                })),
                        ),
                );
            }
            if vis(&query, "theme") {
                let themes = ["System", "Light", "Dark"];
                let mut seg = div().flex().flex_row().gap_2();
                for (i, t) in themes.iter().enumerate() {
                    let mut b = Button::new(format!("set-theme-{i}")).label(t.to_string());
                    if view.theme_idx == i {
                        b = b.primary();
                    }
                    seg = seg.child(b.on_click(cx.listener(move |this, _e, _w, cx| {
                        this.theme_idx = i;
                        // gpui-component ThemeMode has no System variant
                        // (Light/Dark only) — System keeps current mode.
                        if i == 0 {
                            this.settings_write_status =
                                "theme: system-follow unavailable in gpui-component 0.13 (Light/Dark only, logged)".into();
                        } else {
                            let mode = if i == 1 {
                                gpui_kit::component::ThemeMode::Light
                            } else {
                                gpui_kit::component::ThemeMode::Dark
                            };
                            crate::theme::apply_mode(cx, mode);
                        }
                        cx.notify();
                    })));
                }
                content = content.child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Theme"))
                            .child(Label::new("Follow the system, or always use light or dark.")))
                        .child(seg),
                );
            }
            if vis(&query, "accent") {
                const ACCENTS: [&str; 4] = ["Orange", "Blue", "Violet", "Green"];
                content = content.child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Accent color"))
                            .child(Label::new("Color used for buttons, highlights and progress.")))
                        .child(Button::new("set-accent").label(format!("Accent: {}", ACCENTS[view.accent_idx % 4])).on_click(cx.listener(|this, _e, _w, cx| {
                            this.accent_idx = (this.accent_idx + 1) % 4;
                            this.settings_write_status = format!("accent {} selected (spike: label only — real app recolors instantly)", ["Orange","Blue","Violet","Green"][this.accent_idx % 4]);
                            cx.notify();
                        }))),
                );
            }
            content = content.child(section(t("settings.general.preview.title")));
            if vis(&query, "video previews preview") {
                content = content.child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Video previews"))
                            .child(Label::new("Play videos inside the app. Videos do not play well on some Linux systems, so a still image is shown instead by default. Changes apply after a restart."))
                            .child(Label::new("Locked OFF in spike parity (directive: Mac-first check).")))
                        .child(
                            gpui_kit::component::switch::Switch::new("set-previews-locked")
                                .checked(false)
                                .disabled(true),
                        ),
                );
            }
            content = content.child(section("Startup"));
            if vis(&query, "open at login startup autostart") {
                content = content.child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Open at login"))
                            .child(Label::new("Open CompressO automatically when you log in to your computer."))
                            .child(Label::new("Linux user autostart entry (compresso-gpui.desktop). Backend autostart is Tauri-shell-only — no bridge surface.")))
                        .child(
                            gpui_kit::component::switch::Switch::new("set-openlogin")
                                .checked(view.autostart_on)
                                .on_click(cx.listener(|this, checked: &bool, _w, cx| {
                                    // v51: XDG autostart file toggle (state
                                    // re-read from the file after the write).
                                    match crate::bridge::set_autostart(*checked) {
                                        Ok(()) => {
                                            this.autostart_on = crate::bridge::autostart_enabled();
                                            this.settings_write_status = format!(
                                                "open at login: {} ({})",
                                                if this.autostart_on { "created" } else { "removed" },
                                                crate::bridge::autostart_path().display()
                                            );
                                        }
                                        Err(e) => {
                                            this.autostart_on = crate::bridge::autostart_enabled();
                                            this.settings_write_status =
                                                format!("open at login unavailable: {e}");
                                        }
                                    }
                                    cx.notify();
                                })),
                        ),
                );
            }
            content = content.child(section(t("settings.general.performance.title")));
            if vis(&query, "hardware acceleration performance") {
                content = content.child(row(view, cx, "set-hw", t("settings.general.performance.hardwareAcceleration.title"), t("settings.general.performance.hardwareAcceleration.description"), view.hw_accel, |v, x| v.hw_accel = x));
            }
            if vis(&query, "cpu cores maximum threads") {
                content = content.child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Maximum CPU cores"))
                            .child(Label::new("Limits how many CPU cores FFmpeg uses when encoding on the CPU. All cores are used by default.")))
                        .child(
                            div().flex().flex_row().gap_2().items_center()
                                .child(Button::new("cpu-minus").label("-").on_click(cx.listener(|this, _e, _w, cx| {
                                    this.cfg_cpu_cores = (this.cfg_cpu_cores - 1).max(0);
                                    this.settings_write_status = format!("max CPU cores: {} (applied to next job)", if this.cfg_cpu_cores==0 { "All".to_string() } else { this.cfg_cpu_cores.to_string() });
                                    cx.notify();
                                })))
                                .child(Label::new(if view.cfg_cpu_cores == 0 { "All".to_string() } else { view.cfg_cpu_cores.to_string() }))
                                .child(Button::new("cpu-plus").label("+").on_click(cx.listener(|this, _e, _w, cx| {
                                    this.cfg_cpu_cores = (this.cfg_cpu_cores + 1).min(16);
                                    this.settings_write_status = format!("max CPU cores: {} (applied to next job)", if this.cfg_cpu_cores==0 { "All".to_string() } else { this.cfg_cpu_cores.to_string() });
                                    cx.notify();
                                }))),
                        ),
                );
            }
            content = content.child(section(t("settings.general.sleep.title")));
            if vis(&query, "prevent sleep while compressing") {
                content = content.child(row(view, cx, "set-preventsleep", "Prevent sleep while compressing", "Keep the computer awake until the compression is done. The screen can still turn off. Closing the lid still puts it to sleep.", view.prevent_sleep, |v, x| v.prevent_sleep = x));
            }
            if vis(&query, "keep the screen on") {
                content = content.child(
                    div().pl(px(24.0)).child(row(view, cx, "set-keepscreen", "Keep the screen on", "Also keep the screen from turning off while compressing.", view.keep_screen_on, |v, x| v.keep_screen_on = x)),
                );
            }
            content = content.child(section(t("settings.general.sound.title")));
            if vis(&query, "completion sound") {
                content = content.child(row(view, cx, "set-sound", t("settings.general.sound.completionSound.title"), t("settings.general.sound.completionSound.description"), view.completion_sound, |v, x| v.completion_sound = x));
            }
            content = content.child(section("Troubleshooting"));
            content = content.child(Label::new(
                "Logs live in the app data folder (log dir from host resolver). Spike: use the Refresh button above to re-read live settings/log status via bridge.",
            ));
        }
        1 => {
            // ---- Output ----
            content = content.child(section("Saving (These apply to the Standard preset only.)"));
            if vis(&query, "save location folder") {
                let label = match view.save_location.as_str() {
                    "ask" => "Ask",
                    "fixedFolder" => "Fixed folder",
                    _ => "Same folder as original",
                };
                content = content.child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Save location"))
                            .child(Label::new("Save automatically next to the original file, in the same folder.")))
                        .child(Button::new("set-saveloc").label(format!("{label} ▾")).on_click(cx.listener(|this, _e, _w, cx| {
                            this.save_location = match this.save_location.as_str() {
                                "sameFolder" => "ask".into(),
                                "ask" => "fixedFolder".into(),
                                _ => "sameFolder".into(),
                            };
                            this.queue_settings_write();
                            cx.notify();
                        }))),
                );
                if view.save_location == "fixedFolder" {
                    content = content.child(Label::new(format!(
                        "Fixed folder: {} (from bridge settings; spike writes via COMPRESSO_OUT_DIR job folder)",
                        if view.save_folder_str.is_empty() { "—".to_string() } else { view.save_folder_str.clone() }
                    )));
                }
            }
            if vis(&query, "file naming template") {
                content = content.child(
                    div().flex().flex_col().gap_1()
                        .child(Label::new("File naming"))
                        .child(Label::new(format!(
                            "Template for saved file names using tokens like {{name}}, {{date}}, {{time}}, or {{preset}}. Leave empty to keep the original names. Current: {}",
                            if view.cfg_template.is_empty() { "compressO-{name}".to_string() } else { view.cfg_template.clone() }
                        )))
                        .child(
                            div().flex().flex_row().gap_2().items_center()
                                .child(Input::new(&view.template_input).w(px(260.0)))
                                .child(Button::new("set-template-apply").label("Apply template").on_click(cx.listener(|this, _e, _w, cx| {
                                    let v = this.template_input.read(cx).value().to_string();
                    this.cfg_template = v.clone();
                    this.queue_settings_write();
                    this.settings_write_status = format!("file naming template queued: {v}");
                                    cx.notify();
                                }))),
                        )
                        .child(Label::new("Tokens: {name} {date} {time} {preset} · Example: compressO-video.mp4")),
                );
            }
            content = content.child(section("Saved files"));
            if vis(&query, "preserve folder structure") {
                content = content.child(row(view, cx, "set-preserve", t("settings.output.saving.preserveFolders.title"), "Keep the original folder structure when saving.", view.preserve_folders, |v, x| v.preserve_folders = x));
            }
            if vis(&query, "skip larger outputs") {
                content = content.child(row(view, cx, "set-skiplarger", t("settings.output.saving.skipLarger.title"), "Do not save the compressed media when it is larger than the original.", view.skip_larger, |v, x| v.skip_larger = x));
            }
            if vis(&query, "replace original files") {
                content = content.child(row(view, cx, "set-replace", t("settings.output.saving.replaceOriginal.title"), "When a compressed file is saved with the same name in the same folder as its original, the original is moved to Trash and only the compressed file is kept.", view.replace_original, |v, x| v.replace_original = x));
            }
            content = content.child(section("Clipboard"));
            if vis(&query, "copy output clipboard") {
                content = content.child(row(view, cx, "set-copyout", "Copy output to clipboard", "Copy the compressed media to the clipboard after each compression, so it can be pasted right away.", view.copy_output_clipboard, |v, x| v.copy_output_clipboard = x));
            }
            if vis(&query, "copy batch clipboard") {
                content = content.child(row(view, cx, "set-copybatch", "Copy batch output to clipboard", "Copy batch outputs to the clipboard after saving.", view.copy_batch_clipboard, |v, x| v.copy_batch_clipboard = x));
            }
            content = content.child(section("Storage"));
            if vis(&query, "clear cache storage") {
                content = content.child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Clear cache"))
                            .child(Label::new("Free up space by deleting temporary files. Your saved files are not affected.")))
                        .child(Button::new("set-clearcache").label("Clear cache").on_click(cx.listener(|this, _e, _w, cx| {
                            crate::bridge::spawn_bridge_op(this, crate::bridge::BridgeOpKind::ClearCache, crate::bridge::clear_cache_via_bridge);
                            this.settings_write_status = "clearing cache via bridge…".into();
                            cx.notify();
                        }))),
                );
            }
        }
        2 => {
            // ---- Presets ----
            let tabs = ["Video", "Image", "Audio", "Document"];
            let medias = ["video", "image", "audio", "document"];
            let mut tabrow = div().flex().flex_row().gap_2();
            for (i, t) in tabs.iter().enumerate() {
                let mut b = Button::new(format!("preset-tab-{i}")).label(t.to_string());
                if view.settings_preset_tab == i {
                    b = b.primary();
                }
                let ix = i;
                tabrow = tabrow.child(b.on_click(cx.listener(move |this, _e, _w, cx| {
                    this.settings_preset_tab = ix;
                    cx.notify();
                })));
            }
            content = content
                .child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(tabrow)
                        .child(Button::new("preset-new-contract").label("+ New from contract").on_click(cx.listener(|this, _e, _w, cx| {
                            this.preset_detail = "New from contract: tune a contract in the main Output Settings, Validate it, then duplicate/rename here (spike flow, logged)".into();
                            cx.notify();
                        }))),
                )
                .child(Label::new("Its save location and file naming are set in Output."));
            let media = medias[view.settings_preset_tab % 4];
            for p in view.bridge_presets.iter().filter(|p| p.media_type == media) {
                let pid = p.id.clone();
                let pmedia = p.media_type.clone();
                let is_default = p.is_default;
                let pname = p.name.clone();
                let (pid1, pmedia1, pname1) = (pid.clone(), pmedia.clone(), pname.clone());
                let (pid2, pmedia2, pname2) = (pid.clone(), pmedia.clone(), pname.clone());
                let (pid3, pmedia3, pname3) = (pid.clone(), pmedia.clone(), pname.clone());
                let (pid4, pmedia4, pname4) = (pid.clone(), pmedia.clone(), pname.clone());
                content = content.child(
                    div().flex().flex_row().gap_2().items_center()
                        .child(
                            Button::new(format!("preset-star-{pid1}-{pmedia1}"))
                                .label(if is_default { "★" } else { "☆" })
                                .on_click(cx.listener(move |this, _e, _w, cx| {
                                    let (id2, mt2) = (pid1.clone(), pmedia1.clone());
                                    crate::bridge::spawn_bridge_op(this, crate::bridge::BridgeOpKind::PresetDefault, move || crate::bridge::set_default_preset_via_bridge(&id2, &mt2));
                                    this.preset_detail = format!("setting default via bridge… ({pname1})");
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new(format!("preset-open-{pid2}-{pmedia2}"))
                                .label(pname2.clone())
                                .on_click(cx.listener(move |this, _e, _w, cx| {
                                    let (id2, mt2) = (pid2.clone(), pmedia2.clone());
                                    crate::bridge::spawn_bridge_op(this, crate::bridge::BridgeOpKind::PresetApply, move || crate::bridge::get_preset_via_bridge(&id2, &mt2));
                                    this.preset_detail = format!("loading preset via bridge… ({pname2})");
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new(format!("preset-dup-{pid3}-{pmedia3}"))
                                .label("Duplicate")
                                .on_click(cx.listener(move |this, _e, _w, cx| {
                                    let (id2, mt2) = (pid3.clone(), pmedia3.clone());
                                    crate::bridge::spawn_bridge_op(this, crate::bridge::BridgeOpKind::PresetCreate, move || crate::bridge::duplicate_preset_via_bridge(&id2, &mt2));
                                    this.preset_detail = format!("duplicating preset via bridge… ({pname3})");
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new(format!("preset-del-{pid4}-{pmedia4}"))
                                .label("Delete")
                                .on_click(cx.listener(move |this, _e, _w, cx| {
                                    let (id2, mt2) = (pid4.clone(), pmedia4.clone());
                                    crate::bridge::spawn_bridge_op(this, crate::bridge::BridgeOpKind::PresetDelete, move || crate::bridge::delete_preset_via_bridge(&id2, &mt2));
                                    this.preset_detail = format!("deleting preset via bridge… ({pname4})");
                                    cx.notify();
                                })),
                        ),
                );
            }
            if view.bridge_presets.iter().filter(|p| p.media_type == media).count() == 0 {
                content = content.child(Label::new(
                    "There are no presets yet for this type. Adjust the settings of a media file in the main screen to save them as a preset.",
                ));
            }
            if !view.preset_detail.is_empty() {
                content = content.child(Label::new(view.preset_detail.clone()));
            }
            if !view.selected_preset_label.is_empty() {
                content = content.child(Label::new(view.selected_preset_label.clone()));
            }
        }
        3 => {
            // ---- Watch Folder ----
            content = content.child(section("Folders"));
            content = content.child(
                div().flex().flex_row().gap_2().items_center().justify_between()
                    .child(div().flex().flex_col()
                        .child(Label::new("Watch a folder"))
                        .child(Label::new("New media added to these folders, such as screen recordings or downloads, is compressed automatically while CompressO is open.")))
                    .child(Button::new("watch-add").label("Add folder").on_click(cx.listener(|this, _e, _w, cx| {
                        let path = std::env::var("COMPRESSO_WATCH_PATH").unwrap_or_else(|_| {
                            let home = std::env::var("HOME").unwrap_or_else(|_| "~".into());
                            format!("{home}/ref-assets")
                        });
                        this.settings_write_status = format!("adding watched folder via bridge: {path}…");
                        crate::bridge::spawn_bridge_op(this, crate::bridge::BridgeOpKind::WatchAdd, move || crate::bridge::add_watched_folder_via_bridge(&path));
                        cx.notify();
                    }))),
            );
            if view.watch_folders_list.is_empty() {
                content = content.child(Label::new(
                    "No watched folders (bridge settings list is empty). Add one above — env COMPRESSO_WATCH_PATH stand-in for the folder picker.",
                ));
            }
            for wf in view.watch_folders_list.clone() {
                let pth = wf.get("path").and_then(|v| v.as_str()).unwrap_or("—").to_string();
                let en = wf.get("isEnabled").and_then(|v| v.as_bool()).unwrap_or(false);
                content = content.child(Label::new(format!(
                    "{pth} — {}",
                    if en { "enabled" } else { "disabled" }
                )));
            }
        }
        4 => {
            // ---- CLI & AI Agents (static reference content) ----
            content = content
                .child(section("Terminal"))
                .child(Label::new("Terminal command"))
                .child(Label::new("Compress media from a terminal with the compresso command, using your presets and output settings. It is installed. Open a new terminal window to use it."))
                .child(section("Usage"))
                .child(Label::new("Add files or folders after the command. Media is compressed with the default presets unless a preset is chosen. To see every option, run compresso --help."))
                .child(
                    div().flex().flex_row().items_center().gap_2()
                        .child(
                            div().p(px(8.0)).bg(gpui_kit::hsla(0.0, 0.0, 0.92, 1.0))
                                .child(Label::new("compresso ~/Movies/clip.mov --video-preset=\"Standard\"")),
                        )
                        .child(
                            Button::new("cli-copy-usage")
                                .label("Copy")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    copy_snippet(cx, "compresso ~/Movies/clip.mov --video-preset=\"Standard\"");
                                    this.settings_write_status = "copied: compresso ~/Movies/clip.mov --video-preset=\"Standard\"".into();
                                    cx.notify();
                                })),
                        ),
                )
                .child(Label::new("View Examples (real app links to docs; spike shows this page)"))
                .child(section("AI Agents"))
                .child(Label::new("MCP server"))
                .child(Label::new("AI agents, such as Claude, can compress media with your presets. Add this server to the MCP settings of the agent."))
                .child(
                    div().flex().flex_row().items_center().gap_2()
                        .child(
                            div().p(px(8.0)).bg(gpui_kit::hsla(0.0, 0.0, 0.92, 1.0))
                                .child(Label::new("{ \"mcpServers\": { \"compresso\": { \"command\": \"compresso\", \"args\": [\"mcp\"] } } }")),
                        )
                        .child(
                            Button::new("cli-copy-mcp")
                                .primary()
                                .label("Copy")
                                .on_click(cx.listener(|this, _e, _w, cx| {
                                    copy_snippet(cx, "{ \"mcpServers\": { \"compresso\": { \"command\": \"compresso\", \"args\": [\"mcp\"] } } }");
                                    this.settings_write_status = "copied: { \"mcpServers\": { \"compresso\": { \"command\": \"compresso\", \"args\": [\"mcp\"] } } }".into();
                                    cx.notify();
                                })),
                        ),
                );
        }
        5 => {
            // ---- History ----
            let hq = view.hist_input.read(cx).value().to_lowercase();
            let mut orig: u64 = 0;
            let mut comp: u64 = 0;
            for e in &view.history_entries {
                orig += e.get("originalSize").and_then(|v| v.as_u64()).unwrap_or(0);
                comp += e.get("outputSize").and_then(|v| v.as_u64()).unwrap_or(0);
            }
            let saved = orig.saturating_sub(comp);
            let pct = if orig > 0 { saved as f64 / orig as f64 * 100.0 } else { 0.0 };
            content = content.child(
                div().flex().flex_row().gap_2().items_center()
                    .child(Input::new(&view.hist_input).w(px(280.0)))
                    .child(
                        Button::new("hist-clear").label("Clear history").on_click(cx.listener(|this, _e, _w, cx| {
                            crate::bridge::spawn_bridge_op(this, crate::bridge::BridgeOpKind::HistoryClear, crate::bridge::clear_history_via_bridge);
                            this.settings_write_status = "clearing history via bridge…".into();
                            cx.notify();
                        })),
                    ),
            );
            content = content.child(
                div().flex().flex_row().gap_4()
                    .child(stat_block("Space saved", &format!("{saved} B")))
                    .child(stat_block("Files compressed", &view.history_entries.len().to_string()))
                    .child(stat_block("Original size", &format!("{orig} B")))
                    .child(stat_block("Compressed size", &format!("{comp} B")))
                    .child(stat_block("Average reduction", &format!("{pct:.0}%"))),
            );
            let mut shown = 0usize;
            for e in &view.history_entries {
                let path = e.get("originalPath").and_then(|v| v.as_str()).unwrap_or("—");
                if !hq.is_empty() && !path.to_lowercase().contains(&hq) {
                    continue;
                }
                shown += 1;
                if shown > 30 {
                    break;
                }
                let name = std::path::Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.to_string());
                let os = e.get("originalSize").and_then(|v| v.as_u64()).unwrap_or(0);
                let cs = e.get("outputSize").and_then(|v| v.as_u64()).unwrap_or(0);
                let preset = e.get("presetName").and_then(|v| v.as_str()).unwrap_or("Standard");
                let when = e.get("completedAt").and_then(|v| v.as_i64()).unwrap_or(0);
                content = content.child(Label::new(format!(
                    "{name} · {os} B → {cs} B · {preset} · {}",
                    fmt_hist_date(when)
                )));
            }
            if view.history_entries.is_empty() {
                content = content.child(Label::new(
                    if view.hist_loaded {
                        "Compressed media will be listed here."
                    } else {
                        "Loading history via bridge…"
                    },
                ));
            }
        }
        6 => {
            // ---- About ----
            content = content
                .child(Label::new("CompressO").text_size(px(22.0)))
                .child(Label::new("Compress any image/video into a tiny size."))
                .child(section("About"))
                .child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Version 5.0.0"))
                            .child(Label::new("You are on the latest version."))
                            .when(!view.about_update_status.is_empty(), |d| {
                                d.child(Label::new(view.about_update_status.clone()))
                            }))
                        .child(Button::new("about-updates").label("Check for updates").on_click(cx.listener(|this, _e, _w, cx| {
                            // v54: real check via bridge checkForUpdate op
                            // (existing updater::check_update in backend).
                            this.about_update_status = "checking for updates via bridge…".into();
                            crate::bridge::spawn_bridge_op(
                                this,
                                crate::bridge::BridgeOpKind::UpdateCheck,
                                crate::bridge::check_update_via_bridge,
                            );
                            cx.notify();
                        }))),
                )
                .child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Changelog"))
                            .child(Label::new("What's new in every version of CompressO?")))
                        .child(Label::new("View changelog")),
                )
                .child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Website"))
                            .child(Label::new("Downloads, features and documentation.")))
                        .child(Label::new("compresso.codeforreal.com")),
                )
                .child(
                    div().flex().flex_row().gap_2().items_center().justify_between()
                        .child(div().flex().flex_col()
                            .child(Label::new("Free and open-source"))
                            .child(Label::new("Licensed under AGPL-3.0")))
                        .child(Label::new("GitHub")),
                )
                .child(Label::new("Made with ♥ in public by Code For Real"));
        }
        _ => {
            // ---- Credits ----
            content = content
                .child(Label::new("Credits").text_size(px(18.0)))
                .child(Label::new("Open-source tools"))
                .child(Label::new("CompressO would not be possible without these incredible open-source tools and libraries."))
                .child(kv_row("FFmpeg & FFprobe", "Website · GitHub"))
                .child(Label::new("Copyright © 2000-2024 Fabrice Bellard, et al. Licensed under GPL v2+, LGPL v2.1+"))
                .child(kv_row("pngquant", "Website · GitHub"))
                .child(Label::new("Copyright © 2009-2024 Kornel Lesiński Licensed under GPL v3+"))
                .child(kv_row("jpegoptim", "GitHub"))
                .child(Label::new("Copyright © 1996-2024 Timo Kettunen Licensed under GPL v3+"))
                .child(kv_row("gifski", "Website · GitHub"))
                .child(Label::new("Copyright © 2019-2024 ImageOptim LLC, Kornel Lesiński Licensed under AGPL v3+"))
                .child(kv_row("Third-party notices", "View"))
                .child(Label::new("Complete third-party notices and licenses."));
        }
    }

    div()
        .flex()
        .flex_row()
        .size_full()
        .child(sidebar)
        .child(
            div()
                .id("settings-scroll")
                .track_scroll(&view.settings_scroll)
                .overflow_y_scroll()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_3()
                .p(px(16.0))
                .child(content),
        )
        .into_any_element()
}
