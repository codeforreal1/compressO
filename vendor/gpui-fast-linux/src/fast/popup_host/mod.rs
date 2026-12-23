// Modified by Longbridge for gpui-fast.
//! Popups shown beyond a window (`gpui::Deferred::beyond_window`) on Linux:
//! an `xdg_popup` per popup on Wayland ([`wayland`]), an override-redirect
//! window per popup on X11 ([`x11`]).

#[cfg(feature = "wayland")]
pub(crate) mod wayland;
#[cfg(feature = "x11")]
pub(crate) mod x11;
