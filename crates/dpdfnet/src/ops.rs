use std::f32::consts::PI;

use super::weights::{Conv2dParams, GroupedLinearParams, SplitGruLayerParams};

#[inline]
pub fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

#[inline]
pub fn relu_inplace(data: &mut [f32]) {
    for v in data.iter_mut() {
        if *v < 0.0 {
            *v = 0.0;
        }
    }
}

pub fn make_vorbis_window(n_fft: usize) -> Vec<f32> {
    let mut win = Vec::with_capacity(n_fft);
    let nf = n_fft as f32;
    for idx in 0..n_fft {
        let s = (PI * ((idx as f32) + 0.5) / nf).sin();
        win.push((0.5 * PI * s * s).sin());
    }
    win
}

/// General NCHW Conv2d (B=1) supporting groups, asymmetric stride, and horizontal padding.
/// Note vertical padding is always 0 because temporal causality is handled via prepended history.
pub fn conv2d_nchw(
    input: &[f32],
    h_in: usize,
    w_in: usize,
    p: &Conv2dParams,
    stride_h: usize,
    stride_w: usize,
    pad_w: usize,
) -> (Vec<f32>, usize, usize) {
    let h_out = (h_in - p.kh) / stride_h + 1;
    let w_out = (w_in + 2 * pad_w - p.kw) / stride_w + 1;
    let mut out = vec![0.0_f32; p.out_ch * h_out * w_out];

    let in_per_group = p.in_ch / p.groups;
    let out_per_group = p.out_ch / p.groups;
    let has_bias = !p.bias.is_empty();

    if p.kh == 1 && p.kw == 1 && stride_h == 1 && stride_w == 1 && pad_w == 0 {
        let spatial = h_out * w_out;
        for g in 0..p.groups {
            let ic_base = g * in_per_group;
            let oc_base = g * out_per_group;
            for oc_local in 0..out_per_group {
                let oc = oc_base + oc_local;
                let dst = &mut out[oc * spatial..(oc + 1) * spatial];
                if has_bias {
                    dst.fill(p.bias[oc]);
                }
                for ic_local in 0..in_per_group {
                    let w = p.weight[oc * in_per_group + ic_local];
                    let ic = ic_base + ic_local;
                    let src = &input[ic * spatial..(ic + 1) * spatial];
                    for (dst_val, &src_val) in dst.iter_mut().zip(src.iter()) {
                        *dst_val += src_val * w;
                    }
                }
            }
        }
        return (out, h_out, w_out);
    }

    for oc in 0..p.out_ch {
        let g = oc / out_per_group;
        let ic_base = g * in_per_group;
        let bias = if has_bias { p.bias[oc] } else { 0.0 };
        let oc_off = oc * h_out * w_out;
        if has_bias {
            out[oc_off..oc_off + h_out * w_out].fill(bias);
        }

        for ic_local in 0..in_per_group {
            let ic = ic_base + ic_local;
            let ic_off = ic * h_in * w_in;
            let w_off = (oc * in_per_group + ic_local) * p.kh * p.kw;
            for kh_i in 0..p.kh {
                for kw_i in 0..p.kw {
                    let weight = p.weight[w_off + kh_i * p.kw + kw_i];
                    for oh in 0..h_out {
                        let ih = oh * stride_h + kh_i;
                        let in_row = ic_off + ih * w_in;
                        let out_row = oc_off + oh * w_out;
                        for ow in 0..w_out {
                            let iw = (ow * stride_w + kw_i) as isize - (pad_w as isize);
                            if iw >= 0 && (iw as usize) < w_in {
                                out[out_row + ow] += input[in_row + (iw as usize)] * weight;
                            }
                        }
                    }
                }
            }
        }
    }

    (out, h_out, w_out)
}

/// Depthwise ConvTranspose2d(64, 64, (1, 6), stride=(1, 2), padding=(0, 2), groups=64, bias=false).
pub fn subpixel_deconv_1x6_s12_p02(
    input: &[f32],
    channels: usize,
    h: usize,
    w_in: usize,
    weight: &[f32],
) -> (Vec<f32>, usize) {
    let w_out = w_in * 2;
    let mut out = vec![0.0_f32; channels * h * w_out];

    for c in 0..channels {
        let w_c = &weight[c * 6..(c + 1) * 6];
        let in_c = &input[c * h * w_in..(c + 1) * h * w_in];
        let out_c = &mut out[c * h * w_out..(c + 1) * h * w_out];

        for row in 0..h {
            let in_row = &in_c[row * w_in..(row + 1) * w_in];
            let out_row = &mut out_c[row * w_out..(row + 1) * w_out];
            for (iw, &x) in in_row.iter().enumerate() {
                let base_y = (iw * 2) as isize - 2;
                for (k, &wk) in w_c.iter().enumerate() {
                    let ow = base_y + (k as isize);
                    if ow >= 0 && (ow as usize) < w_out {
                        out_row[ow as usize] += x * wk;
                    }
                }
            }
        }
    }

    (out, w_out)
}

