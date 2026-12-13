# CompressO GPUI Migration — Changelog

## Watermark Timeline Editing & Preview Correctness (2026-12-13)

- **Watermark time ranges on the timeline overlay track**: removed the standalone watermark lane card; ranges now edit on the timeline's overlay row (same split/delete/undo/bounds invariants as trim), seeded from and synced back to `watermark.time_ranges`, and sent to the backend regardless of trim being enabled.
- **Watermark visibility correctness**: the watermark image no longer draws in trimmed-out gaps or outside its time ranges in the editor (chrome/handles remain for positioning), never draws inside the transform editor, and the watermark editor always previews the transformed frame (backend overlays after transforms); the media header animates away in watermark edit like in trim/transform, with the timeline "Show transformations" toggle at the left of the right toolbar group (trim edit only).
- **Resize cursors**: directional resize cursors (nwse/nesw/ns/ew) on dynamic watermark bounds, static watermark corners, and video/image transform crop handles.
- **Watermark encode quality**: watermarked encodes get CRF headroom (−6, floored at 18) via `quality_to_crf`, since sharp/saturated graphics degrade far faster than photographic content at the same CRF.
- **Waveform output-preview sync**: waveform peaks are extracted from the file the preview actually shows (output file in output preview, incl. batch customize via the shared `preview_source()` derivation), fixing flat/misaligned waveforms after speed/trim changes; transform-preview gating consolidated into `transform_preview_shown()`.
- **Polish**: watermark settings controls disabled until an image is chosen; `Select` item labels ellipsize and descriptions wrap to 2 lines before the checkmark; batch cards get a compact 40px stats row with centered info; "Preserve existing subtitles" switch uses `Xs` size.
- **Carried over**: previous session's macOS tray window, drop-zone island, and macOS build script work landed in the same commit.

## Batch 2 — Single Image Screen, Watermark, Swift CoreImage Bridge

