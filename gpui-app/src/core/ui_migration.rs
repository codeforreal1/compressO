//! One-time upgrade from 4.x WebStorage, before any service can publish defaults.
//! Keep the marker independent of both the app version and the tool archive.
mod storage;
use super::{
    contract::{
        self,
        translate::{contract_to_preset, preset_to_contract},
        validate::{validate_and_normalize_contract, ValidationMode},
    },
    paths::app_data_dir,
    planning::migrate_prefix_to_template,
    presets::{self, PresetsStoreData, StoredPreset, STANDARD_PRESET_ID},
    settings::{self, DomainSettings, UiPreferences},
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{collections::HashMap, fs, io::Write, path::Path};
type Storage = HashMap<String, String>;
const MARKER: &str = "webstorage-v1.complete";

pub fn pending() -> bool {
    app_data_dir().is_none_or(|dir| !complete(&dir))
}
fn complete(dir: &Path) -> bool {
    fs::read(dir.join(MARKER)).is_ok_and(|bytes| bytes == b"1")
}

pub fn run() -> Result<()> {
    let dir = app_data_dir().context("app data directory unavailable")?;
    migrate(&dir, || {
        // Test, smoke and portable profiles must never read the installed user's data.
        if std::env::var_os("COMPRESSO_DATA_DIR").is_some()
            && !(cfg!(target_os = "macos") && super::paths::home_dir().as_ref() == Some(&dir))
        {
            return Ok(Storage::new());
        }
        storage::read()
    })
}

// Commit one complete file at a time. After a crash, the next run fills only
// missing stores. Concurrent first launches cannot clobber each other's files.
fn create(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("missing parent")?)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path)?;
    Ok(())
}

