//! English fallback strings for the GPUI spike.
//!
//! Copied by key from `src/i18n/locales/en.json` (read-only; that file was NOT
//! modified). The spike has no JSON/i18n dependency (gpui-kit is the only
//! allowed dependency), so strings are a static table here and `t(key)`
//! returns the English value, or the key itself when unwired.
//!
//! Wired keys tonight (see docs/gpui-migration/progress.md):
//! home.*, mediaConfig.*, batch.*, common.*, queue.*, compression.* and the
//! settings.* groups used by the Settings skeleton.

// v36: full shipped en + de locales embedded (read-only include
// from the repo; no copies generated). Lookup order: current
// language map -> en map -> static fallback table -> key.
// v37 D: all 16 shipped locales embedded the same way (registry
// order matches src/i18n/languages.ts LANGUAGES).
static EN_JSON: &str = include_str!("../../src/i18n/locales/en.json");
static ZH_CN_JSON: &str = include_str!("../../src/i18n/locales/zh-CN.json");
static ZH_TW_JSON: &str = include_str!("../../src/i18n/locales/zh-TW.json");
static RU_JSON: &str = include_str!("../../src/i18n/locales/ru.json");
static ES_JSON: &str = include_str!("../../src/i18n/locales/es.json");
static PT_JSON: &str = include_str!("../../src/i18n/locales/pt.json");
static DE_JSON: &str = include_str!("../../src/i18n/locales/de.json");
static FR_JSON: &str = include_str!("../../src/i18n/locales/fr.json");
static JA_JSON: &str = include_str!("../../src/i18n/locales/ja.json");
static KO_JSON: &str = include_str!("../../src/i18n/locales/ko.json");
static PL_JSON: &str = include_str!("../../src/i18n/locales/pl.json");
static TR_JSON: &str = include_str!("../../src/i18n/locales/tr.json");
static IT_JSON: &str = include_str!("../../src/i18n/locales/it.json");
static ID_JSON: &str = include_str!("../../src/i18n/locales/id.json");
static VI_JSON: &str = include_str!("../../src/i18n/locales/vi.json");
static HI_JSON: &str = include_str!("../../src/i18n/locales/hi.json");

/// (code, native name, embedded JSON) for every shipped locale.
pub static LOCALES: &[(&str, &str, &str)] = &[
    ("en", "English", EN_JSON),
    ("zh-CN", "简体中文", ZH_CN_JSON),
    ("zh-TW", "繁體中文", ZH_TW_JSON),
    ("ru", "Русский", RU_JSON),
    ("es", "Español", ES_JSON),
    ("pt", "Português", PT_JSON),
    ("de", "Deutsch", DE_JSON),
    ("fr", "Français", FR_JSON),
    ("ja", "日本語", JA_JSON),
    ("ko", "한국어", KO_JSON),
    ("pl", "Polski", PL_JSON),
    ("tr", "Türkçe", TR_JSON),
    ("it", "Italiano", IT_JSON),
    ("id", "Bahasa Indonesia", ID_JSON),
    ("vi", "Tiếng Việt", VI_JSON),
    ("hi", "हिन्दी", HI_JSON),
];

/// (code, native name) pairs for UI language pickers.
pub fn language_names() -> Vec<(&'static str, &'static str)> {
    LOCALES.iter().map(|(c, n, _)| (*c, *n)).collect()
}

fn json_for(code: &str) -> Option<&'static str> {
    LOCALES.iter().find(|(c, _, _)| *c == code).map(|(_, _, j)| *j)
}

// Tauri's <Trans> turns setting markers into links. GPUI labels and
// tooltips need plain text, while link controls also need the label bounds.
type SettingLink = (&'static str, &'static str, &'static str);

#[derive(Default)]
struct Locale {
    text: std::collections::HashMap<String, &'static str>,
    links: std::collections::HashMap<String, SettingLink>,
}

fn flatten_into(v: &serde_json::Value, prefix: &str, out: &mut Locale) {
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            let key = if prefix.is_empty() {
                k.clone()
            } else {
                format!("{prefix}.{k}")
            };
            flatten_into(val, &key, out);
        }
    } else if let Some(s) = v.as_str() {
        let raw: &'static str = Box::leak(Box::<str>::from(s));
        let text = if raw.contains("<setting>") || raw.contains("</setting>") {
            if let Some((before, rest)) = raw.split_once("<setting>") {
                if let Some((label, after)) = rest.split_once("</setting>") {
                    out.links.insert(prefix.to_owned(), (before, label, after));
                }
            }
            let plain = raw.replace("<setting>", "").replace("</setting>", "");
            Box::leak(plain.into_boxed_str())
        } else {
            raw
        };
        out.text.insert(prefix.to_owned(), text);
    }
}

