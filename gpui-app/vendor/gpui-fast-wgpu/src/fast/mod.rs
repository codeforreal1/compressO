// Modified by Longbridge for gpui-fast.
//! Everything gpui-fast adds to the wgpu renderer lives under this module.
//!
//! The rest of this crate is kept as close to upstream GPUI (Zed's
//! `crates/gpui_wgpu`) as possible, so that pulling in upstream changes stays
//! a matter of merging rather than of rewriting. Upstream files only *call
//! into* this module: a field holding this module's state, a line forwarding a
//! call to it. The logic itself — data structures, algorithms, bookkeeping,
//! tests — is written here, one file per topic.

pub(crate) mod atlas;
pub(crate) mod bind_groups;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod composition;
pub(crate) mod colr_v1;
pub(crate) mod dynamic_textures;
pub(crate) mod emoji_fonts;
pub(crate) mod frame;
pub(crate) mod globals;
pub(crate) mod layers;
pub(crate) mod pass_state;
pub(crate) mod rounded_clip;
pub(crate) mod surface_format;
pub(crate) mod synthetic_italic;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod vertex_storage_probe;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod wgpu_context;
