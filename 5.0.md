# CompressO: Tauri 2 → GPUI Migration Plan

> [!IMPORTANT]
> **Huge Advantage:** CompressO's entire compression engine (`ffmpeg.rs`, `image.rs`, `document.rs`, `ooxml.rs`, `media_process.rs`, `tool_bundle.rs`, `history`, `drop_queue`, `watched_folders`, and `compresso-cli`) is **already written in Rust**. You do **not** need to rewrite the backend — only decouple it from `tauri::AppHandle` and replace the React/WebView UI layer with GPUI.

---

## 1. Honest Trade-Offs: What GPUI Fixes vs. What Gets Harder

| Area | Tauri 2 (Current) | GPUI (Zed's GPU UI Framework) |
| :--- | :--- | :--- |
| **Memory & Startup** | ~150–350 MB RAM (WKWebView/WebView2) | **~25–60 MB RAM**, instant native launch |
| **`asset://` 2 GiB bug & WebView freezes** | Broken >2 GiB on macOS, MKV hangs | **Completely eliminated** (direct disk/GPU access) |
| **State Sync (Main ↔ Tray ↔ Rust)** | 2 isolated JS webviews + `localStorage` + IPC events | **Single Rust process** — zero IPC, direct shared `Entity<T>` state |
| **UI Rendering** | HTML/CSS + HeroUI + Framer Motion | **120fps GPU-accelerated** (`gpui` + `gpui-component`) |
| **Video Playback** | Built-in `<video>` (limited by Safari/WebKit codecs) | **No built-in `<video>`** — must render frames to GPU texture (can play **MKV, HEVC, ProRes, 10GB+ files natively** via FFmpeg/AVFoundation!) |
| **PDF / Office Preview** | `pdfjs-dist` + `@p10node/office-engine` | **PDF:** `hayro` (already in Rust!) → GPUI `RenderImage`. **Office:** no native `DocViewer` equivalent yet |
| **Cross-Platform Maturity** | macOS, Windows, Linux | **macOS** (Metal, rock-solid), **Linux** (Blade/Vulkan, solid), **Windows** (DirectX 11, actively maturing in Zed) |

---

## 2. Step 0 — Cargo Workspace Architecture (Coexist During Migration)

Do **not** do a big-bang rewrite. Split `src-tauri/` into a **Cargo workspace** so the existing Tauri app stays shippable while the GPUI app is built alongside it:

```text
compressO/
  crates/
    compresso-core/        # Pure Rust: ffmpeg, image, document, ooxml, presets, history,
                           # drop_queue, watched_folders, tool_bundle, settings (NO tauri dep!)
    compresso-cli/         # Existing CLI + MCP (depends on compresso-core)
    compresso-gpui/        # New native GPUI desktop app (depends on compresso-core)
  src-tauri/               # Existing Tauri shell (thin wrapper calling compresso-core)
```

### Decoupling `tauri::AppHandle` from `compresso-core`
Currently `src-tauri/src/core/*` takes `&AppHandle` in ~4 places:
1. **App data / cache paths** (`app.path().app_data_dir()`) → replace with a `AppPaths` struct (`directories` crate).
2. **Progress & completion events** (`app.emit(...)`) → replace with a `tokio::sync::broadcast::Sender<AppEvent>` or callback trait `EventSink`.
3. **Cancellation** (`app.listen_any(CancelInProgressCompression)`) → replace with `tokio_util::sync::CancellationToken` (much cleaner than string event listeners!).
4. **Tool bundle extraction** (`tool_bundle.rs`) → pass `AppPaths` instead of `AppHandle`.

---

## 3. Solving the Hardest Parts in GPUI

### 3.1 UI Component Library (`gpui-component`)
Use [`gpui-component`](https://github.com/longbridge/gpui-component) (built on Zed's `gpui`) so you don't build controls from scratch. Direct 1:1 mapping from HeroUI:

| Current HeroUI Component | GPUI / `gpui-component` Equivalent |
| :--- | :--- |
| `Card`, `Divider`, `Button` | `gpui::div()`, `gpui_component::button::Button`, `Divider` |
| `Switch`, `Slider`, `Select`, `Tabs` | `gpui_component::{switch, slider, select, tab}` |
| `TextInput`, `Tooltip`, `Modal` | `gpui_component::{input, tooltip, modal}` |
| `ScrollShadow`, Virtualized Batch Grid | `gpui::uniform_list` (built-in 120fps virtualization!) |
| `Toast` (Sonner) | `gpui_component::notification` |
| `lucide` / custom SVG icons | `gpui::svg()` directly from `src/assets/icons/*.svg` |

### 3.2 Video Playback, Trimming & Scrubbing (No `<video>` Tag!)
Since GPUI renders to a GPU canvas (`RenderImage` / RGBA textures):
- **Phase 1 (Fast & Cross-Platform):**
  - Static thumbnail + interactive timeline scrubber using our bundled FFmpeg to decode frames on demand into `gpui::RenderImage` (instant seeking to any timestamp, works on **MKV, HEVC, AV1, ProRes, 10GB+ files**!).
- **Phase 2 (Full 60fps Playback + Audio):**
  - Decode video frames via `ffmpeg-next` (or piped raw RGBA frames from bundled `ffmpeg` at preview resolution e.g. 720p) into a ring buffer uploaded to GPUI `RenderImage` on `window.request_animation_frame()`, synced with `rodio` (already in `Cargo.toml`!) for audio playback.
  - **Result:** Plays **every format FFmpeg supports** (including 4.3 GB `.mkv` HEVC + DD+5.1!) on macOS, Windows, and Linux with zero codec restrictions.

### 3.3 PDF & Office Document Preview
- **PDFs:** We **already** have `hayro` in Rust! Render visible pages lazily on a background Tokio thread to `RgbaImage` → `gpui::RenderImage` inside a virtualized scroll view. Zoom, rotation, and page jump are trivial and 100% native.
- **Office Docs (`.docx`, `.pptx`, `.xlsx`):**
  - Show embedded `docProps/thumbnail.*` + format card + `undoc` extracted text/markdown preview (and `undoc`'s `tiny-skia` slide renderer for `.pptx`).
  - *(Note: full interactive Word/Excel layout like `@p10node/office-engine` is the one feature that doesn't exist natively in Rust/GPUI yet.)*

### 3.4 Replacing Tauri Plugins & OS Integrations

| Tauri Plugin / Feature | Native Rust Replacement for GPUI |
| :--- | :--- |
| `tauri-plugin-dialog` (file/folder picker) | `rfd` (native macOS/Windows/Linux dialogs) |
| `tauri-plugin-single-instance` | `single-instance` crate (or existing CLI socket lock) |
| `tauri-plugin-autostart` | `auto-launch` crate |
| `tauri-plugin-updater` | Custom `reqwest` + `latest.json` verifier + `self-replace` (or Sparkle on macOS) |
| `tauri-plugin-log` | `tracing` + `tracing-appender` |
| System Tray / Menu Bar Popover | `tray-icon` + `muda` + borderless GPUI popover window |
| Drag & Drop files onto window | Native `gpui::ExternalPaths` drop event (built into GPUI!) |
| i18n (16 locales) | Load the exact existing `src/i18n/locales/*.json` files via a tiny Rust `i18n` helper (`HashMap<String, String>` + `{var}` interpolation) |

---

## 4. 6-Phase Incremental Migration Roadmap

```mermaid
flowchart TD
    P1["Phase 1: Extract compresso-core\n(Decouple from tauri::AppHandle)"]
    P2["Phase 2: GPUI Shell & Import\n(Window, Drag-Drop, Single/Batch Grid, i18n)"]
    P3["Phase 3: Output Settings & Presets\n(Video, Image, Audio, Document panels + Presets)"]
    P4["Phase 4: Native Previews\n(Image, PDF via hayro, Video scrubber/player, Compare slider)"]
    P5["Phase 5: Compression, Save & History\n(Progress rings, Cancel/Pause, Save, History, Settings dialog)"]
    P6["Phase 6: OS Polish & Packaging\n(Tray popover, Watched Folders, Updater, DMG/NSIS/AppImage)"]

    P1 --> P2 --> P3 --> P4 --> P5 --> P6
```

| Phase | Scope | Estimated Effort | Deliverable |
| :--- | :--- | :--- | :--- |
| **Phase 1** | Extract `crates/compresso-core` (replace `AppHandle` with `AppPaths`, `CancellationToken`, `EventSink`) | 3–5 days | Tauri app still builds & passes all tests via `compresso-core` |
| **Phase 2** | Boot `crates/compresso-gpui` with `gpui` + `gpui-component`, theme tokens, 16-locale JSON loader, file picker, drag-drop, single & virtualized batch grid | 4–6 days | Native GPUI window that imports any Video/Image/Audio/PDF/Office file |
| **Phase 3** | Port Output Settings panels (Video, Image, Audio, Document, Modify Pages), Settings store (JSON file instead of `localStorage`), and Presets | 1–2 weeks | Full configuration parity with Tauri UI |
| **Phase 4** | Native previews: `Image` + Before/After compare slider, `hayro` PDF viewer, `MediaTransformer` (crop/rotate), Video frame scrubber + `rodio` playback | 1–2 weeks | Native 120fps previews (plays 4.3 GB MKV natively!) |
| **Phase 5** | Wire compression lanes, progress rings, Cancel/Pause, Save/Auto-Save/Clipboard, History, and Settings modal | 5–7 days | Feature-complete native CompressO |
| **Phase 6** | Tray popover, Watched Folders, CLI/MCP bridge, Updater, macOS `.app`/`.dmg` + Windows NSIS + Linux AppImage bundling (`cargo-packager`) | 1 week | Release-ready 5.0 / 6.0 native binary |

---

## 5. Key Risks & Mitigations

1. **GPUI API churn:** Zed evolves `gpui` quickly. **Mitigation:** Pin a specific `gpui` + `gpui-component` git rev/version in `Cargo.toml` and only bump deliberately.
2. **Windows DX11 / Linux Vulkan packaging:** Test early on Windows/Linux in Phase 2 (don't wait until Phase 6) via GitHub Actions CI.
3. **Interactive Office document preview:** If live Word/Excel rendering is important, you can keep `OfficeViewer` simple (thumbnail + `undoc` extracted text/slides) or embed a lightweight webview *only* if ever needed.

---

### Recommended First Step
Start with **Phase 1 (`crates/compresso-core` extraction)** — it's low-risk, keeps the current Tauri app 100% working, improves the Rust architecture even if you stay on Tauri, and unlocks the GPUI shell immediately afterward.

---

## Next Step

- **Update website regarding dynamic watermark to prevent content theft**
