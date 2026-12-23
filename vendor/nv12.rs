// Shared by the app and both non-Apple GPUI renderers. GPUI allocates sequential
// image IDs starting at zero. Reserve the two high bits on our own video frames
// to identify packed NV12, never infer the format from arbitrary image bytes.
// The atlas is unchanged. Only the tile copy returned for painting carries the
// matrix in the otherwise zero high bits of its padding word.
pub const BT601: u32 = 1;
pub const BT709: u32 = 2;
pub const SHIFT: u32 = usize::BITS - 2;
pub const TILE_SHIFT: u32 = 30;
