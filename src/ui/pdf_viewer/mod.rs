//! **PDF viewing for [GPUI](https://www.gpui.rs/)** — a page-virtualized viewer
//! built on the pure-Rust [`hayro`](https://crates.io/crates/hayro) rasterizer (no
//! native libraries, no system-font dependency).
//!
//! Two layers, use whichever fits:
//!
//! - **Low-level primitives** (host-agnostic, pure): [`parse`] a PDF once, read page
//!   sizes with [`page_dims`], rasterize a page to a [`gpui_kit::RenderImage`] with
//!   [`render_page`], and compute the on-screen page range with [`keep_window`].
//!   Build your own viewer on these.
//! - **A ready component**: [`PdfView`] — a self-contained gpui entity that owns its
//!   document, scroll position, off-thread rendering, and viewport eviction, so an
//!   800-page file stays as light as a one-pager. It also has built-in **zoom**,
//!   **page navigation** (including a jump-to-page input), and **DPI-aware**
//!   rendering with a host-settable **quality** multiplier. Construct it inside
//!   `cx.new` and render the `Entity<PdfView>` like any child view.
//!
//! ```no_run
//! # use std::rc::Rc;
//! # use std::path::PathBuf;
//! # use gpui_kit::AppContext;
//! # use gpui_pdf::{PdfView, PdfStyle};
//! # fn demo(cx: &mut gpui_kit::App, path: PathBuf) {
//! let view = cx.new(|cx| {
//!     PdfView::new(path, Rc::new(PdfStyle::default), Rc::new(|| 1.0), cx)
//! });
//! // then `view.clone()` into your element tree; call `view.update(cx, |v, cx|
//! // v.release(window, cx))` before dropping it (e.g. when its tab closes).
//! # let _ = view;
//! # }
//! ```

mod page_cache;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    AnyView, App, AppContext, Context, EventEmitter, FocusHandle, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, PinchEvent, Render,
    RenderImage, ScrollDelta, ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, Window, div, hsla, img, point, px,
};
// Only the forms layer maps field rects to window space.
#[cfg(feature = "forms")]
use gpui_kit::{Bounds, Pixels};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use image::{Frame, RgbaImage};

#[cfg(feature = "markup")]
use gpui_kit::{MouseMoveEvent, deferred};

#[cfg(feature = "markup")]
mod text;
#[cfg(feature = "markup")]
pub use text::{NormPoint, NormRect, PageText, Selection, extract_page_text};

/// PDF outline / table-of-contents + link extraction (always available — no deps).
mod outline;
pub use outline::{LinkTarget, OutlineItem, PdfLink, outline, page_links};

#[cfg(feature = "forms")]
mod forms;
#[cfg(feature = "forms")]
pub use forms::{FieldKind, FormField, form_fields, normalize_form_appearances, set_form_value};

// ─────────────────────────────── Low-level primitives ───────────────────────────────

/// A parsed PDF. Parse once (not per page) — re-parsing a large file for every page
/// is slow and churns the allocator. [`hayro`]'s `Pdf` is `Send + Sync` (std
/// feature) and caches pages internally, so it's shared via `Arc` across the
/// background render tasks.
pub type Document = Pdf;

/// Why loading a PDF failed.
#[derive(Debug)]
pub enum LoadError {
    /// The PDF is encrypted and the supplied password was missing or wrong — the
    /// caller can prompt for a password and retry via [`parse_with_password`].
    Locked,
    /// Any other failure (malformed file, unsupported encryption, …).
    Other(String),
}

/// Parse a PDF's bytes into a reusable [`Document`]. The `Document` owns the bytes,
/// so the caller can drop its own copy. Returns [`LoadError::Locked`] for a
/// password-protected file (retry with [`parse_with_password`]).
pub fn parse(bytes: Arc<Vec<u8>>) -> Result<Arc<Document>, LoadError> {
    parse_with_password(bytes, "")
}

/// Like [`parse`], but supplies a decryption `password` for an encrypted PDF.
/// Returns [`LoadError::Locked`] if the file is password-protected and `password`
/// is missing or incorrect.
pub fn parse_with_password(
    bytes: Arc<Vec<u8>>,
    password: &str,
) -> Result<Arc<Document>, LoadError> {
    // Form display correctness: give every form widget a directly-renderable
    // appearance stream before hayro sees the bytes (see `forms`). A no-op
    // (or an encrypted/unparseable file) keeps the original bytes.
    #[cfg(feature = "forms")]
    let bytes = normalize_form_appearances(&bytes)
        .map(Arc::new)
        .unwrap_or(bytes);
    match Pdf::new_with_password(bytes, password) {
        Ok(pdf) => Ok(Arc::new(pdf)),
        Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)) => Err(LoadError::Locked),
        Err(e) => Err(LoadError::Other(format!("parse PDF: {e:?}"))),
    }
}

/// Everything [`PdfView`] needs to display a document: the parsed doc, per-page
/// sizes, the outline, per-page links — and, under `forms`, the form fields.
struct Prepared {
    doc: Arc<Document>,
    dims: Vec<(f32, f32)>,
    toc: Vec<OutlineItem>,
    links: Vec<Vec<PdfLink>>,
    /// Enumerated from the ORIGINAL bytes (not the display-normalized ones), so
    /// values/rects match what [`set_form_value`] will rewrite on disk.
    #[cfg(feature = "forms")]
    fields: Vec<FormField>,
}

/// Parse `bytes` with `password` and measure it — the off-thread half of a load,
/// shared by the initial open, a password [`PdfView::unlock`], and
/// [`PdfView::replace_bytes`].
fn prepare(bytes: Arc<Vec<u8>>, password: &str) -> Result<Prepared, LoadError> {
    #[cfg(feature = "forms")]
    let fields = form_fields(&bytes);
    let doc = parse_with_password(bytes, password)?;
    let dims = page_dims(&doc);
    let toc = self::outline::outline(&doc);
    let links = self::outline::page_links(&doc);
    Ok(Prepared {
        doc,
        dims,
        toc,
        links,
        #[cfg(feature = "forms")]
        fields,
    })
}

/// Each page's `(width, height)` in points — cheap to read (no rasterization), so a
/// viewer can lay out correctly-sized page slots before any page renders.
pub fn page_dims(doc: &Document) -> Vec<(f32, f32)> {
    doc.pages().iter().map(|p| p.render_dimensions()).collect()
}

/// Rasterize a single page (0-based) of an already-parsed [`Document`] at `scale`
/// (PDF point-size × this) to a BGRA `RenderImage` composited onto white. Higher
/// scale = sharper but more memory; [`PdfView`] picks `scale` from the display's
/// pixel ratio, zoom, and quality so pages are crisp without wasting memory.
pub fn render_page(doc: &Document, idx: usize, scale: f32) -> Result<Arc<RenderImage>, String> {
    render_page_with_rotation(doc, idx, scale, 0)
}

fn render_page_with_rotation(
    doc: &Document,
    idx: usize,
    scale: f32,
    rotation: i32,
) -> Result<Arc<RenderImage>, String> {
    let pixmaps = hayro::render_pdf(
        doc,
        scale,
        InterpreterSettings::default(),
        &hayro::RenderSettings::default(),
        Some(idx..=idx),
    )
    .ok_or_else(|| format!("render page {idx}"))?;
    let pixmap = pixmaps
        .into_iter()
        .next()
        .ok_or_else(|| format!("no page {idx}"))?;

    let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    let src = pixmap.data_as_u8_slice(); // premultiplied RGBA8, row-major
    let mut bgra = vec![0u8; src.len()];
    for (out, p) in bgra
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(src.as_chunks::<4>().0)
    {
        // Composite premultiplied src over white (out = src + 255-a; src ≤ a so no
        // overflow), then RGBA→BGRA (gpui's RenderImage is BGRA).
        let add = 255 - p[3];
        out[0] = p[2].saturating_add(add); // B
        out[1] = p[1].saturating_add(add); // G
        out[2] = p[0].saturating_add(add); // R
        out[3] = 255;
    }
    let buf = RgbaImage::from_raw(w, h, bgra).ok_or_else(|| "bad pixel buffer".to_string())?;
    let buf = match rotation.rem_euclid(360) {
        90 => image::imageops::rotate90(&buf),
        180 => image::imageops::rotate180(&buf),
        270 => image::imageops::rotate270(&buf),
        _ => buf,
    };
    Ok(Arc::new(RenderImage::new(vec![Frame::new(buf)])))
}

/// True if a link/image `src` points at a PDF (by extension, case-insensitive).
pub fn is_pdf(src: &str) -> bool {
    let src = src.trim_end();
    // A URL query (`report.pdf?v=2`) doesn't change what the file is; `#`
    // stays — it's the page-jump anchor (`file.pdf#p3`), stripped by callers.
    let path = src.split('?').next().unwrap_or(src);
    path.to_lowercase().ends_with(".pdf")
}

// ─────────────────────────────── Viewport virtualization ───────────────────────────────

/// Base on-screen page width (points) at zoom 1.0; pages keep their aspect ratio.
pub const PAGE_WIDTH: f32 = 820.0;
/// Vertical gap between page slots (matches the column `gap`).
const PAGE_GAP: f32 = 10.0;
/// Top/bottom padding of the page column (matches the column `py`).
const PAGE_PAD_Y: f32 = 16.0;
/// Width of the custom vertical scrollbar gutter (px). The thumb floats over the
/// right edge of the viewport (overlay-style), so it doesn't shift the page column.
const SCROLLBAR_W: f32 = 6.0;
/// Minimum thumb height (px) so the scrollbar stays grabbable in very long PDFs.
const MIN_THUMB_H: f32 = 24.0;
/// Extra pages to keep rasterized above and below the visible range, so scrolling
/// finds them already rendered (and small wiggles don't thrash render/evict).
const MARGIN: usize = 3;
/// Memory budget for rendered page bitmaps kept for the lifetime of one open PDF.
/// Pages that scroll out of the window stay cached so scrolling back is instant;
/// only the least-recently-used off-screen pages are evicted once this is exceeded.
/// Everything is released when the viewer closes (see [`PdfView::release`]).
const PAGE_CACHE_BUDGET_BYTES: usize = 96 * 1024 * 1024;
const THUMBNAIL_BUDGET_BYTES: usize = 8 * 1024 * 1024;
const MAX_PAGE_JOBS: usize = 4;

/// Geometry for painting + dragging the custom scrollbar, derived each frame from
/// the content height, the viewport height, and the current scroll offset. `None`
/// when there's nothing to scroll (everything fits, or the viewport isn't laid out
/// yet). All values are px in the scroll area's coordinate frame.
struct ScrollbarMetrics {
    /// Top of the scroll area (track) in window coordinates.
    track_top: f32,
    /// Track height (= viewport height).
    track_h: f32,
    /// Thumb height.
    thumb_h: f32,
    /// Thumb top, relative to the track top.
    thumb_top: f32,
    /// Maximum scrollable distance (content_h − viewport_h).
    max_scroll: f32,
    /// Maximum thumb travel within the track (track_h − thumb_h).
    thumb_max_travel: f32,
}

/// Drag payload for the scrollbar thumb. gpui's `on_drag`/`on_drag_move` is the only
/// move tracking that keeps firing once the cursor leaves the element — or the window —
/// mid-drag (a plain `on_mouse_move` is bounds-gated, which froze the scroll the moment
/// the pointer left the viewer). A scrollbar has no drag "ghost", so the payload renders
/// nothing; the grab offset lives on `PdfView::scrollbar_drag`.
#[derive(Clone)]
struct ScrollbarDrag;

impl Render for ScrollbarDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

/// A page's on-screen height for a given column width, preserving aspect ratio.
fn display_height((w, h): (f32, f32), page_width: f32) -> f32 {
    if w > 0.0 {
        page_width * (h / w)
    } else {
        page_width
    }
}

/// The inclusive page-index range `(start, end)` to keep rasterized for the given
/// scroll position: the pages intersecting the viewport, padded by [`MARGIN`]. Pure
/// (mirrors [`PdfView`]'s slot layout) so it's unit-testable. `page_width` is the
/// on-screen column width (base × zoom); `scroll_y` is how far the content is
/// scrolled down (px ≥ 0); `viewport_h` is the visible height (px).
pub fn keep_window(
    dims: &[(f32, f32)],
    page_width: f32,
    scroll_y: f32,
    viewport_h: f32,
) -> (usize, usize) {
    if dims.is_empty() {
        return (0, 0);
    }
    // Before the first paint the viewport height is unknown (0); assume a page or so
    // high so the first pages still render.
    let vh = if viewport_h > 1.0 { viewport_h } else { 900.0 };
    let top = scroll_y.max(0.0);
    let bottom = top + vh;

    let mut y = PAGE_PAD_Y;
    let mut first: Option<usize> = None;
    let mut last = 0usize;
    for (i, dim) in dims.iter().enumerate() {
        let page_top = y;
        let page_bottom = y + display_height(*dim, page_width);
        if page_bottom > top && page_top < bottom {
            first.get_or_insert(i);
            last = i;
        }
        y = page_bottom + PAGE_GAP;
    }
    let first = first.unwrap_or(0);
    let start = first.saturating_sub(MARGIN);
    let end = (last + MARGIN).min(dims.len() - 1);
    (start, end)
}

/// The index of the page under the line `y` (px down the column; callers pass
/// the viewport's middle) — the "current" page for a page counter, so the last
/// page counts once it fills the view even though it can't scroll to the top.
/// Pure; mirrors the slot layout.
fn current_page(dims: &[(f32, f32)], page_width: f32, scroll_y: f32) -> usize {
    let top = scroll_y.max(0.0);
    let mut y = PAGE_PAD_Y;
    for (i, dim) in dims.iter().enumerate() {
        let page_bottom = y + display_height(*dim, page_width);
        if page_bottom > top {
            return i;
        }
        y = page_bottom + PAGE_GAP;
    }
    dims.len().saturating_sub(1)
}

/// The y offset (px) of page `index`'s top in the laid-out column. Pure.
fn page_top_y(dims: &[(f32, f32)], page_width: f32, index: usize) -> f32 {
    let mut y = PAGE_PAD_Y;
    for dim in dims.iter().take(index) {
        y += display_height(*dim, page_width) + PAGE_GAP;
    }
    y
}

/// The rasterization scale for one page: enough pixels to fill its on-screen size at
/// the display's pixel ratio × the host's quality multiplier, clamped so high
/// zoom/DPI can't mint runaway bitmaps. Pure. `page_width` is the on-screen column
/// width (base × zoom); `page_pt_width` is the page's width in PDF points.
fn render_scale(page_width: f32, scale_factor: f32, quality: f32, page_pt_width: f32) -> f32 {
    if page_pt_width > 0.0 {
        (page_width * scale_factor * quality / page_pt_width).clamp(0.5, MAX_RENDER_SCALE)
    } else {
        1.5
    }
}

