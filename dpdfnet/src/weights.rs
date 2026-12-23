use flate2::read::ZlibDecoder;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, OnceLock};

const WEIGHT_BYTES: &[u8] = include_bytes!("dpdfnet_baseline_qint8.dpdf");
const MAGIC: &[u8; 8] = b"DPDF0001";
const DTYPE_F32: u8 = 0;
const DTYPE_I8: u8 = 1;

static WEIGHTS_ONCE: OnceLock<Result<Arc<DpdfNetWeights>, String>> = OnceLock::new();

#[derive(Clone)]
pub struct Conv2dParams {
    pub out_ch: usize,
    pub in_ch: usize,
    pub kh: usize,
    pub kw: usize,
    pub groups: usize,
    pub weight: Vec<f32>,
    pub bias: Vec<f32>,
}

#[derive(Clone)]
pub struct GroupedLinearParams {
    pub groups: usize,
    pub c_in: usize,
    pub c_out: usize,
    /// Stored as [groups, c_in, c_out] so each [c_out] row is contiguous for SIMD saxpy.
    pub weight: Vec<f32>,
    pub bias: Vec<f32>,
}

#[derive(Clone)]
pub struct SplitGruLayerParams {
    /// [256, 768] pre-dequantized weights (`i8 * scale`), contiguous along 768 output channels.
    pub weight_ih: Vec<f32>,
    pub bias_ih: Vec<f32>,
    /// [256, 768] pre-dequantized weights (`i8 * scale`), contiguous along 768 output channels.
    pub weight_hh: Vec<f32>,
    pub bias_hh: Vec<f32>,
}

pub struct DpdfNetWeights {
    /// [161, 32] row-major
    pub erb_fb: Vec<f32>,
    /// [32, 161] row-major
    pub erb_inv_fb: Vec<f32>,
    /// [32]
    pub erb_norm_init: Vec<f32>,
    /// [96]
    pub spec_norm_init: Vec<f32>,

    pub erb_conv0: Conv2dParams,
    pub erb_conv1_dw: Conv2dParams,
    pub erb_conv1_pw: Conv2dParams,
    pub erb_conv2_dw: Conv2dParams,
    pub erb_conv2_pw: Conv2dParams,
    pub erb_conv3_dw: Conv2dParams,
    pub erb_conv3_pw: Conv2dParams,

    pub df_conv0: Conv2dParams,
    pub df_conv1_dw: Conv2dParams,
    pub df_conv1_pw: Conv2dParams,

    pub df_fc_emb: GroupedLinearParams,
    pub enc_lin_in: GroupedLinearParams,
    pub enc_lin_out: GroupedLinearParams,
    pub erb_lin_in: GroupedLinearParams,
    pub erb_lin_out: GroupedLinearParams,
    pub df_lin_in: GroupedLinearParams,
    pub df_skip: GroupedLinearParams,
    pub df_out: GroupedLinearParams,

    pub enc_gru: Vec<SplitGruLayerParams>,
    pub erb_gru: Vec<SplitGruLayerParams>,
    pub df_gru: Vec<SplitGruLayerParams>,

    pub conv3p: Conv2dParams,
    pub convt3_dw: Conv2dParams,
    pub convt3_pw: Conv2dParams,
    pub conv2p: Conv2dParams,
    pub convt2_deconv: Conv2dParams,
    pub convt2_pw: Conv2dParams,
    pub conv1p: Conv2dParams,
    pub convt1_deconv: Conv2dParams,
    pub convt1_pw: Conv2dParams,
    pub conv0p: Conv2dParams,
    pub conv0_out: Conv2dParams,

    pub df_convp1: Conv2dParams,
    pub df_convp2: Conv2dParams,
}

enum RawTensorData {
    F32(Vec<f32>),
    I8(Vec<i8>),
}

struct RawTensor {
    shape: Vec<usize>,
    data: RawTensorData,
}

