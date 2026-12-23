//! A missing edit preserves the tag. An explicit empty string deletes it.
use super::domain::MediaMetadataConfig;
use serde_json::Value;

pub fn supported(ext: &str, key: &str) -> bool {
    match ext {
        "gif" => false,
        "ts" => key == "title",
        "wav" | "avi" => !matches!(key, "description" | "synopsis" | "creationTime"),
        "mov" => !matches!(key, "description" | "synopsis"),
        // Vorbis comments expose DESCRIPTION as COMMENT.
        "ogg" | "opus" | "flac" => key != "description",
        _ => true,
    }
}

pub fn utc(value: &str) -> Option<jiff::civil::DateTime> {
    Some(
        value
            .parse::<jiff::Timestamp>()
            .ok()?
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .datetime(),
    )
}

/// The bundled MOV muxer treats the Unix epoch as absent and wraps earlier dates.
pub fn creation_time(value: &str, ext: &str) -> Result<String, &'static str> {
    let date = utc(value).ok_or("Use an RFC 3339 date and time with a time zone.")?;
    if matches!(ext, "mov" | "mp4" | "m4a") && date <= jiff::civil::date(1970, 1, 1).at(0, 0, 0, 0)
    {
        return Err("MP4, MOV and M4A require a creation time after 1970-01-01 00:00:00 UTC.");
    }
    Ok(format!("{date}Z"))
}

fn tag_name(key: &str) -> &str {
    match key {
        "year" => "date",
        "creationTime" => "creation_time",
        _ => key,
    }
}

impl MediaMetadataConfig {
    pub fn fields(&self) -> [(&'static str, Option<&str>); 10] {
        [
            ("title", self.title.as_deref()),
            ("artist", self.artist.as_deref()),
            ("album", self.album.as_deref()),
            ("genre", self.genre.as_deref()),
            ("year", self.year.as_deref()),
            ("description", self.description.as_deref()),
            ("synopsis", self.synopsis.as_deref()),
            ("comment", self.comment.as_deref()),
            ("copyright", self.copyright.as_deref()),
            ("creationTime", self.creation_time.as_deref()),
        ]
    }

    pub fn set(&mut self, key: &str, value: Option<String>) {
        *match key {
            "title" => &mut self.title,
            "artist" => &mut self.artist,
            "album" => &mut self.album,
            "genre" => &mut self.genre,
            "year" => &mut self.year,
            "description" => &mut self.description,
            "synopsis" => &mut self.synopsis,
            "comment" => &mut self.comment,
            "copyright" => &mut self.copyright,
            "creationTime" => &mut self.creation_time,
            _ => unreachable!("unknown metadata field"),
        } = value;
    }

    pub fn for_output(&self, ext: &str) -> Self {
        let mut filtered = self.clone();
        for (key, _) in self.fields() {
            if !supported(ext, key) {
                filtered.set(key, None);
            }
        }
        filtered
    }

    pub fn read_probe(&mut self, probe: &Value, ext: &str) {
        let tags = &probe["format"]["tags"];
        let stream = &probe["streams"][0]["tags"];
        let lookup = |tags: &Value, key: &str| {
            tags.as_object()?
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))?
                .1
                .as_str()
                .map(str::to_owned)
        };
        for &key in super::contract::spec::METADATA_TAG_KEYS {
            let name = tag_name(key);
            let value = lookup(tags, name).or_else(|| match (ext, key) {
                ("avi", "album") => lookup(tags, "product"),
                ("ts" | "mts" | "m2ts", "title") => {
                    lookup(&probe["programs"][0]["tags"], "service_name")
                }
                ("ogg" | "opus", _) | (_, "creationTime") => lookup(stream, name),
                _ => None,
            });
            if value.is_some() {
                self.set(key, value);
            }
        }
    }
}