// ─────────────────────────────── Component: PdfView ───────────────────────────────

/// Automatic zoom-to-fit modes — see [`PdfView::fit_width`] / [`PdfView::fit_page`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FitMode {
    /// The page column fills the viewport width.
    Width,
    /// The whole current page fits inside the viewport.
    Page,
}

/// Smallest / largest zoom the viewer allows.
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;
/// Multiplicative step for one zoom-in / zoom-out.
const ZOOM_STEP: f32 = 1.25;
/// Smallest / largest render-quality multiplier the viewer honors.
const MIN_QUALITY: f32 = 0.25;
const MAX_QUALITY: f32 = 3.0;
/// Cap on the rasterization scale, so high zoom on a Retina display can't mint
/// enormous page bitmaps. Above this, pages soften slightly instead of ballooning.
const MAX_RENDER_SCALE: f32 = 4.0;

/// A page's render state. The bitmap is kept while a re-render (zoom / quality
/// change) is in flight, so the page never blanks — gpui rescales the old bitmap
/// until the crisp one lands.
#[derive(Default, Clone)]
struct Slot {
    /// Last rasterized bitmap (may be a stale scale during a re-render); shown scaled
    /// meanwhile. `None` when never rendered or evicted.
    image: Option<Arc<RenderImage>>,
    thumbnail: Option<Arc<RenderImage>>,
    /// Generation `image` was rendered at; if it differs from the view's generation,
    /// the bitmap is stale and the page is re-rendered (while still shown).
    image_gen: u64,
    /// A background rasterization is in flight (don't spawn another).
    loading: bool,
    /// Last frame this slot was inside the viewport window (for LRU cache eviction).
    last_used: u64,
}

fn render_image_bytes(img: &RenderImage) -> usize {
    img.as_bytes(0).map(|b| b.len()).unwrap_or(0)
}

/// Pick off-window cache entries to evict (oldest first) until the cache fits within
/// `budget`. Candidates are `(last_used, page_index, byte_len)`. Pure so it can be
/// unit-tested without a GPUI `Window`.
fn choose_evictions(
    mut candidates: Vec<(u64, usize, usize)>,
    mut total_bytes: usize,
    budget: usize,
) -> Vec<usize> {
    candidates.sort_unstable_by_key(|&(used, idx, _)| (used, idx));
    let mut out = Vec::new();
    for (_, idx, bytes) in candidates {
        if total_bytes <= budget {
            break;
        }
        out.push(idx);
        total_bytes = total_bytes.saturating_sub(bytes);
    }
    out
}

/// Colors for the [`PdfView`] chrome. Map your theme onto this; [`PdfStyle::default`]
/// is a neutral dark palette.
#[derive(Clone, Copy)]
pub struct PdfStyle {
    /// Viewer background.
    pub bg: Hsla,
    /// Page-slot border and the header divider.
    pub border: Hsla,
    /// Background of an unrendered page slot (placeholder) and control hover.
    pub placeholder_bg: Hsla,
    /// "Page N" / "Loading…" placeholder text.
    pub placeholder_fg: Hsla,
    /// Header filename and control text.
    pub header_fg: Hsla,
    /// Header "· N pages" / page counter text.
    pub header_muted: Hsla,
    /// Overlay scrollbar thumb at rest (Tauri zinc-400/45 light, /55 dark).
    pub scrollbar_thumb: Hsla,
}

impl Default for PdfStyle {
    fn default() -> Self {
        Self {
            bg: hsla(0.0, 0.0, 0.12, 1.0),
            border: hsla(0.0, 0.0, 1.0, 0.10),
            placeholder_bg: hsla(0.0, 0.0, 1.0, 0.04),
            placeholder_fg: hsla(0.0, 0.0, 1.0, 0.40),
            header_fg: hsla(0.0, 0.0, 1.0, 0.70),
            header_muted: hsla(0.0, 0.0, 1.0, 0.40),
            scrollbar_thumb: hsla(0.0, 0.0, 0.70, 0.55),
        }
    }
}

/// Supplies the current [`PdfStyle`] at paint time. Because [`PdfView`] is a
/// persistent entity (not rebuilt by its parent each frame), it reads its colors
/// through this closure — returning fresh colors each call lets the viewer follow
/// live theme changes (and differ per window) without the host pushing updates.
pub type PdfStyleFn = Rc<dyn Fn() -> PdfStyle>;

/// Supplies the current render-quality multiplier at paint time (1.0 = native DPI;
/// < 1 is faster and softer, > 1 supersamples). Read like [`PdfStyleFn`], so a host
/// setting change (e.g. a Settings slider) re-renders all open viewers — in every
/// window — automatically. Clamped to a sane range internally.
pub type PdfQualityFn = Rc<dyn Fn() -> f32>;

/// A highlight to draw on the PDF, located by its quote. The host derives these from
/// its own store (e.g. the markdown blocks that link this PDF) and hands them to the
/// viewer via [`PdfView::set_highlights`]; the viewer finds the quote with the text
/// layer and draws a translucent box over each line it spans. (`markup` feature.)
#[cfg(feature = "markup")]
#[derive(Clone)]
pub struct Highlight {
    /// Host identifier, echoed back on click (e.g. to jump to the source note).
    pub id: u64,
    /// 0-based page the quote is on.
    pub page: usize,
    /// The quoted text to locate (matched case- and whitespace-insensitively).
    pub quote: String,
    /// Which occurrence on the page (0-based), for a quote that repeats.
    pub occurrence: usize,
    /// Fill color; drawn translucent.
    pub color: Hsla,
    /// An **area (image-region) highlight**: a normalized page rect drawn
    /// directly — no text layer involved, so it works on scans and figures.
    /// When set, `quote`/`occurrence` are not used for locating.
    pub region: Option<NormRect>,
}

/// Invoked with a [`Highlight`]'s `id` when the user clicks it. (`markup` feature.)
#[cfg(feature = "markup")]
pub type HighlightClickFn = Rc<dyn Fn(u64, &mut Window, &mut gpui_kit::App)>;

/// Invoked when the user finishes a drag-selection in "highlight mode": the page
/// (0-based), the selected one-line quote, which occurrence of it on the page, and the
/// label of the picked color (the opaque tag from [`set_highlight_palette`], for the
/// host to store). The host turns this into a stored note. (`markup` feature.)
#[cfg(feature = "markup")]
pub type CreateHighlightFn =
    Rc<dyn Fn(usize, String, usize, SharedString, &mut Window, &mut gpui_kit::App)>;

/// Invoked when the user finishes a box-drag in "area mode": the page (0-based), the
/// dragged rect in normalized page coordinates, and the label of the picked color.
/// The host stores it and hands it back as a [`Highlight`] with `region` set.
/// (`markup` feature.)
#[cfg(feature = "markup")]
pub type CreateAreaFn = Rc<dyn Fn(usize, NormRect, SharedString, &mut Window, &mut gpui_kit::App)>;

/// The normalized rect spanned by two drag endpoints, in either direction.
/// (`markup` feature.)
#[cfg(feature = "markup")]
fn norm_rect_between(a: NormPoint, b: NormPoint) -> NormRect {
    NormRect {
        x: a.x.min(b.x),
        y: a.y.min(b.y),
        w: (a.x - b.x).abs(),
        h: (a.y - b.y).abs(),
    }
}

/// Invoked from the load-failure pane's "Open in system viewer" button, so the
/// host can hand the file to the OS default app — the viewer itself stays
/// host-agnostic (no process spawning). Set via [`PdfView::set_on_open_external`];
/// without it the pane shows no button.
pub type OpenExternalFn = Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>;

/// Cache state for a page's extracted text layer. (`markup` feature.)
#[cfg(feature = "markup")]
enum TextSlot {
    Loading,
    Ready(PageText),
    Failed,
}

/// One find-in-PDF match: the page it's on and one normalized rect per line it spans.
/// (`search` feature.)
#[cfg(feature = "search")]
struct SearchMatch {
    page: usize,
    rects: Vec<NormRect>,
}

/// A page-virtualized PDF viewer: a scrollable column of page slots, each sized from
/// the PDF's page dimensions up front (so the scrollbar is correct for the whole
/// document) but only rasterized near the viewport. A bounded temporary disk
/// cache backs the in-memory bitmaps. Offscreen evictions free the pixel buffer
/// and GPU texture while a small thumbnail can cover a later disk read.
///
/// Built-in controls: a header with page navigation (‹ / ›, a click-to-edit page
/// counter you can type a number into) and zoom (−, a percentage that resets to
/// 100%, +); the keyboard shortcuts PageUp / PageDown / Home / End and ⌘=/⌘-/⌘0
/// (when the viewer is focused — click it first); DPI-aware rasterization scaled by
/// the host's [quality](PdfQualityFn) multiplier; and no blanking on zoom/quality
/// changes (the old bitmap is shown, rescaled, until the crisp one lands).
///
/// Emitted when the view's lock state changes — encrypted-and-locked, unlocked, or a
/// failed unlock — so a host rendering a password prompt around the viewer knows to
/// re-render. (Fired only on these transitions, not on every redraw.)
pub enum PdfEvent {
    LockChanged,
    /// The file couldn't be read or parsed (see [`PdfView::load_error`]) —
    /// terminal for this view; the viewer shows the message in place of the
    /// loading placeholder. Also fired when a retry-unlock fails with a
    /// non-password error (e.g. an unsupported encryption handler discovered
    /// at unlock time), so a password prompt knows to stand down.
    LoadFailed,
    /// A form-field widget was clicked (`forms` feature): the field's
    /// description and its current window-space bounds — everything a host
    /// needs to toggle a checkbox or seat a text input right over the widget,
    /// write through [`set_form_value`], persist, and call
    /// [`PdfView::replace_bytes`].
    #[cfg(feature = "forms")]
    FieldClicked {
        field: FormField,
        bounds: Bounds<Pixels>,
    },
}

/// Construct with [`PdfView::new`] inside `cx.new`; it loads and measures the file
/// off-thread. Render the resulting `Entity<PdfView>` like any child view. Call
/// [`release`](PdfView::release) before dropping it (e.g. when its tab closes) to
/// free the atlas textures gpui won't free on plain drop.
pub struct PdfView {
    path: PathBuf,
    style: PdfStyleFn,
    quality: PdfQualityFn,
    /// The parsed PDF (shared with the background render tasks); `None` until the
    /// off-thread load finishes.
    pdf: Option<Arc<Document>>,
    /// The raw file bytes, kept so an encrypted PDF can be retried with a password
    /// without re-reading the file. `None` until the load reads them.
    bytes: Option<Arc<Vec<u8>>>,
    /// The PDF is encrypted and not yet unlocked — the host shows a password prompt
    /// and calls [`PdfView::unlock`] instead of rendering the viewer.
    locked: bool,
    /// The most recent [`PdfView::unlock`] used a wrong password — drives the
    /// prompt's "incorrect password" message; cleared on the next attempt.
    unlock_failed: bool,
    /// A terminal read/parse failure — the viewer renders this message
    /// instead of sitting on "Loading PDF…" forever.
    load_error: Option<SharedString>,
    /// Handler behind the failure pane's "Open in system viewer" button.
    on_open_external: Option<OpenExternalFn>,
    /// `(width, height)` in points per page — drives page-slot sizing (with page rotation).
    dims: Vec<(f32, f32)>,
    /// Unrotated page dimensions reported by the PDF.
    base_dims: Vec<(f32, f32)>,
    /// Per-page clockwise rotation overrides (multiples of 90).
    rotations: Vec<i32>,
    /// On-screen column width at zoom 1.0 (host-controlled, e.g. resizable viewer width).
    base_width: Option<f32>,
    /// Per-page render state; only pages near the viewport hold a bitmap.
    pages: Vec<Slot>,
    scroll: ScrollHandle,
    /// While the scrollbar thumb is being dragged: the pointer's vertical offset (px)
    /// from the thumb's top at grab time, so the thumb tracks the cursor. `None` when
    /// not dragging the scrollbar.
    scrollbar_drag: Option<f32>,
    /// Active zoom-to-fit mode: re-fits on every viewport resize until a
    /// manual zoom clears it.
    fit: Option<FitMode>,
    /// Viewport size the fit was last computed for (so a resize re-fits once).
    fit_viewport: (f32, f32),
    /// On-screen zoom factor (1.0 = base width). Affects layout and render scale.
    zoom: f32,
    /// The quality multiplier the pages were last rendered at; compared against the
    /// `quality` source each frame to detect a host setting change.
    last_quality: f32,
    last_scale_factor: f32,
    cache: Arc<page_cache::PageCache>,
    /// Bumped whenever the render scale changes (zoom or quality). Visible pages with
    /// an older `image_gen` re-render; in-flight renders from an older generation are
    /// discarded so a stale-scale bitmap never lands.
    generation: u64,
    /// Painted bitmaps awaiting a `drop_image` (which needs a `Window`); drained at
    /// the top of `ensure_window`. Used when a fresh bitmap replaces an old one.
    pending_drops: Vec<Arc<RenderImage>>,
    /// Monotonic frame tick used to keep recently viewed cached pages longer.
    usage_tick: u64,
    /// `Some` while the page-number field is being edited (the typed digits).
    page_input: Option<String>,
    focus: FocusHandle,
    /// The document outline (bookmarks), extracted once on load; empty if the PDF
    /// has none. Drives the optional table-of-contents panel.
    outline: Vec<OutlineItem>,
    /// Whether the table-of-contents panel is open.
    toc_open: bool,
    /// Per-page clickable link annotations (internal page jumps + external URIs),
    /// extracted once on load. Overlaid as transparent click targets on each page.
    links: Vec<Vec<PdfLink>>,
    /// Form-field widgets (`forms` feature), enumerated on load from the
    /// original bytes. Overlaid like `links`; a click emits
    /// [`PdfEvent::FieldClicked`].
    #[cfg(feature = "forms")]
    form_fields: Vec<FormField>,
    /// Highlights to draw (markup), provided by the host.
    #[cfg(feature = "markup")]
    highlights: Vec<Highlight>,
    /// Per-page extracted text layer, built lazily for pages with highlights.
    #[cfg(feature = "markup")]
    page_text: std::collections::HashMap<usize, TextSlot>,
    /// Click handler for a highlight (markup).
    #[cfg(feature = "markup")]
    on_highlight: Option<HighlightClickFn>,
    /// "Area mode" (only meaningful while `selecting`): a drag marks a page
    /// region instead of selecting text (markup).
    #[cfg(feature = "markup")]
    area_mode: bool,
    /// Called when an area drag finishes, so the host stores it (markup).
    #[cfg(feature = "markup")]
    on_create_area: Option<CreateAreaFn>,
    /// "Highlight mode": dragging over text selects + creates a highlight (markup).
    #[cfg(feature = "markup")]
    selecting: bool,
    /// In-progress drag selection: (page, start, current) in normalized coords.
    #[cfg(feature = "markup")]
    sel_drag: Option<(usize, NormPoint, NormPoint)>,
    /// A finished drag outside highlight mode: text selected for ⌘C. Cleared by
    /// the next mouse-down.
    #[cfg(feature = "markup")]
    text_sel: Option<(usize, NormPoint, NormPoint)>,
    /// Called when a drag-selection finishes, so the host stores the note (markup).
    #[cfg(feature = "markup")]
    on_create: Option<CreateHighlightFn>,
    /// Host-supplied highlight colors `(label, fill)`; the picker shows these and the
    /// label is echoed back on create. Empty → a single default yellow.
    #[cfg(feature = "markup")]
    palette: Vec<(SharedString, Hsla)>,
    /// Index into `palette` for new highlights.
    #[cfg(feature = "markup")]
    active_color: usize,
    /// Whether the color picker dropdown is showing.
    #[cfg(feature = "markup")]
    palette_open: bool,
    /// Page whose highlights are briefly flashing (after a jump from a note), if any.
    #[cfg(feature = "markup")]
    flash: Option<usize>,
    /// Bumped on each reveal; the deferred clear no-ops if a newer flash superseded it.
    #[cfg(feature = "markup")]
    flash_gen: u64,
    /// A reveal requested before the document finished loading; applied once it does.
    #[cfg(feature = "markup")]
    pending_reveal: Option<usize>,
    /// Whether the find-in-PDF bar is open. (`search` feature.)
    #[cfg(feature = "search")]
    search_open: bool,
    /// The current search query (edited in the find bar).
    #[cfg(feature = "search")]
    search_query: String,
    /// Matches across the document, in reading order (page, then top-to-bottom).
    #[cfg(feature = "search")]
    matches: Vec<SearchMatch>,
    /// Index into `matches` of the focused match (the one ↑/↓/Enter cycle through).
    #[cfg(feature = "search")]
    current_match: Option<usize>,
}

