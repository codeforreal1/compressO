//! Image dynamic range types (`domain.rs` contract types).
//! Full HDR inspection & processing (`image_dynamic_range_portable` + `image_codecs`) lands in Stage B3.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DynamicRange {
    #[default]
    Unknown,
    Sdr,
    Hdr,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ImageDynamicRangeMode {
    #[default]
    Keep,
    Boost,
    Sdr,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageDynamicRangeInfo {
    pub supported: bool,
    pub dynamic_range: DynamicRange,
    #[serde(default)]
    pub supports_hdr_jpeg: bool,
}

pub const MAX_BOOST_INTENSITY: f32 = 8.0;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageDynamicRangeConfig {
    pub mode: ImageDynamicRangeMode,
    pub intensity: f32,
}
