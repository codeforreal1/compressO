//! Image-sequence detection from frame naming patterns and FFmpeg input arguments.
//!
//! Pure logic lives here so it can be unit tested without a Tauri `AppHandle` or the bundled
//! tools. A sequence is compressed as a video by `FFMPEG::compress_video` (see `ffmpeg.rs`),
//! which builds its input arguments here instead of reading a single video file.

use crate::core::domain::VideoSequenceConfig;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One frame of a detected sequence, sorted by its numeric frame number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceFrame {
    pub path: PathBuf,
    pub file_name: String,
    pub frame_number: u64,
    pub digit_width: usize,
}

/// A group of files that share the same naming pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SequenceGroup {
    /// Pattern with `#` for the varying digit run, e.g. `frame_#.png`.
    pub signature: String,
    /// Literal part before the frame placeholder, e.g. `frame_`.
    pub prefix: String,
    /// Extension including the dot, e.g. `.png`.
    pub suffix: String,
    pub frames: Vec<SequenceFrame>,
    pub start_frame: u64,
    pub end_frame: u64,
    pub has_gap: bool,
    pub uniform_width: bool,
}

/// How ffmpeg should read the frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SequenceInputPlan {
    /// Contiguous, uniform width, single digit run: `-framerate n -start_number s -i prefix%0Wdsuffix`
    Sequence {
        pattern: String,
        start_number: u64,
    },
    /// Gaps / uneven widths / multiple digit runs: an explicit concat list.
    Concat { files: Vec<String> },
}

struct DigitBlock {
    value: u64,
    width: usize,
}

struct ParsedName {
    stem: String,
    extension: String,
    signature: String,
    stem_with_marks: String,
    blocks: Vec<DigitBlock>,
}

fn split_extension(file_name: &str) -> (&str, &str) {
    match file_name.rfind('.') {
        Some(index) if index > 0 && index < file_name.len() - 1 => {
            (&file_name[..index], &file_name[index + 1..])
        }
        _ => (file_name, ""),
    }
}

/// Replaces every run of ASCII digits with `#`, remembering value and width.
fn parse_name(file_name: &str) -> ParsedName {
    let (stem, extension) = split_extension(file_name);
    let mut blocks = Vec::new();
    let mut signature = String::with_capacity(stem.len());
    let mut marked = String::with_capacity(stem.len());
    let bytes = stem.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index].is_ascii_digit() {
            let start = index;
            while index < bytes.len() && bytes[index].is_ascii_digit() {
                index += 1;
            }
            let digits = &stem[start..index];
            blocks.push(DigitBlock {
                value: digits.parse().unwrap_or(0),
                width: digits.len(),
            });
            signature.push('#');
            marked.push('\u{0}');
        } else {
            let ch = stem[index..].chars().next().unwrap();
            signature.push(ch);
            marked.push(ch);
            index += ch.len_utf8();
        }
    }
    ParsedName {
        stem: stem.to_string(),
        extension: extension.to_string(),
        signature,
        stem_with_marks: marked,
        blocks,
    }
}

/// Builds a signature where only `frame_index` stays `#` and every other digit run is written
/// back as its literal value. Files differing in a non-frame digit run land in different groups
/// (take2 vs take3), while a constant run folds into the name.
fn refine_signature(parsed: &ParsedName, frame_index: usize) -> String {
    let mut result = String::with_capacity(parsed.stem_with_marks.len());
    let mut block_index = 0;
    for ch in parsed.stem_with_marks.chars() {
        if ch == '\u{0}' {
            if block_index == frame_index {
                result.push('#');
            } else {
                result.push_str(&parsed.blocks[block_index].value.to_string());
            }
            block_index += 1;
        } else {
            result.push(ch);
        }
    }
    result
}