impl PdfView {
    /// Create a viewer for `path`, kicking off the off-thread read + parse + measure.
    /// `style` supplies chrome colors and `quality` the DPI multiplier, both read at
    /// paint time (see [`PdfStyleFn`] / [`PdfQualityFn`]). Call inside
    /// `cx.new(|cx| PdfView::new(path, style, quality, cx))`.
    pub fn new(
        path: PathBuf,
        style: PdfStyleFn,
        quality: PdfQualityFn,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_loader(path, style, quality, |p| std::fs::read(p).map_err(|e| e.to_string()), cx)
    }

    /// Supply an in-memory PDF on the same worker used for parsing and measurement.
    pub(crate) fn with_loader(
        path: PathBuf,
        style: PdfStyleFn,
        quality: PdfQualityFn,
        load: fn(&std::path::Path) -> Result<Vec<u8>, String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let load_path = path.clone();
        cx.spawn(async move |this, cx| {
            // Read the file off-thread, keep the bytes (so an encrypted PDF can be
            // retried with a password without re-reading), then parse + measure.
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let bytes = Arc::new(load(&load_path)?);
                    Ok::<_, String>((bytes.clone(), prepare(bytes, "")))
                })
                .await;
            let (bytes, prepared) = match loaded {
                Ok(x) => x,
                Err(e) => {
                    log::error!("read pdf: {e}");
                    let _ = this.update(cx, |this, cx| {
                        this.fail_load(e.to_string(), cx);
                    });
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.bytes = Some(bytes);
                match prepared {
                    Ok(p) => this.install_document(p, cx),
                    // Encrypted: hold for the host to prompt + call `unlock`.
                    Err(LoadError::Locked) => {
                        this.locked = true;
                        cx.emit(PdfEvent::LockChanged);
                        cx.notify();
                    }
                    Err(LoadError::Other(e)) => {
                        log::error!("parse pdf: {e}");
                        this.fail_load(e.to_string(), cx);
                    }
                }
            });
        })
        .detach();

        let last_quality = quality().clamp(MIN_QUALITY, MAX_QUALITY);
        Self {
            path,
            style,
            quality,
            pdf: None,
            bytes: None,
            locked: false,
            unlock_failed: false,
            load_error: None,
            on_open_external: None,
            dims: Vec::new(),
            base_dims: Vec::new(),
            rotations: Vec::new(),
            base_width: None,
            pages: Vec::new(),
            scroll: ScrollHandle::new(),
            scrollbar_drag: None,
            fit: None,
            fit_viewport: (0.0, 0.0),
            zoom: 1.0,
            last_quality,
            last_scale_factor: 0.,
            cache: Arc::default(),
            generation: 0,
            pending_drops: Vec::new(),
            usage_tick: 0,
            page_input: None,
            focus: cx.focus_handle(),
            outline: Vec::new(),
            toc_open: false,
            links: Vec::new(),
            #[cfg(feature = "forms")]
            form_fields: Vec::new(),
            #[cfg(feature = "markup")]
            highlights: Vec::new(),
            #[cfg(feature = "markup")]
            page_text: std::collections::HashMap::new(),
            #[cfg(feature = "markup")]
            on_highlight: None,
            #[cfg(feature = "markup")]
            selecting: false,
            #[cfg(feature = "markup")]
            text_sel: None,
            #[cfg(feature = "markup")]
            area_mode: false,
            #[cfg(feature = "markup")]
            on_create_area: None,
            #[cfg(feature = "markup")]
            sel_drag: None,
            #[cfg(feature = "markup")]
            on_create: None,
            #[cfg(feature = "markup")]
            palette: Vec::new(),
            #[cfg(feature = "markup")]
            active_color: 0,
            #[cfg(feature = "markup")]
            palette_open: false,
            #[cfg(feature = "markup")]
            flash: None,
            #[cfg(feature = "markup")]
            flash_gen: 0,
            #[cfg(feature = "markup")]
            pending_reveal: None,
            #[cfg(feature = "search")]
            search_open: false,
            #[cfg(feature = "search")]
            search_query: String::new(),
            #[cfg(feature = "search")]
            matches: Vec::new(),
            #[cfg(feature = "search")]
            current_match: None,
        }
    }

    /// Store a freshly parsed document + its measurements and clear the lock — the
    /// shared tail of the initial load, a successful [`PdfView::unlock`], and
    /// [`PdfView::replace_bytes`].
    fn install_document(&mut self, prepared: Prepared, cx: &mut Context<Self>) {
        let n = prepared.dims.len();
        self.pdf = Some(prepared.doc);
        self.base_dims = prepared.dims.clone();
        let rotations = self.rotations.clone();
        self.dims = prepared
            .dims
            .iter()
            .enumerate()
            .map(|(i, &(w, h))| {
                let r = rotations.get(i).copied().unwrap_or(0).rem_euclid(360);
                if r == 90 || r == 270 { (h, w) } else { (w, h) }
            })
            .collect();
        if self.rotations.len() != n {
            self.rotations = vec![0; n];
        }
        self.outline = prepared.toc;
        self.links = prepared.links;
        #[cfg(feature = "forms")]
        {
            self.form_fields = prepared.fields;
        }
        // Page slots: on the initial load, empty ones (the next render's
        // `ensure_window` rasterizes the visible window). On a replace_bytes
        // reload, KEEP the old bitmaps and bump the generation instead — the
        // stale page paints until its crisp replacement lands, the same
        // no-blanking swap zoom and quality changes use (blanking every slot
        // flashed the whole viewer black on each form-field write).
        self.cache = Arc::default();
        self.generation = self.generation.wrapping_add(1);
        for slot in &mut self.pages {
            self.pending_drops.extend(slot.thumbnail.take());
        }
        if self.pages.len() == n {
            for slot in &mut self.pages {
                slot.loading = false;
            }
        } else {
            self.usage_tick = 0;
            for slot in std::mem::replace(&mut self.pages, vec![Slot::default(); n]) {
                if let Some(arc) = slot.image {
                    self.pending_drops.push(arc);
                }
            }
        }
        // Stale text layers would locate highlights against the old bytes.
        #[cfg(feature = "markup")]
        self.page_text.clear();
        self.locked = false;
        self.unlock_failed = false;
        cx.emit(PdfEvent::LockChanged);
        cx.notify();
        // A note→PDF jump that arrived before the document loaded: apply it now.
        #[cfg(feature = "markup")]
        if let Some(p) = self.pending_reveal.take() {
            self.reveal_highlight(p, cx);
        }
    }

    /// A field's window-space bounds right now, from its page-normalized rect
    /// — the inverse of `point_to_page`'s mapping (`bounds_for_item` is in the
    /// scroll element's unscrolled frame; y shifts by the scroll offset).
    /// `None` before the page has laid out. (`forms` feature.)
    #[cfg(feature = "forms")]
    fn field_screen_bounds(
        &self,
        page: usize,
        nrect: (f32, f32, f32, f32),
    ) -> Option<Bounds<Pixels>> {
        let cb = self.scroll.bounds_for_item(page)?;
        let (nx, ny, nw, nh) = nrect;
        let w = f32::from(cb.size.width);
        let h = f32::from(cb.size.height);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some(Bounds::new(
            point(
                cb.origin.x + px(nx * w),
                cb.origin.y + self.scroll.offset().y + px(ny * h),
            ),
            gpui_kit::size(px(nw * w), px(nh * h)),
        ))
    }

    /// The document's form fields, as enumerated at load — for a host driving
    /// field-to-field navigation (Tab order is the enumeration order: page,
    /// then document order). (`forms` feature.)
    #[cfg(feature = "forms")]
    pub fn form_fields(&self) -> &[FormField] {
        &self.form_fields
    }

    /// Scroll so `field`'s widget is comfortably on-screen, then return its
    /// fresh window-space bounds — what a host needs to seat an input on a
    /// field reached by Tab rather than by click. `None` before layout.
    /// (`forms` feature.)
    #[cfg(feature = "forms")]
    pub fn reveal_field(
        &mut self,
        field: &FormField,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (pw, ph) = *self.dims.get(field.page)?;
        if pw <= 0.0 || ph <= 0.0 {
            return None;
        }
        let (x0, y0, x1, y1) = field.rect;
        let nrect = (x0 / pw, 1.0 - y1 / ph, (x1 - x0) / pw, (y1 - y0) / ph);
        let cb = self.scroll.bounds_for_item(field.page)?;
        let vp = self.scroll.bounds();
        // Window-space y of the field at the current offset (bounds_for_item is
        // the unscrolled frame; window y = frame y + offset — see point_to_page).
        let field_top = f32::from(cb.origin.y) + nrect.1 * f32::from(cb.size.height);
        let field_h = nrect.3 * f32::from(cb.size.height);
        let off = f32::from(self.scroll.offset().y);
        let (vp_top, vp_bot) = (
            f32::from(vp.origin.y),
            f32::from(vp.origin.y) + f32::from(vp.size.height),
        );
        const MARGIN: f32 = 56.0;
        let win_y = field_top + off;
        let mut new_off = off;
        if win_y < vp_top + MARGIN {
            new_off = vp_top + MARGIN - field_top;
        } else if win_y + field_h > vp_bot - MARGIN {
            new_off = vp_bot - MARGIN - field_h - field_top;
        }
        let max = f32::from(self.scroll.max_offset().y);
        let new_off = new_off.clamp(-max.max(0.0), 0.0);
        if (new_off - off).abs() > 0.5 {
            self.scroll
                .set_offset(point(self.scroll.offset().x, px(new_off)));
            cx.notify();
        }
        self.field_screen_bounds(field.page, nrect)
    }

    /// Swap in a new version of the document — e.g. after a form-field write
    /// rewrote the file — keeping the scroll position, zoom, and view state.
    /// Re-parses off-thread; pages re-render as they come back on screen.
    pub fn replace_bytes(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let bytes = Arc::new(bytes);
        self.bytes = Some(bytes.clone());
        cx.spawn(async move |this, cx| {
            let prepared = cx
                .background_executor()
                .spawn(async move { prepare(bytes, "") })
                .await;
            let _ = this.update(cx, |this, cx| match prepared {
                Ok(p) => this.install_document(p, cx),
                Err(e) => log::error!("replace pdf bytes: {e:?}"),
            });
        })
        .detach();
    }

    /// Whether the PDF is encrypted and awaiting a password — the host should show a
    /// prompt and call [`PdfView::unlock`] rather than rendering the viewer.
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Whether the most recent [`PdfView::unlock`] used a wrong password.
    pub fn unlock_failed(&self) -> bool {
        self.unlock_failed
    }

    /// Retry an encrypted PDF (see [`PdfView::is_locked`]) with `password`, reusing
    /// the bytes already read. Success renders the viewer; a wrong password sets
    /// [`PdfView::unlock_failed`] and leaves it locked. Emits [`PdfEvent::LockChanged`]
    /// either way so a host's password prompt can react.
    pub fn unlock(&mut self, password: String, cx: &mut Context<Self>) {
        let Some(bytes) = self.bytes.clone() else {
            return;
        };
        self.unlock_failed = false;
        cx.spawn(async move |this, cx| {
            let prepared = cx
                .background_executor()
                .spawn(async move { prepare(bytes, &password) })
                .await;
            let _ = this.update(cx, |this, cx| match prepared {
                Ok(p) => this.install_document(p, cx),
                Err(LoadError::Locked) => {
                    this.unlock_failed = true;
                    cx.emit(PdfEvent::LockChanged);
                    cx.notify();
                }
                Err(LoadError::Other(e)) => {
                    // Not a wrong password — e.g. an unsupported encryption
                    // handler discovered at unlock time. Terminal: swap the
                    // prompt for the error pane.
                    log::error!("unlock pdf: {e}");
                    this.locked = false;
                    this.fail_load(e.to_string(), cx);
                    cx.emit(PdfEvent::LockChanged);
                }
            });
        })
        .detach();
    }

    /// Record a terminal load failure (the message renders in the viewer) and
    /// tell the host.
    fn fail_load(&mut self, msg: String, cx: &mut Context<Self>) {
        self.load_error = Some(msg.into());
        cx.emit(PdfEvent::LoadFailed);
        cx.notify();
    }

    /// The terminal read/parse failure shown in place of the viewer, if any.
    pub fn load_error(&self) -> Option<&SharedString> {
        self.load_error.as_ref()
    }

    /// Set the handler behind the failure pane's "Open in system viewer"
    /// button — a graceful hand-off for files hayro can't parse (unsupported
    /// encryption handlers, exotic features). Without one, the pane shows
    /// only the error text.
    pub fn set_on_open_external(&mut self, f: OpenExternalFn) {
        self.on_open_external = Some(f);
    }

    /// Set the highlights to draw — the host derives these from its own store (e.g.
    /// the markdown blocks that link this PDF). Pages with highlights extract their
    /// text layer lazily as they scroll into view, then each quote is located and
    /// boxed. (`markup` feature.)
    #[cfg(feature = "markup")]
    pub fn set_highlights(&mut self, highlights: Vec<Highlight>, cx: &mut Context<Self>) {
        self.highlights = highlights;
        cx.notify();
    }

    /// Set the handler invoked with a highlight's `id` when it's clicked (e.g. to jump
    /// to the source note). (`markup` feature.)
    #[cfg(feature = "markup")]
    pub fn set_on_highlight(&mut self, handler: HighlightClickFn) {
        self.on_highlight = Some(handler);
    }

    /// Set the handler invoked when a drag-selection finishes. (`markup` feature.)
    #[cfg(feature = "markup")]
    pub fn set_on_create_highlight(&mut self, handler: CreateHighlightFn) {
        self.on_create = Some(handler);
    }

    /// Toggle "highlight mode": when on, dragging over text selects it and fires the
    /// create handler instead of doing nothing. (`markup` feature.)
    #[cfg(feature = "markup")]
    pub fn toggle_select_mode(&mut self, cx: &mut Context<Self>) {
        self.selecting = !self.selecting;
        self.area_mode = false;
        self.sel_drag = None;
        // Turning highlight mode on pops the color picker down; off hides it.
        self.palette_open = self.selecting && !self.palette.is_empty();
        cx.notify();
    }

    /// Toggle "area mode": like highlight mode, but a drag marks a page *region*
    /// (an image/figure box) instead of selecting text, firing [`CreateAreaFn`]
    /// on release. Turning it on turns text-highlight mode's selection off (they
    /// share the pen state); turning either mode off clears the other.
    /// (`markup` feature.)
    #[cfg(feature = "markup")]
    pub fn toggle_area_mode(&mut self, cx: &mut Context<Self>) {
        if self.selecting && self.area_mode {
            self.selecting = false;
            self.area_mode = false;
        } else {
            self.selecting = true;
            self.area_mode = true;
        }
        self.sel_drag = None;
        self.palette_open = self.selecting && !self.palette.is_empty();
        cx.notify();
    }

    /// Set the handler invoked when an area (box) drag finishes. (`markup` feature.)
    #[cfg(feature = "markup")]
    pub fn set_on_create_area(&mut self, f: CreateAreaFn, _cx: &mut Context<Self>) {
        self.on_create_area = Some(f);
    }

    /// Set the highlight colors the picker offers, as `(label, fill)` pairs. The label
    /// is opaque to the viewer — it's echoed back via [`CreateHighlightFn`] so the host
    /// can store it (and map it back to a fill for [`set_highlights`]). (`markup`.)
    #[cfg(feature = "markup")]
    pub fn set_highlight_palette(
        &mut self,
        palette: Vec<(SharedString, Hsla)>,
        cx: &mut Context<Self>,
    ) {
        self.palette = palette;
        if self.active_color >= self.palette.len() {
            self.active_color = 0;
        }
        cx.notify();
    }

    /// The fill of the currently-selected palette color (default yellow if unset).
    #[cfg(feature = "markup")]
    fn active_color_hsla(&self) -> Hsla {
        self.palette
            .get(self.active_color)
            .map(|(_, c)| *c)
            .unwrap_or_else(|| hsla(0.14, 0.95, 0.55, 1.0))
    }

    /// The label of the currently-selected palette color (empty if unset).
    #[cfg(feature = "markup")]
    fn active_color_name(&self) -> SharedString {
        self.palette
            .get(self.active_color)
            .map(|(n, _)| n.clone())
            .unwrap_or_default()
    }

    /// Jump to a highlight from its note: scroll `page` into view (bringing its first
    /// highlight near the top when that page's text is already extracted) and briefly
    /// flash the page's highlights so the eye finds them. (`markup` feature.)
    #[cfg(feature = "markup")]
    pub fn reveal_highlight(&mut self, page: usize, cx: &mut Context<Self>) {
        if self.dims.is_empty() {
            // The document is still loading; apply the jump once it's measured.
            self.pending_reveal = Some(page);
            return;
        }
        let page = page.min(self.dims.len() - 1);
        let pw = self.page_width();
        // Default to the page top (like `go_to_page`); if the text is ready, scroll so
        // the first highlight on the page sits just below the viewport top.
        let mut y = if page == 0 {
            0.0
        } else {
            page_top_y(&self.dims, pw, page)
        };
        if let Some(TextSlot::Ready(pt)) = self.page_text.get(&page) {
            if let Some(h) = self.highlights.iter().find(|h| h.page == page) {
                if let Some(r) = pt.locate(&h.quote, h.occurrence).first() {
                    let disp_h = display_height(self.dims[page], pw);
                    y = (page_top_y(&self.dims, pw, page) + r.y * disp_h - 48.0).max(0.0);
                }
            }
        }
        self.scroll.set_offset(point(px(0.0), px(-y)));
        // Flash, then clear after a beat (unless a newer reveal supersedes this one).
        self.flash = Some(page);
        self.flash_gen = self.flash_gen.wrapping_add(1);
        let token = self.flash_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1200))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.flash_gen == token {
                    this.flash = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // ───────────────────────────── Find-in-PDF (search) ─────────────────────────────

    /// Toggle the find bar. On open, extract every page's text (off-thread, cached)
    /// and compute matches; on close, drop them. (`search` feature.)
    #[cfg(feature = "search")]
    pub fn toggle_search(&mut self, cx: &mut Context<Self>) {
        self.search_open = !self.search_open;
        if self.search_open {
            self.ensure_all_text(cx);
            self.recompute_matches(true, cx);
            if let Some(i) = self.current_match {
                self.goto_match(i, cx);
            }
        } else {
            self.matches.clear();
            self.current_match = None;
        }
        cx.notify();
    }

    /// Close the find bar and clear matches. (`search` feature.)
    #[cfg(feature = "search")]
    pub fn close_search(&mut self, cx: &mut Context<Self>) {
        self.search_open = false;
        self.matches.clear();
        self.current_match = None;
        cx.notify();
    }

    /// Re-run the search after the query changed: recompute matches and jump to the
    /// first one. (`search` feature.)
    #[cfg(feature = "search")]
    fn on_search_query_changed(&mut self, cx: &mut Context<Self>) {
        self.ensure_all_text(cx);
        self.recompute_matches(true, cx);
        if let Some(i) = self.current_match {
            self.goto_match(i, cx);
        }
    }

    /// Kick off text extraction for every page (idempotent, cached), so a search sees
    /// pages that were never scrolled into view. (`search` feature.)
    #[cfg(feature = "search")]
    fn ensure_all_text(&mut self, cx: &mut Context<Self>) {
        for p in 0..self.dims.len() {
            self.ensure_page_text(p, cx);
        }
    }

    /// Rebuild the match list from every page whose text is ready. With
    /// `reset_current`, focus the first match; otherwise keep the focused match (by
    /// page + position) across the rebuild, so a mid-sweep refresh doesn't jump. (`search`.)
    #[cfg(feature = "search")]
    fn recompute_matches(&mut self, reset_current: bool, cx: &mut Context<Self>) {
        let prev = if reset_current {
            None
        } else {
            self.current_match
                .and_then(|i| self.matches.get(i))
                .map(|m| (m.page, m.rects.first().map(|r| r.y).unwrap_or(0.0)))
        };
        self.matches.clear();
        let q = self.search_query.trim().to_string();
        if !q.is_empty() {
            for page in 0..self.dims.len() {
                if let Some(TextSlot::Ready(pt)) = self.page_text.get(&page) {
                    for rects in pt.find_matches(&q) {
                        if !rects.is_empty() {
                            self.matches.push(SearchMatch { page, rects });
                        }
                    }
                }
            }
        }
        self.current_match = if self.matches.is_empty() {
            None
        } else if let Some((pg, y)) = prev {
            self.matches
                .iter()
                .enumerate()
                .filter(|(_, m)| m.page == pg)
                .min_by(|(_, a), (_, b)| {
                    let da = (a.rects.first().map(|r| r.y).unwrap_or(0.0) - y).abs();
                    let db = (b.rects.first().map(|r| r.y).unwrap_or(0.0) - y).abs();
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i)
                .or(Some(0))
        } else {
            // Fresh query: start from the page the user is on, not the document top.
            self.match_from_viewport()
        };
        cx.notify();
    }

    /// The index of the first match at or below the current viewport top, so opening
    /// the find bar (or editing the query) starts from the page being read rather than
    /// the start of the document. Wraps to the first match if none are below. Matches
    /// are in reading order, so the first one past the fold is just `position`. (`search`.)
    #[cfg(feature = "search")]
    fn match_from_viewport(&self) -> Option<usize> {
        if self.matches.is_empty() {
            return None;
        }
        let pw = self.page_width();
        let scroll_y = f32::from(-self.scroll.offset().y).max(0.0);
        let idx = self.matches.iter().position(|m| {
            let ry = m.rects.first().map(|r| r.y).unwrap_or(0.0);
            page_top_y(&self.dims, pw, m.page) + ry * display_height(self.dims[m.page], pw)
                >= scroll_y
        });
        Some(idx.unwrap_or(0))
    }

    /// Focus the next match (wrapping) and scroll to it. (`search` feature.)
    #[cfg(feature = "search")]
    pub fn next_match(&mut self, cx: &mut Context<Self>) {
        if self.matches.is_empty() {
            return;
        }
        let n = self.matches.len();
        let i = self.current_match.map_or(0, |c| (c + 1) % n);
        self.current_match = Some(i);
        self.goto_match(i, cx);
    }

    /// Focus the previous match (wrapping) and scroll to it. (`search` feature.)
    #[cfg(feature = "search")]
    pub fn prev_match(&mut self, cx: &mut Context<Self>) {
        if self.matches.is_empty() {
            return;
        }
        let n = self.matches.len();
        let i = self.current_match.map_or(0, |c| (c + n - 1) % n);
        self.current_match = Some(i);
        self.goto_match(i, cx);
    }

    /// Bring match `idx` into view — but only scroll if it isn't already comfortably
    /// visible, so starting a search on the page you're reading doesn't yank it around.
    /// When it does scroll, the match lands a little below the viewport top. (`search`.)
    #[cfg(feature = "search")]
    fn goto_match(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.dims.is_empty() {
            return;
        }
        let Some(m) = self.matches.get(idx) else {
            return;
        };
        let page = m.page.min(self.dims.len() - 1);
        let ry = m.rects.first().map(|r| r.y).unwrap_or(0.0);
        let rh = m.rects.first().map(|r| r.h).unwrap_or(0.0);
        let pw = self.page_width();
        let disp_h = display_height(self.dims[page], pw);
        let top = page_top_y(&self.dims, pw, page) + ry * disp_h;
        let bottom = top + rh * disp_h;
        let scroll_y = f32::from(-self.scroll.offset().y).max(0.0);
        let viewport_h = f32::from(self.scroll.bounds().size.height).max(1.0);
        if top < scroll_y + 8.0 || bottom > scroll_y + viewport_h - 8.0 {
            let y = (top - 80.0).max(0.0);
            self.scroll.set_offset(point(px(0.0), px(-y)));
        }
        cx.notify();
    }

    /// Map a window-space point to the page it's over and normalized page coords.
    ///
    /// Uses gpui's *actual* per-page laid-out bounds (`bounds_for_item`) rather than
    /// re-summing `display_height`. That sum drifts from gpui's pixel-snapped layout
    /// (~0.18px per Letter page), which by ~page 150 of a long PDF lands the highlight a
    /// couple of text rows off the cursor. `bounds_for_item` is in the scroll element's
    /// unscrolled frame, so the cursor is shifted by the scroll offset to match.
    /// (`markup` feature.)
    #[cfg(feature = "markup")]
    fn point_to_page(&self, pos: gpui_kit::Point<gpui_kit::Pixels>) -> Option<(usize, NormPoint)> {
        let probe = f32::from(pos.y) - f32::from(self.scroll.offset().y);
        for i in 0..self.dims.len() {
            let Some(cb) = self.scroll.bounds_for_item(i) else {
                continue;
            };
            let top = f32::from(cb.origin.y);
            let h = f32::from(cb.size.height);
            if h > 0.0 && probe >= top && probe < top + h {
                let left = f32::from(cb.origin.x);
                let w = f32::from(cb.size.width).max(1.0);
                return Some((
                    i,
                    NormPoint {
                        x: ((f32::from(pos.x) - left) / w).clamp(0.0, 1.0),
                        y: ((probe - top) / h).clamp(0.0, 1.0),
                    },
                ));
            }
        }
        None
    }

    /// Extract `page`'s text layer off-thread (cached), so its highlights can be
    /// located on the next frame. (`markup` feature.)
    #[cfg(feature = "markup")]
    fn ensure_page_text(&mut self, page: usize, cx: &mut Context<Self>) {
        if self.page_text.contains_key(&page) {
            return;
        }
        let Some(pdf) = self.pdf.clone() else {
            return;
        };
        self.page_text.insert(page, TextSlot::Loading);
        cx.spawn(async move |this, cx| {
            let extracted = cx
                .background_executor()
                .spawn(async move { extract_page_text(&pdf, page) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.page_text.insert(
                    page,
                    match extracted {
                        Some(pt) => TextSlot::Ready(pt),
                        None => TextSlot::Failed,
                    },
                );
                cx.notify();
                // If a search is running and this was the last page to extract, fold in
                // its matches (keeping the focused one). Doing it once at the end keeps
                // the whole-document sweep from re-searching on every page.
                #[cfg(feature = "search")]
                if this.search_open
                    && !this.search_query.trim().is_empty()
                    && !this
                        .page_text
                        .values()
                        .any(|s| matches!(s, TextSlot::Loading))
                {
                    this.recompute_matches(false, cx);
                }
            });
        })
        .detach();
    }

    /// Free every rasterized page — CPU pixel buffer (by dropping the `Arc`s) *and*
    /// the GPU atlas texture. gpui caches one atlas texture per `RenderImage` on
    /// paint and only frees it via `drop_image`; a raw `ImageSource::Render` is never
    /// auto-evicted, so call this before dropping the view or the textures leak.
    pub fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for arc in std::mem::take(&mut self.pending_drops) {
            cx.drop_image(arc, Some(window));
        }
        self.cache = Arc::default();
        self.pdf = None;
        self.bytes = None;
        for slot in std::mem::take(&mut self.pages) {
            for arc in slot.image.into_iter().chain(slot.thumbnail) {
                cx.drop_image(arc, Some(window));
            }
        }
    }

    /// Free the viewer's GPU textures but **keep** its rendered page bitmaps —
    /// for a host moving this view to a different window (e.g. a tab drag). The
    /// old window's textures are released now; the kept bitmaps re-upload
    /// wherever the view next paints, so its pages appear there immediately,
    /// with scroll, zoom, and (for an encrypted file) the unlocked state intact.
    pub fn detach_textures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for arc in std::mem::take(&mut self.pending_drops) {
            cx.drop_image(arc, Some(window));
        }
        for slot in &self.pages {
            for arc in slot.image.iter().chain(&slot.thumbnail) {
                cx.drop_image(arc.clone(), Some(window));
            }
        }
    }

    /// Set the zoom factor (clamped), keeping the current page in view. Visible pages
    /// re-render crisp at the new scale; their current bitmaps stay on screen
    /// (rescaled) until the fresh ones land, so nothing blanks.
    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        // A manual zoom takes over from any active fit mode.
        self.fit = None;
        self.apply_zoom(zoom, cx);
    }

    fn apply_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let z = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        if (z - self.zoom).abs() < 0.001 {
            return;
        }
        let anchor = self.current_page_index();
        self.zoom = z;
        self.generation = self.generation.wrapping_add(1);
        self.go_to_page(anchor, cx);
        cx.notify();
    }

    /// Fit the page column to the viewport width. Sticky: re-fits as the
    /// viewer resizes, until a manual zoom (buttons, ⌘±/⌘0, [`set_zoom`])
    /// takes over. Toggles off if already active.
    ///
    /// [`set_zoom`]: Self::set_zoom
    pub fn fit_width(&mut self, cx: &mut Context<Self>) {
        self.toggle_fit(FitMode::Width, cx);
    }

    /// Fit the whole current page inside the viewport (both axes). Sticky
    /// like [`fit_width`](Self::fit_width); toggles off if already active.
    pub fn fit_page(&mut self, cx: &mut Context<Self>) {
        self.toggle_fit(FitMode::Page, cx);
    }

    fn toggle_fit(&mut self, mode: FitMode, cx: &mut Context<Self>) {
        self.fit = if self.fit == Some(mode) {
            None
        } else {
            Some(mode)
        };
        self.apply_fit(cx);
        cx.notify();
    }

    /// Compute + apply the zoom for the active fit mode against the current
    /// viewport. No-op before first layout (render re-applies once bounds are
    /// known) or with no fit active.
    fn apply_fit(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.fit else {
            return;
        };
        let vp = self.scroll.bounds().size;
        let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
        if vw <= 1.0 || vh <= 1.0 {
            return;
        }
        self.fit_viewport = (vw, vh);
        // Chrome around the page column: the overlay scrollbar plus the page
        // slots' 1px borders and a hair of breathing room.
        let avail_w = (vw - SCROLLBAR_W - 6.0).max(50.0);
        let zoom = match mode {
            FitMode::Width => avail_w / PAGE_WIDTH,
            FitMode::Page => {
                let (pw, ph) = self
                    .dims
                    .get(self.current_page_index())
                    .copied()
                    .filter(|(w, h)| *w > 0.0 && *h > 0.0)
                    .unwrap_or((612.0, 792.0));
                let avail_h = (vh - 2.0 * PAGE_PAD_Y).max(50.0);
                (avail_h / (PAGE_WIDTH * (ph / pw))).min(avail_w / PAGE_WIDTH)
            }
        };
        self.apply_zoom(zoom, cx);
    }

    /// Zoom in one step.
    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(self.zoom * ZOOM_STEP, cx);
    }

    /// Zoom out one step.
    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(self.zoom / ZOOM_STEP, cx);
    }

    /// Reset zoom to 100%.
    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(1.0, cx);
    }

    /// Scroll so page `index` (0-based, clamped) is at the top of the viewport.
    pub fn go_to_page(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.dims.is_empty() {
            return;
        }
        let i = index.min(self.dims.len() - 1);
        // Align page `i`'s top with the viewport top so the page counter (which reads
        // the topmost visible page from the scroll offset) agrees with where we land.
        // Page 0 goes to the true document top (keeping its column padding).
        let y = if i == 0 {
            0.0
        } else {
            page_top_y(&self.dims, self.page_width(), i)
        };
        self.scroll.set_offset(point(px(0.0), px(-y)));
        cx.notify();
    }

    /// Toggle the table-of-contents (outline) panel.
    pub fn toggle_toc(&mut self, cx: &mut Context<Self>) {
        self.toc_open = !self.toc_open;
        cx.notify();
    }

    /// Whether the document has an outline (bookmarks) to show.
    pub fn has_outline(&self) -> bool {
        !self.outline.is_empty()
    }

    /// Go to the next page.
    pub fn next_page(&mut self, cx: &mut Context<Self>) {
        self.go_to_page(self.current_page_index() + 1, cx);
    }

    /// Go to the previous page.
    pub fn prev_page(&mut self, cx: &mut Context<Self>) {
        self.go_to_page(self.current_page_index().saturating_sub(1), cx);
    }

    /// On-screen column width at the current zoom.
    fn page_width(&self) -> f32 {
        self.base_width.unwrap_or(PAGE_WIDTH) * self.zoom
    }

    /// Number of pages once the document has loaded (0 while loading).
    pub fn page_count(&self) -> usize {
        self.dims.len()
    }

    /// Current visible page index (0-based).
    pub fn current_page(&self) -> usize {
        self.current_page_index()
    }

    /// Current zoom factor (1.0 = 100%).
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Whether the document has loaded and is ready to render.
    pub fn is_loaded(&self) -> bool {
        !self.dims.is_empty() && self.load_error.is_none() && !self.locked
    }

    /// First page aspect ratio (width / height), once measured.
    pub fn page_aspect(&self) -> Option<f32> {
        self.dims.first().and_then(|(w, h)| if *w > 0.0 && *h > 0.0 { Some(w / h) } else { None })
    }

    /// Set the page-column base width (viewport width minus padding, before zoom).
    pub fn set_base_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let w = width.max(120.0);
        if self.base_width.is_some_and(|cur| (cur - w).abs() < 0.5) {
            return;
        }
        let anchor = self.current_page_index();
        self.base_width = Some(w);
        self.generation = self.generation.wrapping_add(1);
        self.go_to_page(anchor, cx);
        cx.notify();
    }

    /// Apply per-page clockwise rotation deltas (degrees). Re-lays out rotated pages.
    pub fn set_page_rotations(&mut self, rotations: &[i32], cx: &mut Context<Self>) {
        if self.base_dims.is_empty() {
            self.rotations = rotations.to_vec();
            return;
        }
        let mut next = vec![0i32; self.base_dims.len()];
        for (i, r) in rotations.iter().enumerate() {
            if i < next.len() {
                next[i] = r.rem_euclid(360);
            }
        }
        if next == self.rotations {
            return;
        }
        let anchor = self.current_page_index();
        for (i, slot) in self.pages.iter_mut().enumerate() {
            if self.rotations.get(i) != next.get(i) {
                self.pending_drops.extend(slot.thumbnail.take());
            }
        }
        self.rotations = next;
        self.dims = self
            .base_dims
            .iter()
            .enumerate()
            .map(|(i, &(w, h))| {
                let r = self.rotations.get(i).copied().unwrap_or(0).rem_euclid(360);
                if r == 90 || r == 270 { (h, w) } else { (w, h) }
            })
            .collect();
        self.generation = self.generation.wrapping_add(1);
        self.go_to_page(anchor, cx);
        cx.notify();
    }

    /// Scrollbar geometry for the current frame, or `None` when the whole document
    /// fits the viewport (no scrollbar needed) or the viewport hasn't been laid out
    /// yet. Shared by `render` (to paint the thumb) and the drag handlers (to map the
    /// pointer back to a scroll offset), so they can't disagree.
    fn scrollbar_metrics(&self) -> Option<ScrollbarMetrics> {
        if self.dims.is_empty() {
            return None;
        }
        let bounds = self.scroll.bounds();
        let viewport_h = f32::from(bounds.size.height);
        if viewport_h < 1.0 {
            return None; // not laid out yet (first frame)
        }
        let page_width = self.page_width();
        // Mirror the page column's layout: `py(PAGE_PAD_Y)` top + bottom, each page's
        // display height, and `PAGE_GAP` between pages.
        let content_h = 2.0 * PAGE_PAD_Y
            + self
                .dims
                .iter()
                .map(|d| display_height(*d, page_width))
                .sum::<f32>()
            + (self.dims.len().saturating_sub(1)) as f32 * PAGE_GAP;
        if content_h <= viewport_h + 1.0 {
            return None; // everything fits — no scrollbar
        }
        let max_scroll = content_h - viewport_h;
        let scroll_y = f32::from(-self.scroll.offset().y).clamp(0.0, max_scroll);
        let track_h = viewport_h;
        // `.max().min()` rather than `.clamp()`: in a viewport shorter than the minimum
        // thumb, `MIN_THUMB_H > track_h` would make `clamp` panic.
        let thumb_h = (viewport_h / content_h * track_h)
            .max(MIN_THUMB_H)
            .min(track_h);
        let thumb_max_travel = (track_h - thumb_h).max(0.0);
        let thumb_top = if max_scroll > 0.0 {
            scroll_y / max_scroll * thumb_max_travel
        } else {
            0.0
        };
        Some(ScrollbarMetrics {
            track_top: f32::from(bounds.origin.y),
            track_h,
            thumb_h,
            thumb_top,
            max_scroll,
            thumb_max_travel,
        })
    }

    /// The page across the middle of the viewport.
    fn current_page_index(&self) -> usize {
        let mid = f32::from(-self.scroll.offset().y + self.scroll.bounds().size.height / 2.0);
        current_page(&self.dims, self.page_width(), mid)
    }

    /// Keep only the pages near the viewport rasterized: render missing / stale
    /// visible pages (at a DPI-, zoom-, and quality-aware scale) and evict the rest.
    /// Called every frame from `render` — cheap (a window calc + slot scan); it only
    /// spawns/evicts when something actually changed. This is what bounds an open
    /// PDF's memory to the on-screen pages instead of the whole document.
    fn ensure_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Free atlas textures retired by an earlier re-render (we have a Window here).
        for arc in std::mem::take(&mut self.pending_drops) {
            cx.drop_image(arc, Some(window));
        }
        if self.dims.is_empty() || self.pdf.is_none() {
            return; // not loaded yet (still reading/parsing)
        }

        // A host quality change invalidates every bitmap (new scale), like a zoom.
        let quality = (self.quality)().clamp(MIN_QUALITY, MAX_QUALITY);
        if (quality - self.last_quality).abs() > 0.01 || self.last_scale_factor != window.scale_factor() {
            self.last_scale_factor = window.scale_factor();
            self.last_quality = quality;
            self.generation = self.generation.wrapping_add(1);
        }

        let page_width = self.page_width();
        let scale_factor = window.scale_factor();
        let scroll_y = f32::from(-self.scroll.offset().y);
        let viewport_h = f32::from(self.scroll.bounds().size.height);
        let (start, end) = keep_window(&self.dims, page_width, scroll_y, viewport_h);
        let generation = self.generation;

        // Extract the text layer (off-thread, cached) for visible pages that need it:
        // pages with highlights, so they can be located + drawn — and, while in
        // highlight mode, *every* visible page, so a drag can select text even on a
        // page that has no highlights yet. Before the early-out below, so an
        // already-rendered page still gets its text extracted.
        #[cfg(feature = "markup")]
        {
            let mut pages: Vec<usize> = self
                .highlights
                .iter()
                .filter(|h| h.region.is_none())
                .map(|h| h.page)
                .filter(|p| (start..=end).contains(p))
                .collect();
            if self.selecting && !self.area_mode {
                pages.extend(start..=end);
            }
            pages.sort_unstable();
            pages.dedup();
            for p in pages {
                self.ensure_page_text(p, cx);
            }
        }

        // Decide what to (re-)render. A visible page renders if it has no bitmap or
        // a stale-generation one; it keeps showing the old bitmap meanwhile.
        // Off-window pages stay cached in memory (so scrolling back is instant);
        // stale off-window bitmaps are dropped, and valid cached pages are evicted
        // least-recently-used only when the memory budget is exceeded.
        self.usage_tick = self.usage_tick.wrapping_add(1);
        let tick = self.usage_tick;
        let mut to_render: Vec<usize> = Vec::new();
        let mut to_evict: Vec<Arc<RenderImage>> = Vec::new();
        let mut evict_candidates: Vec<(u64, usize, usize)> = Vec::new();
        let mut cached_bytes = 0usize;
        let mut thumbnail_bytes = 0;
        let mut thumbnails = Vec::new();
        let mut available = MAX_PAGE_JOBS;
        for (i, slot) in self.pages.iter_mut().enumerate() {
            let in_window = i >= start && i <= end;
            if slot.loading {
                available = available.saturating_sub(1);
            }
            if let Some(small) = &slot.thumbnail {
                let bytes = render_image_bytes(small);
                thumbnail_bytes += bytes;
                if !in_window {
                    thumbnails.push((slot.last_used, i, bytes));
                }
            }
            if in_window {
                slot.last_used = tick;
                if !slot.loading && (slot.image.is_none() || slot.image_gen != generation) {
                    to_render.push(i);
                }
                if let Some(arc) = &slot.image {
                    cached_bytes += render_image_bytes(arc);
                }
            } else if let Some(arc) = &slot.image {
                if slot.image_gen != generation {
                    let old = slot.image.take().unwrap();
                    slot.image_gen = 0;
                    to_evict.push(old);
                } else {
                    cached_bytes += render_image_bytes(arc);
                    evict_candidates.push((slot.last_used, i, render_image_bytes(arc)));
                }
            }
        }
        for idx in choose_evictions(evict_candidates, cached_bytes, PAGE_CACHE_BUDGET_BYTES) {
            if let Some(slot) = self.pages.get_mut(idx) {
                if let Some(old) = slot.image.take() {
                    slot.image_gen = 0;
                    to_evict.push(old);
                }
            }
        }
        for idx in choose_evictions(thumbnails, thumbnail_bytes, THUMBNAIL_BUDGET_BYTES) {
            to_evict.extend(self.pages[idx].thumbnail.take());
        }
        for arc in to_evict {
            cx.drop_image(arc, Some(window));
        }
        if to_render.is_empty() || available == 0 {
            return;
        }

        // Render the pages closest to the middle of the window first, so the page
        // you're looking at fills in before its neighbors.
        let center = self.current_page_index();
        to_render.sort_by_key(|&i| (i as i64 - center as i64).unsigned_abs());

        let pdf = self.pdf.clone().unwrap();
        for i in to_render.into_iter().take(available) {
            self.pages[i].loading = true;
            let session = Arc::downgrade(&self.cache);
            let pdf = pdf.clone();
            let rotation = self.rotations.get(i).copied().unwrap_or(0).rem_euclid(360);
            let base_w = self.base_dims.get(i).map(|d| d.0).unwrap_or(self.dims[i].0);
            let base_h = self.base_dims.get(i).map(|d| d.1).unwrap_or(self.dims[i].1);
            let source_width = if rotation == 90 || rotation == 270 { base_h } else { base_w };
            let scale = render_scale(page_width, scale_factor, quality, source_width);
            let key = (i, scale.to_bits(), rotation);
            cx.spawn(async move |this, cx| {
                let cache = session.clone();
                let result = cx.background_executor().spawn(async move {
                    let hit = cache.upgrade()?.get(key);
                    let fresh = hit.is_none();
                    let image = hit.or_else(|| render_page_with_rotation(&pdf, i, scale, rotation).ok())?;
                    let small = page_cache::thumbnail(&image);
                    Some((image, small, fresh))
                }).await;
                // Publish before compressing for disk. Keep finished pages even
                // when the viewport moved while the worker was running.
                let write = this.update(cx, |this, cx| {
                    if !session.ptr_eq(&Arc::downgrade(&this.cache)) {
                        return None;
                    }
                    let slot = this.pages.get_mut(i)?;
                    slot.loading = false;
                    cx.notify();
                    let (image, small, fresh) = result?;
                    if this.generation != generation {
                        return None;
                    }
                    this.pending_drops.extend(slot.image.replace(image.clone()));
                    this.pending_drops.extend(std::mem::replace(&mut slot.thumbnail, small));
                    slot.image_gen = generation;
                    // Count pending writes against the job limit too.
                    slot.loading = fresh;
                    fresh.then_some(image)
                }).ok().flatten();
                if let Some(image) = write {
                    let cache = session.clone();
                    cx.background_executor().spawn(async move {
                        if let Some(cache) = cache.upgrade() {
                            cache.store(key, &image);
                        }
                    }).await;
                    let _ = this.update(cx, |this, cx| {
                        if session.ptr_eq(&Arc::downgrade(&this.cache)) {
                            this.pages[i].loading = false;
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
    }

    /// One header control button (clickable, hover-highlighted).
    fn control(
        &self,
        id: &'static str,
        label: impl Into<gpui_kit::SharedString>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let style = (self.style)();
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(20.0))
            .px(px(6.0))
            .py(px(1.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .text_color(style.header_fg)
            .hover(|s| s.bg(style.placeholder_bg))
            .child(label.into())
    }

    /// Build a `.tooltip(..)` closure for a header control. gpui core has the tooltip
    /// *hook* but no tooltip *view* (those live in higher-level UI crates we don't
    /// depend on), so we render a small themed one ([`Tip`]), reading colors through
    /// the same style closure at show time.
    ///
    /// Header tooltips stay hidden while a popover (color row, find bar) is open:
    /// they drop down right where the popovers sit.
    fn tip(
        &self,
        text: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        self.tip_if(!self.popover_open(), text)
    }

    /// Is a header popover (color row, find bar) open?
    fn popover_open(&self) -> bool {
        #[cfg(feature = "markup")]
        if self.palette_open {
            return true;
        }
        self.find_open()
    }

    /// Is the find bar open? (Always false without the `search` feature.)
    fn find_open(&self) -> bool {
        #[cfg(feature = "search")]
        return self.search_open;
        #[cfg(not(feature = "search"))]
        false
    }

    /// [`Self::tip`] that shows nothing unless `show` holds. gpui's tooltip
    /// hook always wants a view, so a hidden one is an empty [`Tip`].
    fn tip_if(
        &self,
        show: bool,
        text: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let style_fn = self.style.clone();
        let text: SharedString = if show {
            platform_keys(&text.into()).into()
        } else {
            SharedString::default()
        };
        move |_window, cx| {
            let s = style_fn();
            let text = text.clone();
            cx.new(move |_| Tip {
                text,
                fg: s.header_fg,
                bg: solid(s.bg),
                border: s.border,
            })
            .into()
        }
    }
}

impl EventEmitter<PdfEvent> for PdfView {}

impl Render for PdfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A sticky fit mode re-fits when the viewport size changes (window or
        // sidebar resize) — and computes the first real fit once layout exists.
        if self.fit.is_some() {
            let vp = self.scroll.bounds().size;
            let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
            if (vw - self.fit_viewport.0).abs() > 1.0 || (vh - self.fit_viewport.1).abs() > 1.0 {
                self.apply_fit(cx);
            }
        }
        // Keep only the on-screen pages rasterized for the current scroll position.
        self.ensure_window(window, cx);
        let style = (self.style)();

        if let Some(err) = &self.load_error {
            return load_failed(style, err.clone(), self.on_open_external.clone())
                .into_any_element();
        }
        if self.dims.is_empty() {
            return loading(style).into_any_element();
        }

        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let total = self.dims.len();
        let page_width = self.page_width();
        let current = self.current_page_index();

        // Page slots are *direct* children of the scroll container (assembled below), so
        // `ScrollHandle::bounds_for_item(i)` yields page `i`'s real laid-out bounds —
        // which `point_to_page` maps the cursor against, instead of re-summing
        // `display_height`. That sum drifts from gpui's pixel-snapped layout (~0.18px per
        // Letter page → ~2 text rows off by page 150 of a long PDF).
        let mut slots: Vec<gpui_kit::AnyElement> = Vec::with_capacity(self.dims.len());
        for (i, dim) in self.dims.iter().enumerate() {
            let disp_h = display_height(*dim, page_width);
            let slot = div()
                .relative()
                // The scroll container is now a flex column, so pages must NOT shrink to
                // fit the viewport — keep their full height and let the column overflow.
                .flex_shrink_0()
                .w(px(page_width))
                .h(px(disp_h))
                .rounded(px(12.0))
                .border_1()
                .border_color(style.border)
                .overflow_hidden();
            let slot = match self.pages.get(i).and_then(|s| s.image.as_ref().or(s.thumbnail.as_ref())) {
                Some(image) => slot.child(img(image.clone()).w(px(page_width)).h(px(disp_h))),
                // No bitmap yet: a sized placeholder so layout is stable; it fills in
                // once rasterized.
                None => slot
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(style.placeholder_bg)
                    .child(
                        div()
                            .text_color(style.placeholder_fg)
                            .child(format!("#{}", i + 1)),
                    ),
            };
            // Markup: overlay a translucent, clickable box on each line of every
            // located quote on this page.
            #[cfg(feature = "markup")]
            let slot = {
                let mut slot = slot;
                // Brighten + outline the page's highlights briefly after a jump from
                // a note, so the clicked one is easy to spot.
                let flashing = self.flash == Some(i);
                for h in self.highlights.iter().filter(|h| h.page == i) {
                    let fill = Hsla {
                        a: if flashing { 0.6 } else { 0.35 },
                        ..h.color
                    };
                    // An area highlight is its stored rect; a quote highlight is
                    // one rect per located line (needs the page's text layer).
                    let rects: Vec<NormRect> = match h.region {
                        Some(r) => vec![r],
                        None => match self.page_text.get(&i) {
                            Some(TextSlot::Ready(pt)) => pt.locate(&h.quote, h.occurrence),
                            _ => Vec::new(),
                        },
                    };
                    for (ri, r) in rects.into_iter().enumerate() {
                        let id = h.id;
                        let mut hl = div()
                            .id(gpui_kit::SharedString::from(format!(
                                "pdf-hl-{i}-{}-{ri}",
                                h.id
                            )))
                            .absolute()
                            .left(px(r.x * page_width))
                            .top(px(r.y * disp_h))
                            .w(px(r.w * page_width))
                            .h(px(r.h * disp_h))
                            .rounded(px(1.0))
                            .bg(fill)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(cb) = this.on_highlight.clone() {
                                    cb(id, window, cx);
                                }
                            }));
                        if flashing {
                            hl = hl.border_1().border_color(Hsla { a: 0.95, ..h.color });
                        }
                        slot = slot.child(hl);
                    }
                }
                // Live drag feedback: the raw box in area mode, the text
                // selection's line rects otherwise (also a finished copy selection).
                if let Some((pg, a, b)) = self.sel_drag.or(self.text_sel) {
                    if pg != i { } else {
                    let rects: Vec<NormRect> = if self.selecting && self.area_mode {
                        vec![norm_rect_between(a, b)]
                    } else if let Some(TextSlot::Ready(pt)) = self.page_text.get(&i) {
                        if let Some(sel) = pt.select(a, b) { sel.rects } else { Vec::new() }
                    } else {
                        Vec::new()
                    };
                    for r in rects {
                        slot = slot.child(
                            div()
                                .absolute()
                                .left(px(r.x * page_width))
                                .top(px(r.y * disp_h))
                                .w(px(r.w * page_width))
                                .h(px(r.h * disp_h))
                                .rounded(px(1.0))
                                .bg(hsla(0.58, 0.9, 0.55, 0.3)),
                        );
                    }
                    }
                }
                // Find-in-PDF: box every match on this page; emphasize the focused one.
                #[cfg(feature = "search")]
                for (mi, m) in self.matches.iter().enumerate() {
                    if m.page != i {
                        continue;
                    }
                    let current = self.current_match == Some(mi);
                    let fill = hsla(0.09, 0.95, 0.5, if current { 0.55 } else { 0.3 });
                    for r in &m.rects {
                        let mut b = div()
                            .absolute()
                            .left(px(r.x * page_width))
                            .top(px(r.y * disp_h))
                            .w(px(r.w * page_width))
                            .h(px(r.h * disp_h))
                            .rounded(px(1.0))
                            .bg(fill);
                        if current {
                            b = b.border_1().border_color(hsla(0.09, 0.95, 0.4, 0.95));
                        }
                        slot = slot.child(b);
                    }
                }
                slot
            };
            // Clickable link annotations: transparent overlays that navigate on click
            // (internal page jump or external URL), with a faint hover so they read as
            // links. Coordinates are normalized to the page, like highlights.
            let mut slot = slot;
            if let Some(links) = self.links.get(i) {
                for (li, link) in links.iter().enumerate() {
                    let target = link.target.clone();
                    slot = slot.child(
                        div()
                            .id(SharedString::from(format!("pdf-link-{i}-{li}")))
                            .absolute()
                            .left(px(link.x * page_width))
                            .top(px(link.y * disp_h))
                            .w(px(link.w * page_width))
                            .h(px(link.h * disp_h))
                            .rounded(px(2.0))
                            .cursor_pointer()
                            .hover(|h| h.bg(hsla(0.58, 0.9, 0.55, 0.12)))
                            .on_click(cx.listener(move |this, _, _window, cx| match &target {
                                LinkTarget::Page(p) => this.go_to_page(*p, cx),
                                LinkTarget::Uri(u) => cx.open_url(u),
                            })),
                    );
                }
            }
            // Form-field widgets (forms): transparent click targets like links,
            // with a faint hover so a fillable field reads as interactive. A
            // click emits FieldClicked with the widget's live window bounds —
            // the host toggles/seats an input and writes via set_form_value.
            #[cfg(feature = "forms")]
            {
                let (pw_pt, ph_pt) = self.dims[i];
                for (fi, field) in self.form_fields.iter().enumerate() {
                    if field.page != i || pw_pt <= 0.0 || ph_pt <= 0.0 {
                        continue;
                    }
                    let (x0, y0, x1, y1) = field.rect;
                    let (nx, ny) = (x0 / pw_pt, 1.0 - y1 / ph_pt);
                    let (nw, nh) = ((x1 - x0) / pw_pt, (y1 - y0) / ph_pt);
                    let f = field.clone();
                    slot = slot.child(
                        div()
                            .id(SharedString::from(format!("pdf-field-{i}-{fi}")))
                            .absolute()
                            .left(px(nx * page_width))
                            .top(px(ny * disp_h))
                            .w(px(nw * page_width))
                            .h(px(nh * disp_h))
                            .rounded(px(2.0))
                            .cursor_pointer()
                            .hover(|h| h.bg(hsla(0.25, 0.8, 0.5, 0.12)))
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                if let Some(bounds) =
                                    this.field_screen_bounds(f.page, (nx, ny, nw, nh))
                                {
                                    cx.emit(PdfEvent::FieldClicked {
                                        field: f.clone(),
                                        bounds,
                                    });
                                }
                            })),
                    );
                }
            }
            slots.push(slot.into_any_element());
        }

        // Click-to-edit page counter: shows "N / total", or the typed digits while
        // editing (Enter jumps, Esc cancels — handled in `on_key_down`).
        let counter_label = match &self.page_input {
            Some(buf) if !buf.is_empty() => format!("{buf} / {total}"),
            Some(_) => format!("⌷ / {total}"),
            None => format!("{} / {total}", current + 1),
        };
        let editing = self.page_input.is_some();
        let counter = div()
            .id("pdf-page-counter")
            .min_w(px(78.0))
            .flex()
            .items_center()
            .justify_center()
            .px(px(8.0))
            .py(px(1.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(if editing {
                style.header_fg
            } else {
                style.border
            })
            .text_color(style.header_muted)
            .cursor_pointer()
            .hover(|s| s.bg(style.placeholder_bg))
            .child(counter_label)
            .on_click(cx.listener(|this, _, window, cx| {
                this.page_input.get_or_insert_with(String::new);
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .tooltip(self.tip(format!("{} (⌘⌥G)", crate::i18n::t("pdfViewer.goTo"))));

        // The table-of-contents toggle sits at the left, next to the title, since the
        // panel opens on that side. Only shown when the PDF has an outline.
        let toc_toggle = self.has_outline().then(|| {
            let toc_bg = if self.toc_open {
                style.placeholder_bg
            } else {
                Hsla { a: 0.0, ..style.bg }
            };
            self.control("pdf-toc", "≡")
                .bg(toc_bg)
                .on_click(cx.listener(|this, _, _window, cx| this.toggle_toc(cx)))
                .tooltip(self.tip(crate::i18n::t("pdfViewer.contents")))
        });

        // Header: [☰] filename · N pages … (spacer) … page nav · zoom.
        let header = div()
            .flex_shrink_0()
            .px(px(16.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(style.border)
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .text_size(px(12.0))
            .text_color(style.header_fg)
            .children(toc_toggle)
            .child(format!("📄 {name}"))
            .child(
                div()
                    .text_color(style.header_muted)
                    .child(format!("· {} {total}", crate::i18n::t("documentInfo.pages"))),
            )
            .child(div().flex_1())
            .child(
                self.control("pdf-prev", "‹")
                    .on_click(cx.listener(|this, _, _window, cx| this.prev_page(cx)))
                    .tooltip(self.tip(format!("{} (PageUp)", crate::i18n::t("pdfViewer.previousPage")))),
            )
            .child(counter)
            .child(
                self.control("pdf-next", "›")
                    .on_click(cx.listener(|this, _, _window, cx| this.next_page(cx)))
                    .tooltip(self.tip(format!("{} (PageDown)", crate::i18n::t("pdfViewer.nextPage")))),
            )
            .child(div().w(px(1.0)).h(px(14.0)).mx(px(4.0)).bg(style.border))
            .child(
                self.control("pdf-zoom-out", "−")
                    .on_click(cx.listener(|this, _, _window, cx| this.zoom_out(cx)))
                    .tooltip(self.tip(format!("{} (⌘−)", crate::i18n::t("pdfViewer.zoomOut")))),
            )
            .child(
                self.control(
                    "pdf-zoom-reset",
                    format!("{}%", (self.zoom * 100.0).round() as i32),
                )
                .on_click(cx.listener(|this, _, _window, cx| this.reset_zoom(cx)))
                .tooltip(self.tip(format!("{} (⌘0)", crate::i18n::t("pdfViewer.resetZoom")))),
            )
            .child(
                self.control("pdf-zoom-in", "+")
                    .on_click(cx.listener(|this, _, _window, cx| this.zoom_in(cx)))
                    .tooltip(self.tip(if cfg!(target_os = "macos") {
                        format!("{} (⌘+)", crate::i18n::t("pdfViewer.zoomIn"))
                    } else {
                        format!("{} (Ctrl+=)", crate::i18n::t("pdfViewer.zoomIn"))
                    })),
            )
            .child(div().w(px(1.0)).h(px(14.0)).mx(px(4.0)).bg(style.border))
            .child({
                let mut c = self
                    .control("pdf-fit-width", "↔")
                    .on_click(cx.listener(|this, _, _window, cx| this.fit_width(cx)))
                    .tooltip(self.tip(crate::i18n::t("pdfViewer.fitWidth")));
                if self.fit == Some(FitMode::Width) {
                    c = c.bg(style.placeholder_bg);
                }
                c
            })
            .child({
                let mut c = self
                    .control("pdf-fit-page", "⤢")
                    .on_click(cx.listener(|this, _, _window, cx| this.fit_page(cx)))
                    .tooltip(self.tip(crate::i18n::t("pdfViewer.fitPage")));
                if self.fit == Some(FitMode::Page) {
                    c = c.bg(style.placeholder_bg);
                }
                c
            });

        // Open popovers (color row, find bar), stacked top to bottom under the
        // header's right end so they never overlap each other.
        #[cfg(feature = "markup")]
        let mut popovers: Vec<gpui_kit::AnyElement> = Vec::new();

        // Highlight-mode toggle + color picker (markup): the pen turns drag-to-select
        // on and pops a palette down; the active color shows as a chip beneath it.
        #[cfg(feature = "markup")]
        let header = {
            let mark_bg = if self.selecting {
                style.placeholder_bg
            } else {
                Hsla { a: 0.0, ..style.bg }
            };
            let active = self.active_color_hsla();
            let pen = div()
                .id("pdf-mark")
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(1.0))
                .min_w(px(20.0))
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .text_color(style.header_fg)
                .bg(mark_bg)
                .hover(|s| s.bg(style.placeholder_bg))
                .child("✎")
                .child(div().w(px(12.0)).h(px(2.0)).rounded(px(1.0)).bg(active))
                .on_click(cx.listener(|this, _, _window, cx| this.toggle_select_mode(cx)))
                .tooltip(self.tip(format!("{} (⌘⇧H)", crate::i18n::t("pdfViewer.highlight"))));
            // The area (box) tool: same pen state + palette, but a drag marks a
            // page region instead of selecting text — for figures and scans.
            let area_bg = if self.selecting && self.area_mode {
                style.placeholder_bg
            } else {
                Hsla { a: 0.0, ..style.bg }
            };
            let area = div()
                .id("pdf-area")
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(1.0))
                .min_w(px(20.0))
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .text_color(style.header_fg)
                .bg(area_bg)
                .hover(|s| s.bg(style.placeholder_bg))
                .child("⬚")
                .child(div().w(px(12.0)).h(px(2.0)).rounded(px(1.0)).bg(active))
                .on_click(cx.listener(|this, _, _window, cx| this.toggle_area_mode(cx)))
                .tooltip(self.tip(crate::i18n::t("pdfViewer.highlightArea")));

            // Color-picker row, joining the popover stack below the header.
            if self.palette_open && !self.palette.is_empty() {
                let mut row = div()
                    .flex()
                    .flex_row()
                    .gap_1()
                    .p(px(5.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(style.border)
                    .bg(solid(style.bg));
                for (i, (name, color)) in self.palette.iter().enumerate() {
                    let selected = i == self.active_color;
                    let color = *color;
                    row = row.child(
                        div()
                            .id(SharedString::from(format!("pdf-swatch-{i}")))
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(8.0))
                            .bg(color)
                            .border_2()
                            .border_color(if selected {
                                style.header_fg
                            } else {
                                Hsla { a: 0.0, ..style.bg }
                            })
                            .cursor_pointer()
                            // Swatch names drop below the row, onto the find bar
                            // when that's open too.
                            .tooltip(self.tip_if(!self.find_open(), name.clone()))
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.active_color = i;
                                this.selecting = true;
                                this.palette_open = false;
                                cx.notify();
                            })),
                    );
                }
                popovers.push(row.into_any_element());
            }

            header.child(div().flex().flex_row().gap(px(2.0)).child(pen).child(area))
        };

        // Find toggle (search): a magnifier that opens the find bar.
        #[cfg(feature = "search")]
        let header = {
            let bg = if self.search_open {
                style.placeholder_bg
            } else {
                Hsla { a: 0.0, ..style.bg }
            };
            header.child(
                self.control("pdf-find", "🔍")
                    .bg(bg)
                    .on_click(cx.listener(|this, _, _window, cx| this.toggle_search(cx)))
                    .tooltip(self.tip(format!("{} (⌘F)", crate::i18n::t("pdfViewer.find")))),
            )
        };

        let root = div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(style.bg)
            // Click the viewer to focus it (so keyboard shortcuts work); a mouse-down
            // on a page also starts a drag selection — a highlight in highlight
            // mode, else text to copy.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    #[cfg(feature = "markup")]
                    {
                        this.text_sel = None;
                        if let Some((pg, n)) = this.point_to_page(_ev.position) {
                            this.ensure_page_text(pg, cx);
                            this.sel_drag = Some((pg, n, n));
                        }
                        cx.notify();
                    }
                }),
            )
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                if !(ev.modifiers.control || ev.modifiers.platform) {
                    return;
                }
                cx.stop_propagation();
                let delta = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(p) => p.y * 24.0,
                };
                if delta.abs() < 0.01 {
                    return;
                }
                let dir = if delta < 0.0 { 1.0_f32 } else { -1.0_f32 };
                let step = if delta.abs() < 12.0 { 0.08_f32 } else { 0.25_f32 };
                let next = (this.zoom + dir * step).clamp(MIN_ZOOM, MAX_ZOOM);
                let next = (next * 100.0).round() / 100.0;
                let prev = this.zoom;
                let anchor_page = this.current_page_index();
                this.set_zoom(next, cx);
                let _ = anchor_page;
                let _ = prev;
                let _ = window;
            }))
            .on_pinch(cx.listener(|this, ev: &PinchEvent, _window, cx| {
                let next = (this.zoom + ev.delta * this.zoom).clamp(MIN_ZOOM, MAX_ZOOM);
                let next = (next * 100.0).round() / 100.0;
                this.set_zoom(next, cx);
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _window, cx| {
                let key = ev.keystroke.key.as_str();
                // Page-number entry mode swallows keys until Enter/Esc.
                if this.page_input.is_some() {
                    match key {
                        "escape" => {
                            this.page_input = None;
                            cx.notify();
                        }
                        "enter" => {
                            let n = this
                                .page_input
                                .as_deref()
                                .and_then(|s| s.trim().parse::<usize>().ok());
                            this.page_input = None;
                            if let Some(n) = n {
                                if !this.dims.is_empty() {
                                    this.go_to_page(n.saturating_sub(1).min(this.dims.len() - 1), cx);
                                }
                            }
                            cx.notify();
                        }
                        "backspace" => {
                            if let Some(b) = this.page_input.as_mut() {
                                b.pop();
                            }
                            cx.notify();
                        }
                        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()) => {
                            if let Some(b) = this.page_input.as_mut() {
                                if b.len() < 7 {
                                    b.push_str(k);
                                }
                            }
                            cx.notify();
                        }
                        _ => {}
                    }
                    return;
                }
                let secondary = ev.keystroke.modifiers.secondary(cx);
                // ⌘⌥G: jump to a page (focus the page-number field to type into).
                if secondary && ev.keystroke.modifiers.alt && key == "g" {
                    this.page_input.get_or_insert_with(String::new);
                    cx.notify();
                    return;
                }
                #[cfg(feature = "search")]
                {
                    // ⌘F toggles the find bar; ⌘G / ⌘⇧G step matches (bar open or not).
                    if secondary && key == "f" {
                        this.toggle_search(cx);
                        return;
                    }
                    if secondary && key == "g" {
                        if ev.keystroke.modifiers.shift {
                            this.prev_match(cx);
                        } else {
                            this.next_match(cx);
                        }
                        return;
                    }
                    // While the bar is open, type to edit the query and Enter/⇧Enter to
                    // step matches. Keys we don't consume (arrows, PageUp/Down…) fall
                    // through, so the page still scrolls with the bar open.
                    if this.search_open {
                        match key {
                            "escape" => {
                                this.close_search(cx);
                                return;
                            }
                            "enter" => {
                                if ev.keystroke.modifiers.shift {
                                    this.prev_match(cx);
                                } else {
                                    this.next_match(cx);
                                }
                                return;
                            }
                            "backspace" => {
                                this.search_query.pop();
                                this.on_search_query_changed(cx);
                                return;
                            }
                            _ => {
                                if let Some(ch) =
                                    ev.keystroke.key_char.as_ref().filter(|s| {
                                        !s.is_empty() && !s.chars().any(char::is_control)
                                    })
                                {
                                    this.search_query.push_str(ch);
                                    this.on_search_query_changed(cx);
                                    return;
                                }
                            }
                        }
                    }
                }
                // ⌘⇧H: toggle highlight mode.
                #[cfg(feature = "markup")]
                if secondary && ev.keystroke.modifiers.shift && key == "h" {
                    this.toggle_select_mode(cx);
                    return;
                }
                // ⌘C: copy the selected text.
                #[cfg(feature = "markup")]
                if secondary && key == "c" {
                    if let Some((pg, a, b)) = this.text_sel {
                        if let Some(TextSlot::Ready(pt)) = this.page_text.get(&pg) {
                            if let Some(text) = pt.selected_text(a, b) {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                                return;
                            }
                        }
                    }
                }
                match key {
                    "arrowleft" => this.prev_page(cx),
                    "arrowright" => this.next_page(cx),
                    "pagedown" => this.next_page(cx),
                    "pageup" => this.prev_page(cx),
                    "home" => this.go_to_page(0, cx),
                    "end" => {
                        let last = this.dims.len().saturating_sub(1);
                        this.go_to_page(last, cx);
                    }
                    "=" | "+" if secondary => this.zoom_in(cx),
                    "-" if secondary => this.zoom_out(cx),
                    "0" if secondary => this.reset_zoom(cx),
                    _ => {}
                }
            }));

        // Highlight-mode drag handlers (markup): update the selection on move, and on
        // release resolve it to a quote and hand it to the host to store.
        #[cfg(feature = "markup")]
        let root = root
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _window, cx| {
                let Some((pg, start, _)) = this.sel_drag else {
                    return;
                };
                if let Some((p, n)) = this.point_to_page(ev.position) {
                    if p == pg {
                        this.sel_drag = Some((pg, start, n));
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev, window, cx| {
                    let Some((pg, a, b)) = this.sel_drag.take() else {
                        return;
                    };
                    // Require a real drag: a bare click (or tiny jitter) must not create a
                    // highlight. Threshold is in normalized page coords (~a few pixels).
                    const MIN_DRAG: f32 = 0.005;
                    if (a.x - b.x).abs() < MIN_DRAG && (a.y - b.y).abs() < MIN_DRAG {
                        cx.notify();
                        return;
                    }
                    // Outside highlight mode the drag just selects text to copy.
                    if !this.selecting {
                        this.text_sel = Some((pg, a, b));
                        cx.notify();
                        return;
                    }
                    if this.area_mode {
                        if let Some(cb) = this.on_create_area.clone() {
                            let color = this.active_color_name();
                            cb(pg, norm_rect_between(a, b), color, window, cx);
                        }
                        cx.notify();
                        return;
                    }
                    let sel = match this.page_text.get(&pg) {
                        Some(TextSlot::Ready(pt)) => pt.select(a, b),
                        _ => None,
                    };
                    if let Some(sel) = sel {
                        if let Some(cb) = this.on_create.clone() {
                            let color = this.active_color_name();
                            cb(pg, sel.quote, sel.occurrence, color, window, cx);
                        }
                    }
                    cx.notify();
                }),
            );

        // Find bar (search): a floating bar with the query, match count, and
        // prev/next/close, last in the popover stack.
        #[cfg(feature = "search")]
        if self.search_open {
            let count = if self.search_query.trim().is_empty() {
                // Empty query: the field already shows the "Find…" placeholder, so the
                // count reads "0 / 0" rather than repeating it.
                "0 / 0".to_string()
            } else if self
                .page_text
                .values()
                .any(|s| matches!(s, TextSlot::Loading))
            {
                crate::i18n::t("common.loading").to_string()
            } else if self.matches.is_empty() {
                crate::i18n::t("pdfViewer.noResults").to_string()
            } else {
                format!(
                    "{} / {}",
                    self.current_match.map_or(0, |i| i + 1),
                    self.matches.len()
                )
            };
            let has_query = !self.search_query.is_empty();
            // Query field with a caret. It's static: a blinking caret would need either a
            // focused text widget or a per-frame animation that re-renders the whole
            // viewer; the viewer captures keystrokes directly instead.
            let field = div()
                .min_w(px(120.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0));
            let caret = || {
                div()
                    .w(px(1.5))
                    .h(px(13.0))
                    .rounded(px(1.0))
                    .bg(style.header_fg)
            };
            let field = if has_query {
                field
                    .text_color(style.header_fg)
                    .child(SharedString::from(self.search_query.clone()))
                    .child(caret())
            } else {
                field
                    .child(caret())
                    .child(div().text_color(style.header_muted).child(format!("{}…", crate::i18n::t("pdfViewer.find"))))
            };
            popovers.push(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(style.border)
                    .bg(solid(style.bg))
                    .text_size(px(12.0))
                    .child(field)
                    .child(div().text_color(style.header_muted).child(count))
                    .child(
                        self.control("pdf-find-prev", "‹")
                            .on_click(cx.listener(|this, _, _w, cx| this.prev_match(cx)))
                            .tooltip(self.tip_if(true, format!("{} (⇧⏎ / ⌘⇧G)", crate::i18n::t("pdfViewer.previousMatch")))),
                    )
                    .child(
                        self.control("pdf-find-next", "›")
                            .on_click(cx.listener(|this, _, _w, cx| this.next_match(cx)))
                            .tooltip(self.tip_if(true, format!("{} (⏎ / ⌘G)", crate::i18n::t("pdfViewer.nextMatch")))),
                    )
                    .child(
                        self.control("pdf-find-close", "✕")
                            .on_click(cx.listener(|this, _, _w, cx| this.close_search(cx)))
                            .tooltip(self.tip_if(true, format!("{} (Esc)", crate::i18n::t("common.close")))),
                    )
                    .into_any_element(),
            );
        }

        // The popover stack, deferred so it paints over the page area below the
        // header.
        #[cfg(feature = "markup")]
        let root = if popovers.is_empty() {
            root
        } else {
            root.child(deferred(
                div()
                    .absolute()
                    .top(px(44.0))
                    .right(px(12.0))
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(4.0))
                    .children(popovers),
            ))
        };

        // Custom overlay scrollbar: a draggable thumb floating over the viewport's
        // right edge. `None` when the whole document fits (or before first layout), so
        // it only appears when there's something to scroll. The track is transparent
        // and event-transparent (no id/handlers) — only the thumb is grabbable.
        let scrollbar = self.scrollbar_metrics().map(|m| {
            let thumb_bg = style.scrollbar_thumb;
            let thumb_hover = Hsla {
                a: 0.80,
                ..style.scrollbar_thumb
            };
            div()
                .absolute()
                .top_0()
                .right_0()
                .w(px(SCROLLBAR_W))
                .h(px(m.track_h))
                .child(
                    div()
                        .id("pdf-scrollbar-thumb")
                        .block_mouse_except_scroll()
                        .group("pdf-scrollbar-thumb-group")
                        .absolute()
                        .top(px(m.thumb_top))
                        .right(px(0.0))
                        .w(px(SCROLLBAR_W))
                        .h(px(m.thumb_h))
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .right_0()
                                .w(px(3.0))
                                .h_full()
                                .rounded(px(1.5))
                                .bg(thumb_bg)
                                .group_hover("pdf-scrollbar-thumb-group", move |s| {
                                    s.w(px(SCROLLBAR_W)).bg(thumb_hover)
                                }),
                        )
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                                // Remember where on the thumb we grabbed so it tracks the
                                // cursor without jumping; stop propagation so the viewer's
                                // root mouse-down doesn't also start a highlight selection.
                                if let Some(m) = this.scrollbar_metrics() {
                                    window.focus(&this.focus, cx);
                                    this.scrollbar_drag =
                                        Some(f32::from(ev.position.y) - m.track_top - m.thumb_top);
                                }
                                cx.stop_propagation();
                            }),
                        )
                        // `on_drag` + `on_drag_move` (not a bounds-gated root
                        // `on_mouse_move`) so the thumb keeps following the cursor even
                        // when it leaves the element — or the window — mid-drag.
                        .on_drag(ScrollbarDrag, |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.new(|_| ScrollbarDrag)
                        })
                        .on_drag_move(cx.listener(
                            |this, e: &gpui_kit::DragMoveEvent<ScrollbarDrag>, _window, cx| {
                                let Some(grab) = this.scrollbar_drag else {
                                    return;
                                };
                                let Some(m) = this.scrollbar_metrics() else {
                                    return;
                                };
                                if m.thumb_max_travel <= 0.0 {
                                    return;
                                }
                                let pointer = f32::from(e.event.position.y);
                                let thumb_top =
                                    (pointer - m.track_top - grab).clamp(0.0, m.thumb_max_travel);
                                let scroll_y = thumb_top / m.thumb_max_travel * m.max_scroll;
                                this.scroll.set_offset(point(px(0.0), px(-scroll_y)));
                                cx.notify();
                            },
                        )),
                )
        });

        // "Scroll to top": a floating button over the page area, shown once scrolled
        // down past half a viewport. Jumps to the document top (also bound to Home).
        let scroll_top_btn = {
            let viewport_h = f32::from(self.scroll.bounds().size.height);
            let scroll_y = f32::from(-self.scroll.offset().y).max(0.0);
            (viewport_h > 1.0 && scroll_y > viewport_h * 0.5).then(|| {
                div()
                    .id("pdf-scroll-top")
                    .absolute()
                    .bottom(px(16.0))
                    .right(px(SCROLLBAR_W + 10.0))
                    .size(px(34.0))
                    .rounded(px(17.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(16.0))
                    .bg(solid(style.bg))
                    .text_color(style.header_fg)
                    .border_1()
                    .border_color(style.border)
                    .shadow_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(style.placeholder_bg))
                    .child("↑")
                    .tooltip(self.tip(format!("{} (Home)", crate::i18n::t("pdfViewer.scrollTop"))))
                    .on_click(cx.listener(|this, _, _window, cx| this.go_to_page(0, cx)))
            })
        };

        // Table-of-contents panel: a scrollable, indented outline; click an entry to
        // jump to its page. Built only when toggled open + the PDF has an outline.
        let toc_panel = (self.toc_open && self.has_outline()).then(|| {
            let mut col = div()
                .id("pdf-toc")
                .flex_shrink_0()
                .w(px(280.0))
                .h_full()
                .overflow_y_scroll()
                .border_r_1()
                .border_color(style.border)
                .bg(style.bg)
                .py(px(6.0));
            for (i, item) in self.outline.iter().enumerate() {
                let page = item.page;
                let muted = page.is_none();
                let mut row = div()
                    .id(SharedString::from(format!("pdf-toc-{i}")))
                    .pl(px(10.0 + item.level as f32 * 14.0))
                    .pr(px(10.0))
                    .py(px(3.0))
                    .text_size(px(12.0))
                    .text_color(if muted {
                        style.header_muted
                    } else {
                        style.header_fg
                    })
                    .child(item.title.clone());
                // Resolvable entries are clickable (jump to the page); unresolved ones
                // (named destinations) are shown muted and inert.
                if !muted {
                    row = row
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|h| h.bg(style.placeholder_bg))
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            if let Some(p) = page {
                                this.go_to_page(p, cx);
                            }
                        }));
                }
                col = col.child(row);
            }
            col
        });

        let _ = header;
        root
            .child(
                // Content row: the optional TOC panel beside the scrollable page column.
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .children(toc_panel)
                    .child(
                        // A relative wrapper so the scrollbar can float over the scroll
                        // area's right edge without taking layout space (overlay scrollbar).
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(
                                div()
                                    .id("pdf-scroll")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    // The page column lives directly on the scroll element
                                    // (not nested) so each page is a tracked scroll item —
                                    // `point_to_page` reads real bounds via `bounds_for_item`.
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(PAGE_GAP))
                                    .py(px(PAGE_PAD_Y))
                                    // Scrolling doesn't re-run render on its own; notify so
                                    // the next frame re-runs `ensure_window` + page counter.
                                    .on_scroll(cx.listener(|_this, _ev, _window, cx| {
                                        cx.notify();
                                    }))
                                    .children(slots),
                            )
                            .children(scrollbar)
                            .children(scroll_top_btn),
                    ),
            )
            .into_any_element()
    }
}