fn locale_map(json: &'static str) -> &'static Locale {
    let parsed: serde_json::Value = serde_json::from_str(json).unwrap_or(serde_json::Value::Null);
    let mut out = Locale::default();
    flatten_into(&parsed, "", &mut out);
    Box::leak(Box::new(out))
}

fn en_map() -> &'static Locale {
    locale_map_for("en").expect("en locale is registered")
}

/// Parsed-map cache per language code (parsed once, leaked for 'static).
fn locale_map_for(code: &str) -> Option<&'static Locale> {
    static CODE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<&'static str, &'static Locale>>,
    > = std::sync::OnceLock::new();
    let cache = CODE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut guard = cache.lock().ok()?;
    if let Some(m) = guard.get(code) {
        return Some(*m);
    }
    let json = json_for(code)?;
    // Canonicalize to the registry's &'static code string.
    let canon = LOCALES.iter().find(|(c, _, _)| *c == code).map(|(c, _, _)| *c)?;
    let map = locale_map(json);
    guard.insert(canon, map);
    Some(map)
}

static LANG: std::sync::RwLock<&'static str> = std::sync::RwLock::new("en");

pub fn set_language(lang: &str) {
    // Exact registry code first (keeps zh-CN/zh-TW distinct), then
    // the primary subtag (de-DE -> de), then English.
    let exact = LOCALES.iter().find(|(c, _, _)| *c == lang).map(|(c, _, _)| *c);
    let primary = lang.split(['-', '_']).next().unwrap_or("");
    let by_primary = LOCALES
        .iter()
        .find(|(c, _, _)| *c == primary)
        .map(|(c, _, _)| *c);
    let v = exact.or(by_primary).unwrap_or("en");
    if let Ok(mut g) = LANG.write() {
        *g = v;
    }
}

pub fn language() -> &'static str {
    LANG.read().map(|g| *g).unwrap_or("en")
}

pub fn t(key: &str) -> &'static str {
    locale_map_for(language())
        .and_then(|map| map.text.get(key))
        .or_else(|| en_map().text.get(key))
        .copied()
        .unwrap_or_else(|| t_static(key))
}

/// Return the translated prefix, clickable setting name and suffix.
pub fn setting_link(key: &str, fallback: &'static str) -> SettingLink {
    locale_map_for(language())
        .and_then(|map| map.links.get(key))
        .or_else(|| en_map().links.get(key))
        .copied()
        .unwrap_or(("", fallback, ""))
}