pub fn load_weights() -> Result<Arc<DpdfNetWeights>, String> {
    WEIGHTS_ONCE
        .get_or_init(|| DpdfNetWeights::from_packed_bytes(WEIGHT_BYTES).map(Arc::new))
        .clone()
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| "DPDFNet weight offset overflow".to_string())?;
        if end > self.buf.len() {
            return Err("Unexpected EOF in DPDFNet weights".to_string());
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u16_le(&mut self) -> Result<u16, String> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32_le(&mut self) -> Result<u32, String> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

impl DpdfNetWeights {
    fn from_packed_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 44 || &bytes[..8] != MAGIC {
            return Err("Invalid DPDFNet weight pack header".to_string());
        }
        let raw_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        let expected_hash = &bytes[12..44];

        let mut decoder = ZlibDecoder::new(&bytes[44..]);
        let mut raw = Vec::with_capacity(raw_len);
        decoder
            .read_to_end(&mut raw)
            .map_err(|e| format!("Failed to decompress DPDFNet weights: {e}"))?;
        if raw.len() != raw_len {
            return Err(format!(
                "DPDFNet weight size mismatch: expected {raw_len}, got {}",
                raw.len()
            ));
        }

        let actual_hash = Sha256::digest(&raw);
        if actual_hash.as_slice() != expected_hash {
            return Err("DPDFNet weights SHA-256 verification failed".to_string());
        }

        let mut cur = Cursor { buf: &raw, pos: 0 };
        let count = cur.read_u32_le()? as usize;
        let mut map: HashMap<String, RawTensor> = HashMap::with_capacity(count);

        for _ in 0..count {
            let name_len = cur.read_u16_le()? as usize;
            let name = std::str::from_utf8(cur.read_bytes(name_len)?)
                .map_err(|e| format!("Invalid tensor name UTF-8: {e}"))?
                .to_string();
            let dtype = cur.read_u8()?;
            let ndim = cur.read_u8()? as usize;
            let mut shape = Vec::with_capacity(ndim);
            let mut elem_count: usize = 1;
            for _ in 0..ndim {
                let d = cur.read_u32_le()? as usize;
                shape.push(d);
                elem_count = elem_count
                    .checked_mul(d)
                    .ok_or_else(|| format!("Shape overflow for tensor {name}"))?;
            }
            let data_len = cur.read_u32_le()? as usize;
            let raw_data = cur.read_bytes(data_len)?;
            let data = match dtype {
                DTYPE_F32 => {
                    if data_len != elem_count * 4 {
                        return Err(format!("Byte length mismatch for f32 tensor {name}"));
                    }
                    let vals = raw_data
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .copied()
                        .map(f32::from_le_bytes)
                        .collect();
                    RawTensorData::F32(vals)
                }
                DTYPE_I8 => {
                    if data_len != elem_count {
                        return Err(format!("Byte length mismatch for i8 tensor {name}"));
                    }
                    let vals = raw_data.iter().map(|&b| b as i8).collect();
                    RawTensorData::I8(vals)
                }
                other => return Err(format!("Unknown tensor dtype {other} for {name}")),
            };
            map.insert(name, RawTensor { shape, data });
        }

        Ok(Self {
            erb_fb: take_f32(&mut map, "erb_fb", &[161, 32])?,
            erb_inv_fb: take_f32(&mut map, "erb_inv_fb", &[32, 161])?,
            erb_norm_init: take_f32(&mut map, "erb_norm_init", &[32])?,
            spec_norm_init: take_f32(&mut map, "spec_norm_init", &[96])?,

            erb_conv0: take_conv(
                &mut map,
                "erb_conv0.weight",
                Some("erb_conv0.bias"),
                [64, 1, 3, 3],
                1,
            )?,
            erb_conv1_dw: take_conv(&mut map, "erb_conv1_dw.weight", None, [64, 1, 1, 3], 64)?,
            erb_conv1_pw: take_conv(
                &mut map,
                "erb_conv1_pw.weight",
                Some("erb_conv1_pw.bias"),
                [64, 64, 1, 1],
                1,
            )?,
            erb_conv2_dw: take_conv(&mut map, "erb_conv2_dw.weight", None, [64, 1, 1, 3], 64)?,
            erb_conv2_pw: take_conv(
                &mut map,
                "erb_conv2_pw.weight",
                Some("erb_conv2_pw.bias"),
                [64, 64, 1, 1],
                1,
            )?,
            erb_conv3_dw: take_conv(&mut map, "erb_conv3_dw.weight", None, [64, 1, 1, 3], 64)?,
            erb_conv3_pw: take_conv(
                &mut map,
                "erb_conv3_pw.weight",
                Some("erb_conv3_pw.bias"),
                [64, 64, 1, 1],
                1,
            )?,

            df_conv0: take_conv(
                &mut map,
                "df_conv0.weight",
                Some("df_conv0.bias"),
                [64, 2, 3, 3],
                1,
            )?,
            df_conv1_dw: take_conv(&mut map, "df_conv1_dw.weight", None, [64, 1, 1, 3], 64)?,
            df_conv1_pw: take_conv(
                &mut map,
                "df_conv1_pw.weight",
                Some("df_conv1_pw.bias"),
                [64, 64, 1, 1],
                1,
            )?,

            df_fc_emb: take_gl(&mut map, "df_fc_emb", 32, 96, 16)?,
            enc_lin_in: take_gl(&mut map, "enc_lin_in", 16, 64, 16)?,
            enc_lin_out: take_gl(&mut map, "enc_lin_out", 16, 16, 32)?,
            erb_lin_in: take_gl(&mut map, "erb_lin_in", 16, 32, 16)?,
            erb_lin_out: take_gl(&mut map, "erb_lin_out", 16, 16, 32)?,
            df_lin_in: take_gl(&mut map, "df_lin_in", 8, 64, 32)?,
            df_skip: take_gl(&mut map, "df_skip", 16, 32, 16)?,
            df_out: take_gl(&mut map, "df_out", 16, 16, 60)?,

            enc_gru: take_gru_layers(&mut map, "enc", 1)?,
            erb_gru: take_gru_layers(&mut map, "erb", 2)?,
            df_gru: take_gru_layers(&mut map, "df", 2)?,

            conv3p: take_conv(
                &mut map,
                "conv3p.weight",
                Some("conv3p.bias"),
                [64, 1, 1, 1],
                64,
            )?,
            convt3_dw: take_conv(&mut map, "convt3_dw.weight", None, [64, 1, 1, 3], 64)?,
            convt3_pw: take_conv(
                &mut map,
                "convt3_pw.weight",
                Some("convt3_pw.bias"),
                [64, 64, 1, 1],
                1,
            )?,
            conv2p: take_conv(
                &mut map,
                "conv2p.weight",
                Some("conv2p.bias"),
                [64, 1, 1, 1],
                64,
            )?,
            convt2_deconv: take_conv(&mut map, "convt2.deconv.weight", None, [64, 1, 1, 6], 64)?,
            convt2_pw: take_conv(
                &mut map,
                "convt2.pw.weight",
                Some("convt2.pw.bias"),
                [64, 64, 1, 1],
                1,
            )?,
            conv1p: take_conv(
                &mut map,
                "conv1p.weight",
                Some("conv1p.bias"),
                [64, 1, 1, 1],
                64,
            )?,
            convt1_deconv: take_conv(&mut map, "convt1.deconv.weight", None, [64, 1, 1, 6], 64)?,
            convt1_pw: take_conv(
                &mut map,
                "convt1.pw.weight",
                Some("convt1.pw.bias"),
                [64, 64, 1, 1],
                1,
            )?,
            conv0p: take_conv(
                &mut map,
                "conv0p.weight",
                Some("conv0p.bias"),
                [64, 1, 1, 1],
                64,
            )?,
            conv0_out: take_conv(
                &mut map,
                "conv0_out.weight",
                Some("conv0_out.bias"),
                [1, 64, 1, 3],
                1,
            )?,

            df_convp1: take_conv(&mut map, "df_convp1.weight", None, [10, 32, 5, 1], 2)?,
            df_convp2: take_conv(
                &mut map,
                "df_convp2.weight",
                Some("df_convp2.bias"),
                [10, 10, 1, 1],
                1,
            )?,
        })
    }
}