/// The terminal-failure pane: the file name stays in the tab; the pane says
/// why the viewer is empty (instead of an eternal "Loading PDF…").
fn load_failed(
    style: PdfStyle,
    err: SharedString,
    open_external: Option<OpenExternalFn>,
) -> impl IntoElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(6.))
        .items_center()
        .justify_center()
        .bg(style.bg)
        .child(
            div()
                .text_color(style.placeholder_fg)
                .child(crate::i18n::t("officePreview.unavailable")),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(style.placeholder_fg)
                .max_w(px(520.))
                .child(err),
        )
        // Graceful hand-off: the file may still open fine in the OS viewer
        // (unsupported encryption handler, exotic features).
        .children(open_external.map(|handler| {
            div()
                .id("pdf-open-external")
                .mt(px(8.))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(5.))
                .border_1()
                .border_color(style.border)
                .text_size(px(12.))
                .text_color(style.header_fg)
                .cursor_pointer()
                .hover(|s| s.bg(style.placeholder_bg))
                .child(crate::i18n::t_or("common.openInViewer", "Open in system viewer"))
                .on_click(move |_, window, cx| handler(window, cx))
        }))
}

fn loading(style: PdfStyle) -> impl IntoElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(style.bg)
        .child(div().text_color(style.placeholder_fg).child(crate::i18n::t("common.loading")))
}