fn t_static(key: &str) -> &'static str {
    match key {
        // home (empty state / dropzone)
        "home.dragAndDrop" => "Drag & Drop",
        "home.or" => "Or",
        "home.clickToSelect" => "Click to select media",
        "home.dropAnywhere" => "Drop anywhere...",

        // mediaConfig / batch
        "mediaConfig.filter" => "Media Filter",
        "mediaConfig.all" => "All",
        "mediaConfig.outputSettings" => "Output Settings",
        "mediaConfig.batchSettings" => "Batch Settings",
        "batch.label_videos" => "Videos",
        "batch.label_images" => "Images",
        "batch.label_audio" => "Audio",
        "batch.label_documents" => "Documents",
        "batch.label_media" => "Media",
        "batch.compressed_media" => "Compressed Media",
        "batch.compressed_videos" => "Compressed Videos",
        "batch.compressed_images" => "Compressed Images",
        "batch.compressed_audio" => "Compressed Audio",
        "batch.compressed_documents" => "Compressed Documents",
        "batch.inputSize" => "Input Size",
        "batch.outputSize" => "Output Size",
        "batch.extension" => "Extension",
        "batch.duration" => "Duration",
        "batch.dimensions" => "Dimensions",
        "batch.addMoreMedia" => "Add more media",
        "batch.addMoreTooltip" => "Add more media. You can also drop or paste files.",
        "batch.processing" => "Processing",
        "batch.paused" => "Paused",
        "batch.copyOutput" => "Copy output to clipboard",
        "batch.compareOutput" => "Compare output",
        "batch.previewOutput" => "Preview output",

        // common
        "common.sameFormatAsInput" => "Same format as input",
        "common.lossless" => "Lossless",
        "common.delete" => "Delete",
        "common.cancel" => "Cancel",
        "common.save" => "Save",
        "common.copy" => "Copy",
        "common.copied" => "Copied to clipboard.",
        "common.close" => "Close",
        "common.reset" => "Reset",
        "common.apply" => "Apply",
        "common.edit" => "Edit",

        // compression progress / actions
        "compression.process" => "Process",
        "compression.failed" => "Something went wrong during compression.",
        "compression.confirmCancel" => "Confirm Cancel",
        "compression.cancelling" => "Cancelling...",
        "compression.pauseFailed" => "The compression could not be paused.",
        "compression.resumeFailed" => "The compression could not be resumed.",

        // queue (drop zone)
        "queue.status.waiting" => "Waiting",
        "queue.status.done" => "Done",
        "queue.status.failed" => "Failed",
        "queue.status.cancelled" => "Cancelled",
        "queue.pause" => "Pause",
        "queue.resume" => "Resume",
        "queue.stop" => "Stop",
        "queue.clear" => "Clear",
        "queue.clearFinished" => "Clear the finished media",
        "queue.clearAll" => "Clear all",
        "queue.stopCompression" => "Stop compression",
        "queue.tryAgain" => "Try again",
        "queue.summary.complete" => "Compression complete",
        "queue.compressFailed" => "The media could not be compressed.",
        "queue.saveFailed" => "The compressed media could not be saved.",
        "queue.notSavedLarger" => "Not saved, as it is larger than the original.",
        "queue.noSaveLocation" => "Choose a save location for its preset, in Settings.",
        "queue.fromCommandLine" => "Added from the CLI",
        "queue.accessDenied" => "Not allowed to open this file. Allow access in your system settings.",

        // settings pages
        "settings.pages.general" => "General",
        "settings.pages.output" => "Output",
        "settings.pages.presets" => "Presets",
        "settings.pages.dropZone" => "Drop Zone",
        "settings.pages.about" => "About",
        "settings.pages.credits" => "Credits",
        "settings.pages.watchedFolders" => "Watch Folder",
        "settings.pages.history" => "History",
        "settings.pages.commandLine" => "CLI & AI Agents",
        "settings.open" => "Open Settings",
        "settings.search.label" => "Search settings",
        "settings.search.noResults" => "No settings found.",

        // settings: general
        "settings.general.startup.title" => "Startup",
        "settings.general.startup.openAtLogin.title" => "Open at login",
        "settings.general.startup.openAtLogin.description" =>
            "Open CompressO automatically when you log in to your computer.",
        "settings.general.appearance.title" => "Appearance",
        "settings.general.appearance.theme.title" => "Theme",
        "settings.general.appearance.theme.description" =>
            "Follow the system, or always use light or dark.",
        "settings.general.appearance.accentColor.title" => "Accent color",
        "settings.general.appearance.accentColor.description" =>
            "Color used for buttons, highlights and progress.",
        "settings.general.preview.videoPreviews.title" => "Video previews",
        "settings.general.performance.title" => "Performance",
        "settings.general.performance.hardwareAcceleration.title" =>
            "Use hardware acceleration",
        "settings.general.performance.hardwareAcceleration.description" =>
            "Compress videos faster with hardware acceleration (Files can be slightly larger)",
        "settings.general.performance.cpuThreadLimit.title" => "Maximum CPU cores",
        "settings.general.sound.completionSound.title" => "Completion sound",
        "settings.general.sound.completionSound.description" =>
            "Play a sound when a compression completes.",

        // settings: output
        "settings.output.saving.title" => "Saving",
        "settings.output.saving.location.title" => "Save location",
        "settings.output.saving.location.option_ask" => "Ask every time",
        "settings.output.saving.location.option_fixedFolder" => "Fixed folder",
        "settings.output.saving.location.option_sameFolder" => "Same folder as original",
        "settings.output.saving.preserveFolders.title" => "Preserve folder structure",
        "settings.output.saving.skipLarger.title" => "Skip larger outputs",
        "settings.output.saving.replaceOriginal.title" => "Move original files to Trash",
        "settings.output.saving.prefix.title" => "File naming",
        "settings.output.saving.prefix.placeholder" => "Keep original name",
        "settings.output.storage.clearCache.title" => "Clear cache",
        "settings.output.storage.clearCache.description" =>
            "Free up space by deleting temporary files. Your saved files are not affected.",

        // settings: presets / history
        "settings.presets.name" => "Preset name",
        "settings.presets.delete" => "Delete preset",
        "settings.presets.duplicate" => "Duplicate",
        "settings.presets.cannotDeleteStandard" => "The Standard preset cannot be deleted.",
        "settings.history.clear" => "Clear history",
        "settings.history.search" => "Search by name, folder or preset",
        "settings.history.empty" => "Compressed media will be listed here.",
        "settings.history.stats.saved" => "Space saved",
        "settings.history.stats.files" => "Files compressed",

        // settings: drop zone / watched folders
        "settings.dropZone.compression.title" => "Compression",
        "settings.dropZone.compression.autoCompress.title" => "Compress automatically",
        "settings.dropZone.clipboard.watch.title" => "Watch clipboard",
        "settings.dropZone.watchedFolders.add.title" => "Watch a folder",
        "settings.dropZone.watchedFolders.add.button" => "Add folder",

        // tool preparation (first-run gate in the React app)
        "toolPreparation.title" => "Preparing CompressO",
        "toolPreparation.checking" => "Checking compression tools…",
        "toolPreparation.verifying" => "Verifying compression tools…",
        "toolPreparation.extracting" => "Extracting compression tools…",
        "toolPreparation.retry" => "Retry",
        "toolPreparation.exit" => "Exit",

        _ => "",
    }
}

