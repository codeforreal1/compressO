pub mod ops;
pub mod weights;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use weights::{Conv2dParams, DpdfNetWeights};

const N_FFT: usize = 320;
const HOP: usize = 160;
const FREQ_BINS: usize = 161;
const ERB_BINS: usize = 32;
const DF_BINS: usize = 96;
const DF_ORDER: usize = 5;
const HIDDEN: usize = 256;
const CHUNK_T: usize = 10;
const LOOKAHEAD_SAMPLES: usize = 480;

const EMA_A: f32 = 0.98;
const EMA_ONE_MINUS_A: f32 = 0.02;
const INV_N_FFT: f32 = 1.0 / 320.0; // 0.003125
const DB_SCALE: f32 = 10.0 / std::f32::consts::LN_10;

struct StreamState {
    erb_st: [f32; ERB_BINS],
    spec_st: [f32; DF_BINS],
    stft_tail: [f32; HOP],
    ola_tail: [f32; HOP],
    /// [1, 2, 32]
    erb_c0_buf: Vec<f32>,
    /// [2, 2, 96]
    df_c0_buf: Vec<f32>,
    /// [1, 256]
    h_enc: Vec<f32>,
    /// [2, 256]
    h_erb: Vec<f32>,
    /// [2, 256]
    h_df: Vec<f32>,
    /// [64, 4, 96]
    df_convp_buf: Vec<f32>,
    /// [2, 161, 2]
    mask_spec_buf: Vec<f32>,
    /// [2, 96, 5, 2]
    coefs_buf: Vec<f32>,
    /// [4, 161, 2]
    df_spec_buf: Vec<f32>,
}

impl StreamState {
    fn new(w: &DpdfNetWeights) -> Self {
        let mut erb_st = [0.0_f32; ERB_BINS];
        erb_st.copy_from_slice(&w.erb_norm_init);
        let mut spec_st = [0.0_f32; DF_BINS];
        spec_st.copy_from_slice(&w.spec_norm_init);

        Self {
            erb_st,
            spec_st,
            stft_tail: [0.0_f32; HOP],
            ola_tail: [0.0_f32; HOP],
            erb_c0_buf: vec![0.0_f32; 2 * ERB_BINS],
            df_c0_buf: vec![0.0_f32; 2 * 2 * DF_BINS],
            h_enc: vec![0.0_f32; HIDDEN],
            h_erb: vec![0.0_f32; 2 * HIDDEN],
            h_df: vec![0.0_f32; 2 * HIDDEN],
            df_convp_buf: vec![0.0_f32; 64 * 4 * DF_BINS],
            mask_spec_buf: vec![0.0_f32; 2 * FREQ_BINS * 2],
            coefs_buf: vec![0.0_f32; 2 * DF_BINS * DF_ORDER * 2],
            df_spec_buf: vec![0.0_f32; 4 * FREQ_BINS * 2],
        }
    }
}

pub struct DpdfNetDenoiser {
    weights: Arc<DpdfNetWeights>,
    vorbis_win: Vec<f32>,
    r2c: Arc<dyn RealToComplex<f32>>,
    c2r: Arc<dyn ComplexToReal<f32>>,
}

impl DpdfNetDenoiser {
    pub fn new() -> Result<Self, String> {
        let weights = weights::load_weights()?;
        let mut planner = RealFftPlanner::<f32>::new();
        let r2c = planner.plan_fft_forward(N_FFT);
        let c2r = planner.plan_fft_inverse(N_FFT);
        Ok(Self {
            weights,
            vorbis_win: ops::make_vorbis_window(N_FFT),
            r2c,
            c2r,
        })
    }

    /// Denoise 16 kHz mono PCM in `[-1.0, 1.0]` with exact 480-sample (30 ms) lookahead
    /// compensation so speech stays in zero-sample lip-sync alignment with video.
    pub fn denoise_16k(
        &self,
        pcm16k: &[f32],
        cancel_flag: Option<&AtomicBool>,
    ) -> Result<Vec<f32>, String> {
        let mut input = pcm16k;
        let mut output = Vec::with_capacity(input.len());
        self.denoise_chunks(
            input.len(),
            cancel_flag,
            |buf| {
                buf.copy_from_slice(&input[..buf.len()]);
                input = &input[buf.len()..];
                Ok(())
            },
            |buf| {
                output.extend_from_slice(buf);
                Ok(())
            },
        )?;
        Ok(output)
    }