/// `c` at full opacity: floating surfaces (tooltips, the popover stack, the
/// scroll-to-top button) take the viewer background without its alpha, so a
/// host with a translucent viewer still gets readable popovers.
fn solid(c: Hsla) -> Hsla {
    Hsla { a: 1.0, ..c }
}

/// A minimal themed tooltip view — gpui's `.tooltip()` takes any view, and we don't
/// pull in a UI crate just for one label.
struct Tip {
    text: SharedString,
    fg: Hsla,
    bg: Hsla,
    border: Hsla,
}

impl Render for Tip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // gpui anchors the tooltip's top-left at the mouse position (+1px), i.e. *inside*
        // the hovered control. A transparent top padding on the root shifts the visible
        // box down to clear the control + its bar/header padding. (Padding is applied to
        // a `layout_as_root` element; a top *margin* on the root is ignored.)
        if self.text.is_empty() {
            return div();
        }
        div().pt(px(22.0)).child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(self.border)
                .bg(self.bg)
                .text_color(self.fg)
                .text_size(px(11.0))
                .child(self.text.clone()),
        )
    }
}

/// Mac shortcut glyphs (`⇧⌘X`) as this platform writes them (`Ctrl+Shift+X`);
/// unchanged on macOS. Rewrites every shortcut inside `s`, so whole tooltips
/// like "Zoom in (⌘+)" pass through.
fn platform_keys(s: &str) -> String {
    if cfg!(target_os = "macos") {
        return s.to_string();
    }
    let mut out = String::new();
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    for c in s.chars() {
        match c {
            '⌘' | '⌃' => ctrl = true,
            '⌥' => alt = true,
            '⇧' => shift = true,
            _ => {
                for (on, name) in [(ctrl, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+")] {
                    if on {
                        out.push_str(name);
                    }
                }
                (ctrl, alt, shift) = (false, false, false);
                out.push(c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn is_pdf_sees_through_url_queries() {
        assert!(super::is_pdf("report.pdf"));
        assert!(super::is_pdf("Report.PDF "));
        assert!(super::is_pdf("https://x.test/report.pdf?v=2"));
        assert!(!super::is_pdf("report.pdf.png"));
        assert!(!super::is_pdf("a.png?name=report.pdf"));
    }

    use super::*;

    #[test]
    fn detects_pdf_extension() {
        assert!(is_pdf("a.pdf"));
        assert!(is_pdf("images/B.PDF"));
        assert!(!is_pdf("a.png"));
        assert!(!is_pdf("notapdf"));
    }

    // 10 US-Letter-ish pages (portrait): disp_h = 820 * 11/8.5 ≈ 1061.2 px each.
    fn letter_pages(n: usize) -> Vec<(f32, f32)> {
        vec![(8.5, 11.0); n]
    }

    #[test]
    fn window_at_top_covers_first_pages_plus_margin() {
        let dims = letter_pages(10);
        // Top of the document, ~900px viewport → page 0 visible, ±MARGIN(3).
        assert_eq!(keep_window(&dims, PAGE_WIDTH, 0.0, 900.0), (0, 3));
    }

    #[test]
    fn window_follows_scroll() {
        let dims = letter_pages(10);
        // Scrolled into page 2 (page tops ≈ 16, 1087, 2158, …).
        assert_eq!(keep_window(&dims, PAGE_WIDTH, 2200.0, 900.0), (0, 5));
    }

    #[test]
    fn window_clamps_at_the_end() {
        let dims = letter_pages(10);
        // Scrolled near the bottom: last pages, end clamped to the final index.
        let (start, end) = keep_window(&dims, PAGE_WIDTH, 9000.0, 900.0);
        assert_eq!(end, 9);
        assert!(start >= 5);
    }

    #[test]
    fn empty_doc_is_safe() {
        assert_eq!(keep_window(&[], PAGE_WIDTH, 0.0, 900.0), (0, 0));
    }

    #[test]
    fn current_page_tracks_scroll() {
        let dims = letter_pages(10);
        assert_eq!(current_page(&dims, PAGE_WIDTH, 0.0), 0);
        // Page tops ≈ 16, 1087, 2158; scrolled to 2200 sits in page 2.
        assert_eq!(current_page(&dims, PAGE_WIDTH, 2200.0), 2);
    }

    #[test]
    fn page_top_y_accumulates() {
        let dims = letter_pages(10);
        assert_eq!(page_top_y(&dims, PAGE_WIDTH, 0), PAGE_PAD_Y);
        // page 1 top = pad + one page height + gap.
        let expected = PAGE_PAD_Y + display_height((8.5, 11.0), PAGE_WIDTH) + PAGE_GAP;
        assert!((page_top_y(&dims, PAGE_WIDTH, 1) - expected).abs() < 0.01);
    }

    #[test]
    fn zoom_widens_layout() {
        let dims = letter_pages(3);
        // A wider column pushes later pages further down.
        let one = page_top_y(&dims, PAGE_WIDTH, 2);
        let two = page_top_y(&dims, PAGE_WIDTH * 2.0, 2);
        assert!(two > one);
    }

    #[test]
    fn cache_eviction_keeps_most_recent_pages_within_budget() {
        // Four cached pages of 100 bytes each, budget 250 → evict the two oldest.
        let candidates = vec![(30, 3, 100), (10, 1, 100), (40, 4, 100), (20, 2, 100)];
        let evicted = choose_evictions(candidates, 400, 250);
        assert_eq!(evicted, vec![1, 2]);
        // Under budget → nothing is evicted.
        let candidates = vec![(10, 1, 100), (20, 2, 100)];
        assert!(choose_evictions(candidates, 200, 512).is_empty());
    }

    #[test]
    fn render_scale_scales_with_dpi_quality_and_clamps() {
        // US-Letter (612pt) at base width, native (1×): ~1.34.
        let s = render_scale(PAGE_WIDTH, 1.0, 1.0, 612.0);
        assert!((s - 1.339).abs() < 0.01);
        // 2× display ratio doubles it.
        assert!((render_scale(PAGE_WIDTH, 2.0, 1.0, 612.0) - 2.0 * s).abs() < 0.01);
        // Quality multiplies too.
        assert!((render_scale(PAGE_WIDTH, 1.0, 2.0, 612.0) - 2.0 * s).abs() < 0.01);
        // Clamped at the top end.
        assert_eq!(render_scale(PAGE_WIDTH, 4.0, 3.0, 100.0), MAX_RENDER_SCALE);
        // Zero-width page falls back, never divides by zero.
        assert_eq!(render_scale(PAGE_WIDTH, 2.0, 1.0, 0.0), 1.5);
    }
}
