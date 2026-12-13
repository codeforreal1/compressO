//! CompressO `Image` component matching `src/components/Image/index.tsx`.
//!
//! Wraps GPUI's `img(...)` with embedded asset & file-path support, `ObjectFit`,
//! corner radius presets, and automatic fallback to `images/default-blurred.jpg`.

use std::path::PathBuf;

use gpui_kit::{
    img, px, AnyElement, App, ImageSource, IntoElement, ObjectFit, RenderOnce, SharedString,
    Styled, StyledImage, Window,
};

use crate::ui::tokens::{RADIUS_FULL, RADIUS_LG, RADIUS_MD, RADIUS_SM};

pub const DEFAULT_FALLBACK_ASSET: &str = "images/default-blurred.jpg";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum ImageFit {
    #[default]
    Contain,
    Cover,
    Fill,
    ScaleDown,
    None,
}

impl ImageFit {
    fn to_gpui(self) -> ObjectFit {
        match self {
            Self::Contain => ObjectFit::Contain,
            Self::Cover => ObjectFit::Cover,
            Self::Fill => ObjectFit::Fill,
            Self::ScaleDown => ObjectFit::ScaleDown,
            Self::None => ObjectFit::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum ImageRadius {
    #[default]
    None,
    Sm,
    Md,
    Lg,
    Full,
}

impl ImageRadius {
    fn to_px(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Sm => RADIUS_SM,
            Self::Md => RADIUS_MD,
            Self::Lg => RADIUS_LG,
            Self::Full => RADIUS_FULL,
        }
    }
}

#[derive(IntoElement)]
pub struct Image {
    source: ImageSource,
    fallback: Option<ImageSource>,
    width: Option<f32>,
    height: Option<f32>,
    object_fit: ImageFit,
    radius: ImageRadius,
}

#[allow(dead_code)]
impl Image {
    /// Load an embedded app asset registered in `CompressoAssets` (e.g. `"images/logo.png"`).
    pub fn asset(path: impl Into<SharedString>) -> Self {
        Self {
            source: ImageSource::Resource(gpui_kit::Resource::Embedded(path.into())),
            fallback: Some(ImageSource::Resource(gpui_kit::Resource::Embedded(
                SharedString::from(DEFAULT_FALLBACK_ASSET),
            ))),
            width: None,
            height: None,
            object_fit: ImageFit::Contain,
            radius: ImageRadius::None,
        }
    }

    /// Load a local image file from disk.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self {
            source: ImageSource::from(path.into()),
            fallback: Some(ImageSource::Resource(gpui_kit::Resource::Embedded(
                SharedString::from(DEFAULT_FALLBACK_ASSET),
            ))),
            width: None,
            height: None,
            object_fit: ImageFit::Contain,
            radius: ImageRadius::None,
        }
    }

    /// Render a pre-decoded in-memory `RenderImage` synchronously (zero decode latency / zero flash).
    pub fn render_image(img: std::sync::Arc<gpui_kit::RenderImage>) -> Self {
        Self {
            source: ImageSource::Render(img),
            fallback: None,
            width: None,
            height: None,
            object_fit: ImageFit::Contain,
            radius: ImageRadius::None,
        }
    }

    pub fn w(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn h(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn size(mut self, side: f32) -> Self {
        self.width = Some(side);
        self.height = Some(side);
        self
    }

    pub fn object_fit(mut self, fit: ImageFit) -> Self {
        self.object_fit = fit;
        self
    }

    pub fn radius(mut self, radius: ImageRadius) -> Self {
        self.radius = radius;
        self
    }

    pub fn fallback_asset(mut self, path: impl Into<SharedString>) -> Self {
        self.fallback = Some(ImageSource::Resource(gpui_kit::Resource::Embedded(
            path.into(),
        )));
        self
    }

    pub fn no_fallback(mut self) -> Self {
        self.fallback = None;
        self
    }
}

impl RenderOnce for Image {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let w = self.width;
        let h = self.height;
        let fit = self.object_fit;
        let r = self.radius.to_px();

        let mut el = img(self.source).object_fit(fit.to_gpui()).flex_shrink_0();
        if let Some(w) = w {
            el = el.w(px(w));
        }
        if let Some(h) = h {
            el = el.h(px(h));
        }
        if r > 0.0 {
            el = el.rounded(px(r)).overflow_hidden();
        }
        if let Some(fb) = self.fallback {
            el = el.with_fallback(move || {
                let mut fb_el = img(fb.clone()).object_fit(fit.to_gpui()).flex_shrink_0();
                if let Some(w) = w {
                    fb_el = fb_el.w(px(w));
                }
                if let Some(h) = h {
                    fb_el = fb_el.h(px(h));
                }
                if r > 0.0 {
                    fb_el = fb_el.rounded(px(r)).overflow_hidden();
                }
                AnyElement::from(fb_el.into_any_element())
            });
        }
        el
    }
}