- **Single-image screen (`app/image_screen.rs`, `app/image_ui_config.rs`)**: Header with inline details, aspect-fitted preview (no fullscreen toggle), `Image | Others` tabs. Image tab: Quality/Target Size card (lossless collapse, KB/MB stepper + unsupported warning, HDR-JPEG lossless gating), HDR Boost/Remove row, Resolution (typed W/H + chips + revert, follows crop), Transform editor overlay (shared crop-drag machinery), SVG scale/advanced sections, Extension select. Others tab: Strip Metadata toggle + Watermark. Builder mirrors Tauri's `getMediaItemConfig` image branch; image presets + contract export supported; SVG sources rasterized for preview; animated WebP rejected at import; Image Info modal (Container/Color/EXIF) with the video modal's tab-transition animation. Both info modals lost their titles.
- **Watermark (ported from `origin/5.0.0`)**: Domain `VideoWatermarkConfig` on video + image configs; FFmpeg filter builders (static + randomJump/bounce/cornerHop/pulse, bounds, time-range enable expressions) and image-engine threading ported verbatim; queue/CLI contract parsing; shared settings section in both Others tabs (choose/change/clear, size/opacity/saturation, dynamic controls for video) with preview position-drag in edit mode.
- **macOS Swift/CoreImage bridge (`src/macos/bridge.rs`, `swift-library/`, `build.rs`)**: `swift-bridge` codegen + SwiftPM static library built by `gpui-app/build.rs` (Tauri's integration, dynamic-range functions only). Native `inspect`/`process`/`encode_hdr_jpeg` replace the Phase-5 stubs — HDR Boost for JPEG output works on macOS 15+ with real ISO gain-map files (live-verified). Test fixture `gain-map.jpg` ported.
- **Track**: `MIGRATION_TRACKER.md` records done/remaining work and the batch plan (S1–S6); order is now single audio → batch video.
- Tests: 130 passed (incl. ported watermark filter tests and a watermark encode pixel test).

## Batch 1 — Native Design System, Settings, Full Rust Backend (B1–B5), Video Timeline & FFmpeg Video Player

### 1. Native CompressO GPUI Design System (`gpui-app/src/ui/` + `--gallery`)
- Built 39 custom GPUI components matching CompressO's glassmorphic HeroUI design 1:1 (only `TextInput` and `TextArea` wrap `gpui-kit` for IME/cursor/selection):
  - **Controls**: `Button` (`Xs`/`Sm`/`Md` sizes, `Solid`/`Flat`/`Light`/`Bordered` variants, glass borders, custom `Spinner` loading state), `Switch` (spring toggle animation), `Slider` (tick marks, animated hover thumb, window-level drag capture), `Checkbox`, `Select` (scrollable popover, `beyond_window()`), `Tabs` & `GlidingToggle` (smooth gliding pill + height animation), `StepperInput`, `UnitSwitch`, `ToggleSection`, `ColorPicker` (2D HSV + hue bar + RGB input), `ThemeSwitcher`.
  - **Overlays & Feedback**: `Modal`, `AlertDialogCard`, `Popover`, `Dropdown`, `Tooltip`, `InfoTooltip`, `Accordion`, `Badge`, `Card`, `Code`, `Divider`, `DashedBorder`, `Image` (with fallback), `Progress` / `CircularProgress`, `Spinner`, `ScrollShadow`, `ShortcutHint`, `SettingLink`, `AnimatedLabel`, `AnimatedNumber`, and bottom-center `Toaster` (380ms enter, 360ms exit, smooth slot-height collapse).
  - **gpui-fast Native Popups**: Enabled `.beyond_window()` + screen-aware `.snap_to_window_with_margin(8px)` on `Select`, `Popover`, `ColorPicker`, `Dropdown`, and `Tooltip` so popups float cleanly outside window edges onto the desktop and snap back at screen edges.
  - **Component Parity Gallery (`--gallery`)**: Permanent left-sidebar gallery with live Light/Dark/Accent switcher and interactive demos for every component (including Overlays Beyond-Window edge test and Video Timeline).

### 2. Settings Modal & Native Persistence
- **Full 9-Page Settings Modal (`Cmd+,`)**: General, Output, Presets, Drop Zone, Watch Folder, CLI & AI Agents, History, About, Credits — with live search index, animated sidebar pill, and smooth `CollapsibleRow` child sections.
- **Native Tinted Window Vibrancy**: Wired `WindowBackgroundAppearance::Blurred` (`NSVisualEffectView` on macOS, native backdrop blur on Windows) + transparent `Root` surface + `tint_opacity / 100.0` canvas alpha.
- **Theme → System**: Reads `window.appearance()` (`Dark`/`VibrantDark` vs `Light`) on startup, on switch, and live when macOS switches appearance.
- **16-Language i18n**: Live locale switching across all 16 bundled locale JSON files.
- **Completion Sound**: Wired `rodio` offline playback of embedded `chime.wav` on Settings toggle preview and compression completion.
- **Live Backend Sync**: Changing hardware acceleration, CPU thread limit, sleep prevention, auto-compress, clipboard watching, watched folders (including per-folder Video/Image/Audio/Document presets), or CLI Install/Remove immediately updates the live Rust backend services.
- **Profile-Safe Identifiers**: `gpui-app/build.rs` emits `cfg(compresso_release)` from Cargo `PROFILE` (`debug` → `com.compresso.dev`, `release` → `com.compresso.app`).
- **Graceful First-Launch Tauri Migration (`core/ui_migration.rs`)**: One-time read-only migration of the 5 UI-only preferences (`theme`, `primaryColor`, `tintedWindow`, `tintOpacity`, `language`) from Tauri WebView `localStorage` across macOS (WebKit SQLite UTF-16LE), Linux (WebKitGTK SQLite), and Windows (WebView2 Chromium LevelDB) into `ui_preferences.json`. Domain settings (`settings.json`), presets (`presets.json`), and history (`history.json`) share the exact same schemas and directory with zero migration needed.

### 3. Complete Tauri-Free Rust Backend Port (Stages B1–B5, 92+ Unit Tests Passing)
- **Stage B1 — Host & Runtime Foundation**: Zero-Tauri `core/host.rs` (`AppHandle`, `StaticPaths`, broadcast `EventBus`, synchronous `listen_any` + `EventListenerGuard`, `watch_cancel`/`trigger_cancel`, Tokio runtime, CR/LF `read_line`), `domain`, `cpu_limit`, `media_process`, `orientation`, `tool_bundle`, `sys/{fs,keep_awake,output_registry,logging}`.
- **Stage B2 — Full Video & Audio Engine**: `ffmpeg`, `ffprobe` (`-select_streams V:0` / `-map 0:V:0`), `hardware_encoder`, `planning`, `video_dynamic_range`, `waveform`, `utils/duration`.
- **Stage B3 — Full Image Engine**: `image`, `image_codecs`, `image_info`, `image_dynamic_range`, `image_dynamic_range_portable` (`zune-jpeg`, `oxipng`, `webp`, `svgcleaner`, `vtracer`, `resvg`, `exiftool-rs`, `flate2`).
- **Stage B4 — Contracts, 3-Lane Batch Runner, Queue & Session**: `contract/{mod,spec,validate,translate,patch}`, `batch` (concurrent video/audio/image lanes + pause/cancel), `drop_queue`, `queue_runner`, `session` (`active-session.json`), `compression_status`, `sys/history` (20k-entry coalesced atomic writer), `sys/fs_ops` (`move_file` with Trash-based replace-original, `get_available_path`, `clear_cache_if_idle`).
- **Stage B5 — OS Services & CLI/MCP Server**: `sys/sound` (`rodio`), `sys/clipboard_watch` (`clipboard-rs`), `sys/watch_folders` (`notify-debouncer-mini`), `sys/watch_folders_bridge`, `sys/presets_bridge`, `sys/cli_settings`, `sys/cli_install`, `sys/cli_ops`, `sys/cli_server`.

### 4. Production App Shell, Multi-Track Video Timeline & FFmpeg Video Player
- **Home Dropzone & Video Screen (`app/mod.rs`, `app/video_screen.rs`)**: Renamed binary to `compresso`, pixel-matched Home Dropzone & Video Compression screen, bundled FFprobe import + thumbnail generation.
- **Multi-Track `VideoTimeline` (`ui/timeline.rs`, `ui/timeline_model.rs`)**:
  - Defaults to clean player-only mode (Adaptive Time Ruler + real FFmpeg `COWF` Audio Waveform + centered duration pill), revealing the Trim track & compact `Xs` icon toolbar only when Trim is toggled ON.
  - Supports multi-segment non-overlapping trimming, Dynamic Watermark / timed overlay ranges (`OverlayRange`), clip split markers, cursor-anchored zoom (`1x`–`20x`) + pan, magnetic snapping, grouped zoom pill, `cursor_col_resize` / `cursor_grab` cursors, window-level drag capture, and 64-step Undo/Redo.
- **Bundled-FFmpeg + `cpal` `VideoPlayer` (`core/video_player.rs`, `ui/video_player.rs`)**:
  - Streams on-the-fly 1080p BGRA frames (`<= 1920px` long side, `-hwaccel auto`, `-map 0:V:0`, `256 KB` `BufReader`) directly into GPUI `RenderImage` with `window.drop_image()` GPU texture cleanup (flat VRAM, zero proxy transcode wait even for 4K MKV, 0% CPU when paused).
  - Parallel bundled-FFmpeg stereo PCM audio via `cpal` with instant atomic mute/unmute.
  - Coalesced single-worker seek queue so rapid timeline scrubbing updates live without spawning process storms.
  - Full `[video-player]` structured logging to `CompressO.log`.

---

## Remaining for Batch 2+
1. **Video Screen Full Wiring**: Replace temporary `core/video_compress.rs` with `core::batch` + `core::ffmpeg` + `core::session`, complete Audio & Others tabs, before/after compare slider, visual crop/transform overlay, clips preview, and unified `sys::history`.
2. **Image Compression Screen**: Wire to `core::image::ImageCompressor` (HDR, SVG, lossless, target size, transforms, compare).
3. **Audio Compression Screen**: Audio-only FFmpeg pipeline with cover art + waveform preview.
4. **Batch Mode Screen**: Recursive folder drop, mixed-media grid, per-item customization, 3-lane concurrent execution, folder-preserving save.
5. **Settings & OS Polish**: Preset fixed-folder picker, Drop Zone default preset selectors, native Open-at-Login, single-instance / Open-With, `Cmd+V` paste import, legacy `--spike` cleanup.
6. **Deferred**: Native Menu Bar / System Tray popover, macOS Dock progress, macOS CoreImage HDR bridge, Documents (PDF/Office).
7. **Phase 5 Packaging & Tauri Purge**: Native updater, bundled `tool-bundle` + `compresso-cli`, macOS `.dmg`/Windows NSIS/Linux `.deb`+AppImage (`com.compresso.app`), and removing `src-tauri/` + `src/`.