pub fn ffmpeg_args(
    source: &str,
    target: &str,
    strip: bool,
    edits: Option<&MediaMetadataConfig>,
) -> Result<Vec<String>, String> {
    if strip {
        return Ok([
            "-map_metadata",
            "-1",
            "-map_metadata:s",
            "-1",
            "-map_metadata:c",
            "-1",
        ]
        .map(String::from)
        .to_vec());
    }
    let from = match source {
        "ogg" | "opus" => "0:s:a:0",
        _ => "0",
    };
    let mut args = vec!["-map_metadata".to_string(), from.to_string()];
    if let Some(edits) = edits {
        for (key, value) in edits.fields() {
            let Some(value) = value else { continue };
            if !supported(target, key) {
                return Err(format!("{target} does not support {key}"));
            }
            let value = value.trim();
            let tag = tag_name(key);
            let normalized;
            let value = if key == "creationTime" && !value.is_empty() {
                normalized = creation_time(value, target)?;
                normalized.as_str()
            } else {
                value
            };
            if key == "creationTime" {
                // Do not let a copied track timestamp survive a global edit.
                args.extend(["-metadata:s".into(), "creation_time=".into()]);
            }
            if source == "avi" && key == "album" {
                args.extend(["-metadata".into(), "product=".into()]);
            }
            if target == "ts" {
                args.extend(["-metadata".into(), format!("service_name={value}")]);
            }
            args.extend(["-metadata".into(), format!("{tag}={value}")]);
            if key == "comment" && matches!(target, "ogg" | "opus" | "flac") {
                // A copied DESCRIPTION would otherwise reappear in the edited COMMENT.
                args.extend(["-metadata".into(), "description=".into()]);
            }
            if matches!(target, "ogg" | "opus") {
                args.extend(["-metadata:s:a".into(), format!("{tag}={value}")]);
            }
        }
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        domain::AudioConfig,
        ffmpeg::FFMPEG,
        tools::{tool_command, BundledTool},
    };

    #[test]
    fn metadata_creation_time_guard() {
        for ext in ["mov", "mp4", "m4a"] {
            assert!(creation_time("1960-01-01T00:00:00Z", ext).is_err());
            assert!(creation_time("1970-01-01T00:00:00Z", ext).is_err());
        }
        assert_eq!(
            creation_time("1960-01-02T01:00:00+01:00", "mkv").unwrap(),
            "1960-01-02T00:00:00Z"
        );
    }

    #[tokio::test]
    async fn metadata_bundled_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let audio = AudioConfig {
            denoise_voice: None,
            volume: 100,
            audio_channel_config: None,
            bitrate: None,
            audio_codec: None,
            selected_audio_tracks: None,
            external_audio_paths: None,
        };
        for ext in [
            "mp4", "m4a", "ogg", "opus", "mov", "mkv", "webm", "mp3", "flac", "wav", "avi", "ts",
        ] {
            let source = temp.path().join(format!("source.{ext}"));
            let video = matches!(ext, "mp4" | "mov" | "mkv" | "webm" | "avi" | "ts");
            let mut cmd = tool_command(BundledTool::Ffmpeg).unwrap();
            cmd.args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=440"]);
            if video {
                cmd.args(["-f", "lavfi", "-i", "testsrc2=s=160x120"]);
            }
            assert!(cmd
                .args([
                    "-t",
                    "0.6",
                    "-metadata",
                    "title=Source",
                    "-metadata",
                    "artist=Author",
                    "-metadata",
                    "album=Before",
                    "-metadata",
                    "comment=Before",
                    "-metadata",
                    "genre=Before",
                    "-metadata",
                    "copyright=Before",
                    "-metadata",
                    "date=2019",
                    "-metadata",
                    "creation_time=2021-04-03T12:34:56Z"
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success());
            let original = crate::core::probe::probe_details(source.clone())
                .unwrap()
                .metadata;
            assert_eq!(original.title.as_deref(), Some("Source"), "{ext}");
            for (strip, title, creation) in [
                (false, None, None),
                (false, None, Some("")),
                (false, Some("New"), Some("2024-01-02T03:04:05Z")),
                (false, Some(""), Some("")),
                (true, None, None),
            ] {
                let edits = MediaMetadataConfig {
                    title: title.map(String::from),
                    album: title.map(String::from),
                    genre: title.map(String::from),
                    copyright: title.map(String::from),
                    comment: title.map(String::from),
                    synopsis: title.map(String::from),
                    description: title.map(String::from),
                    year: title.map(|s| {
                        if s.is_empty() {
                            String::new()
                        } else {
                            "2023".into()
                        }
                    }),
                    creation_time: creation.map(String::from),
                    ..Default::default()
                }
                .for_output(ext);
                let out = FFMPEG::new_plain()
                    .unwrap()
                    .compress_video(
                        source.to_str().unwrap(),
                        ext,
                        None,
                        &nanoid::nanoid!(),
                        None,
                        &audio,
                        50,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(strip),
                        Some(&edits),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                    .unwrap_or_else(|err| panic!("{ext}: {err}"));
                let result = tool_command(BundledTool::Ffprobe)
                    .unwrap()
                    .args([
                        "-v",
                        "error",
                        "-of",
                        "json",
                        "-show_entries",
                        "format_tags:stream_tags:program_tags",
                    ])
                    .arg(&out.file_path)
                    .output()
                    .unwrap();
                std::fs::remove_file(&out.file_path).unwrap();
                assert!(result.status.success());
                let probe: Value = serde_json::from_slice(&result.stdout).unwrap();
                let mut tags = MediaMetadataConfig::default();
                tags.read_probe(&probe, ext);
                if ext == "ts" && (strip || title == Some("")) {
                    // MPEG-TS supplies a generated service name if the original is omitted.
                    assert_ne!(tags.title.as_deref(), Some("Source"));
                    continue;
                }
                assert_eq!(
                    tags.title.as_deref(),
                    if strip {
                        None
                    } else {
                        title.or(Some("Source")).filter(|s| !s.is_empty())
                    },
                    "{ext} {probe}"
                );
                assert_eq!(
                    tags.artist.as_deref(),
                    (!strip && ext != "ts").then_some("Author"),
                    "{ext} {probe}"
                );
                for ((key, input), (_, actual)) in original.fields().into_iter().zip(tags.fields())
                {
                    if matches!(key, "title" | "artist" | "creationTime") || !supported(ext, key) {
                        continue;
                    }
                    let expected = if strip {
                        None
                    } else {
                        match title {
                            None => input,
                            Some("") => None,
                            Some(_) if key == "year" => Some("2023"),
                            value => value,
                        }
                    };
                    assert_eq!(actual, expected, "{ext} {key} {probe}");
                }
                if supported(ext, "creationTime") {
                    let expected = if strip {
                        None
                    } else {
                        creation.or(Some("2021-04-03T12:34:56Z")).and_then(utc)
                    };
                    assert_eq!(
                        tags.creation_time.as_deref().and_then(utc),
                        expected,
                        "{ext} {probe}"
                    );
                    for stream in probe["streams"].as_array().unwrap() {
                        if let Some(value) = stream["tags"]["creation_time"].as_str() {
                            assert_eq!(utc(value), expected, "{ext} {probe}");
                        }
                    }
                }
            }
        }
    }
}