/// Detects all image sequences in a list of file names/paths.
///
/// Files without digits or without an extension are ignored. A digit run identical across a
/// whole bucket is treated as a literal part of the name; the rightmost varying run is the frame
/// number. Frames are sorted numerically (never lexicographically).
pub fn detect_sequences<I, P>(paths: I) -> Vec<SequenceGroup>
where
    I: IntoIterator<Item = P>,
    P: AsRef<Path>,
{
    let mut coarse: HashMap<String, Vec<(PathBuf, ParsedName)>> = HashMap::new();
    for path in paths {
        let path = path.as_ref().to_path_buf();
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let parsed = parse_name(file_name);
        if parsed.blocks.is_empty() || parsed.extension.is_empty() {
            continue;
        }
        let key = format!("{}.{}", parsed.signature, parsed.extension.to_lowercase());
        coarse.entry(key).or_default().push((path, parsed));
    }

    let mut groups = Vec::new();
    for (_, bucket) in coarse {
        // Rightmost digit run that actually varies is the frame number.
        let block_count = bucket[0].1.blocks.len();
        let varying: Vec<usize> = (0..block_count)
            .filter(|&index| {
                !bucket
                    .iter()
                    .all(|(_, parsed)| parsed.blocks[index].value == bucket[0].1.blocks[index].value)
            })
            .collect();
        if varying.is_empty() {
            continue;
        }
        let frame_index = *varying.last().unwrap();

        let mut refined: HashMap<String, Vec<(PathBuf, ParsedName)>> = HashMap::new();
        for (path, parsed) in bucket {
            let signature = refine_signature(&parsed, frame_index);
            let key = format!("{}.{}", signature, parsed.extension.to_lowercase());
            refined.entry(key).or_default().push((path, parsed));
        }

        for (signature, mut members) in refined {
            let mut frames: Vec<SequenceFrame> = members
                .iter_mut()
                .map(|(path, parsed)| SequenceFrame {
                    path: path.clone(),
                    file_name: format!("{}.{}", parsed.stem, parsed.extension),
                    frame_number: parsed.blocks[frame_index].value,
                    digit_width: parsed.blocks[frame_index].width,
                })
                .collect();
            frames.sort_by(|a, b| {
                a.frame_number
                    .cmp(&b.frame_number)
                    .then_with(|| a.file_name.cmp(&b.file_name))
            });
            let start_frame = frames[0].frame_number;
            let end_frame = frames[frames.len() - 1].frame_number;
            let has_gap = frames
                .windows(2)
                .any(|pair| pair[1].frame_number != pair[0].frame_number + 1);
            let uniform_width = frames
                .iter()
                .all(|frame| frame.digit_width == frames[0].digit_width);
            let hash_index = signature.find('#').unwrap_or(signature.len());
            groups.push(SequenceGroup {
                prefix: signature[..hash_index].to_string(),
                suffix: format!(
                    ".{}",
                    members[0].1.extension
                ),
                signature,
                frames,
                start_frame,
                end_frame,
                has_gap,
                uniform_width,
            });
        }
    }
    groups.sort_by(|a, b| a.signature.cmp(&b.signature));
    groups
}

/// Chooses the ffmpeg input strategy for a group.
pub fn plan_sequence_input(group: &SequenceGroup) -> SequenceInputPlan {
    let varying_runs = group.signature.matches('#').count();
    if !group.has_gap && group.uniform_width && varying_runs == 1 {
        SequenceInputPlan::Sequence {
            pattern: format!(
                "{}%0{}d{}",
                group.prefix, group.frames[0].digit_width, group.suffix
            ),
            start_number: group.start_frame,
        }
    } else {
        SequenceInputPlan::Concat {
            files: group
                .frames
                .iter()
                .map(|frame| frame.file_name.clone())
                .collect(),
        }
    }
}

/// Escapes a path for an ffmpeg concat-list `file` directive.
/// Backslashes are doubled and single quotes are escaped per ffmpeg's concat syntax.
pub fn concat_list_line(path: &Path) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    format!("file '{}'\n", normalized.replace('\'', "'\\''"))
}

/// Writes the concat list of a sequence whose frames are given explicitly (gaps / uneven widths).
/// Every frame lasts `1 / fps` seconds, so the frame rate applies to the concat path too.
pub fn build_concat_list(frames: &[String], fps: &str) -> String {
    let duration = 1.0 / fps.parse::<f64>().unwrap_or(30.0).max(0.001);
    let mut content = String::new();
    for frame in frames {
        content.push_str(&concat_list_line(Path::new(frame)));
        content.push_str(&format!("duration {}\n", duration));
    }
    content
}