/// Like `t`, but falls back to `fallback` when the key is not wired yet.
pub fn t_or(key: &str, fallback: &'static str) -> &'static str {
    let s = t(key);
    if s.is_empty() { fallback } else { s }
}

/// Translate `key` and replace i18next `{{name}}` placeholders with `args`.
pub fn t_fmt(key: &str, fallback: &str, args: &[(&str, &str)]) -> String {
    let base = t(key);
    let mut out = if base.is_empty() {
        fallback.to_string()
    } else {
        base.to_string()
    };
    for (k, v) in args {
        out = out.replace(&format!("{{{{{k}}}}}"), v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_markup_is_never_shown_as_text() {
        for &(code, _, _) in LOCALES {
            let locale = locale_map_for(code).unwrap();
            for (key, text) in &locale.text {
                assert!(!text.contains("<setting>") && !text.contains("</setting>"), "{code}: {key}");
            }
            for key in [
                "settings.dropZone.compression.autoCompress.needsSaveLocation",
                "dropZone.needsSaveLocation",
                "presets.save.hint",
                "settings.presets.standardOutput",
            ] {
                let &(before, label, after) = locale.links.get(key)
                    .unwrap_or_else(|| panic!("missing link in {code}: {key}"));
                assert!(!label.is_empty(), "{code}: {key}");
                assert_eq!(locale.text[key], format!("{before}{label}{after}"));
            }
        }
    }

    #[test]
    fn t_fmt_interpolates_placeholders() {
        // Fallback path (unwired key): placeholders in the fallback
        // template must be replaced, never shown literally (the
        // "Subtitle Stream {{number}}" modal bug).
        assert_eq!(
            t_fmt(
                "nonexistent.key.for-test",
                "Subtitle Stream {{number}}",
                &[("number", "3")]
            ),
            "Subtitle Stream 3"
        );
        // Locale path: the shipped en string interpolates the same way.
        let rendered = t_fmt(
            "mediaInfo.subtitleStream",
            "Subtitle Stream {{number}}",
            &[("number", "2")],
        );
        assert!(!rendered.contains("{{"), "unreplaced placeholder: {rendered}");
        assert!(rendered.ends_with('2'), "number not interpolated: {rendered}");
    }
}

pub fn trash_description() -> &'static str {
    t(if cfg!(target_os = "windows") {
        "settings.output.saving.replaceOriginal.description_windows"
    } else {
        "settings.output.saving.replaceOriginal.description"
    })
}
