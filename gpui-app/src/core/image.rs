use crate::core::domain::{
    BatchImageCompressionProgress, CustomEvents, ImageBatchCompressionResult,
    ImageBatchIndividualCompressionResult, ImageCompressionConfig, ImageCompressionProgress,
    ImageCompressionResult, ImageContainer, ImageTargetSize, MediaTransformHistory, SvgConfig,
    VideoWatermarkConfig,
};
use crate::core::ffmpeg::{build_transform_filters, build_watermark_filter, FFMPEG, WatermarkOverlayFormat};
use crate::core::media_process::MediaProcessExecutorBuilder;
use crate::core::orientation::{get_image_orientation, reset_exif_orientation, write_upright_copy};
use crate::sys::fs::{get_file_metadata, get_image_dimension};
use image::{ImageDecoder, ImageEncoder, ImageReader};
use img_parts::{
    jpeg::Jpeg,
    png::{Png, PngChunk},
    Bytes,
};
use log::error;
use nanoid::nanoid;
use oxipng::{optimize, Deflaters, InFile, Options, OutFile, StripChunks};
use resvg::{self, tiny_skia, usvg};
use std::fs;
use std::io::BufWriter;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use crate::core::host::AppHandle;

pub use crate::core::contract::spec::{
    IMAGE_INPUT_ONLY_EXTENSIONS as INPUT_ONLY_EXTENSIONS,
    IMAGE_WRITABLE_EXTENSIONS as EXTENSIONS,
};

/// The qualities searched for a target size (see `ImageCompressor::compress_image_to_size`): the
/// highest is tried first (above it, outputs grow much more than they improve)
const TARGET_SIZE_MAX_QUALITY: u8 = 95;
/// Below this quality an image looks worse than a smaller one at it: the dimensions are lowered
/// first, & lower qualities are only tried at the smallest dimensions
const TARGET_SIZE_FLOOR_QUALITY: u8 = 40;
const TARGET_SIZE_MIN_QUALITY: u8 = 1;
/// The search stops when the qualities that fit & that are too large are this close
const TARGET_SIZE_QUALITY_PRECISION: u8 = 3;
/// An output this close under the size (as a part of it) is kept without searching further
const TARGET_SIZE_CLOSE_ENOUGH: f64 = 0.93;
/// How many times the dimensions are lowered at most
const TARGET_SIZE_SCALE_ROUNDS: usize = 5;
/// The dimensions are never lowered below this longer side, in pixels
const TARGET_SIZE_MIN_LONGER_SIDE: f64 = 320.0;

/// Whether an image can be compressed to a target size: not SVGs (vector) & GIFs (animated), as
/// input or output
pub fn supports_target_size(input_path: &str, convert_to_extension: &str) -> bool {
    let input = super::image_codecs::extension(input_path);
    let output = convert_to_extension.to_lowercase();
    !matches!(input.as_str(), "svg" | "gif") && !matches!(output.as_str(), "svg" | "gif")
}

#[cfg(test)]
mod webp_tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("WebP 日本語 {}", nanoid!()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn native_avif_encoder_and_bundled_decoder_are_available() {
        let fixture = Fixture::new();
        let source = image::RgbaImage::from_fn(48, 32, |x, y| {
            image::Rgba([(x * 5) as u8, (y * 7) as u8, 42, 255])
        });
        let mut bytes = Vec::new();
        image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut bytes, 6, 60)
            .write_image(source.as_raw(), 48, 32, image::ExtendedColorType::Rgba8)
            .unwrap();
        fs::write(fixture.path("encoded.avif"), bytes).unwrap();
        let ffmpeg = crate::core::tool_bundle::resolve_tool_path("ffmpeg").unwrap();
        let output = Command::new(ffmpeg)
            .args([
                "-v",
                "error",
                "-i",
                &fixture.path("encoded.avif"),
                "-frames:v",
                "1",
                &fixture.path("decoded.png"),
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            image::image_dimensions(fixture.path("decoded.png")).unwrap(),
            source.dimensions()
        );
    }

    #[test]
    fn jpeg_conversion_uses_native_webp_quality_range() {
        let fixture = Fixture::new();
        let source = image::RgbImage::from_fn(160, 120, |x, y| {
            image::Rgb([
                (x * 17 + y * 31) as u8,
                (x * 43 + y * 13) as u8,
                (x * 7 + y * 61) as u8,
            ])
        });
        source.save(fixture.path("input.jpg")).unwrap();
        for quality in [1, 40, 95] {
            let output = fixture.path(&format!("quality-{quality}.webp"));
            encode_webp_file(&fixture.path("input.jpg"), &output, false, quality).unwrap();
            assert_eq!(
                image::image_dimensions(&output).unwrap(),
                source.dimensions()
            );
            assert_eq!(
                image::guess_format(&fs::read(&output).unwrap()).unwrap(),
                image::ImageFormat::WebP
            );
        }
        assert!(
            fs::metadata(fixture.path("quality-1.webp")).unwrap().len()
                < fs::metadata(fixture.path("quality-95.webp")).unwrap().len()
        );
    }

    #[test]
    fn lossless_webp_preserves_alpha_and_guesses_intermediate_format() {
        let fixture = Fixture::new();
        let source = image::RgbaImage::from_fn(32, 24, |x, y| {
            image::Rgba([
                (x * 7) as u8,
                (y * 9) as u8,
                42,
                if x < 8 { 0 } else { 255 },
            ])
        });
        source
            .save_with_format(fixture.path("input.temp"), image::ImageFormat::Png)
            .unwrap();
        encode_webp_file(
            &fixture.path("input.temp"),
            &fixture.path("lossless.webp"),
            true,
            50,
        )
        .unwrap();
        let restored = image::open(fixture.path("lossless.webp"))
            .unwrap()
            .to_rgba8();
        assert_eq!(source.dimensions(), restored.dimensions());
        for (original, decoded) in source.pixels().zip(restored.pixels()) {
            assert_eq!(original[3], decoded[3]);
            if original[3] != 0 {
                assert_eq!(original, decoded);
            }
        }
    }

    #[test]
    fn invalid_webp_input_and_unsupported_dimensions_return_errors() {
        let fixture = Fixture::new();
        fs::write(fixture.path("bad.png"), b"invalid image").unwrap();
        assert!(encode_webp_file(
            &fixture.path("bad.png"),
            &fixture.path("bad.webp"),
            false,
            50
        )
        .is_err());
        image::RgbaImage::new(16384, 1)
            .save(fixture.path("wide.png"))
            .unwrap();
        assert!(encode_webp_file(
            &fixture.path("wide.png"),
            &fixture.path("wide.webp"),
            false,
            50
        )
        .is_err());
        assert!(!Path::new(&fixture.path("wide.webp")).exists());
    }
}

// Use the statically linked encoder for both conversion and recompression. Some bundled
// FFmpeg builds have a WebP decoder but no encoder, so encoding must not depend on FFmpeg.
fn encode_webp_file(
    input_path: &str,
    output_path: &str,
    lossless: bool,
    quality: u8,
) -> Result<(), String> {
    let image = ImageReader::open(input_path)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|error| error.to_string())?
        .decode()
        .map_err(|error| error.to_string())?
        .to_rgba8();
    let encoder = webp::Encoder::from_rgba(image.as_raw(), image.width(), image.height());
    // The convenience encode()/encode_lossless() methods unwrap errors and can panic.
    let encoded = encoder
        .encode_simple(
            lossless,
            if lossless {
                75.0
            } else {
                quality.min(100) as f32
            },
        )
        .map_err(|error| format!("{error:?}"))?;
    fs::write(output_path, &*encoded).map_err(|error| error.to_string())
}

/// One compression of an image while reaching a target size, kept aside
#[derive(Clone)]
struct SizeAttempt {
    path: PathBuf,
    size: u64,
    quality: u8,
    /// The part of its size it was compressed at (1 for its full size)
    scale: f64,
}

/// Preprocessed (EXIF-oriented and/or transformed/scaled) raster inputs reused across all quality
/// attempts of a single scale round in `compress_image_to_size`.
enum PreparedScaleSource {
    None,
    Raster {
        _work: super::image_codecs::Workspace,
        path: String,
    },
    HdrJpeg {
        _work: super::image_codecs::Workspace,
        base: String,
        hdr: String,
    },
}

fn dimensions_for_scale(
    config: &ImageCompressionConfig,
    scale: f64,
) -> Result<Option<(f64, f64)>, String> {
    if scale < 1.0 {
        let (width, height) = config
            .target_size
            .as_ref()
            .and_then(|target| target.dimensions)
            .ok_or("The image has no dimensions to lower")?;
        Ok(Some((
            (width * scale).round().max(1.0),
            (height * scale).round().max(1.0),
        )))
    } else {
        Ok(config.dimensions)
    }
}

/// Estimates the next quality inside `(fits, too_large)` from measured sizes at both bounds,
/// clamped to `[0.25, 0.75]` of the interval so worst-case shrinkage remains logarithmic.
fn interpolated_quality(
    fits: u8,
    fits_size: u64,
    too_large: u8,
    too_large_size: u64,
    limit: u64,
) -> u8 {
    let span = too_large.saturating_sub(fits);
    if span <= 1 {
        return fits;
    }
    let ratio = if too_large_size > fits_size {
        let goal = (limit as f64) * 0.96;
        ((goal - fits_size as f64) / (too_large_size - fits_size) as f64).clamp(0.25, 0.75)
    } else {
        0.5
    };
    let step = ((span as f64) * ratio).round() as u8;
    (fits + step.clamp(1, span - 1)).clamp(fits + 1, too_large - 1)
}

// Source builds don't ship the VTracer CLI. Run the linked library in a
// separate process so cancellation can terminate the entire trace, including
// its allocations. Keep this private invocation separate from file-open args.
const SVG_WORKER: &str = "COMPRESSO_INTERNAL_SVG_WORKER";

fn svg_worker_command(input: &str, output: &str, config: &SvgConfig) -> Result<Command, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = super::tools::command_for_path(&exe);
    let job = serde_json::to_string(&(input, output, config)).map_err(|e| e.to_string())?;
    cmd.env(SVG_WORKER, job)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    // The Rust test harness replaces main().
    #[cfg(test)]
    cmd.args([
        "--exact",
        "core::image::cancellation_tests::svg_worker_round_trip",
    ]);
    Ok(cmd)
}

pub(crate) fn run_svg_worker() -> Option<Result<(), String>> {
    let job = std::env::var_os(SVG_WORKER)?;
    Some(trace_svg(&job.to_string_lossy()))
}

fn trace_svg(job: &str) -> Result<(), String> {
    let (input, output, config): (PathBuf, PathBuf, SvgConfig) =
        serde_json::from_str(job).map_err(|e| e.to_string())?;
    vtracer::convert_image_to_svg(&input, &output, trace_config(&config))
}

fn trace_config(config: &SvgConfig) -> vtracer::Config {
    let preset = if config.is_bw.unwrap_or(false) {
        vtracer::Preset::Bw
    } else {
        vtracer::Preset::Poster
    };
    vtracer::Config {
        filter_speckle: config.filter_speckle.unwrap_or(4).min(16),
        color_precision: config.color_precision.unwrap_or(6).clamp(1, 8),
        layer_difference: config.layer_difference.unwrap_or(16).clamp(0, 255),
        corner_threshold: config.corner_threshold.unwrap_or(60).clamp(0, 180),
        length_threshold: config.length_threshold.unwrap_or(4.0).clamp(3.5, 10.0),
        splice_threshold: config.splice_threshold.unwrap_or(45).clamp(0, 180),
        ..vtracer::Config::from_preset(preset)
    }
}

pub struct ImageCompressor {
    app: Option<AppHandle>,
    assets_dir: PathBuf,
    owner_window: Option<String>,
}

impl ImageCompressor {
    pub fn new(app: &AppHandle) -> Result<Self, String> {
        let assets_dir = super::compression_job::assets(app)?;

        Ok(Self {
            app: Some(app.to_owned()),
            assets_dir,
            owner_window: None,
        })
    }