fn take_f32(
    map: &mut HashMap<String, RawTensor>,
    name: &str,
    expected_shape: &[usize],
) -> Result<Vec<f32>, String> {
    let t = map
        .remove(name)
        .ok_or_else(|| format!("Missing DPDFNet tensor: {name}"))?;
    if t.shape != expected_shape {
        return Err(format!(
            "Shape mismatch for {name}: expected {:?}, got {:?}",
            expected_shape, t.shape
        ));
    }
    match t.data {
        RawTensorData::F32(v) => Ok(v),
        RawTensorData::I8(_) => Err(format!("Expected f32 tensor for {name}, got i8")),
    }
}

fn take_dequant_gru_matrix(
    map: &mut HashMap<String, RawTensor>,
    prefix: &str,
) -> Result<Vec<f32>, String> {
    let q_name = format!("{prefix}.weight.mm_T_quantized");
    let s_name = format!("{prefix}.weight.mm_T_scale");
    let qt = map
        .remove(&q_name)
        .ok_or_else(|| format!("Missing DPDFNet tensor: {q_name}"))?;
    if qt.shape != [256, 768] {
        return Err(format!(
            "Shape mismatch for {q_name}: expected [256, 768], got {:?}",
            qt.shape
        ));
    }
    let q_vals = match qt.data {
        RawTensorData::I8(v) => v,
        RawTensorData::F32(_) => return Err(format!("Expected i8 for {q_name}")),
    };
    let scales = take_f32(map, &s_name, &[768])?;
    let mut out = Vec::with_capacity(256 * 768);
    for row in 0..256 {
        let base = row * 768;
        for col in 0..768 {
            out.push((q_vals[base + col] as f32) * scales[col]);
        }
    }
    Ok(out)
}