    /// Process one recording in bounded memory. Each call starts independent
    /// recurrent state. Only immutable FFT plans and model parameters are shared.
    pub fn denoise_chunks(
        &self,
        samples: usize,
        cancel: Option<&AtomicBool>,
        mut read: impl FnMut(&mut [f32]) -> Result<(), String>,
        mut write: impl FnMut(&[f32]) -> Result<(), String>,
    ) -> Result<(), String> {
        const STEP: usize = CHUNK_T * HOP;
        const DELAY: usize = 2 * HOP + LOOKAHEAD_SAMPLES;
        let check = || {
            if cancel.is_some_and(|f| f.load(Ordering::Acquire)) {
                Err("CANCELLED".to_owned())
            } else {
                Ok(())
            }
        };
        check()?;
        if samples == 0 {
            return Ok(());
        }
        let end = samples.checked_add(DELAY).ok_or("Recording too long")?;
        let mut state = StreamState::new(&self.weights);
        let mut previous = [0.0; 2 * STEP];
        let mut input = [0.0; STEP];
        for start in (0..end).step_by(STEP) {
            check()?;
            let count = samples.saturating_sub(start).min(STEP);
            input.fill(0.0);
            if count > 0 {
                read(&mut input[..count])?;
            }
            if start == 0 {
                for (dst, src) in state.stft_tail.iter_mut().zip(input[1..=HOP].iter().rev()) {
                    *dst = *src;
                }
            }
            // Reflect after the zero lookahead just like the reference padding.
            // The flush block may reflect into either of the two preceding blocks.
            let padded = samples + LOOKAHEAD_SAMPLES;
            for i in padded.saturating_sub(start)..STEP {
                let src = reflect_index(padded, (start + i) as isize);
                if src < samples {
                    input[i] = if src < start {
                        previous[2 * STEP - (start - src)]
                    } else {
                        input[src - start]
                    };
                }
            }
            check()?;
            let block = self.step_chunk(&input, CHUNK_T, &mut state)?;
            check()?;
            write(&block[DELAY.saturating_sub(start)..(end - start).min(STEP)])?;
            previous.copy_within(STEP.., 0);
            previous[STEP..].copy_from_slice(&input);
        }
        check()
    }

    #[cfg(test)]
    fn original_whole_track(
        &self,
        pcm16k: &[f32],
        cancel_flag: Option<&AtomicBool>,
    ) -> Result<Vec<f32>, String> {
        if pcm16k.is_empty() {
            return Ok(Vec::new());
        }

        // Append 480 trailing zero samples so lookahead frames flush cleanly (`ui.py` parity),
        // then pad (160 left reflect, 480 + CHUNK_T * 160 right reflect) like `streamer.py`.
        let mut with_lookahead = Vec::with_capacity(pcm16k.len() + LOOKAHEAD_SAMPLES);
        with_lookahead.extend_from_slice(pcm16k);
        with_lookahead.resize(pcm16k.len() + LOOKAHEAD_SAMPLES, 0.0);

        let left_pad = HOP;
        let right_pad = LOOKAHEAD_SAMPLES + CHUNK_T * HOP;
        let padded = reflect_pad_1d(&with_lookahead, left_pad, right_pad);

        let mut state = StreamState::new(&self.weights);
        state.stft_tail.copy_from_slice(&padded[..HOP]);

        let total_avail = padded.len() - HOP;
        let step_samples = CHUNK_T * HOP;
        let n_chunks = total_avail / step_samples;
        let mut all_out = Vec::with_capacity(n_chunks * step_samples);

        for chunk_idx in 0..n_chunks {
            if cancel_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
                return Err("CANCELLED".to_string());
            }
            let start = HOP + chunk_idx * step_samples;
            let chunk_in = &padded[start..start + step_samples];
            let chunk_out = self.step_chunk(chunk_in, CHUNK_T, &mut state)?;
            all_out.extend_from_slice(&chunk_out);
        }

