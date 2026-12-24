//! Build one-shot contracts from the same settings used for compression.
//! A shared batch export has no source file, so it cannot inherit a member's edits.
use super::{
    batch_screen::BatchFilterTab,
    image_ui_config::ImageUiConfig,
    video_ui_config::{ExternalSubtitleUi, VideoUiConfig, WatermarkUi},
    CompressoApp,
};
use crate::core::{
    contract::{one_shot::file_edits, translate::preset_to_contract},
    domain::VideoWatermarkConfig,
    presets::{PresetsStoreData, StoredPreset},
    probe::MediaKind,
};
use serde_json::{json, Value};

impl WatermarkUi {
    fn contract_value(&self, video: bool) -> Value {
        let wm = self.to_domain(video);
        let mut value = json!({
            "imagePath":wm.image_path, "x":wm.x, "y":wm.y, "width":wm.width,
            "opacity":wm.opacity, "saturation":wm.saturation,
        });
        if video {
            if let Some(bounds) = wm.dynamic_bounds {
                value["dynamicBounds"] = json!(bounds);
            }
            if let Some(ranges) = wm.time_ranges {
                value["timeRanges"] = json!(ranges);
            }
            value["isDynamic"] = json!(wm.is_dynamic);
            value["dynamicMode"] = json!(wm.dynamic_mode);
            value["dynamicInterval"] = json!(wm.dynamic_interval);
            value["dynamicSpeed"] = json!(wm.dynamic_speed);
            value["dynamicSeed"] = json!(wm.dynamic_seed);
            value["dynamicStartFromCenter"] = json!(wm.dynamic_start_from_center);
        }
        value
    }
}

impl From<VideoWatermarkConfig> for WatermarkUi {
    fn from(wm: VideoWatermarkConfig) -> Self {
        let defaults = Self::default();
        Self {
            image_path: Some(wm.image_path),
            x: wm.x,
            y: wm.y,
            width: wm.width,
            opacity: wm.opacity,
            saturation: wm.saturation,
            is_dynamic: wm.is_dynamic,
            dynamic_mode: wm.dynamic_mode.unwrap_or(defaults.dynamic_mode),
            dynamic_interval: wm.dynamic_interval.unwrap_or(defaults.dynamic_interval),
            dynamic_speed: wm.dynamic_speed.unwrap_or(defaults.dynamic_speed),
            dynamic_seed: wm.dynamic_seed.unwrap_or(defaults.dynamic_seed),
            dynamic_start_from_center: wm.dynamic_start_from_center,
            time_ranges: wm.time_ranges,
            dynamic_bounds: wm.dynamic_bounds,
        }
    }
}

impl VideoUiConfig {
    pub(super) fn clear_file_edits(&mut self) {
        self.custom_metadata = Default::default();
        self.enable_watermark = false;
        self.watermark = None;
        self.enable_subtitles = false;
        self.preserve_existing_subtitles = false;
        self.external_subtitles.clear();
        self.enable_custom_thumbnail = false;
        self.custom_thumbnail_path = None;
    }

    fn export_assets(&self, settings: &mut Value, source: &str) {
        if self.is_audio_output() {
            return;
        }
        let ext = self.resolved_extension(source);
        if self.enable_watermark {
            if let Some(wm) = self.watermark.as_ref().filter(|wm| wm.has_image()) {
                settings["video"]["watermark"] = wm.contract_value(true);
            }
        }
        if self.enable_custom_thumbnail && !matches!(ext.as_str(), "gif" | "webm" | "ts") {
            if let Some(path) = self
                .custom_thumbnail_path
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                settings["video"]["thumbnail"] = json!(path);
            }
        }
        if self.enable_subtitles && !matches!(ext.as_str(), "gif" | "avi" | "ts") {
            let tracks: Vec<_> = self
                .external_subtitles
                .iter()
                .filter(|s| !s.path.trim().is_empty())
                .map(|s| {
                    let language = s.language.trim();
                    json!({"path":s.path,"language":if language.is_empty() {"und"} else {language},
                    "title":s.title.as_deref().map(str::trim).filter(|s|!s.is_empty())})
                })
                .collect();
            if self.preserve_existing_subtitles || !tracks.is_empty() {
                settings["subtitles"] =
                    json!({"preserveExisting":self.preserve_existing_subtitles,"tracks":tracks});
            }
        }
    }

    pub(super) fn restore_file_edits(&mut self, contract: &Value) {
        let edits = file_edits(contract);
        self.custom_metadata = edits.metadata.unwrap_or_default();
        self.custom_thumbnail_path = edits.thumbnail;
        self.enable_custom_thumbnail = self.custom_thumbnail_path.is_some();
        self.watermark = edits.watermark.map(Into::into);
        self.enable_watermark = self.watermark.is_some();
        self.enable_subtitles = edits.subtitles.is_some();
        self.preserve_existing_subtitles = edits
            .subtitles
            .as_ref()
            .and_then(|s| s.preserve_existing_subtitles)
            .unwrap_or(false);
        self.external_subtitles = edits
            .subtitles
            .into_iter()
            .flat_map(|s| s.subtitles)
            .filter_map(|s| {
                Some(ExternalSubtitleUi {
                    path: s.subtitle_path?,
                    language: s.language,
                    title: s.title,
                    file_name: s.file_name,
                })
            })
            .collect();
    }
}

