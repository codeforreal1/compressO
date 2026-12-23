//! CompressO SVG icon registry (all 51 SVGs from `src/assets/icons/`) and
//! composite `AssetSource` delegating fallback assets to `gpui_kit::assets::Assets`.
//!
//! Sizing parity: React's `Icon` sets `width = ${size / 20}rem`, which at 16px
//! root font-size equals `size * 0.8` physical pixels (`size={20}` -> `16px`).

use std::borrow::Cow;

use gpui_kit::{
    px, radians, size, svg, AssetSource, Hsla, IntoElement, RenderOnce, SharedString, Styled,
    Transformation,
};

macro_rules! define_icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[allow(dead_code)]
        pub enum CompressoIconName {
            $($variant),*
        }

        impl CompressoIconName {
            pub const fn asset_path(self) -> &'static str {
                match self {
                    $(Self::$variant => concat!("icons/compresso/", $file)),*
                }
            }

            fn bytes_for_path(path: &str) -> Option<&'static [u8]> {
                match path {
                    $(concat!("icons/compresso/", $file) => Some(include_bytes!(concat!("../../assets/icons/", $file))),)*
                    _ => None,
                }
            }

            pub const ALL_PATHS: &'static [&'static str] = &[
                $(concat!("icons/compresso/", $file)),*
            ];
        }
    };
}

define_icons! {
    AddMedia => "add-media.svg",
    Audio => "audio.svg",
    AudioMuted => "audio-muted.svg",
    Back => "back.svg",
    Caret => "caret.svg",
    Chevron => "chevron.svg",
    Clock => "clock.svg",
    Compare => "compare.svg",
    Compresso => "compresso.svg",
    Copy => "copy.svg",
    Cross => "cross.svg",
    CurvedArrow => "curved-arrow.svg",
    Document => "document.svg",
    Download => "download.svg",
    DragAndDrop => "drag-and-drop.svg",
    DragHorizontal => "drag-horizontal.svg",
    Dropzone => "dropzone.svg",
    Error => "error.svg",
    Expand => "expand.svg",
    ExternalLink => "external-link.svg",
    FileExplorer => "file-explorer.svg",
    FlipHorizontal => "flip-horizontal.svg",
    FlipVertical => "flip-vertical.svg",
    Github => "github.svg",
    Image => "image.svg",
    Info => "info.svg",
    LowResHeart => "low-res-heart.svg",
    Music => "music.svg",
    Pause => "pause.svg",
    Pencil => "pencil.svg",
    Pin => "pin.svg",
    PinFilled => "pin-filled.svg",
    Play => "play.svg",
    Plus => "plus.svg",
    Power => "power.svg",
    Question => "question.svg",
    Redo => "redo.svg",
    RotateLeft => "rotate-left.svg",
    RotateRight => "rotate-right.svg",
    Scissors => "scissors.svg",
    Search => "search.svg",
    Setting => "setting.svg",
    Star => "star.svg",
    Stop => "stop.svg",
    Terminal => "terminal.svg",
    ThemeDark => "theme-dark.svg",
    ThemeLight => "theme-light.svg",
    ThemeSystem => "theme-system.svg",
    Tick => "tick.svg",
    Trash => "trash.svg",
    Undo => "undo.svg",
    Video => "video.svg",
    Warning => "warning.svg",
    WatchedFolder => "watched-folder.svg",
    Zoom => "zoom.svg",
}

/// Embedded raster image assets (from `assets/images/`).
pub const EMBEDDED_IMAGES: &[(&str, &[u8])] = &[
    ("images/logo.png", include_bytes!("../../assets/images/logo.png")),
    (
        "images/default-blurred.jpg",
        include_bytes!("../../assets/images/default-blurred.jpg"),
    ),
];

/// Composite GPUI `AssetSource` serving CompressO's 51 custom SVG icons and
/// embedded raster images first, then falling back to `gpui_kit::assets::Assets`.
pub struct CompressoAssets;

impl AssetSource for CompressoAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = CompressoIconName::bytes_for_path(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        for &(img_path, bytes) in EMBEDDED_IMAGES {
            if path == img_path {
                return Ok(Some(Cow::Borrowed(bytes)));
            }
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut out = gpui_kit::assets::Assets.list(path)?;
        for &p in CompressoIconName::ALL_PATHS {
            if p.starts_with(path) {
                out.push(SharedString::from(p));
            }
        }
        for &(p, _) in EMBEDDED_IMAGES {
            if p.starts_with(path) {
                out.push(SharedString::from(p));
            }
        }
        Ok(out)
    }
}

/// CompressO SVG icon element matching `src/components/Icon/index.tsx`.
#[derive(IntoElement)]
pub struct CompressoIcon {
    name: CompressoIconName,
    /// React `size` prop (default 20 -> 16px). Rendered size = `size * 0.8` px.
    size: f32,
    color: Option<Hsla>,
    rotate_rad: Option<f32>,
    flip_x: bool,
}

impl CompressoIcon {
    pub fn new(name: CompressoIconName) -> Self {
        Self {
            name,
            size: 20.0,
            color: None,
            rotate_rad: None,
            flip_x: false,
        }
    }

    /// Match React's `<Icon size={n} />` (`width = n / 20 rem = n * 0.8 px`).
    pub fn size(mut self, react_size: f32) -> Self {
        self.size = react_size;
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    pub fn rotate_rad(mut self, rad: f32) -> Self {
        self.rotate_rad = Some(rad);
        self
    }

    /// Mirrors Tailwind's `-scale-x-100` (used for rotate-right).
    pub fn flip_x(mut self) -> Self {
        self.flip_x = true;
        self
    }
}

impl RenderOnce for CompressoIcon {
    fn render(self, _window: &mut gpui_kit::Window, _cx: &mut gpui_kit::App) -> impl IntoElement {
        let side = px(self.size * 0.8);
        let mut el = svg()
            .path(self.name.asset_path())
            .w(side)
            .h(side)
            .flex_shrink_0();
        if let Some(c) = self.color {
            el = el.text_color(c);
        }
        if self.flip_x {
            el = el.with_transformation(Transformation::scale(size(-1.0, 1.0)));
        } else if let Some(rad) = self.rotate_rad {
            el = el.with_transformation(Transformation::rotate(radians(rad)));
        }
        el
    }
}
