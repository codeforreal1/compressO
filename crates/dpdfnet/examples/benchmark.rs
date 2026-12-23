//! Run with cargo run --release -p compresso-dpdfnet --example benchmark
use compresso_dpdfnet::DpdfNetDenoiser;
use std::{hint::black_box, time::Instant};

fn main() {
    const RATE: usize = 16000;
    const SECONDS: usize = 30;
    let mut seed = 73u32;
    let pcm: Vec<_> = (0..RATE * SECONDS)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = seed as i32 as f32 / i32::MAX as f32;
            0.3 * (t * 880.0).sin() * (t * 9.0).sin() + 0.04 * noise
        })
        .collect();
    let mut times = Vec::new();
    for i in 0..4 {
        let start = Instant::now();
        let model = DpdfNetDenoiser::new().unwrap();
        let init = start.elapsed();
        let timer = Instant::now();
        let output = model.denoise_16k(black_box(&pcm), None).unwrap();
        let elapsed = timer.elapsed().as_secs_f64();
        assert_eq!(output.len(), pcm.len());
        assert!(output.iter().all(|v| v.is_finite()));
        if i > 0 {
            times.push(elapsed);
        }
        println!(
            "run={i} init_ms={:.3} inference_s={elapsed:.3}",
            init.as_secs_f64() * 1000.0
        );
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{} {} median_s={:.3} realtime={:.2}x",
        std::env::consts::OS,
        std::env::consts::ARCH,
        times[1],
        SECONDS as f64 / times[1]
    );
}