pub(super) fn media_contract(
    kind: MediaKind,
    source: Option<&str>,
    video: &VideoUiConfig,
    image: &ImageUiConfig,
    id: &str,
    store: &PresetsStoreData,
) -> Value {
    let (media_type, name, settings) = match kind {
        MediaKind::Video => ("video", &video.preset_name, video.to_preset_settings()),
        MediaKind::Audio => (
            "audio",
            &video.preset_name,
            CompressoApp::cfg_to_audio_preset_settings(video),
        ),
        MediaKind::Image => ("image", &image.preset_name, image.to_preset_settings()),
        MediaKind::Document => unreachable!("documents use DocumentUiConfig::history_contract"),
    };
    let mut contract = preset_to_contract(&StoredPreset {
        id: id.into(),
        name: name.clone(),
        media_type: media_type.into(),
        settings,
        output: store
            .presets
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.output.clone()),
        revision: None,
        updated_at: None,
    });
    if let Some(ext) = source {
        if kind == MediaKind::Image {
            if image.enable_watermark && image.resolved_extension(ext) != "svg" {
                if let Some(wm) = image.watermark.as_ref().filter(|wm| wm.has_image()) {
                    contract["settings"]["image"]["watermark"] = wm.contract_value(false);
                }
            }
        } else {
            video.export_metadata(&mut contract, ext);
            if kind == MediaKind::Video {
                video.export_assets(&mut contract["settings"], ext);
            }
        }
    }
    contract
}