/// Default input frame rate for a detected image sequence (editable in the preview).
pub const DEFAULT_INPUT_FPS: f64 = 30.0;
/// Input frame rate bounds offered in the preview.
pub const MIN_INPUT_FPS: f64 = 0.1;
pub const MAX_INPUT_FPS: f64 = 240.0;

/// Human-readable signature of a sequence (`frame_#.png`), derived from its pattern or first frame.
pub fn sequence_signature(sequence: &VideoSequenceConfig) -> String {
    if let Some(pattern) = sequence.pattern.as_deref() {
        if let Some(start) = pattern.find("%0") {
            if let Some(end) = pattern[start..].find('d') {
                return format!("{}#{}", &pattern[..start], &pattern[start + end + 1..]);
            }
        }
        return pattern.to_string();
    }
    if let Some(first) = sequence.frames.as_ref().and_then(|frames| frames.first()) {
        let path = Path::new(first);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(first);
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let signature = parse_name(name).signature;
        return if ext.is_empty() {
            signature
        } else {
            format!("{signature}.{ext}")
        };
    }
    String::new()
}

/// Builds the `VideoSequenceConfig` of a detected group for the given input frame rate.
pub fn sequence_config_from_group(group: &SequenceGroup, fps: f64) -> VideoSequenceConfig {
    let fps = if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        DEFAULT_INPUT_FPS
    };
    let (input_mode, pattern, start_number, frames, frame_count) = match plan_sequence_input(group) {
        SequenceInputPlan::Sequence {
            pattern,
            start_number,
        } => ("sequence", Some(pattern), Some(start_number), None, group.frames.len()),
        SequenceInputPlan::Concat { .. } => (
            "concat",
            None,
            None,
            Some(
                group
                    .frames
                    .iter()
                    .map(|frame| frame.path.to_string_lossy().to_string())
                    .collect(),
            ),
            group.frames.len(),
        ),
    };
    let directory = group
        .frames
        .first()
        .and_then(|frame| frame.path.parent())
        .map(|parent| parent.to_string_lossy().to_string())
        .unwrap_or_default();
    VideoSequenceConfig {
        fps: fps.to_string(),
        input_mode: input_mode.to_string(),
        directory,
        pattern,
        start_number,
        frames,
        frame_count,
    }
}