        // `streamer.py` strips 320 STFT/OLA samples; `ui.py` strips the remaining 480 lookahead samples.
        let total_offset = 320 + LOOKAHEAD_SAMPLES;
        let mut out = vec![0.0_f32; pcm16k.len()];
        if all_out.len() > total_offset {
            let copy_len = (all_out.len() - total_offset).min(pcm16k.len());
            out[..copy_len].copy_from_slice(&all_out[total_offset..total_offset + copy_len]);
        }
        Ok(out)
    }

    fn step_chunk(
        &self,
        pcm_chunk: &[f32],
        t_steps: usize,
        state: &mut StreamState,
    ) -> Result<Vec<f32>, String> {
        let w = &self.weights;
        debug_assert_eq!(pcm_chunk.len(), t_steps * HOP);

        let mut stft_buf = Vec::with_capacity(HOP + pcm_chunk.len());
        stft_buf.extend_from_slice(&state.stft_tail);
        stft_buf.extend_from_slice(pcm_chunk);
        state
            .stft_tail
            .copy_from_slice(&pcm_chunk[pcm_chunk.len() - HOP..]);

        let mut frame = vec![0.0_f32; N_FFT];
        let mut fft_out = self.r2c.make_output_vec();
        let mut fft_scratch = self.r2c.make_scratch_vec();

        // [T, 161, 2]
        let mut spec_scaled = vec![0.0_f32; t_steps * FREQ_BINS * 2];
        // [T, 161]
        let mut pwr = vec![0.0_f32; t_steps * FREQ_BINS];

        for t in 0..t_steps {
            let base = t * HOP;
            for i in 0..N_FFT {
                frame[i] = stft_buf[base + i] * self.vorbis_win[i];
            }
            self.r2c
                .process_with_scratch(&mut frame, &mut fft_out, &mut fft_scratch)
                .map_err(|e| format!("DPDFNet rfft failed: {e}"))?;

            let spec_t = &mut spec_scaled[t * FREQ_BINS * 2..(t + 1) * FREQ_BINS * 2];
            let pwr_t = &mut pwr[t * FREQ_BINS..(t + 1) * FREQ_BINS];
            for (f, c) in fft_out.iter().enumerate() {
                let re = c.re * INV_N_FFT;
                let im = c.im * INV_N_FFT;
                spec_t[f * 2] = re;
                spec_t[f * 2 + 1] = im;
                pwr_t[f] = re * re + im * im;
            }
        }

        let erb_band = ops::matmul_tkn(&pwr, &w.erb_fb, t_steps, FREQ_BINS, ERB_BINS);
        let mut erb_feat = vec![0.0_f32; t_steps * ERB_BINS];
        // NCHW [2, T, 96]
        let mut spec_feat = vec![0.0_f32; 2 * t_steps * DF_BINS];

        for t in 0..t_steps {
            for b in 0..ERB_BINS {
                let erb_raw = (erb_band[t * ERB_BINS + b] + 1e-10_f32).ln() * DB_SCALE;
                state.erb_st[b] = state.erb_st[b] * EMA_A + erb_raw * EMA_ONE_MINUS_A;
                erb_feat[t * ERB_BINS + b] = (erb_raw - state.erb_st[b]) * 0.025_f32;
            }

            let pwr_t = &pwr[t * FREQ_BINS..];
            let spec_t = &spec_scaled[t * FREQ_BINS * 2..];
            for f in 0..DF_BINS {
                let mag = pwr_t[f].sqrt();
                state.spec_st[f] = state.spec_st[f] * EMA_A + mag * EMA_ONE_MINUS_A;
                let div = 1.0_f32 / (state.spec_st[f] + 1e-12_f32).sqrt();
                spec_feat[t * DF_BINS + f] = spec_t[f * 2] * div;
                spec_feat[t_steps * DF_BINS + t * DF_BINS + f] = spec_t[f * 2 + 1] * div;
            }
        }

        // ERB Conv Encoder
        let erb_h = t_steps + 2;
        let mut erb_in = vec![0.0_f32; erb_h * ERB_BINS];
        erb_in[..2 * ERB_BINS].copy_from_slice(&state.erb_c0_buf);
        erb_in[2 * ERB_BINS..].copy_from_slice(&erb_feat);
        state
            .erb_c0_buf
            .copy_from_slice(&erb_in[t_steps * ERB_BINS..(t_steps + 2) * ERB_BINS]);

        let (mut e0, _, _) = ops::conv2d_nchw(&erb_in, erb_h, ERB_BINS, &w.erb_conv0, 1, 1, 1);
        ops::relu_inplace(&mut e0);
        let e1 = run_dw_pw(&e0, t_steps, 32, &w.erb_conv1_dw, &w.erb_conv1_pw, 2);
        let e2 = run_dw_pw(&e1, t_steps, 16, &w.erb_conv2_dw, &w.erb_conv2_pw, 2);
        let e3 = run_dw_pw(&e2, t_steps, 8, &w.erb_conv3_dw, &w.erb_conv3_pw, 1);

        // DF Conv Encoder: [2, T+2, 96]
        let mut df_in = vec![0.0_f32; 2 * erb_h * DF_BINS];
        for ch in 0..2 {
            let dst = &mut df_in[ch * erb_h * DF_BINS..(ch + 1) * erb_h * DF_BINS];
            dst[..2 * DF_BINS]
                .copy_from_slice(&state.df_c0_buf[ch * 2 * DF_BINS..(ch + 1) * 2 * DF_BINS]);
            dst[2 * DF_BINS..]
                .copy_from_slice(&spec_feat[ch * t_steps * DF_BINS..(ch + 1) * t_steps * DF_BINS]);
            state.df_c0_buf[ch * 2 * DF_BINS..(ch + 1) * 2 * DF_BINS]
                .copy_from_slice(&dst[t_steps * DF_BINS..(t_steps + 2) * DF_BINS]);
        }

        let (mut c0, _, _) = ops::conv2d_nchw(&df_in, erb_h, DF_BINS, &w.df_conv0, 1, 1, 1);
        ops::relu_inplace(&mut c0);
        let c1 = run_dw_pw(&c0, t_steps, DF_BINS, &w.df_conv1_dw, &w.df_conv1_pw, 2);

        // Permute NCHW [64, T, W] -> [T, W, 64] for cemb & emb
        let c1_flat = permute_chw_to_hwc(&c1, 64, t_steps, 48);
        let mut cemb = ops::grouped_linear(&c1_flat, t_steps, &w.df_fc_emb);
        ops::relu_inplace(&mut cemb);

        let emb = permute_chw_to_hwc(&e3, 64, t_steps, 8);
        let mut comb = vec![0.0_f32; t_steps * 1024];
        for t in 0..t_steps {
            comb[t * 1024..t * 1024 + 512].copy_from_slice(&emb[t * 512..(t + 1) * 512]);
            comb[t * 1024 + 512..(t + 1) * 1024].copy_from_slice(&cemb[t * 512..(t + 1) * 512]);
        }

        let mut enc_in = ops::grouped_linear(&comb, t_steps, &w.enc_lin_in);
        ops::relu_inplace(&mut enc_in);
        let enc_out = ops::split_gru(&enc_in, t_steps, &mut state.h_enc, &w.enc_gru);
        let mut lsnr_emb = ops::grouped_linear(&enc_out, t_steps, &w.enc_lin_out);
        ops::relu_inplace(&mut lsnr_emb);

        // ERB Decoder
        let mut erb_gin = ops::grouped_linear(&lsnr_emb, t_steps, &w.erb_lin_in);
        ops::relu_inplace(&mut erb_gin);
        let erb_gout = ops::split_gru(&erb_gin, t_steps, &mut state.h_erb, &w.erb_gru);
        let mut erb_emb = ops::grouped_linear(&erb_gout, t_steps, &w.erb_lin_out);
        ops::relu_inplace(&mut erb_emb);

        let d3_in = permute_hwc_to_chw(&erb_emb, t_steps, 8, 64);
        let (mut p3, _, _) = ops::conv2d_nchw(&e3, t_steps, 8, &w.conv3p, 1, 1, 0);
        relu_add_inplace(&mut p3, &d3_in);
        let d3 = run_dw_pw(&p3, t_steps, 8, &w.convt3_dw, &w.convt3_pw, 1);

        let (mut p2, _, _) = ops::conv2d_nchw(&e2, t_steps, 8, &w.conv2p, 1, 1, 0);
        relu_add_inplace(&mut p2, &d3);
        let (de2, _) =
            ops::subpixel_deconv_1x6_s12_p02(&p2, 64, t_steps, 8, &w.convt2_deconv.weight);
        let (mut d2, _, _) = ops::conv2d_nchw(&de2, t_steps, 16, &w.convt2_pw, 1, 1, 0);
        ops::relu_inplace(&mut d2);

        let (mut p1, _, _) = ops::conv2d_nchw(&e1, t_steps, 16, &w.conv1p, 1, 1, 0);
        relu_add_inplace(&mut p1, &d2);
        let (de1, _) =
            ops::subpixel_deconv_1x6_s12_p02(&p1, 64, t_steps, 16, &w.convt1_deconv.weight);
        let (mut d1, _, _) = ops::conv2d_nchw(&de1, t_steps, 32, &w.convt1_pw, 1, 1, 0);
        ops::relu_inplace(&mut d1);

        let (mut p0, _, _) = ops::conv2d_nchw(&e0, t_steps, 32, &w.conv0p, 1, 1, 0);
        relu_add_inplace(&mut p0, &d1);
        let (mut m_erb, _, _) = ops::conv2d_nchw(&p0, t_steps, 32, &w.conv0_out, 1, 1, 1);
        for v in m_erb.iter_mut() {
            *v = ops::sigmoid(*v);
        }

        let mask = ops::matmul_tkn(&m_erb, &w.erb_inv_fb, t_steps, ERB_BINS, FREQ_BINS);

        let mut spec_masked = vec![0.0_f32; t_steps * FREQ_BINS * 2];
        for t in 0..t_steps {
            let src = if t < 2 {
                &state.mask_spec_buf[t * FREQ_BINS * 2..(t + 1) * FREQ_BINS * 2]
            } else {
                &spec_scaled[(t - 2) * FREQ_BINS * 2..(t - 1) * FREQ_BINS * 2]
            };
            let dst = &mut spec_masked[t * FREQ_BINS * 2..(t + 1) * FREQ_BINS * 2];
            let m = &mask[t * FREQ_BINS..(t + 1) * FREQ_BINS];
            for f in 0..FREQ_BINS {
                dst[f * 2] = src[f * 2] * m[f];
                dst[f * 2 + 1] = src[f * 2 + 1] * m[f];
            }
        }
        update_ring_2(
            &mut state.mask_spec_buf,
            &spec_scaled,
            t_steps,
            FREQ_BINS * 2,
        );

        // DF Decoder
        let mut df_gin = ops::grouped_linear(&lsnr_emb, t_steps, &w.df_lin_in);
        ops::relu_inplace(&mut df_gin);
        let df_gout = ops::split_gru(&df_gin, t_steps, &mut state.h_df, &w.df_gru);
        let skip = ops::grouped_linear(&lsnr_emb, t_steps, &w.df_skip);
        let mut df_hidden = vec![0.0_f32; df_gout.len()];
        for i in 0..df_gout.len() {
            df_hidden[i] = df_gout[i] + skip[i];
        }
        let mut df_fc = ops::grouped_linear(&df_hidden, t_steps, &w.df_out);
        for v in df_fc.iter_mut() {
            *v = v.tanh();
        }

        // df_convp over [64, T+4, 96]
        let convp_h = t_steps + 4;
        let mut convp_in = vec![0.0_f32; 64 * convp_h * DF_BINS];
        for ch in 0..64 {
            let dst = &mut convp_in[ch * convp_h * DF_BINS..(ch + 1) * convp_h * DF_BINS];
            dst[..4 * DF_BINS]
                .copy_from_slice(&state.df_convp_buf[ch * 4 * DF_BINS..(ch + 1) * 4 * DF_BINS]);
            dst[4 * DF_BINS..]
                .copy_from_slice(&c0[ch * t_steps * DF_BINS..(ch + 1) * t_steps * DF_BINS]);
            state.df_convp_buf[ch * 4 * DF_BINS..(ch + 1) * 4 * DF_BINS]
                .copy_from_slice(&dst[t_steps * DF_BINS..(t_steps + 4) * DF_BINS]);
        }

        let (cp1, _, _) = ops::conv2d_nchw(&convp_in, convp_h, DF_BINS, &w.df_convp1, 1, 1, 0);
        let (mut cp2, _, _) = ops::conv2d_nchw(&cp1, t_steps, DF_BINS, &w.df_convp2, 1, 1, 0);
        ops::relu_inplace(&mut cp2);
        let convp = permute_chw_to_hwc(&cp2, 10, t_steps, DF_BINS);

        let coef_stride = DF_BINS * DF_ORDER * 2;
        let mut coefs_cur = vec![0.0_f32; t_steps * coef_stride];
        for i in 0..coefs_cur.len() {
            coefs_cur[i] = df_fc[i] + convp[i];
        }

        let mut coefs_del = vec![0.0_f32; t_steps * coef_stride];
        if t_steps >= 2 {
            coefs_del[..2 * coef_stride].copy_from_slice(&state.coefs_buf);
            coefs_del[2 * coef_stride..].copy_from_slice(&coefs_cur[..(t_steps - 2) * coef_stride]);
            state
                .coefs_buf
                .copy_from_slice(&coefs_cur[(t_steps - 2) * coef_stride..]);
        } else {
            coefs_del[..t_steps * coef_stride]
                .copy_from_slice(&state.coefs_buf[..t_steps * coef_stride]);
            let rem = 2 - t_steps;
            state.coefs_buf.copy_within(t_steps * coef_stride.., 0);
            state.coefs_buf[rem * coef_stride..].copy_from_slice(&coefs_cur);
        }

        // Complex 5-tap DF FIR over [T+4, 161, 2]
        let spec_frame_stride = FREQ_BINS * 2;
        let mut df_spec_cat = vec![0.0_f32; (t_steps + 4) * spec_frame_stride];
        df_spec_cat[..4 * spec_frame_stride].copy_from_slice(&state.df_spec_buf);
        df_spec_cat[4 * spec_frame_stride..].copy_from_slice(&spec_masked);
        state
            .df_spec_buf
            .copy_from_slice(&df_spec_cat[t_steps * spec_frame_stride..]);

        // Inverse STFT + Vorbis window + overlap-add
        let mut out_pcm = vec![0.0_f32; (t_steps + 1) * HOP];
        out_pcm[..HOP].copy_from_slice(&state.ola_tail);

        let mut c_in = self.c2r.make_input_vec();
        let mut td_out = self.c2r.make_output_vec();
        let mut ifft_scratch = self.c2r.make_scratch_vec();

        for t in 0..t_steps {
            let coef_t = &coefs_del[t * coef_stride..];
            for f in 0..DF_BINS {
                let mut out_r = 0.0_f32;
                let mut out_i = 0.0_f32;
                let cf = &coef_t[f * DF_ORDER * 2..];
                for tap in 0..DF_ORDER {
                    let s_off = (t + tap) * spec_frame_stride + f * 2;
                    let sr = df_spec_cat[s_off];
                    let si = df_spec_cat[s_off + 1];
                    let cr = cf[tap * 2];
                    let ci = cf[tap * 2 + 1];
                    out_r += sr * cr - si * ci;
                    out_i += sr * ci + si * cr;
                }
                c_in[f].re = out_r * 320.0;
                c_in[f].im = out_i * 320.0;
            }
            let high_off = (t + 2) * spec_frame_stride;
            for f in DF_BINS..FREQ_BINS {
                c_in[f].re = df_spec_cat[high_off + f * 2] * 320.0;
                c_in[f].im = df_spec_cat[high_off + f * 2 + 1] * 320.0;
            }
            // realfft requires strictly zero imaginary parts on DC and Nyquist bins
            c_in[0].im = 0.0;
            c_in[FREQ_BINS - 1].im = 0.0;

            self.c2r
                .process_with_scratch(&mut c_in, &mut td_out, &mut ifft_scratch)
                .map_err(|e| format!("DPDFNet irfft failed: {e}"))?;

            let ola_dst = &mut out_pcm[t * HOP..t * HOP + N_FFT];
            for i in 0..N_FFT {
                ola_dst[i] += td_out[i] * INV_N_FFT * self.vorbis_win[i];
            }
        }

        state.ola_tail.copy_from_slice(&out_pcm[t_steps * HOP..]);
        out_pcm.truncate(t_steps * HOP);
        Ok(out_pcm)
    }
}

