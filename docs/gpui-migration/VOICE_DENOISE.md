# Denoise Voice

The audio and video pipelines share a cancellation flag across FFmpeg decoding, model inference and final encoding. Inference processes blocks of 100 ms of audio and checks for cancellation between blocks. This interval describes audio length. Wall-clock cancellation latency depends on the machine and process shutdown time.

Model weights load once per process. Each track gets independent inference state. Streaming keeps model buffers bounded, though temporary PCM and WAV files still use disk space proportional to recording length. The intermediate WAV has a 4 GiB size limit per track.

## Progress

For known durations, decoding and inference together receive 75% of the progress range for audio and 40% for video. Selected tracks share this range equally. Within each track, FFmpeg timestamps measure the first 10% and samples written measure the remaining 90%. Encoding uses output timestamps adjusted for playback speed. The indicator holds its highest value across retries and stops at 99% until completion. These weights approximate relative cost, so progress does not predict time remaining.

## Verification

Run from the repository root with the bundled tools available.

```sh
cd gpui-app
cargo test --locked --workspace
cargo run --locked --release -p compresso-dpdfnet --example benchmark
```

On macOS, bundled FFmpeg tests cancelled real jobs during each stage and checked for leftover partial files. The timing test checked markers after trimming at 0.8× and 1.25× playback speed, including reordered embedded tracks and an attached track. The tolerance was 55 ms. Model tests on all three platforms checked sample alignment, streamed output against the original implementation, cancellation and shared weights.

## Release-mode CPU benchmark

Each run processes 30 seconds of deterministic synthetic audio at 16 kHz. The benchmark creates a fresh denoiser per run, checks output length and finite samples, and reports the median inference time of three runs after one warm-up. Construction is timed separately.

| ARM64 environment | First construction | Subsequent construction | Median inference | Throughput |
| --- | ---: | ---: | ---: | ---: |
| macOS, Apple M4 Pro | 16.430 ms | 0.011–0.012 ms | 1.271 s | 23.60× real time |
| Windows VM | 38.893 ms | 0.026–0.042 ms | 1.452 s | 20.66× real time |
| Pop!_OS 24.04 VM | 20.614 ms | 0.016–0.022 ms | 1.348 s | 22.26× real time |

Measurements used standalone copies of the model crate with the same lockfile and stable Rust in release mode. They exclude FFmpeg, disk I/O and the UI. VM scheduling affects results. Native x64 throughput, full media processing on Windows and Linux, and perceived speech quality remain unverified.
