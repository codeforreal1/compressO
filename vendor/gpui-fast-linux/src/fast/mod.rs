// Modified by Longbridge for gpui-fast.
//! Everything gpui-fast adds to the Linux platform lives under this module.
//!
//! The rest of this crate is kept as close to upstream GPUI (Zed's
//! `crates/gpui_linux`) as possible, so that pulling in upstream changes stays
//! a matter of merging rather than of rewriting. Upstream files only *call
//! into* this module: a field holding this module's state, a line forwarding a
//! call to it. The logic itself is written here, one file per topic.

#[cfg(any(feature = "wayland", feature = "x11"))]
pub(crate) mod composition;
#[cfg(any(feature = "wayland", feature = "x11"))]
pub(crate) mod popup_host;
#[cfg(feature = "wayland")]
pub(crate) mod wayland_connection;
#[cfg(feature = "wayland")]
pub(crate) mod wayland_viewport;
#[cfg(feature = "x11")]
pub(crate) mod x11_compositor;
#[cfg(feature = "x11")]
pub(crate) mod x11_focus;
#[cfg(feature = "x11")]
pub(crate) mod x11_pointer_exit;
#[cfg(feature = "x11")]
pub(crate) mod x11_scale;
#[cfg(feature = "x11")]
pub(crate) mod xim;
