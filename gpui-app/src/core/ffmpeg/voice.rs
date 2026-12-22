//! A single monotonic timeline across selected tracks, encoder passes and retries.
use super::{format_ffmpeg_duration, AppHandle, CustomEvents, VideoCompressionProgress};
use compresso_dpdfnet::DpdfNetDenoiser;
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};

pub(super) enum VoiceInput {
    Stream(usize),
    Filter(String),
}

pub(super) struct VoiceProgress {
    pub video_id: String,
    pub batch_id: String,
    pub cancelled: Arc<AtomicBool>,
    app: Option<AppHandle>,
    source_secs: f64,
    output_secs: f64,
    tracks: usize,
    voice_share: f64,
    last: AtomicU64,
}

impl VoiceProgress {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        app: Option<AppHandle>,
        video_id: &str,
        batch_id: &str,
        cancelled: Arc<AtomicBool>,
        source_secs: f64,
        speed: f64,
        tracks: usize,
        audio_only: bool,
    ) -> Self {
        Self {
            app,
            video_id: video_id.into(),
            batch_id: batch_id.into(),
            cancelled,
            source_secs,
            output_secs: source_secs / speed,
            tracks: tracks.max(1),
            // Audio-only encoding is typically much faster than video encoding.
            voice_share: if audio_only { 0.75 } else { 0.4 },
            last: AtomicU64::new(0),
        }
    }

    pub fn check(&self) -> Result<(), String> {
        if self.cancelled.load(Ordering::Acquire) {
            Err("CANCELLED".into())
        } else {
            Ok(())
        }
    }

    pub fn decode(&self, track: usize, seconds: f64) {
        if self.source_secs > 0.0 {
            self.track(track, 0.1 * (seconds / self.source_secs).min(1.0));
        }
    }

    fn track(&self, track: usize, fraction: f64) {
        self.report(self.voice_share * (track as f64 + fraction) / self.tracks as f64);
    }

    pub fn encode(&self, seconds: f64) {
        self.report(self.voice_share + (1.0 - self.voice_share) * seconds / self.output_secs);
    }

    fn report(&self, fraction: f64) {
        if self.output_secs <= 0.0 || self.check().is_err() {
            return;
        }
        // Limit events to tenths of a percent. Only job completion reports 100%.
        let tick = (fraction * 1000.0).min(990.0) as u64;
        if tick <= self.last.fetch_max(tick, Ordering::Relaxed) {
            return;
        }
        crate::core::host::emit_opt(
            self.app.as_ref(),
            CustomEvents::VideoCompressionProgress.as_ref(),
            VideoCompressionProgress {
                video_id: self.video_id.clone(),
                batch_id: self.batch_id.clone(),
                current_duration: format_ffmpeg_duration(self.output_secs * tick as f64 / 1000.0),
            },
        );
    }

    pub fn infer(&self, track: usize, pcm: &Path, wav: &Path) -> Result<(), String> {
        self.check()?;
        let file = File::open(pcm).map_err(|e| e.to_string())?;
        let bytes = file.metadata().map_err(|e| e.to_string())?.len();
        if bytes == 0 || bytes % 4 != 0 {
            return Err("Invalid decoded voice samples".into());
        }
        let mut input = BufReader::new(file);
        let mut output = wav_writer(wav, bytes, 16000)?;
        let samples = (bytes / 4) as usize;
        self.track(track, 0.1);
        self.check()?;
        let model = DpdfNetDenoiser::new()?;
        let mut completed = 0;
        let mut buffer = Vec::new();
        model.denoise_chunks(
            samples,
            Some(&self.cancelled),
            |chunk| {
                buffer.resize(chunk.len() * 4, 0);
                input.read_exact(&mut buffer).map_err(|e| e.to_string())?;
                for (sample, raw) in chunk.iter_mut().zip(buffer.as_chunks::<4>().0.iter()) {
                    *sample = f32::from_le_bytes(*raw);
                }
                Ok(())
            },
            |chunk| {
                for sample in chunk {
                    output
                        .write_all(&sample.to_le_bytes())
                        .map_err(|e| e.to_string())?;
                }
                completed += chunk.len();
                if completed < samples {
                    self.track(track, 0.1 + 0.9 * completed as f64 / samples as f64);
                }
                Ok(())
            },
        )?;
        output.flush().map_err(|e| e.to_string())?;
        self.track(track, 1.0);
        self.check()
    }
}

fn wav_writer(path: &Path, bytes: u64, sample_rate: u32) -> Result<BufWriter<File>, String> {
    let data_bytes = u32::try_from(bytes).map_err(|_| "Denoised audio exceeds WAV 4 GiB limit")?;
    let riff_size = data_bytes
        .checked_add(36)
        .ok_or_else(|| "Denoised audio exceeds WAV header limit".to_string())?;
    let byte_rate = sample_rate * 4;
    let file =
        File::create(path).map_err(|e| format!("Failed to create denoised WAV {path:?}: {e}"))?;
    let mut writer = BufWriter::new(file);
    writer
        .write_all(b"RIFF")
        .and_then(|_| writer.write_all(&riff_size.to_le_bytes()))
        .and_then(|_| writer.write_all(b"WAVEfmt "))
        .and_then(|_| writer.write_all(&16_u32.to_le_bytes()))
        // IEEE float (format tag 3), mono (1 ch), 32-bit float
        .and_then(|_| writer.write_all(&3_u16.to_le_bytes()))
        .and_then(|_| writer.write_all(&1_u16.to_le_bytes()))
        .and_then(|_| writer.write_all(&sample_rate.to_le_bytes()))
        .and_then(|_| writer.write_all(&byte_rate.to_le_bytes()))
        .and_then(|_| writer.write_all(&4_u16.to_le_bytes()))
        .and_then(|_| writer.write_all(&32_u16.to_le_bytes()))
        .and_then(|_| writer.write_all(b"data"))
        .and_then(|_| writer.write_all(&data_bytes.to_le_bytes()))
        .map_err(|e| format!("Failed to write denoised WAV header: {e}"))?;
    Ok(writer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_counts_tracks_once_and_stays_monotonic_on_retries() {
        let app = AppHandle::new();
        let id = nanoid::nanoid!();
        let progress = VoiceProgress::new(None, &id, "batch", Arc::default(), 10., 2., 2, false);
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let capture = events.clone();
        let listener = app.listen_any(
            CustomEvents::VideoCompressionProgress.as_ref(),
            move |evt| {
                let p: VideoCompressionProgress = serde_json::from_str(evt.payload()).unwrap();
                if p.video_id == id {
                    capture.lock().unwrap().push(
                        super::super::parse_ffmpeg_duration_secs(&p.current_duration).unwrap(),
                    );
                }
            },
        );
        progress.decode(0, 5.);
        progress.track(0, 1.);
        progress.decode(1, 10.);
        progress.track(1, 1.);
        progress.encode(2.5);
        progress.encode(0.1);
        progress.encode(5.1);
        progress.cancelled.store(true, Ordering::Release);
        progress.encode(5.2);
        app.unlisten(listener);
        assert_eq!(*events.lock().unwrap(), vec![0.05, 1., 1.1, 2., 3.5, 4.95]);
    }
}