fn run_dw_pw(
    input: &[f32],
    h: usize,
    w: usize,
    dw: &Conv2dParams,
    pw: &Conv2dParams,
    stride_w: usize,
) -> Vec<f32> {
    let (dw_out, h1, w1) = ops::conv2d_nchw(input, h, w, dw, 1, stride_w, 1);
    let (mut pw_out, _, _) = ops::conv2d_nchw(&dw_out, h1, w1, pw, 1, 1, 0);
    ops::relu_inplace(&mut pw_out);
    pw_out
}

fn relu_add_inplace(a: &mut [f32], b: &[f32]) {
    for (dst, &rhs) in a.iter_mut().zip(b.iter()) {
        *dst = dst.max(0.0) + rhs;
    }
}

fn permute_chw_to_hwc(src: &[f32], c: usize, h: usize, w: usize) -> Vec<f32> {
    let mut dst = vec![0.0_f32; h * w * c];
    let hw = h * w;
    for ch in 0..c {
        let ch_off = ch * hw;
        for pos in 0..hw {
            dst[pos * c + ch] = src[ch_off + pos];
        }
    }
    dst
}

fn permute_hwc_to_chw(src: &[f32], h: usize, w: usize, c: usize) -> Vec<f32> {
    let mut dst = vec![0.0_f32; c * h * w];
    let hw = h * w;
    for pos in 0..hw {
        let src_off = pos * c;
        for ch in 0..c {
            dst[ch * hw + pos] = src[src_off + ch];
        }
    }
    dst
}