fn take_conv(
    map: &mut HashMap<String, RawTensor>,
    w_name: &str,
    b_name: Option<&str>,
    expected_w: [usize; 4],
    groups: usize,
) -> Result<Conv2dParams, String> {
    let weight = take_f32(map, w_name, &expected_w)?;
    let bias = match b_name {
        Some(bn) => take_f32(map, bn, &[expected_w[0]])?,
        None => Vec::new(),
    };
    Ok(Conv2dParams {
        out_ch: expected_w[0],
        in_ch: expected_w[1] * groups,
        kh: expected_w[2],
        kw: expected_w[3],
        groups,
        weight,
        bias,
    })
}

fn take_gl(
    map: &mut HashMap<String, RawTensor>,
    name: &str,
    g: usize,
    c_in: usize,
    c_out: usize,
) -> Result<GroupedLinearParams, String> {
    let weight = take_f32(map, &format!("{name}.weight"), &[g, c_in, c_out])?;
    let bias = take_f32(map, &format!("{name}.bias"), &[g * c_out])?;
    Ok(GroupedLinearParams {
        groups: g,
        c_in,
        c_out,
        weight,
        bias,
    })
}

fn take_gru_layers(
    map: &mut HashMap<String, RawTensor>,
    prefix: &str,
    layers: usize,
) -> Result<Vec<SplitGruLayerParams>, String> {
    let mut out = Vec::with_capacity(layers);
    for l in 0..layers {
        let ih_p = format!("{prefix}_ih.{l}");
        let hh_p = format!("{prefix}_hh.{l}");
        let weight_ih = take_dequant_gru_matrix(map, &ih_p)?;
        let bias_ih = take_f32(map, &format!("{ih_p}.bias"), &[768])?;
        let weight_hh = take_dequant_gru_matrix(map, &hh_p)?;
        let bias_hh = take_f32(map, &format!("{hh_p}.bias"), &[768])?;
        out.push(SplitGruLayerParams {
            weight_ih,
            bias_ih,
            weight_hh,
            bias_hh,
        });
    }
    Ok(out)
}