impl CompressoApp {
    pub(super) fn current_media_contract(&self, store: &PresetsStoreData) -> Value {
        let Some(media) = self.active_single_media() else {
            return Value::Null;
        };
        let batch = self.media.len() > 1 && self.batch.selected_media_index.is_none();
        let kind = if batch {
            match self.batch.active_tab {
                BatchFilterTab::Videos => MediaKind::Video,
                BatchFilterTab::Images => MediaKind::Image,
                BatchFilterTab::Audio => MediaKind::Audio,
                BatchFilterTab::Documents => MediaKind::Document,
                BatchFilterTab::All => media.kind,
            }
        } else {
            media.kind
        };
        let id = match (batch, kind) {
            (true, MediaKind::Video) => &self.batch.video_preset_id,
            (true, MediaKind::Audio) => &self.batch.audio_preset_id,
            (true, MediaKind::Image) => &self.batch.image_preset_id,
            (true, MediaKind::Document) => &self.batch.document_preset_id,
            (false, MediaKind::Image) => &self.image_preset_applied_id,
            (false, MediaKind::Document) => &self.document_preset_applied_id,
            _ => &self.preset_applied_id,
        };
        if kind == MediaKind::Document {
            let count = media
                .document_info
                .as_ref()
                .map_or(0, |info| info.page_count);
            let mut contract = self.document_config.history_contract(count, id, store);
            if batch && self.document_config.merge_pdfs {
                contract["settings"]["merge"] = json!(true);
            }
            return contract;
        }
        let video = if batch && kind == MediaKind::Audio {
            &self.batch.common_audio_config
        } else {
            &self.video_config
        };
        media_contract(
            kind,
            (!batch).then_some(media.extension.as_str()),
            video,
            &self.image_config,
            id,
            store,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::contract::{
        translate::contract_to_preset,
        validate::{validate_and_normalize_contract, ValidationMode},
    };

    fn video() -> VideoUiConfig {
        let mut cfg = VideoUiConfig::default();
        cfg.keep_metadata = true;
        cfg.custom_metadata.artist = Some("New artist".into());
        cfg.custom_metadata.creation_time = Some(String::new());
        cfg.enable_custom_thumbnail = true;
        cfg.custom_thumbnail_path = Some("/tmp/new cover.png".into());
        cfg.enable_watermark = true;
        cfg.watermark = Some(WatermarkUi {
            image_path: Some("/tmp/logo.png".into()),
            is_dynamic: true,
            dynamic_mode: "bounce".into(),
            dynamic_bounds: Some(crate::core::domain::WatermarkBounds {
                x: 0.1,
                y: 0.2,
                width: 0.6,
                height: 0.7,
            }),
            time_ranges: Some(vec![crate::core::domain::VideoTrimSegment {
                start: 2.,
                end: 4.,
            }]),
            opacity: 62.,
            ..Default::default()
        });
        cfg.enable_subtitles = true;
        cfg.preserve_existing_subtitles = true;
        cfg.external_subtitles.push(ExternalSubtitleUi {
            path: "/tmp/caption.srt".into(),
            language: "eng".into(),
            title: Some("Caption".into()),
            file_name: None,
        });
        cfg
    }

    fn validated(
        kind: MediaKind,
        ext: Option<&str>,
        cfg: &VideoUiConfig,
        image: &ImageUiConfig,
    ) -> Value {
        let raw = media_contract(kind, ext, cfg, image, "standard", &Default::default());
        let result = validate_and_normalize_contract(&raw, ValidationMode::OneShot, false);
        assert!(result.ok, "{:?} {raw}", result.errors);
        result.contract.unwrap()
    }

    #[test]
    fn file_dates_round_trip_in_single_batch_and_history() {
        let mut video = VideoUiConfig::default();
        let mut image = ImageUiConfig::default();
        let mut document = crate::app::document_ui_config::DocumentUiConfig::default();
        assert!(video.strip_file_dates && image.strip_file_dates && document.strip_file_dates);
        video.strip_file_dates = false;
        image.strip_file_dates = false;
        document.strip_file_dates = false;
        for (kind, ext) in [(MediaKind::Video, "mp4"), (MediaKind::Audio, "mp3"), (MediaKind::Image, "png")] {
            for source in [Some(ext), None] {
                let contract = validated(kind, source, &video, &image);
                assert_eq!(contract["settings"]["stripFileDates"], false);
                let settings = contract_to_preset("dates".into(), &contract).settings;
                if kind == MediaKind::Image {
                    let mut restored = ImageUiConfig::default();
                    restored.apply_preset_settings(&settings, None, ext);
                    assert!(!restored.strip_file_dates);
                } else {
                    let mut restored = VideoUiConfig::default();
                    restored.apply_preset_settings(&settings, None);
                    assert!(!restored.strip_file_dates);
                }
            }
        }
        let contract = document.history_contract(1, "dates", &Default::default());
        let mut restored = crate::app::document_ui_config::DocumentUiConfig::default();
        restored.apply_preset_settings(&contract_to_preset("dates".into(), &contract).settings);
        assert!(!restored.strip_file_dates);

        let legacy = json!({});
        video.apply_preset_settings(&legacy, None);
        image.apply_preset_settings(&legacy, None, "png");
        document.apply_preset_settings(&legacy);
        assert!(video.strip_file_dates && image.strip_file_dates && document.strip_file_dates);
    }

    #[test]
    fn history_round_trips_audio_and_video_without_polluting_presets() {
        for (kind, ext) in [(MediaKind::Audio, "mp3"), (MediaKind::Video, "mp4")] {
            let contract = validated(kind, Some(ext), &video(), &Default::default());
            let preset = contract_to_preset("standard".into(), &contract);
            let mut cfg = VideoUiConfig::default();
            cfg.apply_preset_settings(&preset.settings, None);
            cfg.restore_file_edits(&contract);
            assert!(cfg.keep_metadata);
            assert_eq!(cfg.custom_metadata.artist.as_deref(), Some("New artist"));
            assert_eq!(cfg.custom_metadata.creation_time.as_deref(), Some(""));
            assert_eq!(cfg.custom_metadata.title, None);
            assert_eq!(cfg.enable_custom_thumbnail, kind == MediaKind::Video);
            assert_eq!(cfg.enable_subtitles, kind == MediaKind::Video);
            assert_eq!(cfg.enable_watermark, kind == MediaKind::Video);
            if kind == MediaKind::Video {
                assert_eq!(
                    cfg.custom_thumbnail_path.as_deref(),
                    Some("/tmp/new cover.png")
                );
                assert!(cfg.preserve_existing_subtitles);
                let sub = &cfg.external_subtitles[0];
                assert_eq!(sub.file_name.as_deref(), Some("caption.srt"));
                assert_eq!(sub.language, "eng");
                assert_eq!(sub.title.as_deref(), Some("Caption"));
                let wm = cfg.watermark.as_ref().unwrap();
                assert!(wm.is_dynamic);
                assert_eq!(wm.dynamic_mode, "bounce");
                assert_eq!(wm.opacity, 62.);
                assert_eq!(wm.dynamic_bounds.as_ref().unwrap().height, 0.7);
                assert_eq!(wm.time_ranges.as_ref().unwrap()[0].end, 4.);
            }
            let shared = validated(kind, None, &cfg, &Default::default());
            for c in [shared, preset_to_contract(&preset)] {
                let edits = file_edits(&c);
                assert!(
                    edits.metadata.is_none()
                        && edits.thumbnail.is_none()
                        && edits.subtitles.is_none()
                        && edits.watermark.is_none()
                );
            }
        }
    }

    #[test]
    fn image_watermark_is_static_and_excluded_for_svg() {
        let mut img = ImageUiConfig::default();
        img.enable_watermark = true;
        img.watermark = video().watermark;
        let c = validated(MediaKind::Image, Some("jpg"), &Default::default(), &img);
        let wm = file_edits(&c).watermark.unwrap();
        assert_eq!(wm.image_path, "/tmp/logo.png");
        assert!(!wm.is_dynamic);
        assert_eq!(wm.opacity, 62.);
        img.extension = "svg".into();
        let c = media_contract(
            MediaKind::Image,
            Some("jpg"),
            &Default::default(),
            &img,
            "standard",
            &Default::default(),
        );
        assert!(c["settings"]["image"]["watermark"].is_null());
    }

    #[test]
    fn preset_reset_clears_removals_and_paths() {
        let mut cfg = video();
        cfg.clear_file_edits();
        assert!(cfg.custom_metadata.is_empty());
        assert!(cfg.custom_thumbnail_path.is_none() && !cfg.enable_custom_thumbnail);
        assert!(cfg.watermark.is_none() && !cfg.enable_watermark);
        assert!(
            cfg.external_subtitles.is_empty()
                && !cfg.preserve_existing_subtitles
                && !cfg.enable_subtitles
        );
    }

    #[test]
    fn invalid_watermark_regions_and_ranges_are_rejected() {
        for (key, bad) in [
            ("dynamicBounds", json!({"x":0.5,"y":0,"width":1,"height":1})),
            ("timeRanges", json!([{"start":4,"end":2}])),
        ] {
            let mut contract =
                validated(MediaKind::Video, Some("mp4"), &video(), &Default::default());
            contract["settings"]["video"]["watermark"][key] = bad;
            assert!(!validate_and_normalize_contract(&contract, ValidationMode::OneShot, false).ok);
        }
    }

    #[test]
    fn unsupported_assets_and_disabled_edits_stay_out() {
        let mut cfg = video();
        cfg.keep_metadata = false;
        for ext in ["gif", "ts", "mp3"] {
            cfg.extension = ext.into();
            let c = media_contract(
                MediaKind::Video,
                Some("mp4"),
                &cfg,
                &Default::default(),
                "standard",
                &Default::default(),
            );
            let edits = file_edits(&c);
            assert!(
                edits.metadata.is_none() && edits.thumbnail.is_none() && edits.subtitles.is_none()
            );
            assert_eq!(edits.watermark.is_some(), ext != "mp3");
        }
        cfg.extension = "mp4".into();
        cfg.external_subtitles.clear();
        let c = validated(MediaKind::Video, Some("mp4"), &cfg, &Default::default());
        cfg.restore_file_edits(&c);
        assert!(
            cfg.enable_subtitles
                && cfg.preserve_existing_subtitles
                && cfg.external_subtitles.is_empty()
        );
    }
}