fn update_ring_2(ring: &mut [f32], chunk: &[f32], t_steps: usize, frame_stride: usize) {
    if t_steps >= 2 {
        ring.copy_from_slice(&chunk[(t_steps - 2) * frame_stride..]);
    } else {
        ring.copy_within(frame_stride.., 0);
        ring[frame_stride..].copy_from_slice(chunk);
    }
}

/// Match `np.pad(x, (left, right), mode="reflect")` for arbitrary non-empty 1D signals,
/// clamping safely when `x` is shorter than `right`.
#[cfg(test)]
fn reflect_pad_1d(x: &[f32], left: usize, right: usize) -> Vec<f32> {
    let n = x.len();
    let mut out = Vec::with_capacity(left + n + right);
    for i in (1..=left).rev() {
        out.push(x[reflect_index(n, -(i as isize))]);
    }
    out.extend_from_slice(x);
    for i in 0..right {
        out.push(x[reflect_index(n, (n + i) as isize)]);
    }
    out
}

#[inline]
fn reflect_index(len: usize, mut idx: isize) -> usize {
    if len <= 1 {
        return 0;
    }
    let period = (len as isize - 1) * 2;
    idx = idx.rem_euclid(period);
    if idx >= len as isize {
        (period - idx) as usize
    } else {
        idx as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn synthetic_noisy_speech_16k(duration_s: f32) -> Vec<f32> {
        let n = (duration_s * 16000.0) as usize;
        let mut phase = 0.0_f32;
        let mut state: u64 = 42;
        let mut out = Vec::with_capacity(n);
        let mut max_voice = 0.0_f32;
        let mut raw_voice = Vec::with_capacity(n);
        let mut env = Vec::with_capacity(n);

        for i in 0..n {
            let t = (i as f32) / 16000.0;
            let gate = if (2.0 * PI * 0.6 * t).sin() > -0.1 {
                1.0
            } else {
                0.0
            };
            let mod_s = (2.0 * PI * 3.2 * t).sin();
            env.push(gate * (0.5 + 0.5 * mod_s * mod_s));

            let f0 = 140.0 + 25.0 * (2.0 * PI * 1.1 * t).sin();
            phase += 2.0 * PI * f0 / 16000.0;
            let mut v = 0.0_f32;
            for k in 1..10 {
                v += (1.0 / (k as f32)) * ((k as f32) * phase).sin();
            }
            if v.abs() > max_voice {
                max_voice = v.abs();
            }
            raw_voice.push(v);
        }

        for i in 0..n {
            // Simple Box-Muller deterministic noise
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let u1 = (((state >> 32) as f32) / (u32::MAX as f32)).max(1e-6);
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let u2 = ((state >> 32) as f32) / (u32::MAX as f32);
            let z = (-2.0 * u1.ln()).sqrt() * (2.0 * PI * u2).cos();
            let voice = (raw_voice[i] / max_voice) * 0.45 * env[i];
            let sample = (voice + z * 0.04).clamp(-0.99, 0.99);
            out.push(sample);
        }
        out
    }

    #[test]
    fn loads_weights_and_preserves_length_and_zero_delay() {
        let denoiser = DpdfNetDenoiser::new().expect("weights and FFT init must succeed");
        let noisy = synthetic_noisy_speech_16k(1.5);
        let clean = denoiser
            .denoise_16k(&noisy, None)
            .expect("denoising must succeed");
        assert_eq!(clean.len(), noisy.len());
        assert!(clean.iter().all(|v| v.is_finite()));

        // Verify zero-lag alignment between denoised speech and original signal
        let mut best_lag: isize = 0;
        let mut best_corr = f64::NEG_INFINITY;
        for lag in -640_isize..=640 {
            let mut corr = 0.0_f64;
            for (i, &sample) in noisy.iter().enumerate().take(noisy.len() - 1000).skip(1000) {
                let j = (i as isize + lag) as usize;
                corr += (sample as f64) * (clean[j] as f64);
            }
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }
        assert!(
            best_lag.abs() <= 4,
            "expected near-zero lag alignment, got lag={best_lag}"
        );
    }

    #[test]
    fn streaming_matches_reference_and_batch_state_is_independent() {
        let a = DpdfNetDenoiser::new().unwrap();
        let b = DpdfNetDenoiser::new().unwrap();
        assert!(Arc::ptr_eq(&a.weights, &b.weights));
        let input = synthetic_noisy_speech_16k(0.5);
        for len in [
            0, 1, 159, 160, 799, 800, 801, 1599, 1600, 1601, 2399, 2401, 4781,
        ] {
            assert_eq!(
                a.denoise_16k(&input[..len], None).unwrap(),
                b.original_whole_track(&input[..len], None).unwrap(),
                "samples={len}"
            );
        }
    }

    #[test]
    fn cancellation_between_chunks_stops_input_and_output() {
        let flag = AtomicBool::new(false);
        let mut reads = 0;
        let mut written = 0;
        let result = DpdfNetDenoiser::new().unwrap().denoise_chunks(
            160000,
            Some(&flag),
            |_| {
                reads += 1;
                Ok(())
            },
            |chunk| {
                written += chunk.len();
                flag.store(true, Ordering::Release);
                Ok(())
            },
        );
        assert_eq!(result.unwrap_err(), "CANCELLED");
        assert_eq!((reads, written), (1, 800));
    }

    #[test]
    fn cancellation_flag_aborts_cleanly() {
        let denoiser = DpdfNetDenoiser::new().unwrap();
        let noisy = synthetic_noisy_speech_16k(0.5);
        let cancel = AtomicBool::new(true);
        let err = denoiser.denoise_16k(&noisy, Some(&cancel)).unwrap_err();
        assert_eq!(err, "CANCELLED");
    }

    #[test]
    fn attenuates_noise_while_preserving_speech_energy() {
        let denoiser = DpdfNetDenoiser::new().unwrap();
        let noisy = synthetic_noisy_speech_16k(2.0);
        let clean = denoiser.denoise_16k(&noisy, None).unwrap();

        // In synthetic_noisy_speech_16k, frames where gate == 0 are pure Gaussian noise;
        // verify denoised RMS during noise-only pauses is substantially reduced.
        let mut noisy_pause_energy = 0.0_f64;
        let mut clean_pause_energy = 0.0_f64;
        let mut pause_samples = 0usize;
        for (i, (&n, &c)) in noisy.iter().zip(clean.iter()).enumerate() {
            let t = (i as f32) / 16000.0;
            if (2.0 * PI * 0.6 * t).sin() < -0.35 && i >= 1600 && i + 1600 < noisy.len() {
                noisy_pause_energy += (n as f64) * (n as f64);
                clean_pause_energy += (c as f64) * (c as f64);
                pause_samples += 1;
            }
        }
        assert!(pause_samples > 1000);
        let noise_reduction_db =
            10.0 * ((noisy_pause_energy + 1e-12) / (clean_pause_energy + 1e-12)).log10();
        assert!(
            noise_reduction_db > 10.0,
            "expected >10 dB noise attenuation during pauses, got {noise_reduction_db:.2} dB"
        );
    }
}