/// The ffmpeg input arguments of an image sequence, replacing `-i <video>`:
/// - `sequence`: `-framerate <fps> [-start_number <n>] -i <directory>/<pattern>`, the frame rate
///   being an INPUT option (it is the timing of the still images);
/// - `concat`: `-f concat -safe 0 -i <concat list>`, the frames carrying their own timing in the
///   list (see `build_concat_list`).
pub fn sequence_input_args(
    sequence: &VideoSequenceConfig,
    concat_list_path: Option<&str>,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if sequence.input_mode == "concat" {
        if let Some(list) = concat_list_path {
            args.extend([
                "-f".to_string(),
                "concat".to_string(),
                "-safe".to_string(),
                "0".to_string(),
                "-i".to_string(),
                list.to_string(),
            ]);
        }
        return args;
    }
    let pattern = sequence.pattern.clone().unwrap_or_default();
    let directory = sequence.directory.replace('\\', "/");
    let directory = directory.trim_end_matches('/');
    let input = if directory.is_empty() {
        pattern
    } else {
        format!("{}/{}", directory, pattern)
    };
    args.extend(["-framerate".to_string(), sequence.fps.clone()]);
    if let Some(start_number) = sequence.start_number {
        args.extend(["-start_number".to_string(), start_number.to_string()]);
    }
    args.extend(["-i".to_string(), input]);
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn parse_name_handles_multiple_digit_runs() {
        let parsed = parse_name("take2_frame0030.png");
        assert_eq!(parsed.signature, "take#_frame#");
        assert_eq!(parsed.blocks.len(), 2);
        assert_eq!(parsed.blocks[0].value, 2);
        assert_eq!(parsed.blocks[1].value, 30);
        assert_eq!(parsed.blocks[1].width, 4);
    }

    #[test]
    fn detects_fixed_width_sequence() {
        let files = names(&["frame_0001.png", "frame_0002.png", "frame_0003.png"]);
        let groups = detect_sequences(files);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].signature, "frame_#.png");
        assert_eq!(groups[0].start_frame, 1);
        assert_eq!(groups[0].end_frame, 3);
        assert!(!groups[0].has_gap);
        assert_eq!(
            plan_sequence_input(&groups[0]),
            SequenceInputPlan::Sequence {
                pattern: "frame_%04d.png".to_string(),
                start_number: 1,
            }
        );
    }

    #[test]
    fn splits_different_prefixes() {
        let files = names(&[
            "shotA_001.png",
            "shotA_002.png",
            "shotB_001.png",
            "shotB_002.png",
        ]);
        let groups = detect_sequences(files);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].signature, "shotA_#.png");
        assert_eq!(groups[1].signature, "shotB_#.png");
    }

    #[test]
    fn fixed_digit_run_stays_literal() {
        let files = names(&[
            "take2_frame0030.png",
            "take2_frame0031.png",
            "take3_frame0030.png",
            "take3_frame0031.png",
        ]);
        let groups = detect_sequences(files);
        assert_eq!(groups.len(), 2);
        assert!(groups
            .iter()
            .any(|group| group.signature == "take2_frame#.png"));
        assert!(groups
            .iter()
            .any(|group| group.signature == "take3_frame#.png"));
    }

    #[test]
    fn constant_leading_run_folds_into_name() {
        let files = names(&[
            "take2_frame0030.png",
            "take2_frame0031.png",
            "take2_frame0032.png",
        ]);
        let groups = detect_sequences(files);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].signature, "take2_frame#.png");
        assert_eq!(groups[0].start_frame, 30);
        assert_eq!(groups[0].end_frame, 32);
        assert_eq!(
            plan_sequence_input(&groups[0]),
            SequenceInputPlan::Sequence {
                pattern: "take2_frame%04d.png".to_string(),
                start_number: 30,
            }
        );
    }

    #[test]
    fn sorts_numerically_and_detects_gaps() {
        let files = names(&["f0001.png", "f0003.png", "f0005.png"]);
        let groups = detect_sequences(files);
        assert_eq!(groups.len(), 1);
        assert!(groups[0].has_gap);
        assert_eq!(
            groups[0]
                .frames
                .iter()
                .map(|frame| frame.frame_number)
                .collect::<Vec<_>>(),
            vec![1, 3, 5]
        );
        assert_eq!(
            plan_sequence_input(&groups[0]),
            SequenceInputPlan::Concat {
                files: vec![
                    "f0001.png".to_string(),
                    "f0003.png".to_string(),
                    "f0005.png".to_string()
                ]
            }
        );
    }

    #[test]
    fn uneven_width_uses_concat() {
        let files = names(&["img_1.png", "img_10.png", "img_2.png"]);
        let groups = detect_sequences(files);
        assert_eq!(groups.len(), 1);
        assert!(!groups[0].uniform_width);
        assert_eq!(
            groups[0]
                .frames
                .iter()
                .map(|frame| frame.frame_number)
                .collect::<Vec<_>>(),
            vec![1, 2, 10]
        );
        assert!(matches!(
            plan_sequence_input(&groups[0]),
            SequenceInputPlan::Concat { .. }
        ));
    }

    #[test]
    fn ignores_digit_free_names() {
        assert!(detect_sequences(names(&["only_one.png"])).is_empty());
        assert!(detect_sequences(names(&["cover.png", "poster.png"])).is_empty());
    }

    #[test]
    fn a_single_file_forms_no_group() {
        // A lone image has no varying digit run, so it is not a sequence.
        let groups = detect_sequences(names(&["frame_0001.png"]));
        assert_eq!(groups.len(), 0);
    }

    #[test]
    fn concat_list_line_normalizes_separators() {
        assert_eq!(
            concat_list_line(Path::new("dir\\frame_0001.png")),
            "file 'dir/frame_0001.png'\n"
        );
    }

    #[test]
    fn sequence_input_args_put_framerate_before_input() {
        let sequence = VideoSequenceConfig {
            fps: "24".to_string(),
            input_mode: "sequence".to_string(),
            directory: "C:\\frames".to_string(),
            pattern: Some("frame_%04d.png".to_string()),
            start_number: Some(1),
            frames: None,
            frame_count: 2,
        };
        let args = sequence_input_args(&sequence, None);
        assert_eq!(
            args,
            vec![
                "-framerate",
                "24",
                "-start_number",
                "1",
                "-i",
                "C:/frames/frame_%04d.png"
            ]
        );
    }

    #[test]
    fn concat_input_args_use_concat_list_without_framerate() {
        let sequence = VideoSequenceConfig {
            fps: "30".to_string(),
            input_mode: "concat".to_string(),
            directory: "C:\\frames".to_string(),
            pattern: None,
            start_number: None,
            frames: Some(vec!["C:\\frames\\f0001.png".to_string()]),
            frame_count: 1,
        };
        let args = sequence_input_args(&sequence, Some("list.txt"));
        assert_eq!(args, vec!["-f", "concat", "-safe", "0", "-i", "list.txt"]);
        let list = build_concat_list(
            &["C:\\frames\\f0001.png".to_string()],
            "30",
        );
        assert!(list.starts_with("file 'C:/frames/f0001.png'\nduration "));
        assert!(list.ends_with('\n'));
    }

    #[test]
    fn config_from_group_continuous_sequence() {
        let groups = detect_sequences(names(&[
            "frames/frame_0001.png",
            "frames/frame_0002.png",
            "frames/frame_0003.png",
        ]));
        let config = sequence_config_from_group(&groups[0], DEFAULT_INPUT_FPS);
        assert_eq!(config.input_mode, "sequence");
        assert_eq!(config.fps, "30");
        assert_eq!(config.directory, "frames");
        assert_eq!(config.pattern.as_deref(), Some("frame_%04d.png"));
        assert_eq!(config.start_number, Some(1));
        assert_eq!(config.frame_count, 3);
        assert_eq!(sequence_signature(&config), "frame_#.png");
    }

    #[test]
    fn config_from_group_gap_and_uneven_width_use_concat() {
        for (files, expected) in [
            (
                vec!["dir/frame_0001.png", "dir/frame_0003.png"],
                vec!["dir/frame_0001.png", "dir/frame_0003.png"],
            ),
            (
                vec!["dir/frame_1.png", "dir/frame_10.png", "dir/frame_2.png"],
                vec!["dir/frame_1.png", "dir/frame_2.png", "dir/frame_10.png"],
            ),
        ] {
            let groups = detect_sequences(names(&files));
            let config = sequence_config_from_group(&groups[0], 24.0);
            assert_eq!(config.input_mode, "concat");
            assert_eq!(config.fps, "24");
            assert_eq!(config.frame_count, files.len());
            assert_eq!(
                config.frames.as_ref().unwrap(),
                &expected.iter().map(|f| f.to_string()).collect::<Vec<_>>()
            );
            assert_eq!(sequence_signature(&config), "frame_#.png");
            let list = build_concat_list(config.frames.as_ref().unwrap(), &config.fps);
            assert_eq!(list.matches("file '").count(), files.len());
            assert!(list.lines().any(|line| line.starts_with("duration 0.0416")));
        }
    }

    #[test]
    fn config_from_group_clamps_invalid_fps() {
        let groups = detect_sequences(names(&["a_1.png", "a_2.png"]));
        assert_eq!(
            sequence_config_from_group(&groups[0], 0.0).fps,
            DEFAULT_INPUT_FPS.to_string()
        );
        assert_eq!(
            sequence_config_from_group(&groups[0], -5.0).fps,
            DEFAULT_INPUT_FPS.to_string()
        );
        assert_eq!(MIN_INPUT_FPS, 0.1);
        assert_eq!(MAX_INPUT_FPS, 240.0);
    }
}
