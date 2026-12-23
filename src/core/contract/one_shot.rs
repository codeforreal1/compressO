//! File-specific edits shared by queue jobs and History. Never part of a saved preset.
use crate::core::domain::{
    MediaMetadataConfig, SubtitleConfig, SubtitlesConfig, VideoWatermarkConfig,
};
use serde_json::Value;
use std::path::Path;

fn parse_contract_watermark(
    wm: &serde_json::Map<String, Value>,
    allow_dynamic: bool,
) -> Option<VideoWatermarkConfig> {
    let path = wm
        .get("imagePath")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())?;
    Some(VideoWatermarkConfig {
        image_path: path.to_string(),
        x: wm.get("x").and_then(|v| v.as_f64()).unwrap_or(0.05),
        y: wm.get("y").and_then(|v| v.as_f64()).unwrap_or(0.05),
        width: wm.get("width").and_then(|v| v.as_f64()).unwrap_or(0.2),
        opacity: wm.get("opacity").and_then(|v| v.as_f64()).unwrap_or(100.0),
        saturation: wm
            .get("saturation")
            .and_then(|v| v.as_f64())
            .unwrap_or(100.0),
        is_dynamic: allow_dynamic
            && wm
                .get("isDynamic")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        dynamic_mode: if allow_dynamic {
            wm.get("dynamicMode")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        } else {
            None
        },
        dynamic_interval: if allow_dynamic {
            wm.get("dynamicInterval").and_then(|v| v.as_f64())
        } else {
            None
        },
        dynamic_speed: if allow_dynamic {
            wm.get("dynamicSpeed").and_then(|v| v.as_f64())
        } else {
            None
        },
        dynamic_seed: if allow_dynamic {
            wm.get("dynamicSeed").and_then(|v| v.as_f64())
        } else {
            None
        },
        dynamic_start_from_center: if allow_dynamic {
            wm.get("dynamicStartFromCenter")
                .and_then(|v| v.as_bool())
                .unwrap_or(true)
        } else {
            true
        },
        time_ranges: wm
            .get("timeRanges")
            .filter(|_| allow_dynamic)
            .and_then(|v| serde_json::from_value(v.clone()).ok()),
        dynamic_bounds: wm
            .get("dynamicBounds")
            .filter(|_| allow_dynamic)
            .and_then(|v| serde_json::from_value(v.clone()).ok()),
    })
}

#[derive(Default)]
pub(crate) struct FileEdits {
    pub keep_metadata: bool,
    pub metadata: Option<MediaMetadataConfig>,
    pub thumbnail: Option<String>,
    pub subtitles: Option<SubtitlesConfig>,
    pub watermark: Option<VideoWatermarkConfig>,
}

pub(crate) fn file_edits(contract: &Value) -> FileEdits {
    let mut result = FileEdits::default();
    let settings = &contract["settings"];
    if settings["metadata"]["mode"].as_str() == Some("keep") {
        result.keep_metadata = true;
        if let Some(set) = settings["metadata"]["set"].as_object() {
            let mut edits = MediaMetadataConfig::default();
            for &key in super::spec::METADATA_TAG_KEYS {
                edits.set(
                    key,
                    set.get(key).and_then(|v| v.as_str()).map(str::to_owned),
                );
            }
            result.metadata = Some(edits);
        }
    }

    if contract["mediaType"].as_str() == Some("video") {
        if let Some(thumb) = settings["video"]["thumbnail"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            result.thumbnail = Some(thumb.to_string());
        }
        if let Some(wm) = settings["video"]["watermark"].as_object() {
            if let Some(parsed) = parse_contract_watermark(wm, true) {
                result.watermark = Some(parsed);
            }
        }
        if let Some(subs) = settings["subtitles"].as_object() {
            let preserve_existing = subs.get("preserveExisting").and_then(|v| v.as_bool());
            let tracks: Vec<SubtitleConfig> = subs
                .get("tracks")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|track| {
                            let path = track.get("path")?.as_str()?.to_string();
                            let file_name = Path::new(&path)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .map(str::to_string);
                            Some(SubtitleConfig {
                                subtitle_path: Some(path),
                                language: track
                                    .get("language")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("und")
                                    .to_string(),
                                title: track
                                    .get("title")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string),
                                file_name,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !tracks.is_empty() || preserve_existing == Some(true) {
                result.subtitles = Some(SubtitlesConfig {
                    should_enable_subtitles: Some(!tracks.is_empty()),
                    preserve_existing_subtitles: preserve_existing,
                    subtitles: tracks,
                });
            }
        }
    }

    if contract["mediaType"] == "image" {
        result.watermark = settings["image"]["watermark"]
            .as_object()
            .and_then(|wm| parse_contract_watermark(wm, false));
    }
    result
}