pub fn grouped_linear(input: &[f32], rows: usize, p: &GroupedLinearParams) -> Vec<f32> {
    let total_in = p.groups * p.c_in;
    let total_out = p.groups * p.c_out;
    debug_assert_eq!(input.len(), rows * total_in);

    let mut out = vec![0.0_f32; rows * total_out];
    for r in 0..rows {
        let x_row = &input[r * total_in..(r + 1) * total_in];
        let y_row = &mut out[r * total_out..(r + 1) * total_out];
        y_row.copy_from_slice(&p.bias);

        for g in 0..p.groups {
            let xg = &x_row[g * p.c_in..(g + 1) * p.c_in];
            let yg = &mut y_row[g * p.c_out..(g + 1) * p.c_out];
            let wg = &p.weight[g * p.c_in * p.c_out..(g + 1) * p.c_in * p.c_out];

            for ci in 0..p.c_in {
                let xv = xg[ci];
                let w_slice = &wg[ci * p.c_out..(ci + 1) * p.c_out];
                for co in 0..p.c_out {
                    yg[co] += xv * w_slice[co];
                }
            }
        }
    }

    out
}

#[inline]
fn linear_256_to_768(x: &[f32], weight: &[f32], bias: &[f32], out: &mut [f32]) {
    out.copy_from_slice(bias);
    for (k, &xk) in x.iter().enumerate() {
        let w_row = &weight[k * 768..(k + 1) * 768];
        for (o, &w) in out.iter_mut().zip(w_row.iter()) {
            *o += xk * w;
        }
    }
}

pub fn split_gru(
    input: &[f32],
    t_steps: usize,
    h_state: &mut [f32],
    layers: &[SplitGruLayerParams],
) -> Vec<f32> {
    const H: usize = 256;
    debug_assert_eq!(input.len(), t_steps * H);
    debug_assert_eq!(h_state.len(), layers.len() * H);

    let mut cur = input.to_vec();
    let mut gx_all = vec![0.0_f32; t_steps * 3 * H];
    let mut gh = vec![0.0_f32; 3 * H];
    let mut next_cur = vec![0.0_f32; t_steps * H];

    for (layer_idx, layer) in layers.iter().enumerate() {
        for t in 0..t_steps {
            linear_256_to_768(
                &cur[t * H..(t + 1) * H],
                &layer.weight_ih,
                &layer.bias_ih,
                &mut gx_all[t * 3 * H..(t + 1) * 3 * H],
            );
        }

        let h = &mut h_state[layer_idx * H..(layer_idx + 1) * H];
        for t in 0..t_steps {
            linear_256_to_768(h, &layer.weight_hh, &layer.bias_hh, &mut gh);
            let gx = &gx_all[t * 3 * H..(t + 1) * 3 * H];
            for i in 0..H {
                let r = sigmoid(gx[i] + gh[i]);
                let z = sigmoid(gx[H + i] + gh[H + i]);
                let n_g = (gx[2 * H + i] + r * gh[2 * H + i]).tanh();
                let next_h = (h[i] - n_g) * z + n_g;
                h[i] = next_h;
                next_cur[t * H + i] = next_h;
            }
        }
        cur.copy_from_slice(&next_cur);
    }

    cur
}

/// `[T, K] @ [K, N]` row-major matrix multiplication
pub fn matmul_tkn(a: &[f32], b: &[f32], t: usize, k: usize, n: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; t * n];
    for row in 0..t {
        let a_row = &a[row * k..(row + 1) * k];
        let o_row = &mut out[row * n..(row + 1) * n];
        for ki in 0..k {
            let av = a_row[ki];
            let b_row = &b[ki * n..(ki + 1) * n];
            for col in 0..n {
                o_row[col] += av * b_row[col];
            }
        }
    }
    out
}