    /// Plain-host constructor (v34): assets dir from the installed
    /// plain host resolver; tool resolution via `command_plain`.
    pub fn new_plain() -> Result<Self, String> {
        let base_dir = crate::core::paths::app_cache_dir()
            .or_else(|| crate::core::host::host_paths().and_then(|h| h.app_data_dir()))
            .ok_or_else(|| "app cache/data dir unavailable".to_string())?;
        let assets_dir = base_dir.join("assets");
        std::fs::create_dir_all(&assets_dir).map_err(|e| e.to_string())?;
        Ok(Self {
            app: None,
            assets_dir,
            owner_window: None,
        })
    }

    fn tool_command(&self, tool: &str) -> Result<std::process::Command, String> {
        match &self.app {
            Some(app) => super::tool_bundle::command(app, tool),
            None => super::tool_bundle::command_plain(tool),
        }
    }

    fn executor_builder(&self) -> MediaProcessExecutorBuilder {
        match &self.app {
            Some(app) => MediaProcessExecutorBuilder::new(app.clone()),
            None => MediaProcessExecutorBuilder::new_plain(),
        }
    }

    fn workspace(&self) -> Result<super::image_codecs::Workspace, String> {
        match &self.app {
            Some(app) => super::image_codecs::Workspace::new(app),
            None => super::image_codecs::Workspace::new_plain(),
        }
    }

    fn ffmpeg_new(&self) -> Result<super::ffmpeg::FFMPEG, String> {
        match &self.app {
            Some(app) => super::ffmpeg::FFMPEG::new(app),
            None => super::ffmpeg::FFMPEG::new_plain(),
        }
    }

    /// Window the processes belong to (`None` by default, i.e. detached/headless), see `MediaProcessExecutorBuilder`
    pub fn with_owner_window(mut self, label: &str) -> Self {
        self.owner_window = Some(label.to_string());
        self
    }

    pub fn with_owner_window_opt(mut self, label: Option<&str>) -> Self {
        self.owner_window = label.map(str::to_string);
        self
    }

    pub fn get_asset_dir(&self) -> String {
        self.assets_dir.display().to_string()
    }

    pub fn get_pngquant_command(&self) -> Result<Command, String> {
        self.tool_command("pngquant")
            .map_err(|e| format!("Failed to create pngquant command: {}", e))
    }

    pub fn get_jpegoptim_command(&self) -> Result<Command, String> {
        self.tool_command("jpegoptim")
            .map_err(|e| format!("Failed to create jpegoptim command: {}", e))
    }

    pub fn get_gifski_command(&self) -> Result<Command, String> {
        self.tool_command("gifski")
            .map_err(|e| format!("Failed to create gifski command: {}", e))
    }