fn migrate(dir: &Path, read: impl FnOnce() -> Result<Storage>) -> Result<()> {
    if complete(dir) {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let settings_path = dir.join("settings.json");
    let presets_path = dir.join("presets.json");
    let ui_path = dir.join("ui_preferences.json");
    let cli_path = dir.join("cli-settings.json");
    let needs_settings = !settings_path.try_exists()?;
    let needs_presets = !presets_path.try_exists()?;
    let needs_ui = !ui_path.try_exists()?;
    let map = if needs_settings || needs_presets || needs_ui {
        read()?
    } else {
        Storage::new()
    };
    let cli_bytes = if cli_path.try_exists()? {
        Some(fs::read(&cli_path)?)
    } else {
        None
    };
    let cli = match cli_bytes
        .as_deref()
        .map(serde_json::from_slice::<Value>)
        .transpose()
    {
        Ok(value) => value.unwrap_or(Value::Null),
        // A derived cache can be rebuilt if the primary stores are available.
        Err(_)
            if (!needs_settings || map.contains_key("saveLocation"))
                && (!needs_presets
                    || map.contains_key("presetContracts")
                    || map.contains_key("presets")) =>
        {
            Value::Null
        }
        Err(err) => return Err(err).context("unreadable legacy CLI snapshot"),
    };
    // Validate everything before creating the first file. A bad input is
    // retryable and must not be mistaken for an empty account.
    let domain: DomainSettings = if needs_settings {
        domain_from_map(&map, &cli)?
    } else {
        let doc: Value = serde_json::from_slice(&fs::read(&settings_path)?)?;
        serde_json::from_value(doc.get("settings").unwrap_or(&doc).clone())?
    };
    let data: PresetsStoreData = if needs_presets {
        presets_from_map(&map, &cli)?
    } else {
        serde_json::from_slice(&fs::read(&presets_path)?)?
    };
    if needs_settings {
        create(
            &settings_path,
            &serde_json::to_vec_pretty(&json!({"schemaVersion":1,"settings":domain}))?,
        )?;
    }
    if needs_presets {
        create(&presets_path, &serde_json::to_vec_pretty(&data)?)?;
    }
    if needs_ui {
        create(&ui_path, &serde_json::to_vec_pretty(&prefs_from_map(&map))?)?;
    }
    // CLI is derived. Keep the original for recovery, even if the process
    // exits between replacing the snapshot and publishing the marker.
    if let Some(bytes) = cli_bytes {
        let backup = dir.join("cli-settings.pre-webstorage-v1.json");
        if !backup.try_exists()? {
            create(&backup, &bytes)?;
        }
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut tmp, &contract::build_cli_settings_json(&data, &domain))?;
    tmp.as_file().sync_all()?;
    tmp.persist(&cli_path)?;
    if dir.join(MARKER).try_exists()? && !complete(dir) {
        fs::remove_file(dir.join(MARKER))?;
    }
    if !complete(dir) {
        create(&dir.join(MARKER), b"1")?;
    }
    log::info!(
        "[migration] WebStorage v1 complete ({} presets, {} watched folders)",
        data.presets.len(),
        domain.watched_folders.len()
    );
    Ok(())
}

fn domain_from_map(map: &Storage, cli: &Value) -> Result<DomainSettings> {
    let mut out = serde_json::to_value(DomainSettings::default())?;
    // 4.3's snapshot contains a subset of settings, useful if WebStorage
    // was cleared. Never resurrect deleted rules from a stale snapshot.
    if !map.contains_key("saveLocation") {
        if let Some(list) = cli["presets"].as_array() {
            if let Some(std) = list.iter().find(|p| p["id"] == STANDARD_PRESET_ID) {
                for (src, dst) in [
                    ("saveLocation", "saveLocation"),
                    ("saveFolder", "saveFolder"),
                    ("fileNameTemplate", "outputFileNameTemplate"),
                ] {
                    if let Some(v) = std["output"].get(src) {
                        out[dst] = v.clone();
                    }
                }
            }
        }
        for key in ["watchedFolders", "showMenuBarIcon"] {
            if let Some(v) = cli.get(key) {
                out[key] = v.clone();
            }
        }
        let output = &cli["output"];
        for key in [
            "preserveFolderStructure",
            "replaceOriginalFiles",
            "useHardwareAcceleration",
        ] {
            if let Some(v) = output[key].as_bool() {
                out[key] = json!(v);
            }
        }
        if let Some(v) = output["skipLargerOutputs"].as_bool() {
            out["saveLargerOutputs"] = json!(!v);
        }
        if let Some(v) = output["reachTargetSizesWithoutAcceleration"].as_bool() {
            out["retryTargetSizeOnCpu"] = json!(v);
        }
    }
    if let Some(prefix) = map.get("outputFilePrefix") {
        out["outputFileNameTemplate"] = json!(migrate_prefix_to_template(Some(prefix)));
    }
    for &key in settings::WRITABLE_SETTING_KEYS
        .iter()
        .chain([&"watchedFolders"])
    {
        let Some(value) = map.get(key) else { continue };
        out[key] = match key {
            "watchedFolders" => serde_json::from_str(value).context("invalid watched folders")?,
            "cpuThreadLimit" => json!(value.parse::<usize>().ok().filter(|v| *v > 0)),
            _ if out[key].is_boolean() => json!(value
                .parse::<bool>()
                .with_context(|| format!("invalid {key}"))?),
            _ => json!(value),
        };
    }
    Ok(serde_json::from_value(out)?)
}

fn presets_from_map(map: &Storage, cli: &Value) -> Result<PresetsStoreData> {
    let (mut doc, legacy) = if let Some(raw) = map.get("presetContracts") {
        let doc: Value = serde_json::from_str(raw)?;
        ensure!(doc["schemaVersion"] == 2, "unknown preset contract version");
        (doc, false)
    } else if let Some(raw) = map.get("presets") {
        let doc: Value = serde_json::from_str(raw)?;
        ensure!(doc["schemaVersion"] == 1, "unknown legacy preset version");
        (doc, true)
    } else if let Some(entries) = cli["presets"].as_array() {
        let custom: Vec<_> = entries
            .iter()
            .filter(|v| v["id"] != STANDARD_PRESET_ID)
            .collect();
        (
            json!({"presets":custom,"defaultPresetIds":cli["defaultPresetIds"]}),
            false,
        )
    } else {
        return Ok(Default::default());
    };
    let mut data = PresetsStoreData::default();
    if !doc["defaultPresetIds"].is_null() {
        data.default_preset_ids = serde_json::from_value(doc["defaultPresetIds"].take())?;
    }
    for entry in doc["presets"].as_array().context("missing presets list")? {
        let id = entry["id"]
            .as_str()
            .context("missing preset ID")?
            .to_owned();
        ensure!(
            id != STANDARD_PRESET_ID && !id.is_empty(),
            "invalid preset ID"
        );
        let mut preset = if legacy {
            let mut p: StoredPreset = serde_json::from_value(entry.clone())?;
            ensure!(p.settings.is_object(), "invalid legacy settings");
            if let Some(output) = p.output.as_mut() {
                ensure!(output.is_object(), "invalid legacy output");
                if !output["fileNameTemplate"].is_string() {
                    output["fileNameTemplate"] =
                        json!(migrate_prefix_to_template(output["filePrefix"].as_str()));
                }
            }
            // Match the React v1 fallback for valid older settings outside
            // the current contract's ranges.
            let check = validate_and_normalize_contract(
                &preset_to_contract(&p),
                ValidationMode::Preset,
                false,
            );
            if let Some(c) = check.contract {
                contract_to_preset(id, &c)
            } else {
                p
            }
        } else {
            let check =
                validate_and_normalize_contract(&entry["contract"], ValidationMode::Preset, false);
            let contract = check.contract.context("invalid preset contract")?;
            contract_to_preset(id, &contract)
        };
        ensure!(
            entry["mediaType"] == preset.media_type
                && contract::spec::MEDIA_TYPES.contains(&preset.media_type.as_str()),
            "invalid preset media type"
        );
        preset.name = entry["name"]
            .as_str()
            .context("missing preset name")?
            .into();
        preset.revision = Some(entry["revision"].as_u64().unwrap_or(1));
        preset.updated_at = entry["updatedAt"].as_str().map(String::from);
        data.presets.push(preset);
    }
    Ok(presets::sanitize(data))
}
fn prefs_from_map(map: &HashMap<String, String>) -> UiPreferences {
    let mut prefs = UiPreferences::default();

    if let Some(lang) = map.get("language") {
        let trimmed = lang.trim();
        if !trimmed.is_empty() {
            prefs.language = trimmed.to_string();
        }
    }

    if let Some(theme) = map.get("theme") {
        match theme.trim().to_ascii_lowercase().as_str() {
            "light" => prefs.theme = "light".to_string(),
            "dark" => prefs.theme = "dark".to_string(),
            "system" => prefs.theme = "system".to_string(),
            _ => {}
        }
    }

    if let Some(color) = map.get("primaryColor") {
        if let Some(rgb) = parse_primary_color(color) {
            prefs.primary_color = rgb;
        }
    }

    if let Some(tinted) = map.get("tintedWindow") {
        prefs.tinted_window = tinted.trim().eq_ignore_ascii_case("true");
    }

    if let Some(opacity) = map.get("tintOpacity") {
        let cleaned = opacity.trim().trim_matches(|c| c == '\'' || c == '"');
        if let Ok(val) = cleaned.parse::<f64>() {
            prefs.tint_opacity = val.clamp(30.0, 100.0);
        }
    }

    prefs.compare_output = map.get("compareOutput").is_some_and(|v| v == "true");
    prefs.show_edits = map.get("showEdits").is_none_or(|v| v != "false");
    prefs
}

/// Parses Tauri's `primaryColor` value (`"255 132 0"`, `"rgb(255, 132, 0)"`, or `"#ff8400"`).
fn parse_primary_color(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim().trim_matches('"').trim_matches('\'');
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some((r, g, b));
        }
        return None;
    }
    let inner = s
        .strip_prefix("rgb(")
        .and_then(|v| v.strip_suffix(')'))
        .unwrap_or(s);
    let nums: Vec<u8> = inner
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|tok| !tok.is_empty())
        .filter_map(|tok| tok.parse::<u8>().ok())
        .collect();
    if nums.len() == 3 {
        Some((nums[0], nums[1], nums[2]))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(dir: &Path, file: &str) -> Value {
        serde_json::from_slice(&fs::read(dir.join(file)).unwrap()).unwrap()
    }
    fn profile() -> Storage {
        let contract = contract::spec::default_image_contract();
        Storage::from([
        ("presetContracts".into(),json!({"schemaVersion":2,"presets":[{"id":"p","name":"東京","revision":4,"mediaType":"image","contract":contract}],"defaultPresetIds":{"image":"p"}}).to_string()),
        ("presets".into(),"obsolete".into()),
        ("watchedFolders".into(),json!([{"id":"wf","path":"/photos","isEnabled":true,"presetIds":{"image":"p"}}]).to_string()),
        ("dropZoneImagePresetId".into(),"p".into()),
        ("theme".into(),"dark".into()),("showEdits".into(),"false".into()),
        ("saveLocation".into(),"fixedFolder".into()),("saveFolder".into(),"/output".into()),
        ("autoCompress".into(),"false".into()),("cpuThreadLimit".into(),"3".into()),
        ("outputFilePrefix".into(),"Old-".into()),("outputFileNameTemplate".into(),"new-{name}".into()),
    ])
    }

    #[test]
    fn contracts_and_automation_are_ready_on_first_launch() -> Result<()> {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        fs::write(dir.join("cli-settings.json"), "{}")?;
        migrate(dir, || Ok(profile()))?;
        let settings = read(dir, "settings.json")["settings"].clone();
        assert_eq!(settings["watchedFolders"][0]["presetIds"]["image"], "p");
        assert_eq!(settings["dropZoneImagePresetId"], "p");
        assert_eq!(settings["cpuThreadLimit"], 3);
        assert_eq!(settings["autoCompress"], false);
        assert_eq!(settings["outputFileNameTemplate"], "new-{name}");
        let data = read(dir, "presets.json");
        assert_eq!(data["presets"][0]["name"], "東京");
        assert_eq!(data["presets"][0]["revision"], 4);
        assert_eq!(data["defaultPresetIds"]["image"], "p");
        assert_eq!(read(dir, "ui_preferences.json")["showEdits"], false);
        assert_eq!(read(dir, "cli-settings.pre-webstorage-v1.json"), json!({}));
        let cli = read(dir, "cli-settings.json");
        assert_eq!(cli["defaultPresetIds"]["image"], "p");
        assert_eq!(cli["watchedFolders"][0]["presetIds"]["image"], "p");
        assert!(cli["presets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "p" && p["output"]["saveFolder"] == "/output"));
        let recovered = presets_from_map(&Storage::new(), &cli)?;
        assert_eq!(recovered.presets[0].name, "東京");
        assert_eq!(
            domain_from_map(&Storage::new(), &cli)?
                .save_folder
                .as_deref(),
            Some("/output")
        );
        Ok(())
    }

    #[test]
    fn legacy_prefix_and_output_survive_upgrade() -> Result<()> {
        let map=Storage::from([
       ("outputFilePrefix".into(),"zip-".into()),
       ("presets".into(),json!({"schemaVersion":1,"presets":[{"id":"pic","name":"Pictures","mediaType":"image","settings":{"quality":80},"output":{"saveLocation":"sameFolder","saveFolder":null,"filePrefix":"foo-"}}],"defaultPresetIds":{"image":"pic","video":"gone"}}).to_string())
    ]);
        let data = presets_from_map(&map, &Value::Null)?;
        assert_eq!(data.default_preset_ids.image, "pic");
        assert_eq!(data.default_preset_ids.video, "standard");
        assert_eq!(
            data.presets[0].output.as_ref().unwrap()["fileNameTemplate"],
            "foo-{name}"
        );
        assert_eq!(
            domain_from_map(&map, &Value::Null)?.output_file_name_template,
            "zip-{name}"
        );
        Ok(())
    }
    #[test]
    fn interrupted_upgrade_resumes_and_never_reimports_after_success() -> Result<()> {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        fs::write(dir.join("settings.json"), r#"{"saveLocation":"ask"}"#)?;
        fs::write(dir.join("ui_preferences.json"), r#"{"theme":"light"}"#)?;
        migrate(dir, || Ok(profile()))?;
        assert_eq!(read(dir, "settings.json")["saveLocation"], "ask");
        assert_eq!(read(dir, "ui_preferences.json")["theme"], "light");
        assert_eq!(read(dir, "presets.json")["defaultPresetIds"]["image"], "p");
        fs::remove_file(dir.join("presets.json"))?;
        migrate(dir, || panic!("completed migration must not run again"))?;
        assert!(!dir.join("presets.json").exists());
        Ok(())
    }
    #[test]
    fn invalid_inputs_do_not_commit_or_overwrite_and_can_retry() -> Result<()> {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        fs::write(dir.join("cli-settings.json"), "{}")?;
        assert!(migrate(dir, || anyhow::bail!("DB locked")).is_err());
        let mut map = profile();
        map.insert("presetContracts".into(), "{".into());
        assert!(migrate(dir, || Ok(map)).is_err());
        assert!(!dir.join("settings.json").exists());
        assert!(!complete(dir));
        assert_eq!(read(dir, "cli-settings.json"), json!({}));
        migrate(dir, || Ok(profile()))?;
        assert!(complete(dir));
        Ok(())
    }
    #[test]
    fn clean_install_and_existing_native_profiles_are_independent_of_tools() -> Result<()> {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        migrate(dir, || Ok(Storage::new()))?;
        assert_eq!(read(dir, "presets.json")["presets"], json!([]));
        assert_eq!(
            read(dir, "settings.json")["settings"]["replaceOriginalFiles"],
            false
        );
        fs::remove_file(dir.join(MARKER))?;
        migrate(dir, || panic!("all stores already exist"))?;
        Ok(())
    }
    #[test]
    fn malformed_only_snapshot_is_preserved_until_retry() -> Result<()> {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let cli = dir.join("cli-settings.json");
        fs::write(&cli, "{")?;
        assert!(migrate(dir, || Ok(Storage::new())).is_err());
        assert_eq!(fs::read_to_string(&cli)?, "{");
        assert!(!complete(dir));
        migrate(dir, || Ok(profile()))?;
        assert_eq!(
            fs::read_to_string(dir.join("cli-settings.pre-webstorage-v1.json"))?,
            "{"
        );
        Ok(())
    }

    #[test]
    fn existing_native_presets_win_independently_of_settings() -> Result<()> {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let native = br#"{"schemaVersion":2,"presets":[]}"#;
        fs::write(dir.join("presets.json"), native)?;
        migrate(dir, || Ok(profile()))?;
        assert_eq!(fs::read(dir.join("presets.json"))?, native);
        assert_eq!(read(dir, "settings.json")["settings"]["cpuThreadLimit"], 3);
        assert_eq!(
            read(dir, "cli-settings.json")["defaultPresetIds"]["image"],
            "standard"
        );
        Ok(())
    }

    #[test]
    fn parses_all_primary_color_formats() {
        assert_eq!(parse_primary_color("255 132 0"), Some((255, 132, 0)));
        assert_eq!(parse_primary_color("rgb(12, 34, 56)"), Some((12, 34, 56)));
        assert_eq!(parse_primary_color("#ff8400"), Some((255, 132, 0)));
        assert_eq!(parse_primary_color("invalid"), None);
    }
}
