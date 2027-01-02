//! Exercise production planning and the shared batch encoder with real, generated media.
//! No user files, desktop session, network or installed system FFmpeg are required.
use super::*;
use crate::app::video_ui_config::{ExternalSubtitleUi, VideoUiConfig, WatermarkUi};
use crate::core::{
    batch::compress_media_batch,
    domain::{MediaBatchCompressionResult, VideoCompressionResult},
    ffmpeg::{EncoderEvent, EncoderMode, ENCODER_EVENT},
    probe::{probe_details, ProbedMedia},
    tools::{tool_command, BundledTool},
};
use nanoid::nanoid;
use std::fs;
use std::process::Command;

// Settings, tool discovery and output fingerprints are process-wide. Give each
// scenario a clean profile without changing environment variables in the test runner.
fn isolated(run: impl std::future::Future<Output = ()>) {
    const CHILD: &str = "COMPRESSO_REGRESSION_CASE";
    let thread = std::thread::current();
    let name = thread.name().expect("named Rust test");
    if let Ok(expected) = std::env::var(CHILD) {
        assert_eq!(expected, name);
        crate::core::host::runtime().block_on(Box::pin(run));
        return;
    }
    // Avoid running several high-resolution encoders concurrently on CI.
    static SERIAL: Mutex<()> = Mutex::new(());
    let _lock = SERIAL.lock().unwrap_or_else(|err| err.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    for key in [
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "XDG_CACHE_HOME",
        "COMPRESSO_DATA_DIR",
    ] {
        cmd.env(key, dir.path());
    }
    let out = cmd
        .env(CHILD, name)
        .args(["--exact", name, "--nocapture"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{name}\n{stdout}\n{stderr}"
    );
    eprint!("{stderr}");
}

#[test]
fn stale_desktop_settings_cannot_restore_trash_or_overwrite_other_clients() {
    isolated(async {
        use crate::core::settings;
        use crate::ui::settings_dialog::SettingsState;

        let host = AppHandle::new();
        let mut desktop = SettingsState::default();
        let (initial, _) = settings::update_with(&host, |d| {
            d.set_replace_original_files(true);
            d.show_menu_bar_icon = false;
            d.watch_clipboard = false;
            Ok(())
        }).unwrap();
        desktop.apply_domain(initial);
        assert!(desktop.replace_original);

        // Simulate edits arriving before the desktop consumes the change events.
        settings::patch_from_json(&host, &serde_json::json!({
            "replaceOriginalFiles": false,
            "cpuThreadLimit": 1,
            "useHardwareAcceleration": true,
            "copyBatchOutputToClipboard": false,
            "outputFileNameTemplate": "custom-{name}",
            "enableVideoPreviews": true
        })).unwrap();
        let (mut expected, _) = settings::update_with(&host, |d| {
            d.auto_compress = false;
            d.watch_clipboard = true;
            Ok(())
        }).unwrap();
        assert!(!crate::sys::clipboard_watch::is_enabled());
        desktop.tinted_window = !desktop.tinted_window;
        desktop.persist_appearance();
        assert_eq!(settings::get(&host), expected);
        for enabled in [true, false, true] {
            desktop.update_domain(|d| d.copy_output_to_clipboard = enabled);
            expected.copy_output_to_clipboard = enabled;
            assert_eq!(settings::get(&host), expected);
            assert!(!desktop.replace_original && !desktop.copy_batch_to_clipboard);
            assert!(!desktop.drop_auto_compress && desktop.drop_watch_clipboard);
            assert!(desktop.hardware_acceleration);
            assert_eq!(desktop.cpu_thread_limit, 1.0);
            assert_eq!(desktop.output_file_name_template, "custom-{name}");
            assert_eq!(crate::core::cpu_limit::thread_limit(), Some(1));
            assert!(crate::core::hardware_encoder::is_enabled());
        }
    });
}

fn fixture(file: &str, args: &[&str]) -> ProbedMedia {
    let path = crate::core::paths::app_data_dir().unwrap().join(file);
    let output = tool_command(BundledTool::Ffmpeg)
        .unwrap()
        .args(["-nostdin", "-v", "error", "-n"])
        .args(args)
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "fixture {file}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    probe_details(path).unwrap()
}

fn video(size: &str, fps: u32, frames: u32) -> ProbedMedia {
    fixture(
        "test clip.mov",
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=size={size}:rate={fps}"),
            "-frames:v",
            &frames.to_string(),
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-threads",
            "2",
            "-crf",
            "12",
            "-metadata",
            "title=Source title",
        ],
    )
}

fn inspect(path: &str) -> Value {
    let out = tool_command(BundledTool::Ffprobe)
        .unwrap()
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
            path,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn settings(hardware: bool) -> DomainSettings {
    DomainSettings {
        use_hardware_acceleration: hardware,
        retry_target_size_on_cpu: true,
        cpu_thread_limit: Some(2),
        ..Default::default()
    }
}

async fn plan(media: &ProbedMedia, ui: &VideoUiConfig, hardware: bool) -> MediaItemConfig {
    plan_with_settings(media, ui, settings(hardware)).await
}

async fn plan_with_settings(
    media: &ProbedMedia,
    ui: &VideoUiConfig,
    settings: DomainSettings,
) -> MediaItemConfig {
    let mut cfg = ui.to_domain_config(media, &settings);
    ui.plan_target_size(&AppHandle::new(), media, &settings, &mut cfg)
        .await
        .unwrap();
    if ui.mode == "targetSize" {
        let target = cfg.target_size.as_ref().expect("Target Size was bypassed");
        assert_eq!(
            target.size_in_bytes,
            (ui.target_size_mb * 1_000_000.).round() as u64
        );
        assert!(
            cfg.preset_name.is_some(),
            "hidden Lossless flag took precedence"
        );
    } else {
        assert!(cfg.target_size.is_none());
    }
    MediaItemConfig {
        video_config: Some(cfg),
        image_config: None,
        document_config: None,
    }
}

async fn batch(items: Vec<MediaItemConfig>) -> (MediaBatchCompressionResult, Vec<EncoderEvent>) {
    let id = nanoid!();
    let app = AppHandle::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = app.listen_any(ENCODER_EVENT, move |p| {
        let _ = tx.send(serde_json::from_str::<EncoderEvent>(p.payload()).unwrap());
    });
    let _guard = EventListenerGuard::for_app(app.clone(), listener);
    let count = items.len();
    let result = compress_media_batch(
        app,
        id.clone(),
        items,
        Arc::new(AtomicBool::new(false)),
        false,
    )
    .await
    .unwrap();
    assert_eq!(result.results.len(), count);
    (result, rx.try_iter().filter(|e| e.batch_id == id).collect())
}

async fn encode(item: MediaItemConfig) -> (VideoCompressionResult, Vec<EncoderMode>) {
    let id = item.video_config.as_ref().unwrap().video_id.clone();
    let (mut result, events) = batch(vec![item]).await;
    let Some(MediaCompressionResult::Video(video)) = result.results.remove(&id) else {
        panic!("missing video {id}")
    };
    (video, events.into_iter().map(|e| e.mode).collect())
}

fn bytes(path: &str) -> u64 {
    let size = fs::metadata(path).unwrap().len();
    assert!(size > 0);
    size
}

fn dimensions(info: &Value) -> (u64, u64) {
    let v = &info["streams"][0];
    (v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap())
}

#[test]
fn lossless_to_target_size_and_back() {
    isolated(async {
        let media = video("1280x720", 30, 90);
        let mut ui = VideoUiConfig {
            lossless: true,
            ..Default::default()
        };
        let mut size = 0;
        for target in [None, Some(0.5), Some(0.2), None] {
            if let Some(mb) = target {
                ui.mode = "targetSize".into();
                ui.target_size_mb = mb;
            } else {
                ui.mode = "quality".into();
            }
            let item = plan(&media, &ui, false).await;
            assert_eq!(
                item.video_config.as_ref().unwrap().preset_name.is_none(),
                target.is_none()
            );
            let (result, modes) = encode(item).await;
            let actual = bytes(&result.file_path);
            assert!(!modes.is_empty() && modes.iter().all(|m| *m == EncoderMode::Cpu));
            eprintln!("target {target:?} MB: {actual} bytes, {modes:?}");
            if let Some(mb) = target {
                assert!(actual <= (mb * 1_000_000.) as u64 && actual < size);
            } else {
                assert!(
                    actual > size,
                    "switching back to Lossless still produced a targeted file"
                );
            }
            size = actual;
        }
        assert_eq!(bytes(media.path.to_str().unwrap()), media.size_bytes);
    });
}

#[test]
fn target_size_ignores_manual_settings_and_restores_them_in_quality() {
    isolated(async {
        let media = video("640x360", 30, 60);
        let mut ui = VideoUiConfig {
            mode: "targetSize".into(),
            target_size_mb: 0.2,
            enable_codec: true,
            codec: "h265".into(),
            enable_transform: true,
            rotate_deg: 90,
            enable_speed: true,
            speed: 2.,
            enable_trim: true,
            trim_start_secs: 0.25,
            trim_end_secs: 1.75,
            ..Default::default()
        };
        let baseline = plan(&media, &ui, false).await.video_config.unwrap();
        assert_eq!(baseline.dimensions, None);
        assert_eq!(baseline.fps, None);
        let mut items = Vec::new();
        for (q, lossless) in [(9, false), (50, false), (100, false), (100, true)] {
            ui.quality = q;
            ui.lossless = lossless;
            ui.enable_dimensions = true;
            ui.dimensions = Some((180, 320));
            ui.enable_fps = true;
            ui.fps = 12;
            ui.mode = "targetSize".into();
            assert_eq!(ui.displayed_dimensions(Some((640, 360))), Some((360, 640)));
            let mut item = plan(&media, &ui, false).await;
            let cfg = item.video_config.as_mut().unwrap();
            assert_eq!(
                serde_json::to_value(&*cfg).unwrap(),
                serde_json::to_value(&baseline).unwrap()
            );
            cfg.video_id = format!("q{q}-{lossless}");
            items.push(item);
            ui.mode = "quality".into();
            let restored = ui.to_domain_config(&media, &settings(false));
            assert_eq!(restored.dimensions, Some((180., 320.)));
            assert_eq!(restored.fps.as_deref(), Some("12"));
            assert_eq!(restored.preset_name.is_none(), lossless);
            assert_eq!(restored.quality, if lossless { 101 } else { q });
        }
        let (results, _) = batch(items).await;
        for (id, result) in results.results {
            let MediaCompressionResult::Video(video) = result else {
                panic!("missing {id}")
            };
            let info = inspect(&video.file_path);
            let size = bytes(&video.file_path);
            eprintln!("{id} target 0.2 MB: {size} bytes");
            assert!(size <= 200_000);
            assert_eq!(dimensions(&info), (360, 640));
            assert_eq!(info["streams"][0]["codec_name"], "hevc");
            assert_eq!(info["streams"][0]["r_frame_rate"], "30/1");
            let duration: f64 = info["format"]["duration"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap();
            assert!((duration - 0.75).abs() < 0.1);
        }
    });
}

#[test]
fn hardware_size_retries_follow_the_cpu_preference() {
    isolated(async {
        let media = video("1280x720", 30, 90);
        let ui = VideoUiConfig {
            mode: "targetSize".into(),
            target_size_mb: 0.25,
            ..Default::default()
        };
        for retry in [false, true] {
            let mut item = plan_with_settings(
                &media,
                &ui,
                DomainSettings {
                    retry_target_size_on_cpu: retry,
                    ..settings(true)
                },
            )
            .await;
            let target = item
                .video_config
                .as_mut()
                .unwrap()
                .target_size
                .as_mut()
                .unwrap();
            assert_eq!(target.retry_on_cpu, retry);
            // Deliberately overshoot to exercise the real retry loop.
            target.video_bitrate *= 3;
            let (result, modes) = encode(item).await;
            let size = bytes(&result.file_path);
            eprintln!("retry on CPU={retry}: {modes:?}, {size} bytes");
            assert!(modes.len() > 1 && result.other_outputs.iter().any(|o| o.size > 250_000));
            if modes[0] == EncoderMode::Hardware && modes[1] != EncoderMode::CpuFallback {
                assert_eq!(
                    modes[1],
                    if retry {
                        EncoderMode::Cpu
                    } else {
                        EncoderMode::Hardware
                    }
                );
            } else {
                assert!(modes.contains(&EncoderMode::CpuFallback));
            }
            if retry {
                assert!(size <= 250_000);
            }
        }
    });
}

#[test]
fn quality_resolution_and_hardware_selection() {
    isolated(async {
        let media = video("3840x2160", 24, 24);
        for hw in [false, true] {
            for codec in ["h264", "h265"] {
                let mut sizes = vec![];
                for (width, q) in [(1920, 9), (1280, 9), (1280, 90)] {
                    let height = width * 9 / 16;
                    let ui = VideoUiConfig {
                        enable_dimensions: true,
                        dimensions: Some((width, height)),
                        quality: q,
                        enable_codec: true,
                        codec: codec.into(),
                        ..Default::default()
                    };
                    let (result, modes) = encode(plan(&media, &ui, hw).await).await;
                    let out = inspect(&result.file_path);
                    assert_eq!(dimensions(&out), (width.into(), height.into()));
                    assert_eq!(
                        out["streams"][0]["codec_name"],
                        if codec == "h265" { "hevc" } else { "h264" }
                    );
                    assert_eq!(out["streams"][0]["nb_frames"], "24");
                    assert!(!modes.is_empty());
                    if !hw {
                        assert_eq!(modes, [EncoderMode::Cpu]);
                    } else {
                        assert!(matches!(
                            modes.last(),
                            Some(EncoderMode::Hardware | EncoderMode::CpuFallback)
                        ));
                    }
                    sizes.push(bytes(&result.file_path));
                    eprintln!(
                        "{codec} {width} q={q} hw={hw} {modes:?}: {} bytes",
                        sizes.last().unwrap()
                    );
                }
                // Allow encoder variation, but reject near-identical files caused by a bitrate floor.
                assert!(
                    sizes[1] * 100 < sizes[0].min(sizes[2]) * 95,
                    "{codec} hw={hw} {sizes:?}"
                );
            }
        }
    });
}

#[test]
fn large_recording_with_two_mb_budget_and_retries() {
    isolated(async {
        // Beyond the H.264 VideoToolbox width limit of some Macs. The
        // planner may lower dimensions or FPS, or use software encoding.
        let media = video("4412x2622", 60, 214);
        let ui = VideoUiConfig {
            lossless: true,
            mode: "targetSize".into(),
            target_size_mb: 2.,
            ..Default::default()
        };
        let item = plan(&media, &ui, true).await;
        let cfg = item.video_config.as_ref().unwrap();
        let dims = cfg.dimensions.unwrap_or((4412., 2622.));
        let fps = cfg.fps.as_deref().unwrap_or("60").parse::<f64>().unwrap();
        let (result, modes) = encode(item).await;
        let info = inspect(&result.file_path);
        let size = bytes(&result.file_path);
        eprintln!("2 MB target: {size} bytes at {dims:?} {modes:?}");
        assert!(size <= 2_000_000);
        assert_eq!(dimensions(&info), (dims.0 as u64, dims.1 as u64));
        assert_eq!(info["streams"][0]["codec_name"], "h264");
        let rate = info["streams"][0]["avg_frame_rate"].as_str().unwrap();
        let (num, den) = rate.split_once('/').unwrap();
        let actual_fps = num.parse::<f64>().unwrap() / den.parse::<f64>().unwrap();
        assert!(
            (fps - actual_fps).abs() < 0.1,
            "expected {fps} fps, got {rate}"
        );
        let duration: f64 = info["format"]["duration"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!((duration - media.duration_secs.unwrap()).abs() < 0.15);
    });
}

#[test]
fn target_retry_after_an_underestimate_keeps_a_fitting_output() {
    isolated(async {
        let media = video("640x360", 30, 90);
        let ui = VideoUiConfig {
            mode: "targetSize".into(),
            target_size_mb: 0.1,
            quality: 100,
            ..Default::default()
        };
        let mut item = plan(&media, &ui, false).await;
        // Force only the initial estimate to be optimistic. The encoder must
        // measure the actual file and recover with a bitrate pass.
        let cfg = item.video_config.as_mut().unwrap();
        cfg.dimensions = None;
        cfg.fps = None;
        cfg.target_size.as_mut().unwrap().video_bitrate *= 3;
        let (result, modes) = encode(item).await;
        assert!(modes.len() > 1, "expected a retry, got {modes:?}");
        assert!(result.other_outputs.iter().any(|x| x.size > 100_000));
        assert!(bytes(&result.file_path) <= 100_000);
        assert_eq!(
            inspect(&result.file_path)["streams"][0]["codec_name"],
            "h264"
        );
    });
}

#[test]
fn codec_overrides_in_one_batch() {
    isolated(async {
        let media = video("320x180", 24, 12);
        let mut items = vec![];
        let defaults = VideoUiConfig {
            extension: "mp4".into(),
            ..Default::default()
        };
        let cases = [("h264", "mp4"), ("vp9", "webm"), ("av1", "mkv")];
        for (codec, ext) in cases {
            let mut source = media.clone();
            source.id = codec.into();
            let mut ui = defaults.clone();
            if codec != "h264" {
                ui.enable_codec = true;
                ui.codec = codec.into();
                ui.extension = ext.into();
            }
            items.push(plan(&source, &ui, codec == "vp9").await);
        }
        let (results, events) = batch(items).await;
        // No VP9 hardware encoder is registered. Requesting acceleration must
        // fall back to software without silently changing the selected codec.
        assert!(events
            .iter()
            .any(|e| e.video_id == "vp9" && e.mode == EncoderMode::CpuFallback));
        for (codec, ext) in cases {
            let MediaCompressionResult::Video(result) = &results.results[codec] else {
                panic!("missing {codec}")
            };
            assert!(result.file_path.ends_with(&format!(".{ext}")));
            let out = inspect(&result.file_path);
            assert_eq!(out["streams"][0]["codec_name"], codec);
            assert_eq!(dimensions(&out), (320, 180));
        }
    });
}

fn assert_tone_start(path: &str, track: usize, expected_secs: f64) {
    let audio = tool_command(BundledTool::Ffmpeg)
        .unwrap()
        .args([
            "-v",
            "error",
            "-i",
            path,
            "-map",
            &format!("0:a:{track}"),
            "-ac",
            "1",
            "-ar",
            "8000",
            "-f",
            "s16le",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        audio.status.success(),
        "{}",
        String::from_utf8_lossy(&audio.stderr)
    );
    let first = audio
        .stdout
        .chunks_exact(2)
        .position(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() > 800)
        .expect("silent audio track");
    let secs = first as f64 / 8000.;
    assert!(
        (secs - expected_secs).abs() < 0.06,
        "track {track} began at {secs}s, expected {expected_secs}s"
    );
}

#[test]
fn video_edits_audio_tracks_and_subtitles() {
    isolated(async {
        let media = fixture(
            "two tracks.mp4",
            &[
                "-f",
                "lavfi",
                "-i",
                "color=black:size=640x360:duration=4:rate=24",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=4:sample_rate=48000",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=880:duration=4:sample_rate=48000,afade=t=in:st=2:d=0.01",
                "-map",
                "0:V:0",
                "-map",
                "1:a",
                "-map",
                "2:a",
                "-c:v",
                "libx264",
                "-threads",
                "2",
                "-c:a",
                "aac",
            ],
        );
        let mark = media.path.with_file_name("white square.png");
        image::RgbImage::from_pixel(64, 64, image::Rgb([255, 255, 255]))
            .save(&mark)
            .unwrap();
        let mut ui = VideoUiConfig {
            enable_trim: true,
            trim_start_secs: 1.,
            trim_end_secs: 3.,
            enable_speed: true,
            speed: 2.,
            enable_transform: true,
            rotate_deg: 90,
            enable_watermark: true,
            watermark: Some(WatermarkUi {
                image_path: Some(mark.to_string_lossy().into_owned()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (result, _) = encode(plan(&media, &ui, false).await).await;
        let info = inspect(&result.file_path);
        assert_eq!(dimensions(&info), (360, 640));
        let streams = info["streams"].as_array().unwrap();
        assert_eq!(
            streams
                .iter()
                .filter(|s| s["codec_type"] == "audio")
                .count(),
            2
        );
        for stream in streams {
            let duration: f64 = stream["duration"].as_str().unwrap().parse().unwrap();
            assert!((duration - 1.).abs() < 0.1, "stream duration {duration}");
        }
        // A tone starting at 2s must now begin at (2 - 1) / 2 seconds.
        assert_tone_start(&result.file_path, 0, 0.);
        assert_tone_start(&result.file_path, 1, 0.5);
        // A white mark must actually be visible on the otherwise black frame.
        let frame = tool_command(BundledTool::Ffmpeg)
            .unwrap()
            .args([
                "-v",
                "error",
                "-i",
                &result.file_path,
                "-map",
                "0:V:0",
                "-frames:v",
                "1",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
                "-",
            ])
            .output()
            .unwrap();
        assert!(frame.status.success());
        assert!(frame.stdout.iter().filter(|&&p| p > 200).count() > 500);
        let subs = media.path.with_file_name("sample.srt");
        fs::write(&subs, "1\n00:00:00,000 --> 00:00:00,800\nHello\n").unwrap();
        ui = VideoUiConfig {
            enable_audio_tracks: true,
            selected_audio_tracks: vec![1],
            enable_dimensions: true,
            dimensions: Some((544, 306)),
            enable_subtitles: true,
            external_subtitles: vec![ExternalSubtitleUi {
                path: subs.to_string_lossy().into_owned(),
                language: "eng".into(),
                title: None,
                file_name: None,
            }],
            ..Default::default()
        };
        let (out, _) = encode(plan(&media, &ui, false).await).await;
        let info = inspect(&out.file_path);
        assert_eq!(dimensions(&info), (544, 306));
        assert_tone_start(&out.file_path, 0, 2.);
        let streams = info["streams"].as_array().unwrap();
        assert_eq!(
            streams
                .iter()
                .filter(|s| s["codec_type"] == "audio")
                .count(),
            1
        );
        assert!(streams.iter().any(|s| s["codec_type"] == "subtitle"));
    });
}

#[test]
fn metadata_default_keep_override_and_remove() {
    isolated(async {
        let media = video("320x180", 24, 12);
        for (keep, edit, expected) in [
            (false, None, None),
            (true, None, Some("Source title")),
            (true, Some("Updated"), Some("Updated")),
            (true, Some(""), None),
        ] {
            let mut ui = VideoUiConfig {
                keep_metadata: keep,
                ..Default::default()
            };
            ui.custom_metadata.title = edit.map(String::from);
            let (result, _) = encode(plan(&media, &ui, false).await).await;
            assert_eq!(
                inspect(&result.file_path)["format"]["tags"]["title"].as_str(),
                expected
            );
        }
    });
}

#[test]
fn mixed_batch_audio_image_and_document() {
    isolated(async {
        use crate::app::{document_ui_config::DocumentUiConfig, image_ui_config::ImageUiConfig};
        let audio = fixture(
            "audio.wav",
            &[
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2:sample_rate=48000",
            ],
        );
        let audio_ui = VideoUiConfig {
            extension: "mp3".into(),
            denoise_voice: true,
            ..Default::default()
        };
        let audio_item = plan(&audio, &audio_ui, false).await;
        assert_eq!(
            audio_item
                .video_config
                .as_ref()
                .unwrap()
                .audio_config
                .denoise_voice,
            Some(true)
        );

        let image = fixture(
            "image.png",
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360",
                "-frames:v",
                "1",
                "-threads",
                "1",
            ],
        );
        let image_ui = ImageUiConfig {
            extension: "jpg".into(),
            enable_dimensions: true,
            dimensions: Some((320, 180)),
            ..Default::default()
        };
        let image_item = MediaItemConfig {
            image_config: Some(image_ui.to_domain_config(&image, None)),
            video_config: None,
            document_config: None,
        };

        let pdf = audio.path.with_file_name("document.pdf");
        crate::core::document::tests::build_synthetic_pdf(&pdf, 3, 100, 100, true, false);
        let doc = probe_details(pdf).unwrap();
        let doc_ui = DocumentUiConfig {
            should_select_pages: true,
            selected_pages: Some(vec![1, 3]),
            ..Default::default()
        };
        let doc_item = MediaItemConfig {
            document_config: Some(doc_ui.to_domain_config(&doc, false)),
            image_config: None,
            video_config: None,
        };

        let (results, _) = batch(vec![audio_item, image_item, doc_item]).await;
        let MediaCompressionResult::Video(a) = &results.results[&audio.id] else {
            panic!("missing audio")
        };
        let sound = inspect(&a.file_path);
        assert_eq!(sound["streams"][0]["codec_name"], "mp3");
        let duration: f64 = sound["format"]["duration"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!((duration - 2.).abs() < 0.1);
        let MediaCompressionResult::Image(i) = &results.results[&image.id] else {
            panic!("missing image")
        };
        assert_eq!(image::image_dimensions(&i.file_path).unwrap(), (320, 180));
        assert_eq!(
            image::guess_format(&fs::read(&i.file_path).unwrap()).unwrap(),
            image::ImageFormat::Jpeg
        );
        let MediaCompressionResult::Document(d) = &results.results[&doc.id] else {
            panic!("missing document")
        };
        assert_eq!(
            crate::core::document::inspect_pdf(Path::new(&d.file_path))
                .unwrap()
                .page_count,
            2
        );
    });
}

#[test]
fn drop_watch_and_command_jobs_respect_the_same_video_target() {
    isolated(async {
        use crate::core::drop_queue::{CliContracts, CliJob, CliPresetIds};
        use crate::core::settings::{StoredWatchedFolder, WatchedFolderPresetIds};
        let media = video("640x360", 24, 48);
        let app = AppHandle::new();
        let ui = VideoUiConfig {
            mode: "targetSize".into(),
            lossless: true,
            target_size_mb: 0.2,
            quality: 9,
            enable_dimensions: true,
            dimensions: Some((320, 180)),
            enable_fps: true,
            fps: 12,
            extension: "mp4".into(),
            ..Default::default()
        };
        let mut preset = translate::standard_preset("video");
        preset.id = "small".into();
        preset.settings = ui.to_preset_settings();
        // Old saved presets can have conflicting controls even when hidden.
        preset.settings["shouldDisableCompression"] = true.into();
        let value = translate::preset_to_contract(&preset);
        assert!(value["settings"]["video"]["resolution"].is_null());
        assert!(value["settings"]["video"]["fps"].is_null());
        let checked = crate::core::contract::validate_contract_value(&value, None, None);
        assert_eq!(checked["ok"], true, "{checked}");
        let contract = checked["contract"].clone();
        assert_eq!(contract["settings"]["compression"]["targetSizeMB"], 0.2);
        let presets = PresetsStoreData {
            presets: vec![preset],
            ..Default::default()
        };
        let domain = DomainSettings {
            drop_zone_video_preset_id: "small".into(),
            watched_folders: vec![StoredWatchedFolder {
                id: "inbox".into(),
                path: media.path.parent().unwrap().to_string_lossy().into_owned(),
                is_enabled: true,
                preset_ids: Some(WatchedFolderPresetIds {
                    video: Some("small".into()),
                    ..Default::default()
                }),
            }],
            ..settings(false)
        };
        for source in ["drop", "watch", "cli-preset", "one-shot"] {
            let mut item = super::tests::sample_queue_item();
            item.id = source.into();
            item.path = media.path.to_string_lossy().into_owned();
            match source {
                "watch" => item.watch_folder_id = Some("inbox".into()),
                "cli-preset" => {
                    item.cli_job = Some(CliJob {
                        preset_ids: CliPresetIds {
                            video: Some("small".into()),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                }
                "one-shot" => {
                    item.cli_job = Some(CliJob {
                        contracts: CliContracts {
                            video: Some(contract.clone()),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                }
                _ => {}
            }
            let job = prepare_queue_item(&app, &item, &domain, &presets)
                .await
                .unwrap();
            let cfg = job.media_config.video_config.as_ref().unwrap();
            assert_eq!(
                cfg.target_size.as_ref().expect(source).size_in_bytes,
                200_000
            );
            assert_eq!(cfg.convert_to_extension, "mp4");
            assert_eq!(cfg.quality, planning::DEFAULT_VIDEO_QUALITY);
            assert_eq!(cfg.dimensions, None);
            assert_eq!(cfg.fps, None);
            assert!(cfg.preset_name.is_some());
            if item.cli_job.is_some() {
                for retry in [false, true] {
                    let job = item.cli_job.as_mut().unwrap();
                    job.use_hardware_acceleration = Some(true);
                    job.reach_target_sizes_without_acceleration = Some(retry);
                    let queued = prepare_queue_item(&app, &item, &domain, &presets)
                        .await
                        .unwrap();
                    assert_eq!(
                        queued
                            .media_config
                            .video_config
                            .unwrap()
                            .target_size
                            .unwrap()
                            .retry_on_cpu,
                        retry
                    );
                }
            }
            let batch = compress_media_batch_headless(
                &app,
                nanoid!(),
                vec![job.media_config],
                Arc::new(AtomicBool::new(false)),
                false,
            )
            .await
            .unwrap();
            let MediaCompressionResult::Video(v) = &batch.results[source] else {
                panic!("missing {source}")
            };
            let size = bytes(&v.file_path);
            assert!(size <= 200_000, "{source}: {size}");
            assert!(v.file_path.ends_with(".mp4"));
            assert!(crate::sys::output_registry::is_output(
                &app,
                Path::new(&v.file_path)
            ));
        }
    });
}