    pub async fn compress_image(
        &mut self,
        input_path: &str,
        convert_to_extension: &str,
        svg_scale_factor: Option<f32>,
        is_lossless: Option<bool>,
        quality: u8,
        image_id: &str,
        batch_id: Option<&str>,
        strip_metadata: Option<bool>,
        svg_config: Option<SvgConfig>,
        dimensions: Option<(f64, f64)>,
        transform_history: Option<&MediaTransformHistory>,
    ) -> Result<ImageCompressionResult, String> {
        self.compress_image_with_prepared_source(
            input_path,
            None,
            convert_to_extension,
            svg_scale_factor,
            is_lossless,
            quality,
            image_id,
            batch_id,
            strip_metadata,
            svg_config,
            dimensions,
            transform_history,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn compress_image_with_prepared_source(
        &mut self,
        input_path: &str,
        prepared_source: Option<&str>,
        convert_to_extension: &str,
        svg_scale_factor: Option<f32>,
        is_lossless: Option<bool>,
        quality: u8,
        image_id: &str,
        batch_id: Option<&str>,
        strip_metadata: Option<bool>,
        svg_config: Option<SvgConfig>,
        dimensions: Option<(f64, f64)>,
        transform_history: Option<&MediaTransformHistory>,
        watermark: Option<&VideoWatermarkConfig>,
    ) -> Result<ImageCompressionResult, String> {
        super::compression_job::check()?;
        let original_path = Path::new(input_path);
        if !original_path.exists() {
            return Err(String::from("Image file does not exist."));
        }
        if prepared_source.is_none() && super::image_info::ImageInfo::is_animated_webp(input_path)
        {
            return Err(String::from("Animated WebP images are not supported."));
        }

        let original_metadata = get_file_metadata(input_path)?;
        let original_extension = original_metadata.extension.to_lowercase();

        let convert_to_extension = if INPUT_ONLY_EXTENSIONS.contains(&convert_to_extension) {
            "png"
        } else {
            convert_to_extension
        };
        let output_extension = convert_to_extension;
        let watermark = if output_extension == "svg" {
            None
        } else {
            watermark.filter(|w| !w.image_path.trim().is_empty())
        };

        // HDR PNG must never go through pngquant (8-bit palette quantization). It can
        // still be optimized losslessly and resized with the high-precision filters.
        if original_extension == "png"
            && output_extension == "png"
            && super::image_codecs::png_is_hdr(original_path)?
        {
            let work = self.workspace()?;
            let transformed = work.0.join("transformed.png");
            let source = if dimensions.is_some() || transform_history.is_some() || watermark.is_some()
            {
                self.apply_spatial_transformations(
                    input_path,
                    transformed.to_str().ok_or("Invalid image path")?,
                    dimensions,
                    transform_history,
                    watermark,
                    image_id,
                )
                .await?;
                super::image_codecs::preserve_png_color(original_path, &transformed)?;
                transformed.as_path()
            } else {
                original_path
            };
            let output_filename = format!("{image_id}.png");
            let output = self.assets_dir.join(&output_filename);
            self.compress_png(
                source.to_str().ok_or("Invalid image path")?,
                output.to_str().ok_or("Invalid image path")?,
                image_id,
                batch_id.unwrap_or(image_id),
                true,
                quality,
            )
            .await?;
            super::image_codecs::preserve_png_color(source, &output)?;
            if !strip_metadata.unwrap_or(true) {
                self.copy_image_metadata(
                    ImageContainer::Png,
                    input_path,
                    output.to_str().ok_or("Invalid image path")?,
                )?;
            }
            return Ok(ImageCompressionResult {
                image_id: image_id.to_owned(),
                file_name: output_filename,
                file_path: output.to_string_lossy().into_owned(),
                file_metadata: Some(get_file_metadata(
                    output.to_str().ok_or("Invalid image path")?,
                )?),
                is_target_size_reached: None,
            });
        }

        if super::image_codecs::is_modern(&original_extension)
            || super::image_codecs::is_modern(output_extension)
        {
            return self
                .compress_modern_image(
                    input_path,
                    output_extension,
                    svg_scale_factor,
                    is_lossless,
                    quality,
                    image_id,
                    batch_id,
                    strip_metadata,
                    svg_config,
                    dimensions,
                    transform_history,
                    watermark,
                )
                .await;
        }

        let supported = EXTENSIONS.iter().any(|&ext| ext == output_extension);
        if !supported {
            return Err(format!(
                "Unsupported convert to extension: {}",
                output_extension
            ));
        }

        let output_filename = format!("{}.{}", image_id, output_extension);
        let output_path: PathBuf = [self.assets_dir.clone(), PathBuf::from(&output_filename)]
            .iter()
            .collect();

        let need_conversion = convert_to_extension != original_extension;

        // avif is decoded to png upfront, so its intermediate files hold png data
        let working_extension = if original_extension == "avif" {
            "png"
        } else {
            original_extension.as_str()
        };

        let intermediate_path: Option<PathBuf> = if need_conversion {
            let temp_filename = format!("{}_temp.{}", image_id, working_extension);
            Some(
                [self.assets_dir.clone(), PathBuf::from(&temp_filename)]
                    .iter()
                    .collect(),
            )
        } else {
            None
        };

        let batch_id = match batch_id {
            Some(id) => String::from(id),
            None => nanoid!(),
        };

        let decoded_avif_path: Option<PathBuf> = if original_extension == "avif" {
            let decoded_path: PathBuf = [
                self.assets_dir.clone(),
                PathBuf::from(format!("{}_decoded.png", image_id)),
            ]
            .iter()
            .collect();
            self.decode_avif_to_png(input_path, decoded_path.to_str().unwrap())
                .await?;
            Some(decoded_path)
        } else {
            None
        };
        let source_path = decoded_avif_path
            .as_ref()
            .and_then(|p| p.to_str())
            .unwrap_or(input_path);

        // Photos stored sideways with an EXIF orientation (e.g. portrait photos from phones) are made
        // upright first: the transforms, the dimensions & the crop are all for the image as it is
        // displayed, and the compressors drop the orientation
        let orientation = if prepared_source.is_none()
            && matches!(
                original_extension.as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "tiff" | "tif"
            ) {
            get_image_orientation(input_path)
        } else {
            None
        };
        let upright_path: Option<PathBuf> = if let Some(prepared) = prepared_source {
            let _ = prepared;
            None
        } else {
            match orientation {
                Some(orientation) => {
                    let upright_path: PathBuf = [
                        self.assets_dir.clone(),
                        PathBuf::from(format!("{}_upright.{}", image_id, working_extension)),
                    ]
                    .iter()
                    .collect();
                    write_upright_copy(source_path, upright_path.to_str().unwrap(), orientation)?;
                    Some(upright_path)
                }
                None => None,
            }
        };
        let source_path = prepared_source.unwrap_or_else(|| {
            upright_path
                .as_ref()
                .and_then(|p| p.to_str())
                .unwrap_or(source_path)
        });

        // Removed once the image is done (not on a timer: an image compressed again right away, e.g.
        // to reach a target size, writes the same file)
        let mut transform_temp_to_remove: Option<PathBuf> = None;
        let transform_input_path = if prepared_source.is_none()
            && !original_extension.eq("svg")
            && (dimensions.is_some() || transform_history.is_some() || watermark.is_some())
        {
            let transform_temp_filename = format!("{}_transformed.{}", image_id, working_extension);
            let transform_temp_path: PathBuf = [
                self.assets_dir.clone(),
                PathBuf::from(&transform_temp_filename),
            ]
            .iter()
            .collect();

            // only send the dimensions to ffmpeg if the new dimension > original dimension; otherwise gifski will handle it
            let filtered_dimensions = if original_extension.eq("gif") {
                if let Ok((original_width, _1)) = get_image_dimension(input_path) {
                    if let Some((new_width, _2)) = dimensions {
                        if new_width > (original_width as f64) {
                            dimensions
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                dimensions
            };

            self.apply_spatial_transformations(
                source_path,
                transform_temp_path.to_str().unwrap(),
                filtered_dimensions,
                transform_history,
                watermark,
                image_id,
            )
            .await?;

            let transform_temp_path_string = transform_temp_path.to_str().unwrap().to_string();
            transform_temp_to_remove = Some(transform_temp_path);
            transform_temp_path_string
        } else {
            source_path.to_string()
        };

        super::compression_job::check()?;
        let compression_output_path = intermediate_path.as_ref().unwrap_or(&output_path);

        match original_extension.as_str() {
            "png" => {
                self.compress_png(
                    &transform_input_path,
                    compression_output_path.to_str().unwrap(),
                    image_id,
                    batch_id.as_str(),
                    is_lossless.unwrap_or(true),
                    quality,
                )
                .await?
            }
            "jpg" | "jpeg" => {
                self.compress_jpeg(
                    &transform_input_path,
                    compression_output_path.to_str().unwrap(),
                    image_id,
                    batch_id.as_str(),
                    is_lossless.unwrap_or(true),
                    quality,
                )
                .await?
            }
            "webp" => {
                self.compress_webp(
                    &transform_input_path,
                    compression_output_path.to_str().unwrap(),
                    is_lossless.unwrap_or(true),
                    quality,
                )
                .await?
            }
            "gif" => {
                self.compress_gif(
                    &transform_input_path,
                    compression_output_path.to_str().unwrap(),
                    image_id,
                    batch_id.as_str(),
                    is_lossless.unwrap_or(true),
                    quality,
                    dimensions,
                )
                .await?
            }
            "avif" if !need_conversion => {
                self.compress_avif(
                    &transform_input_path,
                    compression_output_path.to_str().unwrap(),
                    quality,
                )
                .await?
            }
            "bmp" | "tiff" | "tif" | "avif" => {
                // No dedicated compressor; these are re-encoded during the conversion below
            }
            "svg" => {
                if convert_to_extension != "svg" {
                    // Completely skip the compression for svg if converting to another format
                } else {
                    self.compress_svg(
                        &transform_input_path,
                        compression_output_path.to_str().unwrap(),
                    )
                    .await?
                }
            }
            _ => {
                return Err(format!(
                    "Unsupported source format: {}. Original file will be copied.",
                    original_extension
                ))
            }
        };

        super::compression_job::check()?;
        if !Path::exists(&compression_output_path) {
            // If compression was skipped, copy the original file
            fs::copy(&transform_input_path, &compression_output_path).map_err(|e| e.to_string())?;
        }

        if need_conversion {
            let convert_to_ext = convert_to_extension;
            match original_extension.as_str() {
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tiff" | "tif" | "avif" => {
                    if convert_to_ext.eq("svg") {
                        let svg_result = self
                            .convert_raster_to_svg_img(
                                compression_output_path.to_str().unwrap(),
                                output_path.to_str().unwrap(),
                                svg_config.clone(),
                                image_id,
                                batch_id.as_str(),
                            )
                            .await;

                        // Cancellation is terminal, even if it arrived just as tracing failed.
                        super::compression_job::check()?;
                        if matches!(&svg_result, Err(e) if e == "CANCELLED") {
                            return Err("CANCELLED".into());
                        }
                        // Only retry actual conversion failures with a PNG intermediate.
                        if svg_result.is_err() && original_extension != "png" {
                            log::warn!("[image] Direct SVG conversion failed, converting to PNG and retrying");

                            let temp_png_path = format!(
                                "{}_temp_png.png",
                                output_path.to_str().unwrap().trim_end_matches(".svg")
                            );

                            match self
                                .convert_image_via_ffmpeg(
                                    compression_output_path.to_str().unwrap(),
                                    &temp_png_path,
                                    "png",
                                    100, // full quality
                                )
                                .await
                            {
                                Ok(_) => {
                                    let retry_result = self
                                        .convert_raster_to_svg_img(
                                            &temp_png_path,
                                            output_path.to_str().unwrap(),
                                            svg_config.clone(),
                                            image_id,
                                            batch_id.as_str(),
                                        )
                                        .await;

                                    let _ = fs::remove_file(&temp_png_path);

                                    retry_result?;
                                }
                                Err(e) => {
                                    log::error!("[image] PNG conversion for retry failed: {}", e);
                                    return Err(format!("SVG conversion failed: {}", e));
                                }
                            }
                        } else {
                            svg_result?;
                        }
                    } else if convert_to_ext.eq("avif") {
                        self.compress_avif(
                            compression_output_path.to_str().unwrap(),
                            output_path.to_str().unwrap(),
                            quality,
                        )
                        .await?;
                    } else {
                        self.convert_image_via_ffmpeg(
                            compression_output_path.to_str().unwrap(),
                            output_path.to_str().unwrap(),
                            output_extension,
                            quality,
                        )
                        .await?;
                    }
                }
                "svg" if convert_to_ext.eq("avif") => {
                    let temp_png_path = format!(
                        "{}_temp_png.png",
                        output_path.to_str().unwrap().trim_end_matches(".avif")
                    );
                    self.convert_svg_to_raster_img(
                        compression_output_path.to_str().unwrap(),
                        &temp_png_path,
                        "png",
                        svg_scale_factor,
                    )?;
                    if let Some(wm) = watermark {
                        let wm_path = format!("{temp_png_path}_wm.png");
                        self.apply_spatial_transformations(
                            &temp_png_path,
                            &wm_path,
                            None,
                            None,
                            Some(wm),
                            image_id,
                        )
                        .await?;
                        fs::rename(&wm_path, &temp_png_path).map_err(|e| e.to_string())?;
                    }
                    let avif_result = self
                        .compress_avif(&temp_png_path, output_path.to_str().unwrap(), quality)
                        .await;
                    let _ = fs::remove_file(&temp_png_path);
                    avif_result?;
                }
                "svg" => {
                    self.convert_svg_to_raster_img(
                        compression_output_path.to_str().unwrap(),
                        output_path.to_str().unwrap(),
                        convert_to_ext,
                        svg_scale_factor,
                    )?;
                    if let Some(wm) = watermark {
                        let wm_out =
                            format!("{}_wm.{}", output_path.to_string_lossy(), convert_to_ext);
                        self.apply_spatial_transformations(
                            output_path.to_str().unwrap(),
                            &wm_out,
                            None,
                            None,
                            Some(wm),
                            image_id,
                        )
                        .await?;
                        fs::rename(&wm_out, &output_path).map_err(|e| e.to_string())?;
                    }
                }
                _ => return Err("Unsupported extension".to_string()),
            }

            // Clean up intermediate temp file
            if let Some(intermediate) = intermediate_path {
                let _ = fs::remove_file(&intermediate);
            }
        }

        if let Some(decoded_avif) = decoded_avif_path {
            let _ = fs::remove_file(&decoded_avif);
        }
        if let Some(upright) = upright_path {
            let _ = fs::remove_file(&upright);
        }
        if let Some(transform_temp) = transform_temp_to_remove {
            let _ = fs::remove_file(&transform_temp);
        }

        if !strip_metadata.unwrap_or(true) {
            match output_extension {
                "png" => {
                    let _ = self.copy_image_metadata(
                        ImageContainer::Png,
                        input_path,
                        output_path.to_str().unwrap(),
                    );
                }
                "jpg" | "jpeg" => {
                    let _ = self.copy_image_metadata(
                        ImageContainer::Jpeg,
                        input_path,
                        output_path.to_str().unwrap(),
                    );
                }
                _ => {
                    // No support for now
                }
            }
            // The kept orientation would rotate the upright pixels again
            if orientation.is_some() {
                let _ = reset_exif_orientation(output_path.to_str().unwrap());
            }
        }

        let compressed_metadata = get_file_metadata(&output_path.to_string_lossy().to_string())?;

        Ok(ImageCompressionResult {
            image_id: image_id.to_string(),
            file_name: output_filename,
            file_path: output_path.display().to_string(),
            file_metadata: Some(compressed_metadata),
            is_target_size_reached: None,
        })
    }

    /// Compresses an image as its config says: to fit within its target size when it has one (see
    /// `compress_image_to_size`), otherwise at its quality
    pub async fn compress_image_config(
        &mut self,
        config: &ImageCompressionConfig,
        batch_id: Option<&str>,
    ) -> Result<ImageCompressionResult, String> {
        super::compression_job::check()?;
        let jpeg_output = matches!(config.convert_to_extension.as_str(), "jpg" | "jpeg");
        let preserve_range = super::image_dynamic_range::ImageDynamicRangeConfig {
            mode: super::image_dynamic_range::ImageDynamicRangeMode::Original,
            intensity: 1.0,
        };
        let range_config = config.dynamic_range.as_ref().or(if jpeg_output {
            Some(&preserve_range)
        } else {
            None
        });
        if let Some(range_config) = range_config {
            if config.hdr_jpeg_base_path.is_none()
                && (range_config.mode
                    != super::image_dynamic_range::ImageDynamicRangeMode::Original
                    || jpeg_output)
            {
                let cancelled = Arc::new(AtomicBool::new(false));
                let flag = cancelled.clone();
                let ids = [
                    config.image_id.clone(),
                    batch_id.unwrap_or(&config.image_id).to_owned(),
                ];
                // Also stops the decoder of a JPEG XL/HEIC source (see `inspect_source`)
                let cancel_ids = ids.to_vec();
                let flag_for_watch = flag.clone();
                let _cancel_listener = crate::core::host::watch_cancel(
                    self.app.as_ref(),
                    &cancel_ids,
                    move || flag_for_watch.store(true, Ordering::SeqCst),
                );
                let (info, readable_source) = Box::pin(super::image_dynamic_range::inspect_source_opt(
                    self.app.as_ref(),
                    &config.image_path,
                    self.owner_window.as_deref(),
                    &cancel_ids,
                ))
                .await?;
                if cancelled.load(Ordering::SeqCst) {
                    return Err("CANCELLED".into());
                }
                // Existing HDR is kept in JPEG with a gain map, which needs Core Image
                let preserves_hdr_jpeg = jpeg_output
                    && info.supports_hdr_jpeg
                    && info.dynamic_range == super::image_dynamic_range::DynamicRange::Hdr
                    && range_config.mode
                        == super::image_dynamic_range::ImageDynamicRangeMode::Original;
                if info.supported
                    && (super::image_dynamic_range::applies(range_config.mode, info.dynamic_range)
                        || preserves_hdr_jpeg)
                {
                    if range_config.mode == super::image_dynamic_range::ImageDynamicRangeMode::Boost
                        && !(matches!(config.convert_to_extension.as_str(), "png" | "jxl")
                            || (jpeg_output && info.supports_hdr_jpeg))
                    {
                        return Err(if info.supports_hdr_jpeg {
                            "HDR Boost requires PNG, JPEG XL, or JPEG output"
                        } else {
                            "HDR Boost requires PNG or JPEG XL output"
                        }
                        .into());
                    }
                    let work = self.workspace()?;
                    let mut prepared = config.clone();
                    prepared.image_path =
                        work.0.join("processed.png").to_string_lossy().into_owned();
                    prepared.dynamic_range = None;
                    if jpeg_output
                        && info.supports_hdr_jpeg
                        && range_config.mode
                            != super::image_dynamic_range::ImageDynamicRangeMode::Sdr
                    {
                        prepared.hdr_jpeg_base_path =
                            Some(work.0.join("sdr.png").to_string_lossy().into_owned());
                    }
                    let input = config.image_path.clone();
                    let output = prepared.image_path.clone();
                    let options = range_config.clone();
                    let sdr_output = prepared.hdr_jpeg_base_path.clone();
                    let strip_metadata = config.strip_metadata.unwrap_or(true);
                    let uses_core_image = info.supports_hdr_jpeg;
                    crate::core::host::spawn_blocking(move || {
                        if !uses_core_image {
                            super::image_dynamic_range_portable::process(
                                &readable_source,
                                &output,
                                &options,
                                strip_metadata,
                            )
                        } else if let Some(base) = sdr_output {
                            super::image_dynamic_range::process_with_sdr_base(
                                &input,
                                &output,
                                &options,
                                strip_metadata,
                                Some(&base),
                            )
                        } else {
                            super::image_dynamic_range::process(
                                &input,
                                &output,
                                &options,
                                strip_metadata,
                            )
                        }
                    })
                    .await
                    .map_err(|e| e.to_string())??;
                    if cancelled.load(Ordering::SeqCst) {
                        return Err("CANCELLED".into());
                    }
                    // Preprocess once, before all quality/target-size attempts. The workspace
                    // stays alive across this await and is removed on success or failure.
                    return Box::pin(self.compress_image_config(&prepared, batch_id)).await;
                }
            }
        }
        if let Some(target) = &config.target_size {
            if supports_target_size(&config.image_path, &config.convert_to_extension) {
                return self.compress_image_to_size(config, batch_id, target).await;
            }
        }
        self.compress_image_attempt(
            config,
            batch_id,
            config.dimensions,
            config.is_lossless,
            config.quality,
        )
        .await
    }

    async fn compress_image_attempt(
        &mut self,
        config: &ImageCompressionConfig,
        batch_id: Option<&str>,
        dimensions: Option<(f64, f64)>,
        lossless: Option<bool>,
        quality: u8,
    ) -> Result<ImageCompressionResult, String> {
        self.compress_image_attempt_prepared(
            config, batch_id, dimensions, lossless, quality, None, None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn compress_image_attempt_prepared(
        &mut self,
        config: &ImageCompressionConfig,
        batch_id: Option<&str>,
        dimensions: Option<(f64, f64)>,
        lossless: Option<bool>,
        quality: u8,
        prepared_raster: Option<&str>,
        prepared_hdr_pair: Option<(&str, &str)>,
    ) -> Result<ImageCompressionResult, String> {
        if let Some(base) = &config.hdr_jpeg_base_path {
            if lossless.unwrap_or(false) {
                return Err(
                    "HDR JPEG encoding is lossy; choose PNG or JPEG XL for lossless output".into(),
                );
            }
            let _work;
            let (base_input, hdr_input) = if let Some((b, h)) = prepared_hdr_pair {
                (b.to_string(), h.to_string())
            } else {
                let work = self.workspace()?;
                let mut inputs = [base.clone(), config.image_path.clone()];
                if dimensions.is_some()
                    || config.transform_history.is_some()
                    || config.watermark.as_ref().is_some_and(|w| !w.image_path.trim().is_empty())
                {
                    for (index, input) in inputs.iter_mut().enumerate() {
                        let transformed = work.0.join(format!("rendition{index}.png"));
                        self.apply_spatial_transformations(
                            input,
                            transformed.to_str().ok_or("Invalid image path")?,
                            dimensions,
                            config.transform_history.as_ref(),
                            config
                                .watermark
                                .as_ref()
                                .filter(|w| !w.image_path.trim().is_empty()),
                            &config.image_id,
                        )
                        .await?;
                        super::image_codecs::preserve_png_color(Path::new(input), &transformed)?;
                        *input = transformed.to_string_lossy().into_owned();
                    }
                }
                _work = work;
                (inputs[0].clone(), inputs[1].clone())
            };
            let file_name = format!("{}.{}", config.image_id, config.convert_to_extension);
            let output = self.assets_dir.join(&file_name);
            let output_path = output.to_string_lossy().into_owned();
            let destination = output_path.clone();
            let strip_metadata = config.strip_metadata.unwrap_or(true);
            crate::core::host::spawn_blocking(move || {
                super::image_dynamic_range::encode_hdr_jpeg(
                    &base_input,
                    &hdr_input,
                    &destination,
                    quality,
                    strip_metadata,
                )
            })
            .await
            .map_err(|e| e.to_string())??;
            return Ok(ImageCompressionResult {
                image_id: config.image_id.clone(),
                file_name,
                file_metadata: Some(get_file_metadata(&output_path)?),
                file_path: output_path,
                is_target_size_reached: None,
            });
        }
        self.compress_image_with_prepared_source(
            &config.image_path,
            prepared_raster,
            config.convert_to_extension.as_str(),
            config.svg_scale_factor,
            lossless,
            quality,
            &config.image_id,
            batch_id,
            config.strip_metadata,
            config.svg_config.clone(),
            dimensions,
            config.transform_history.as_ref(),
            if prepared_raster.is_some() {
                None
            } else {
                config
                    .watermark
                    .as_ref()
                    .filter(|w| !w.image_path.trim().is_empty())
            },
        )
        .await
    }

    async fn prepare_scale_source(
        &self,
        config: &ImageCompressionConfig,
        dimensions: Option<(f64, f64)>,
    ) -> Result<PreparedScaleSource, String> {
        let active_watermark = if config.convert_to_extension == "svg" {
            None
        } else {
            config
                .watermark
                .as_ref()
                .filter(|w| !w.image_path.trim().is_empty())
        };
        if let Some(base) = &config.hdr_jpeg_base_path {
            if dimensions.is_none()
                && config.transform_history.is_none()
                && active_watermark.is_none()
            {
                return Ok(PreparedScaleSource::None);
            }
            let work = self.workspace()?;
            let mut inputs = [base.clone(), config.image_path.clone()];
            for (index, input) in inputs.iter_mut().enumerate() {
                let transformed = work.0.join(format!("rendition{index}.png"));
                self.apply_spatial_transformations(
                    input,
                    transformed.to_str().ok_or("Invalid image path")?,
                    dimensions,
                    config.transform_history.as_ref(),
                    active_watermark,
                    &config.image_id,
                )
                .await?;
                super::image_codecs::preserve_png_color(Path::new(input), &transformed)?;
                *input = transformed.to_string_lossy().into_owned();
            }
            return Ok(PreparedScaleSource::HdrJpeg {
                _work: work,
                base: inputs[0].clone(),
                hdr: inputs[1].clone(),
            });
        }

        let original_extension = super::image_codecs::extension(&config.image_path);
        let convert_to_extension = if INPUT_ONLY_EXTENSIONS.contains(&config.convert_to_extension.as_str()) {
            "png"
        } else {
            config.convert_to_extension.as_str()
        };
        if original_extension == "avif"
            || original_extension == "svg"
            || original_extension == "gif"
            || super::image_codecs::is_modern(&original_extension)
            || super::image_codecs::is_modern(convert_to_extension)
        {
            return Ok(PreparedScaleSource::None);
        }
        if original_extension == "png"
            && convert_to_extension == "png"
            && super::image_codecs::png_is_hdr(Path::new(&config.image_path)).unwrap_or(false)
        {
            return Ok(PreparedScaleSource::None);
        }

        let orientation = if matches!(
            original_extension.as_str(),
            "jpg" | "jpeg" | "png" | "webp" | "tiff" | "tif"
        ) {
            get_image_orientation(&config.image_path)
        } else {
            None
        };
        if orientation.is_none()
            && dimensions.is_none()
            && config.transform_history.is_none()
            && active_watermark.is_none()
        {
            return Ok(PreparedScaleSource::None);
        }

        let work = self.workspace()?;
        let upright_source = if let Some(orientation) = orientation {
            let upright_path = work.0.join(format!("upright.{original_extension}"));
            write_upright_copy(
                &config.image_path,
                upright_path.to_str().ok_or("Invalid image path")?,
                orientation,
            )?;
            upright_path.to_string_lossy().into_owned()
        } else {
            config.image_path.clone()
        };

        if dimensions.is_some() || config.transform_history.is_some() || active_watermark.is_some()
        {
            let transformed_path = work.0.join(format!("transformed.{original_extension}"));
            let transformed_str = transformed_path.to_str().ok_or("Invalid image path")?;
            self.apply_spatial_transformations(
                &upright_source,
                transformed_str,
                dimensions,
                config.transform_history.as_ref(),
                active_watermark,
                &config.image_id,
            )
            .await?;
            Ok(PreparedScaleSource::Raster {
                _work: work,
                path: transformed_path.to_string_lossy().into_owned(),
            })
        } else {
            Ok(PreparedScaleSource::Raster {
                _work: work,
                path: upright_source,
            })
        }
    }

    /// Compresses an image to fit within a size (see `ImageTargetSize`). The output's size is never
    /// predicted, only measured: each attempt is a full compression, & the one kept becomes the
    /// output as it is (nothing is encoded again after it is chosen), so encoders need not give the
    /// same bytes every time.
    ///
    /// The highest quality that fits is found by halving the range of qualities. When even a
    /// fairly low quality (`TARGET_SIZE_FLOOR_QUALITY`) is larger, the dimensions are lowered by
    /// how much it is over (the size of an image follows its number of pixels) & the qualities
    /// searched again, down to a smallest size, where lower qualities are tried last. The largest
    /// attempt within the size is kept (the most quality), or the smallest when none fits.
    pub async fn compress_image_to_size(
        &mut self,
        config: &ImageCompressionConfig,
        batch_id: Option<&str>,
        target: &ImageTargetSize,
    ) -> Result<ImageCompressionResult, String> {
        let limit = target.size_in_bytes.max(1);
        // Without its dimensions, only the quality is lowered
        let smallest_scale = match target.dimensions {
            Some((width, height)) => {
                (TARGET_SIZE_MIN_LONGER_SIDE / width.max(height).max(1.0)).min(1.0)
            }
            None => 1.0,
        };
        let output_extension = config.convert_to_extension.as_str();

        // Each attempt is moved aside as `<id>_size<n>.<extension>`, as the next one writes the
        // same output
        let mut attempts: Vec<SizeAttempt> = Vec::new();
        let result = async {
            let mut scale = 1.0_f64;
            for round in 0..TARGET_SIZE_SCALE_ROUNDS {
                super::compression_job::check()?;
                let scale_dims = dimensions_for_scale(config, scale)?;
                let prepared = self.prepare_scale_source(config, scale_dims).await?;
                let highest = self
                    .size_attempt_prepared(
                        config,
                        batch_id,
                        scale,
                        scale_dims,
                        &prepared,
                        TARGET_SIZE_MAX_QUALITY,
                        &mut attempts,
                    )
                    .await?;
                if highest <= limit {
                    break;
                }
                let at_floor = self
                    .size_attempt_prepared(
                        config,
                        batch_id,
                        scale,
                        scale_dims,
                        &prepared,
                        TARGET_SIZE_FLOOR_QUALITY,
                        &mut attempts,
                    )
                    .await?;
                if at_floor <= limit {
                    self.search_quality(
                        config,
                        batch_id,
                        scale,
                        scale_dims,
                        &prepared,
                        limit,
                        (TARGET_SIZE_FLOOR_QUALITY, at_floor),
                        (TARGET_SIZE_MAX_QUALITY, highest),
                        &mut attempts,
                    )
                    .await?;
                    break;
                }
                let is_smallest =
                    scale <= smallest_scale + f64::EPSILON || round + 1 == TARGET_SIZE_SCALE_ROUNDS;
                if is_smallest {
                    // At the smallest dimensions, a lower quality is the only way left
                    let lowest = self
                        .size_attempt_prepared(
                            config,
                            batch_id,
                            scale,
                            scale_dims,
                            &prepared,
                            TARGET_SIZE_MIN_QUALITY,
                            &mut attempts,
                        )
                        .await?;
                    if lowest <= limit {
                        self.search_quality(
                            config,
                            batch_id,
                            scale,
                            scale_dims,
                            &prepared,
                            limit,
                            (TARGET_SIZE_MIN_QUALITY, lowest),
                            (TARGET_SIZE_FLOOR_QUALITY, at_floor),
                            &mut attempts,
                        )
                        .await?;
                    }
                    break;
                }
                // Pixels for the size it is over at the floor quality, & a little less, as smaller
                // images compress slightly less well; always lower by a step, never below the
                // smallest size
                let estimated = scale * (limit as f64 / at_floor as f64).sqrt() * 0.95;
                scale = estimated.min(scale * 0.9).max(smallest_scale);
            }
            // The lowered dimensions are estimated: an output well under the size is made once
            // more a little larger, at the same quality (below a size that was too large)
            if let Some(fitting) = attempts
                .iter()
                .filter(|attempt| attempt.size <= limit)
                .max_by_key(|attempt| attempt.size)
                .cloned()
            {
                if fitting.scale < 1.0
                    && (fitting.size as f64) < limit as f64 * TARGET_SIZE_CLOSE_ENOUGH
                {
                    let too_large = attempts
                        .iter()
                        .filter(|attempt| {
                            attempt.size > limit
                                && attempt.quality == fitting.quality
                                && attempt.scale > fitting.scale
                        })
                        .map(|attempt| attempt.scale)
                        .fold(1.0_f64, f64::min);
                    let larger =
                        (fitting.scale * (limit as f64 / fitting.size as f64).sqrt() * 0.97)
                            .min(too_large - 0.01)
                            .min(1.0);
                    if larger > fitting.scale * 1.03 {
                        let scale_dims = dimensions_for_scale(config, larger)?;
                        let prepared = self.prepare_scale_source(config, scale_dims).await?;
                        self.size_attempt_prepared(
                            config,
                            batch_id,
                            larger,
                            scale_dims,
                            &prepared,
                            fitting.quality,
                            &mut attempts,
                        )
                        .await?;
                    }
                }
            }
            Ok::<(), String>(())
        }
        .await;

        if let Err(error) = result {
            for attempt in &attempts {
                let _ = fs::remove_file(&attempt.path);
            }
            return Err(error);
        }

        let best = attempts
            .iter()
            .filter(|attempt| attempt.size <= limit)
            .max_by_key(|attempt| attempt.size)
            .or_else(|| attempts.iter().min_by_key(|attempt| attempt.size))
            .cloned()
            .ok_or_else(|| String::from("The image could not be compressed."))?;
        log::info!(
            "[image] Target size {} bytes: kept {} bytes (quality {}, {:.0}% of its size) of {} attempts",
            limit,
            best.size,
            best.quality,
            best.scale * 100.0,
            attempts.len()
        );

        // The extension the attempts were written with (e.g. PNG for a BMP)
        let extension = best
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or(output_extension);
        let output_filename = format!("{}.{}", config.image_id, extension);
        let output_path = self.assets_dir.join(&output_filename);
        for attempt in &attempts {
            if attempt.path != best.path {
                let _ = fs::remove_file(&attempt.path);
            }
        }
        fs::rename(&best.path, &output_path).map_err(|e| e.to_string())?;

        Ok(ImageCompressionResult {
            image_id: config.image_id.clone(),
            file_name: output_filename,
            file_path: output_path.display().to_string(),
            file_metadata: Some(get_file_metadata(output_path.to_str().unwrap())?),
            is_target_size_reached: Some(best.size <= limit),
        })
    }

    /// The highest quality in `(fits, too_large)` whose output is within `limit`, at a part of the
    /// image's size, using byte-ratio interpolation bounded away from the ends so convergence takes
    /// fewer encoder runs while preserving worst-case logarithmic shrink (see `compress_image_to_size`).
    #[allow(clippy::too_many_arguments)]
    async fn search_quality(
        &mut self,
        config: &ImageCompressionConfig,
        batch_id: Option<&str>,
        scale: f64,
        dimensions: Option<(f64, f64)>,
        prepared: &PreparedScaleSource,
        limit: u64,
        (mut fits, mut fits_size): (u8, u64),
        (mut too_large, mut too_large_size): (u8, u64),
        attempts: &mut Vec<SizeAttempt>,
    ) -> Result<(), String> {
        while too_large.saturating_sub(fits) > TARGET_SIZE_QUALITY_PRECISION {
            let quality = interpolated_quality(fits, fits_size, too_large, too_large_size, limit);
            let size = self
                .size_attempt_prepared(
                    config,
                    batch_id,
                    scale,
                    dimensions,
                    prepared,
                    quality,
                    attempts,
                )
                .await?;
            if size <= limit {
                fits = quality;
                fits_size = size;
                if size as f64 >= limit as f64 * TARGET_SIZE_CLOSE_ENOUGH {
                    break;
                }
            } else {
                too_large = quality;
                too_large_size = size;
            }
        }
        Ok(())
    }

    /// One attempt to reach a target size (see `compress_image_to_size`), reusing the preprocessed
    /// oriented/transformed source for this `scale`.
    #[allow(clippy::too_many_arguments)]
    async fn size_attempt_prepared(
        &mut self,
        config: &ImageCompressionConfig,
        batch_id: Option<&str>,
        scale: f64,
        dimensions: Option<(f64, f64)>,
        prepared: &PreparedScaleSource,
        quality: u8,
        attempts: &mut Vec<SizeAttempt>,
    ) -> Result<u64, String> {
        super::compression_job::check()?;
        let (prepared_raster, prepared_hdr_pair) = match prepared {
            PreparedScaleSource::None => (None, None),
            PreparedScaleSource::Raster { path, .. } => (Some(path.as_str()), None),
            PreparedScaleSource::HdrJpeg { base, hdr, .. } => {
                (None, Some((base.as_str(), hdr.as_str())))
            }
        };
        let result = self
            .compress_image_attempt_prepared(
                config,
                batch_id,
                dimensions,
                // A lossless output cannot be made smaller by its quality
                Some(false),
                quality,
                prepared_raster,
                prepared_hdr_pair,
            )
            .await?;
        super::compression_job::check()?;
        let output = PathBuf::from(&result.file_path);
        let extension = output
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or(config.convert_to_extension.as_str())
            .to_string();
        let path = self.assets_dir.join(format!(
            "{}_size{}.{}",
            config.image_id,
            attempts.len(),
            extension
        ));
        fs::rename(&output, &path).map_err(|e| e.to_string())?;
        let size = fs::metadata(&path).map_err(|e| e.to_string())?.len();
        log::info!(
            "[image] Target size attempt {}: quality {}, {:.0}% of its size, {} bytes",
            attempts.len(),
            quality,
            scale * 100.0,
            size
        );
        attempts.push(SizeAttempt {
            path,
            size,
            quality,
            scale,
        });
        Ok(size)
    }

    pub async fn compress_images_batch(
        &mut self,
        batch_id: &str,
        images: Vec<ImageCompressionConfig>,
    ) -> Result<ImageBatchCompressionResult, String> {
        let mut results: std::collections::HashMap<String, ImageCompressionResult> =
            std::collections::HashMap::new();
        let total_count = images.len();

        for (index, image_config) in images.iter().enumerate() {
            let image_id = &image_config.image_id;

            let app_clone = self.app.clone();
            let batch_id_clone = batch_id.to_string();
            let image_id_clone = image_id.clone();

            // Forward ImageCompressionProgress -> BatchImageCompressionProgress via native EventBus
            struct AbortOnDrop(Option<tokio::task::JoinHandle<()>>);
            impl Drop for AbortOnDrop {
                fn drop(&mut self) {
                    if let Some(h) = self.0.take() {
                        h.abort();
                    }
                }
            }
            let _ = &app_clone;
            let _progress_listener = {
                let mut rx = crate::core::host::subscribe_events();
                let batch_id_fwd = batch_id_clone.to_owned();
                let image_id_fwd = image_id_clone.clone();
                let handle = crate::core::host::spawn(async move {
                    while let Ok(evt) = rx.recv().await {
                        if evt.name == CustomEvents::ImageCompressionProgress.as_ref() {
                            if let Ok(progress) =
                                serde_json::from_value::<ImageCompressionProgress>(evt.payload)
                            {
                                if progress.image_id == image_id_fwd {
                                    let batch_progress = BatchImageCompressionProgress {
                                        batch_id: batch_id_fwd.clone(),
                                        current_index: index,
                                        total_count,
                                        image_progress: progress,
                                    };
                                    crate::core::host::emit_event(
                                        CustomEvents::BatchImageCompressionProgress.as_ref(),
                                        serde_json::to_value(batch_progress)
                                            .unwrap_or(serde_json::Value::Null),
                                    );
                                }
                            }
                        }
                    }
                });
                AbortOnDrop(Some(handle))
            };

            let config = ImageCompressionConfig {
                strip_metadata: Some(image_config.strip_metadata.unwrap_or(true)),
                ..image_config.clone()
            };

            match self.compress_image_config(&config, Some(batch_id)).await {
                Ok(result) => {
                    let image_id = result.image_id.clone();
                    results.insert(image_id.clone(), result.clone());

                    let app_clone2 = self.app.clone();
                    let batch_id_clone2 = batch_id.to_string();

                    tokio::spawn(async move {
                        {
                            // To the whole app (any window can be compressing)
                            let window = app_clone2.clone();
                            let individual_result = ImageBatchIndividualCompressionResult {
                                batch_id: batch_id_clone2,
                                result,
                            };
                            crate::core::host::emit_opt(
                                window.as_ref(),
                                CustomEvents::BatchImageIndividualCompressionCompletion.as_ref(),
                                individual_result,
                            );
                        }
                    });
                }
                Err(e) => {
                    error!("Failed to compress image at index {}: {}", index, e);
                }
            }
        }

        Ok(ImageBatchCompressionResult { results })
    }

    async fn compress_png(
        &mut self,
        input_path: &str,
        output_path: &str,
        image_id: &str,
        batch_id: &str,
        is_lossless: bool,
        quality: u8,
    ) -> Result<(), String> {
        if is_lossless {
            let mut options = Options::default();

            options.deflate = Deflaters::Libdeflater { compression: 12 };
            options.optimize_alpha = true;
            options.strip = StripChunks::All;

            optimize(
                &InFile::Path(PathBuf::from(input_path)),
                &OutFile::Path {
                    path: Some(PathBuf::from(output_path)),
                    preserve_attrs: false,
                },
                &options,
            )
            .map_err(|e| format!("PNG optimization failed: {:?}", e))?;

            return Ok(());
        } else {
            // pngquant compresses this copy in place: on Windows it reads its arguments in the
            // system's legacy code page, so it cannot open originals whose names have other
            // characters (e.g. the narrow space before "PM" in macOS screenshot names). The copy's
            // name is plain.
            std::fs::copy(input_path, &output_path).map_err(|e| e.to_string())?;

            let quality_str = quality.clamp(1, 100).to_string();

            let result = self
                .run_pngquant(output_path, output_path, image_id, batch_id, &quality_str)
                .await;

            match result {
                Err(e) => {
                    if e.eq("CANCELLED") {
                        return Err(e);
                    }

                    log::warn!(
                        "[image] pngquant attempt 1 failed: {}. Retrying with quality 0-{}...",
                        e,
                        quality
                    );

                    self.run_pngquant(
                        output_path,
                        output_path,
                        image_id,
                        batch_id,
                        &format!("0-{}", quality),
                    )
                    .await?;
                    return Ok(());
                }
                Ok(_) => {
                    return Ok(());
                }
            }
        }
    }

    async fn run_pngquant(
        &mut self,
        input_path: &str,
        output_path: &str,
        image_id: &str,
        batch_id: &str,
        quality_str: &str,
    ) -> Result<PathBuf, String> {
        let mut args: Vec<&str> = vec!["--quality", quality_str, "--force", "--strip"];

        args.push("--output");
        args.push(output_path);
        args.push(input_path);

        log::info!("[image] pngquant command: {:?}", args);

        let mut pngquant_cmd = self.get_pngquant_command()?;

        pngquant_cmd.args(&args);

        let cancel_callback = Arc::new(|| {
            log::info!("CANCELLED PNG");
        });

        let executor = self.executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .command(pngquant_cmd)
            .with_cancel_support(
                vec![image_id.to_string(), batch_id.to_string()],
                Some(cancel_callback),
            )
            .build()?;

        let result = executor.spawn_and_wait().await?;

        if !result.success() {
            return Err(String::from("Failed to run pngquant"));
        }

        Ok(PathBuf::from(output_path))
    }

    async fn compress_jpeg(
        &mut self,
        input_path: &str,
        output_path: &str,
        image_id: &str,
        batch_id: &str,
        is_lossless: bool,
        quality: u8,
    ) -> Result<(), String> {
        std::fs::copy(input_path, &output_path).map_err(|e| e.to_string())?;

        let jpeg_quality = quality.max(1).min(100).to_string();

        let mut args: Vec<&str> = vec!["-o", "-q", "--all-progressive", "--strip-all"];

        if is_lossless {
            args.push("--max=100");
        } else {
            args.push("-m");
            args.push(&jpeg_quality);
        }

        args.push(output_path);

        log::info!("[image] jpegoptim final command{:?}", args);

        let mut jpegoptim_cmd = self.get_jpegoptim_command()?;

        jpegoptim_cmd.args(&args);

        let cancel_callback = Arc::new(|| {
            log::info!("CANCELLED JPEG");
        });

        let executor = self.executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .command(jpegoptim_cmd)
            .with_cancel_support(
                vec![image_id.to_string(), batch_id.to_string()],
                Some(cancel_callback),
            )
            .build()?;

        let result = executor.spawn_and_wait().await?;

        if !result.success() {
            return Err(String::from("Failed to convert to jpeg."));
        }

        Ok(())
    }

    async fn compress_modern_image(
        &mut self,
        input: &str,
        format: &str,
        svg_scale: Option<f32>,
        lossless: Option<bool>,
        quality: u8,
        image_id: &str,
        batch_id: Option<&str>,
        strip_metadata: Option<bool>,
        svg_config: Option<SvgConfig>,
        dimensions: Option<(f64, f64)>,
        transforms: Option<&MediaTransformHistory>,
        watermark: Option<&VideoWatermarkConfig>,
    ) -> Result<ImageCompressionResult, String> {
        let work = self.workspace()?;
        let cancel_ids = vec![
            image_id.to_string(),
            batch_id.unwrap_or(image_id).to_string(),
        ];
        let ext = super::image_codecs::extension(input);
        if format == "jxl"
            && matches!(ext.as_str(), "jpg" | "jpeg")
            && lossless.unwrap_or(true)
            && dimensions.is_none()
            && transforms.is_none()
            && watermark.is_none()
            && get_image_orientation(input).is_none()
        {
            let output_filename = format!("{image_id}.jxl");
            let output = self.assets_dir.join(&output_filename);
            super::image_codecs::transcode_jpeg_opt(
                self.app.as_ref(),
                input,
                output.to_str().unwrap(),
                strip_metadata.unwrap_or(true),
                self.owner_window.as_deref(),
                &cancel_ids,
            )
            .await?;
            return Ok(ImageCompressionResult {
                image_id: image_id.to_string(),
                file_name: output_filename,
                file_path: output.to_string_lossy().into_owned(),
                file_metadata: Some(get_file_metadata(output.to_str().unwrap())?),
                is_target_size_reached: None,
            });
        }
        let decoded = if super::image_codecs::is_modern(&ext) {
            super::image_codecs::decoded_png_opt(
                self.app.as_ref(),
                input,
                self.owner_window.as_deref(),
                &cancel_ids,
            )
                .await?
        } else if ext == "svg" {
            let path = work.0.join("source.png");
            self.convert_svg_to_raster_img(
                input,
                path.to_str().ok_or("Invalid cache path")?,
                "png",
                svg_scale,
            )?;
            path
        } else if ext == "avif" {
            let path = work.0.join("source.png");
            self.decode_avif_to_png(input, path.to_str().ok_or("Invalid cache path")?)
                .await?;
            path
        } else if ext == "gif" {
            return Err("Converting GIF to JPEG XL or HEIC/HEIF is not supported yet; export a still image first".into());
        } else {
            PathBuf::from(input)
        };
        let decoded_str = decoded.to_str().ok_or("Invalid image path")?;
        super::image_codecs::validate_png_output(&decoded, format)?;
        if !super::image_codecs::is_modern(format) {
            return Box::pin(self.compress_image_with_prepared_source(
                decoded_str,
                None,
                format,
                svg_scale,
                lossless,
                quality,
                image_id,
                batch_id,
                strip_metadata,
                svg_config,
                dimensions,
                transforms,
                watermark,
            ))
            .await;
        }
        // Normalize all supported raster sources to lossless PNG, never recompress the source
        // JPEG/WebP at the requested output quality before the final encode.
        let orientation = get_image_orientation(decoded_str);
        let normalized = work.0.join("normalized.png");
        let profile = {
            let mut decoder = ImageReader::open(&decoded)
                .map_err(|e| e.to_string())?
                .with_guessed_format()
                .map_err(|e| e.to_string())?
                .into_decoder()
                .map_err(|e| e.to_string())?;
            let profile = decoder.icc_profile().map_err(|e| e.to_string())?;
            let exif = if !strip_metadata.unwrap_or(true) {
                let mut exif = decoder.exif_metadata().map_err(|e| e.to_string())?;
                if let Some(data) = &mut exif {
                    let _ = image::metadata::Orientation::remove_from_exif_chunk(data);
                }
                exif
            } else {
                None
            };
            let mut pixels =
                image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
            if let Some(orientation) = orientation {
                pixels.apply_orientation(orientation);
            }
            let mut encoder = image::codecs::png::PngEncoder::new(
                fs::File::create(&normalized).map_err(|e| e.to_string())?,
            );
            if let Some(profile) = &profile {
                encoder
                    .set_icc_profile(profile.clone())
                    .map_err(|e| e.to_string())?;
            }
            if let Some(exif) = exif {
                encoder.set_exif_metadata(exif).map_err(|e| e.to_string())?;
            }
            pixels
                .write_with_encoder(encoder)
                .map_err(|e| e.to_string())?;
            profile
        };
        super::image_codecs::preserve_png_color(&decoded, &normalized)?;
        let transformed = work.0.join("transformed.png");
        let source = if dimensions.is_some() || transforms.is_some() || watermark.is_some() {
            self.apply_spatial_transformations(
                normalized.to_str().unwrap(),
                transformed.to_str().unwrap(),
                dimensions,
                transforms,
                watermark,
                image_id,
            )
            .await?;
            if let Some(profile) = profile {
                super::compression_job::check()?;
                let pixels = image::open(&transformed).map_err(|e| e.to_string())?;
                let mut encoder = image::codecs::png::PngEncoder::new(
                    fs::File::create(&transformed).map_err(|e| e.to_string())?,
                );
                encoder
                    .set_icc_profile(profile)
                    .map_err(|e| e.to_string())?;
                pixels
                    .write_with_encoder(encoder)
                    .map_err(|e| e.to_string())?;
            }
            super::image_codecs::preserve_png_color(&normalized, &transformed)?;
            if !strip_metadata.unwrap_or(true) {
                self.copy_image_metadata(
                    ImageContainer::Png,
                    normalized.to_str().unwrap(),
                    transformed.to_str().unwrap(),
                )?;
            }
            &transformed
        } else {
            &normalized
        };
        let output_filename = format!("{image_id}.{format}");
        let output = self.assets_dir.join(&output_filename);
        super::image_codecs::encode_opt(
            self.app.as_ref(),
            source.to_str().unwrap(),
            output.to_str().unwrap(),
            format,
            quality,
            lossless.unwrap_or(true),
            self.owner_window.as_deref(),
            &cancel_ids,
        )
        .await?;
        Ok(ImageCompressionResult {
            image_id: image_id.to_string(),
            file_name: output_filename,
            file_path: output.to_string_lossy().into_owned(),
            file_metadata: Some(get_file_metadata(output.to_str().unwrap())?),
            is_target_size_reached: None,
        })
    }

    async fn compress_webp(
        &mut self,
        input_path: &str,
        output_path: &str,
        is_lossless: bool,
        quality: u8,
    ) -> Result<(), String> {
        encode_webp_file(input_path, output_path, is_lossless, quality)
    }

    async fn compress_avif(
        &self,
        input_path: &str,
        output_path: &str,
        quality: u8,
    ) -> Result<(), String> {
        // Intermediate files may carry another format's extension, so detect it from content
        let img = ImageReader::open(input_path)
            .and_then(|reader| reader.with_guessed_format())
            .map_err(|e| e.to_string())?
            .decode()
            .map_err(|e| e.to_string())?;

        let width = img.width();
        let height = img.height();
        let rgba: Vec<u8> = img.to_rgba8().into_raw();

        let file = fs::File::create(output_path).map_err(|e| e.to_string())?;
        let mut writer = BufWriter::new(file);
        // speed: 1 (slowest, smallest) - 10 (fastest)
        let encoder = image::codecs::avif::AvifEncoder::new_with_speed_quality(
            &mut writer,
            6,
            quality.clamp(1, 100),
        );
        encoder
            .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;

        Ok(())
    }

    /// The image crate can't decode avif, so let ffmpeg decode it to png first
    pub(crate) async fn decode_avif_to_png(&self, input_path: &str, output_path: &str) -> Result<(), String> {
        // ffmpeg exposes the avif alpha plane as a second stream, so merge it back when present
        let with_alpha = vec![
            "-i",
            input_path,
            "-filter_complex",
            "[0:v:0][0:v:1]alphamerge",
            "-frames:v",
            "1",
            "-y",
            output_path,
        ];
        let without_alpha = vec!["-i", input_path, "-frames:v", "1", "-y", output_path];

        for cmd_args in [with_alpha, without_alpha] {
            let ffmpeg = self.ffmpeg_new()?.with_owner_window_opt(self.owner_window.as_deref());
            let mut ffmpeg_cmd = ffmpeg.get_ffmpeg_command()?;
            ffmpeg_cmd.args(&cmd_args);

            let executor = self.executor_builder()
                .owner_window_opt(self.owner_window.as_deref())
                .command(ffmpeg_cmd)
                .build()?;

            if executor.spawn_and_wait().await?.success() && Path::new(output_path).exists() {
                return Ok(());
            }
        }

        Err(String::from("Failed to decode avif image."))
    }

    async fn compress_gif(
        &mut self,
        input_path: &str,
        output_path: &str,
        image_id: &str,
        batch_id: &str,
        is_lossless: bool,
        quality: u8,
        dimensions: Option<(f64, f64)>,
    ) -> Result<(), String> {
        let output_path_str = output_path.to_string();

        let gifski_quality = if is_lossless {
            100 // No support for true lossless, we'll just compress into highest quality
        } else {
            quality.clamp(1, 100)
        };

        let quality_str = gifski_quality.to_string();

        let mut args = vec!["-Q", &quality_str];

        let width_string: String = if dimensions.is_some() {
            let (w, _) = dimensions.unwrap();
            (w.round() as u32).to_string()
        } else {
            String::from("")
        };

        if width_string.len() > 0 {
            args.extend_from_slice(&["-W", &width_string]);
        }

        args.extend_from_slice(&["-o", &output_path_str, input_path]);

        log::info!("[image] gifski command: {:?}", args);

        let mut gifski_cmd = self.get_gifski_command()?;

        gifski_cmd.args(&args);

        let cancel_callback = Arc::new(|| {
            log::info!("CANCELLED GIF");
        });

        let executor = self.executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .command(gifski_cmd)
            .with_cancel_support(
                vec![image_id.to_string(), batch_id.to_string()],
                Some(cancel_callback),
            )
            .build()?;

        let result = executor.spawn_and_wait().await?;

        if !result.success() {
            return Err(String::from("gifski failed"));
        }

        Ok(())
    }

    async fn compress_svg(&mut self, input_path: &str, output_path: &str) -> Result<(), String> {
        let svg_content =
            svgcleaner::cleaner::load_file(input_path).map_err(|err| err.to_string())?;

        let tree = usvg::Tree::from_str(&svg_content, &usvg::Options::default())
            .map_err(|err| err.to_string())?;
        let normalized_svg = tree.to_string(&usvg::WriteOptions::default());

        let mut doc =
            svgcleaner::cleaner::parse_data(&normalized_svg, &svgcleaner::ParseOptions::default())
                .map_err(|err| err.to_string())?;

        svgcleaner::cleaner::clean_doc(
            &mut doc,
            &svgcleaner::CleaningOptions {
                remove_unused_defs: true,
                resolve_use: false,
                ungroup_groups: false,
                ungroup_defs: false,
                group_by_style: false,
                merge_gradients: false,
                remove_title: true,
                remove_desc: true,
                remove_metadata: true,
                remove_dupl_linear_gradients: true,
                remove_dupl_radial_gradients: true,
                remove_dupl_fe_gaussian_blur: true,
                remove_invalid_stops: true,
                remove_invisible_elements: true,
                remove_version: true,
                remove_unreferenced_ids: true,
                trim_ids: true,
                remove_xmlns_xlink_attribute: true,
                remove_needless_attributes: true,
                remove_gradient_attributes: true,
                remove_default_attributes: true,
                join_style_attributes: svgcleaner::StyleJoinMode::All,
                apply_transform_to_shapes: true,
                apply_transform_to_paths: true,
                apply_transform_to_gradients: true,
                paths_to_relative: true,
                convert_shapes: false,
                convert_segments: false,
                remove_unused_segments: false,
                coordinates_precision: 2,
                properties_precision: 2,
                paths_coordinates_precision: 2,
                transforms_precision: 2,
                remove_text_attributes: false,
                remove_unused_coordinates: false,
                regroup_gradient_stops: false,
            },
            &svgcleaner::WriteOptions::default(),
        )
        .map_err(|err| err.to_string())?;

        svgcleaner::cleaner::save_file(&doc.to_string().into_bytes(), output_path)
            .map_err(|err| err.to_string())?;

        Ok(())
    }

    /// Both the packaged CLI and the development worker are tracked children.
    async fn convert_raster_to_svg_img(
        &self,
        input_path: &str,
        output_path: &str,
        svg_config: Option<SvgConfig>,
        image_id: &str,
        batch_id: &str,
    ) -> Result<(), String> {
        super::compression_job::check()?;
        let config = svg_config.unwrap_or_default();
        let cmd = if let Ok(mut cmd) = self.tool_command("vtracer") {
            let preset = if config.is_bw.unwrap_or(false) {
                "bw"
            } else {
                "poster"
            };
            let config = trace_config(&config);
            cmd.args([
                "-i",
                input_path,
                "-o",
                output_path,
                "--preset",
                preset,
                "--filter_speckle",
                &config.filter_speckle.to_string(),
                "--color_precision",
                &config.color_precision.to_string(),
                "--gradient_step",
                &config.layer_difference.to_string(),
                "--corner_threshold",
                &config.corner_threshold.to_string(),
                "--segment_length",
                &config.length_threshold.to_string(),
                "--splice_threshold",
                &config.splice_threshold.to_string(),
            ]);
            cmd
        } else {
            svg_worker_command(input_path, output_path, &config)?
        };
        let result = self
            .executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .command(cmd)
            .with_cancel_support(vec![image_id.to_owned(), batch_id.to_owned()], None)
            .build()?
            .spawn_and_wait()
            .await?;
        if !result.success() {
            return Err(format!(
                "vtracer failed to convert image to SVG (exit {})",
                result.code()
            ));
        }
        Ok(())
    }

    pub fn convert_svg_to_raster_img(
        &self,
        input_path: &str,
        output_path: &str,
        output_format: &str,
        scale_factor: Option<f32>,
    ) -> Result<(), String> {
        let svg_data = fs::read(input_path).map_err(|err| err.to_string())?;
        let svg_string = std::str::from_utf8(&svg_data).map_err(|err| err.to_string())?;

        let tree = usvg::Tree::from_str(svg_string, &usvg::Options::default())
            .map_err(|err| err.to_string())?;

        let pixmap_size = tree.size().to_int_size();

        let scale_factor = scale_factor.unwrap_or(2.0);
        let scaled_width = (pixmap_size.width() as f32 * scale_factor) as u32;
        let scaled_height = (pixmap_size.height() as f32 * scale_factor) as u32;

        let mut pixmap =
            tiny_skia::Pixmap::new(scaled_width, scaled_height).ok_or("Failed to create pixmap")?;

        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale_factor, scale_factor),
            &mut pixmap.as_mut(),
        );

        match output_format {
            "png" => {
                pixmap
                    .save_png(&output_path)
                    .map_err(|err| err.to_string())?;
            }
            "jpg" | "jpeg" => {
                let rgba_data = pixmap.data();
                let mut rgb_data = Vec::with_capacity((scaled_width * scaled_height * 3) as usize);

                for pixel in rgba_data.chunks(4) {
                    let r = pixel[0];
                    let g = pixel[1];
                    let b = pixel[2];
                    let a = pixel[3] as f32 / 255.0;

                    // Composite over black background (0, 0, 0)
                    let r_composite = (r as f32 * a) as u8;
                    let g_composite = (g as f32 * a) as u8;
                    let b_composite = (b as f32 * a) as u8;

                    rgb_data.push(r_composite);
                    rgb_data.push(g_composite);
                    rgb_data.push(b_composite);
                }

                let file = fs::File::create(&output_path).map_err(|e| e.to_string())?;
                let mut writer = BufWriter::new(file);
                let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 100);
                encoder
                    .write_image(
                        &rgb_data,
                        scaled_width,
                        scaled_height,
                        image::ExtendedColorType::Rgb8,
                    )
                    .map_err(|err| err.to_string())?;
            }
            "webp" => {
                let encoder = webp::Encoder::from_rgba(pixmap.data(), scaled_width, scaled_height);
                let webp_data = encoder.encode_lossless();

                fs::write(&output_path, webp_data.to_vec()).map_err(|err| err.to_string())?;
            }
            _ => return Err(format!("Unsupported output format: {}", output_format)),
        }

        Ok(())
    }

    fn render_svg_tree_to_raster_img(
        tree: &usvg::Tree,
        output_path: &str,
        output_format: &str,
        scale_factor: Option<f32>,
    ) -> Result<(), String> {
        let pixmap_size = tree.size().to_int_size();

        let scale_factor = scale_factor.unwrap_or(2.0);
        let scaled_width = ((pixmap_size.width() as f32 * scale_factor).round() as u32).max(1);
        let scaled_height = ((pixmap_size.height() as f32 * scale_factor).round() as u32).max(1);

        let mut pixmap =
            tiny_skia::Pixmap::new(scaled_width, scaled_height).ok_or("Failed to create pixmap")?;

        resvg::render(
            tree,
            tiny_skia::Transform::from_scale(scale_factor, scale_factor),
            &mut pixmap.as_mut(),
        );

        match output_format {
            "png" => {
                pixmap
                    .save_png(&output_path)
                    .map_err(|err| err.to_string())?;
            }
            "jpg" | "jpeg" => {
                let rgba_data = pixmap.data();
                let mut rgb_data = Vec::with_capacity((scaled_width * scaled_height * 3) as usize);

                for pixel in rgba_data.chunks(4) {
                    let r = pixel[0];
                    let g = pixel[1];
                    let b = pixel[2];
                    let a = pixel[3] as f32 / 255.0;

                    // Composite over black background (0, 0, 0)
                    let r_composite = (r as f32 * a) as u8;
                    let g_composite = (g as f32 * a) as u8;
                    let b_composite = (b as f32 * a) as u8;

                    rgb_data.push(r_composite);
                    rgb_data.push(g_composite);
                    rgb_data.push(b_composite);
                }

                let file = fs::File::create(&output_path).map_err(|e| e.to_string())?;
                let mut writer = BufWriter::new(file);
                let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 100);
                encoder
                    .write_image(
                        &rgb_data,
                        scaled_width,
                        scaled_height,
                        image::ExtendedColorType::Rgb8,
                    )
                    .map_err(|err| err.to_string())?;
            }
            "webp" => {
                let encoder = webp::Encoder::from_rgba(pixmap.data(), scaled_width, scaled_height);
                let webp_data = encoder.encode_lossless();

                fs::write(&output_path, webp_data.to_vec()).map_err(|err| err.to_string())?;
            }
            _ => return Err(format!("Unsupported output format: {}", output_format)),
        }

        Ok(())
    }

    /// Rasterizes an SVG watermark to PNG at a crisp bounded resolution (`1024..=2048` longer side)
    /// so small icons stay sharp without exploding memory on giant artboards.
    pub(crate) fn rasterize_svg_watermark_png(
        &self,
        input_path: &str,
        output_path: &str,
    ) -> Result<(), String> {
        let svg_data = fs::read(input_path).map_err(|err| err.to_string())?;
        let tree = usvg::Tree::from_data(&svg_data, &usvg::Options::default())
            .map_err(|err| err.to_string())?;
        let pixmap_size = tree.size().to_int_size();
        let scale_factor = svg_watermark_scale_factor(pixmap_size.width(), pixmap_size.height());
        Self::render_svg_tree_to_raster_img(&tree, output_path, "png", Some(scale_factor))
    }

    pub async fn convert_image_via_ffmpeg(
        &self,
        input_path: &str,
        output_path: &str,
        output_format: &str,
        quality: u8,
    ) -> Result<(), String> {
        if !PathBuf::from(input_path).exists() {
            return Err(String::from("Input image file does not exist."));
        }

        if output_format.eq_ignore_ascii_case("webp") {
            return encode_webp_file(input_path, output_path, false, quality);
        }

        let mut cmd_args: Vec<String> = Vec::new();

        cmd_args.push("-i".to_string());
        cmd_args.push(input_path.to_string());

        let output_format_lower = output_format.to_lowercase();
        match output_format_lower.as_str() {
            "jpg" | "jpeg" => {
                let jpeg_qscale = (((100 - quality) as f32 / 99.0) * 9.0 + 1.0).round() as u32;
                cmd_args.push("-q:v".to_string()); // 1-31 scale (lower is better) but we'll interpolate between 1-10 only
                cmd_args.push(jpeg_qscale.to_string());
                cmd_args.push("-filter_complex".to_string());
                cmd_args.push(
                    "color=black:s=1x1[bg];[bg][0:v]scale2ref[bg][img];[bg][img]overlay[out]"
                        .to_string(),
                );
                cmd_args.push("-map".to_string());
                cmd_args.push("[out]".to_string());
                cmd_args.push("-frames:v".to_string());
                cmd_args.push("1".to_string());
            }
            "png" => {
                let compression_level = (((quality as f32 - 1.0) / 99.0 * 4.0) + 5.0).round() as u8;
                cmd_args.push("-compression_level".to_string());
                cmd_args.push(compression_level.to_string()); // 0-9 (higher is better) but we'll interpolate between 4-9 only
                cmd_args.push("-pred".to_string());
                cmd_args.push("mixed".to_string());
            }
            _ => {
                return Err("Unsupported output format".to_string());
            }
        }

        cmd_args.push("-map_metadata".to_string());
        cmd_args.push("-1".to_string());

        cmd_args.push("-y".to_string());
        cmd_args.push(output_path.to_string());

        log::info!("[ffmpeg-image] conversion command: {:?}", cmd_args);

        let ffmpeg = self.ffmpeg_new()?.with_owner_window_opt(self.owner_window.as_deref());
        let mut ffmpeg_cmd = ffmpeg.get_ffmpeg_command()?;

        ffmpeg_cmd.args(&cmd_args);

        let conversion_id = format!("img_convert_{}", nanoid!());

        let executor = self.executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .command(ffmpeg_cmd)
            .with_cancel_support(vec![conversion_id], None)
            .build()?;

        let result = executor.spawn_and_wait().await?;

        if !result.success() {
            return Err(String::from("FFmpeg conversion failed"));
        }

        if !PathBuf::from(output_path).exists() {
            return Err(String::from("Output file was not created"));
        }

        let output_metadata = get_file_metadata(&output_path)?;
        if output_metadata.size == 0 {
            return Err(String::from("Output file is empty"));
        }

        Ok(())
    }

    fn copy_image_metadata(
        &self,
        container: ImageContainer,
        src: &str,
        dst: &str,
    ) -> Result<(), String> {
        match container {
            ImageContainer::Png => {
                let src_bytes = fs::read(src).map_err(|err| err.to_string())?;
                let dst_bytes = fs::read(dst).map_err(|err| err.to_string())?;

                let src_png =
                    Png::from_bytes(Bytes::from(src_bytes)).map_err(|err| err.to_string())?;
                let mut dst_png =
                    Png::from_bytes(Bytes::from(dst_bytes)).map_err(|err| err.to_string())?;

                let metadata_kinds = [b"tEXt", b"zTXt", b"iTXt", b"iCCP", b"eXIf"];
                let mut chunks_to_keep: Vec<PngChunk> = Vec::new();

                for chunk in dst_png.chunks() {
                    let kind = chunk.kind();
                    let is_metadata = metadata_kinds.iter().any(|&mk| kind == *mk);
                    if !is_metadata {
                        chunks_to_keep.push(chunk.clone());
                    }
                }

                dst_png.chunks_mut().clear();
                for chunk in chunks_to_keep {
                    dst_png.chunks_mut().push(chunk);
                }

                for chunk in src_png.chunks() {
                    let kind = chunk.kind();
                    if kind == *b"tEXt"
                        || kind == *b"zTXt"
                        || kind == *b"iTXt"
                        || kind == *b"iCCP"
                        || kind == *b"eXIf"
                    {
                        dst_png
                            .chunks_mut()
                            .insert(1, PngChunk::new(kind, chunk.contents().clone()));
                    }
                }

                let encoded_bytes = dst_png.encoder().bytes();
                fs::write(dst, encoded_bytes).map_err(|err| err.to_string())?;
            }
            ImageContainer::Jpeg => {
                let src_bytes = fs::read(src).map_err(|err| err.to_string())?;
                let dst_bytes = fs::read(dst).map_err(|err| err.to_string())?;

                let src_jpeg =
                    Jpeg::from_bytes(Bytes::from(src_bytes)).map_err(|err| err.to_string())?;
                let mut dst_jpeg =
                    Jpeg::from_bytes(Bytes::from(dst_bytes)).map_err(|err| err.to_string())?;

                for segment in src_jpeg.segments() {
                    let marker = segment.marker();
                    if (0xE0..=0xEF).contains(&marker) || marker == 0xFE {
                        dst_jpeg.segments_mut().insert(1, segment.clone());
                    }
                }

                fs::write(dst, dst_jpeg.encoder().bytes()).map_err(|err| err.to_string())?;
            }
        }

        Ok(())
    }

    /// Applies spatial transformations (crop, rotate, flip, scale) to an image using FFmpeg
    async fn apply_spatial_transformations(
        &self,
        input_path: &str,
        output_path: &str,
        dimensions: Option<(f64, f64)>,
        transform_history: Option<&MediaTransformHistory>,
        watermark: Option<&VideoWatermarkConfig>,
        image_id: &str,
    ) -> Result<(), String> {
        if !PathBuf::from(input_path).exists() {
            return Err(String::from("Input image file does not exist."));
        }

        let mut filters = build_transform_filters(transform_history, dimensions);

        // Palette images (e.g. pngquant output) can't go through the transform filters as-is, and
        // ffmpeg's automatic conversion picks a format without alpha, turning transparent pixels
        // opaque. Converting to rgba first keeps the transparency.
        let extension = Path::new(input_path)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_lowercase();
        let active_watermark = watermark.filter(|w| !w.image_path.trim().is_empty());
        if (!filters.is_empty() || active_watermark.is_some())
            && !["jpg", "jpeg", "gif"].contains(&extension.as_str())
        {
            let high_depth = ImageReader::open(input_path)
                .ok()
                .and_then(|reader| reader.with_guessed_format().ok())
                .and_then(|reader| reader.into_decoder().ok())
                .is_some_and(|decoder| {
                    decoder.color_type().bits_per_pixel()
                        / decoder.color_type().channel_count() as u16
                        > 8
                });
            filters.insert(
                0,
                if high_depth {
                    "format=rgba64le"
                } else {
                    "format=rgba"
                }
                .to_string(),
            );
        }
        let ffmpeg = self.ffmpeg_new()?.with_owner_window_opt(self.owner_window.as_deref());
        let prepared_watermark = if let Some(wm) = active_watermark {
            Some((ffmpeg.prepare_watermark_image(wm, image_id, true).await?, wm))
        } else {
            None
        };

        let mut cmd_args: Vec<String> = Vec::new();
        cmd_args.push("-i".to_string());
        cmd_args.push(input_path.to_string());

        if let Some(((ref wm_path, _, _), wm)) = prepared_watermark {
            cmd_args.push("-i".to_string());
            cmd_args.push(wm_path.clone());
            let mut static_wm = wm.clone();
            static_wm.is_dynamic = false;
            let base_chain = if filters.is_empty() {
                build_watermark_filter(
                    1,
                    "0:v:0",
                    "outv",
                    &static_wm,
                    WatermarkOverlayFormat::Rgb,
                    false,
                    None,
                )
            } else {
                format!(
                    "[0:v:0]{}[prewm];{}",
                    filters.join(","),
                    build_watermark_filter(
                        1,
                        "prewm",
                        "outv",
                        &static_wm,
                        WatermarkOverlayFormat::Rgb,
                        false,
                        None,
                    )
                )
            };
            cmd_args.push("-filter_complex".to_string());
            cmd_args.push(base_chain);
            cmd_args.push("-map".to_string());
            cmd_args.push("[outv]".to_string());
        } else {
            let filter_complex = filters.join(",");
            if !filter_complex.is_empty() {
                cmd_args.push("-vf".to_string());
                cmd_args.push(filter_complex);
            }
        }

        let out_ext = Path::new(output_path)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_lowercase();
        if matches!(out_ext.as_str(), "jpg" | "jpeg") {
            cmd_args.push("-q:v".to_string());
            cmd_args.push("1".to_string());
            cmd_args.push("-qmin".to_string());
            cmd_args.push("1".to_string());
        }

        cmd_args.push("-map_metadata".to_string());
        cmd_args.push("-1".to_string());

        cmd_args.push("-y".to_string());
        cmd_args.push(output_path.to_string());

        log::info!("[image-transform] FFmpeg command: {:?}", cmd_args);

        let mut ffmpeg_cmd = ffmpeg.get_ffmpeg_command()?;

        ffmpeg_cmd.args(&cmd_args);

        let executor = self.executor_builder()
            .owner_window_opt(self.owner_window.as_deref())
            .command(ffmpeg_cmd)
            .build()?;

        let result = executor.spawn_and_wait().await?;

        if !result.success() {
            return Err(String::from("FFmpeg transformation failed"));
        }

        if !PathBuf::from(output_path).exists() {
            return Err(String::from("Transformed output file was not created"));
        }

        let output_metadata = get_file_metadata(&output_path)?;
        if output_metadata.size == 0 {
            return Err(String::from("Transformed output file is empty"));
        }

        Ok(())
    }
}

#[cfg(test)]
mod target_size_tests {
    use super::interpolated_quality;

    #[test]
    fn interpolated_quality_aims_near_limit_and_stays_strictly_inside_bounds() {
        let q = interpolated_quality(40, 200_000, 95, 1_200_000, 500_000);
        assert!(q > 40 && q < 95);
        // Linear target 480k between 200k..1.2M (~28% into 55 -> ~55)
        assert!(q < 65);

        let high = interpolated_quality(40, 200_000, 95, 600_000, 500_000);
        assert!(high > 65 && high < 95);

        let degenerate = interpolated_quality(50, 400_000, 55, 300_000, 500_000);
        assert!(degenerate > 50 && degenerate < 55);
    }
}

fn svg_watermark_scale_factor(width: u32, height: u32) -> f32 {
    let longer = width.max(height).max(1) as f32;
    longer.clamp(1024.0, 2048.0) / longer
}

#[cfg(test)]
mod svg_watermark_scale_tests {
    #[test]
    fn svg_watermark_scale_factor_bounds_output_size() {
        assert!((super::svg_watermark_scale_factor(24, 24) - (1024.0 / 24.0)).abs() < 0.01);
        assert!((super::svg_watermark_scale_factor(1500, 1000) - 1.0).abs() < 0.001);
        assert!((super::svg_watermark_scale_factor(4096, 2048) - 0.5).abs() < 0.001);
    }
}

#[cfg(test)]
mod watermark_encode_tests {
    use super::*;
    use crate::core::domain::VideoWatermarkConfig;

    #[test]
    fn image_watermark_is_overlaid() {
        // Use the same stack size as a production image job. The default
        // Windows test thread stack is too small for nested debug decoders.
        crate::core::host::init_native_host();
        crate::core::host::runtime()
            .block_on(crate::core::host::spawn(check_watermark()))
            .expect("watermark worker failed");
    }

    async fn check_watermark() {
        let Ok(mut comp) = ImageCompressor::new_plain() else {
            return;
        };
        // Gate on the bundled tools being resolvable (dev bundle).
        match crate::core::ffmpeg::FFMPEG::new_plain() {
            Ok(f) if f.get_ffmpeg_command().is_ok() => {}
            _ => return,
        }
        let dir = std::env::temp_dir().join(format!(
            "compresso-wm-test-{}",
            nanoid::nanoid!()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("base.png");
        let logo = dir.join("logo.png");
        image::RgbImage::from_pixel(200, 120, image::Rgb([40u8, 80, 160]))
            .save(&base)
            .unwrap();
        image::RgbaImage::from_pixel(40, 40, image::Rgba([255u8, 0, 0, 255]))
            .save(&logo)
            .unwrap();
        let config = ImageCompressionConfig {
            hdr_jpeg_base_path: None,
            dynamic_range: None,
            image_id: "wm-test".into(),
            image_path: base.to_string_lossy().into_owned(),
            convert_to_extension: "png".into(),
            svg_scale_factor: None,
            is_lossless: Some(true),
            quality: 100,
            strip_metadata: Some(true),
            svg_config: None,
            dimensions: None,
            transform_history: None,
            watermark: Some(VideoWatermarkConfig {
                image_path: logo.to_string_lossy().into_owned(),
                x: 0.0,
                y: 0.0,
                width: 0.25,
                opacity: 100.0,
                saturation: 100.0,
                is_dynamic: false,
                dynamic_mode: None,
                dynamic_interval: None,
                dynamic_speed: None,
                dynamic_seed: None,
                dynamic_start_from_center: true,
                time_ranges: None,
                dynamic_bounds: None,
            }),
            target_size: None,
        };
        let result = comp
            .compress_image_config(&config, Some("wm-test-batch"))
            .await
            .expect("watermark encode");
        let out = image::open(&result.file_path)
            .expect("output opens")
            .to_rgba8();
        let corner = out.get_pixel(10, 10);
        assert!(
            corner[0] > 200 && corner[1] < 60 && corner[2] < 60,
            "expected red watermark at corner, got {corner:?}"
        );
        let far = out.get_pixel(190, 110);
        assert!(
            far[2] > 100 && far[0] < 100,
            "expected blue base far from watermark, got {far:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    use crate::core::{batch, compression_job, host};

    #[test]
    fn svg_worker_round_trip() {
        if let Some(result) = run_svg_worker() {
            return result.unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("test image.png");
        let output = dir.path().join("test output.svg");
        image::RgbImage::from_fn(64, 64, |x, _| {
            image::Rgb([if x < 32 { 255 } else { 0 }, 0, 0])
        })
        .save(&input)
        .unwrap();
        let result = svg_worker_command(
            input.to_str().unwrap(),
            output.to_str().unwrap(),
            &SvgConfig::default(),
        )
        .unwrap()
        .output()
        .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(fs::read_to_string(output).unwrap().contains("<path"));
    }

    #[tokio::test]
    async fn cancel_active_svg_trace_and_clean_scratch() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("large.jpg");
        image::RgbImage::from_fn(1536, 1024, |x, y| {
            image::Rgb([(x * y) as u8, (x ^ y) as u8, (x + y) as u8])
        })
        .save(&input)
        .unwrap();
        let app = AppHandle::new();
        let id = nanoid!();
        let token = Arc::new(AtomicBool::new(false));
        let _guard = batch::watch_batch(&app, &id, token.clone());
        let task = compression_job::run(dir.path().into(), id.clone(), token, async {
            let encoder = ImageCompressor::new(&app)?;
            let output = encoder.assets_dir.join("partial.svg");
            fs::write(&output, "<svg>").unwrap();
            encoder
                .convert_raster_to_svg_img(
                    input.to_str().unwrap(),
                    output.to_str().unwrap(),
                    None,
                    "svg-image",
                    &id,
                )
                .await?;
            Err::<ImageCompressionResult, _>("trace finished before cancellation".to_string())
        });
        tokio::pin!(task);
        tokio::select! {
            result = &mut task => panic!("trace ended early: {result:?}"),
            _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {
                host::trigger_cancel(std::slice::from_ref(&id));
            }
        }
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), task)
            .await
            .unwrap();
        assert!(matches!(result, Err(ref e) if e == "CANCELLED"));
        assert!(input.is_file());
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }

    #[tokio::test]
    async fn cancel_active_png_encoder_and_remove_its_output() {
        if crate::core::tool_bundle::resolve_tool_path("pngquant").is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.png");
        image::RgbImage::from_fn(512, 512, |x, y| image::Rgb([x as u8, y as u8, (x * y) as u8]))
            .save(&input).unwrap();
        let app = AppHandle::new();
        let id = nanoid!();
        let token = Arc::new(AtomicBool::new(false));
        let _guard = batch::watch_batch(&app, &id, token.clone());
        let task = compression_job::run(dir.path().into(), id.clone(), token, async {
            ImageCompressor::new(&app)?.compress_image(
                input.to_str().unwrap(), "png", None, Some(false), 50,
                &id, Some(&id), Some(true), None, None, None,
            ).await
        });
        tokio::pin!(task);
        // Poll through launch, then cancel while the codec is pending.
        tokio::select! {
            biased;
            result = &mut task => panic!("expected pending encoder, got {result:?}"),
            _ = std::future::ready(()) => host::trigger_cancel(std::slice::from_ref(&id)),
        }
        assert!(matches!(task.await, Err(ref e) if e == "CANCELLED"));
        assert!(input.is_file());
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }
}
