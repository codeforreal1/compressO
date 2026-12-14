# Documents Migration — GPUI

**Status:** PDF path implemented and live-smoked (2026-12-14), including the follow-up review polish (compact viewer pill/scrollbar/radii, "N pages" header, animated Modify Pages + preset actions, clickable shared slider marks, corrected rotate icons/hints/info tooltip, localized save-preset modal, single-page output preview header parity, batch-grid page outputs, shared video-style compression progress overlay). OOXML (DOCX/PPTX/XLSX) backend is ported and unit-tested; icon-only Office frontend UI is deferred per the scope decision below.
**Date:** 2026-12-14
**Branch:** `gpui-migration`
**Scope:** Port CompressO document support (PDF, DOCX, PPTX, XLSX) from Tauri to the native GPUI app.

## 1. Decisions

These are the agreed scope decisions:

1. **PDF gets full native viewer parity** with the Tauri `PdfViewer` feature set.
   - Native GPUI rendering using `hayro` (via a forked/adapted `gpui-pdf` viewer).
   - No WebView, no `pdfjs-dist`, no JS assets.
2. **DOCX / PPTX / XLSX get no rendered preview.**
   - Display the document icon + extension badge, like audio files show their icon.
   - They still work end-to-end for compression, inspection, metadata, presets, batch, queue, CLI, save and history — exactly like Tauri minus the preview.
   - No WebView, no `office-engine`, no Typst/office2pdf, no LibreOffice anywhere.
3. **No embedded webview for anything.**
   - The GPUI app remains pure Rust/GPUI on macOS, Windows and Linux.
   - No WebKitGTK/WebView2/Wayland/X11-window-composition requirements are added.
4. **PDF-only UI features are hidden/disabled for Office files.**
   - Tauri's backend already ignores page selection/rotation/split for OOXML; GPUI should not show dead controls.
5. **Office compression backend is still ported in full.**
   - `ooxml.rs` inspect/compress/metadata/target-size/image-DPI/grayscale/strip logic comes from `src-tauri/src/core/ooxml.rs`.

## 2. Current state (verified)

### Tauri side (reference implementation)

**Backend (`src-tauri/src/core/`):**
- `document.rs` — PDF metadata/inspection, hayro page rendering (thumbnail/page export), lopdf compression/target-size/split/export-to-images/merge, `compress_document` entry, OOXML dispatch.
- `ooxml.rs` — DOCX/PPTX/XLSX archive inspection, metadata, embedded thumbnail extraction, image/zip recompression, target-size bisection, metadata strip/edit.
- `domain.rs` — `DocumentBasicInfo`, `DocumentTargetSize`, `DocumentMetadataConfig`, `DocumentCompressionConfig`, `DocumentCompressionProgress`, `DocumentPageOutput`, `DocumentCompressionResult`.
- `contract/spec.rs` — document input extensions `["pdf","docx","pptx","xlsx"]`, image output formats `["png","jpg","jpeg","webp","avif"]`, `DOCUMENT_OUTPUT_FORMATS = ["pdf", ...images]`.
- `tauri_commands/document.rs` — `inspect_document_for_import`, `get_document_basic_info`, `get_document_metadata`, `merge_documents`.
- `tauri_commands/media.rs`, `core/batch.rs` lane dispatch, `core/queue_runner.rs`, `core/session.rs`, `sys/cli_ops.rs`, `sys/cli_server.rs` — document compression/result/progress/CLI paths.
- Dependencies already used: `hayro 0.9.0`, `lopdf 0.47.0`, `image 0.25`, `zip 2.3.0`, `flate2`, `sha2`.

**Frontend (`src/`):**
- `types/compression.ts` — document extensions, image output helper (`isDocumentImageExtension`), PDF/Office helpers, `DocumentCompressionConfig`/result types.
- `types/app.ts` — `DocumentConfig`, `DocumentFile`, `DocumentBasicInfo`, `DocumentPageOutputItem`.
- `types/preset.ts` — `documentPresetFields`.
- `components/PdfViewer/index.tsx` — pdfjs viewer: virtualized pages, zoom 50–250%, page nav, keyboard, resize handles, jump-to-page, rotation overlay, fallback thumbnail.
- `components/OfficeViewer/index.tsx` — webview-only document renderer; **not ported** (out of scope).
- `routes/(root)/ui/DocumentInfo.tsx` — container + metadata tabs.
- `routes/(root)/ui/PreviewDocumentPages.tsx` — split-page/image-page output grid + single-page preview.
- `routes/(root)/ui/MediaThumbnail.tsx` — PDF view / Office icon fallback / first-page image.
- `routes/(root)/ui/output-settings/document-settings/*` — quality/lossless/target size, image DPI, grayscale, page selection, merge PDFs, extension, strip extras, metadata fields.
- `routes/(root)/-media.ts`, `-state.ts`, `-compression.ts`, `-presets.ts`, `-save.ts`, `-history.ts`, `ui/StartCompression.tsx` — import/inspect, config, contract mapping, presets, save page outputs, merge PDFs, history.

### GPUI app (`gpui-app/`) gaps

- `src/core/` has **no** `document.rs` or `ooxml.rs`.
- `src/core/contract/spec.rs` — `DOCUMENT_INPUT_EXTENSIONS = ["pdf"]`, `DOCUMENT_OUTPUT_FORMATS = ["pdf"]`; needs all four inputs + image outputs + helper constants.
- `src/core/probe.rs` — `MediaKind` only has `Video`, `Image`, `Audio`; `probe_media` has no document branch.
- `src/core/batch.rs` — document branch only logs `"Document compression … is deferred in GPUI migration"`.
- `src/core/queue_runner.rs` — `prepare_document_item` exists (contract/preset parsing) but document execution/outputs are not wired to a compressor.
- `src/sys/cli_ops.rs` — document inspect returns `basicInfo: null`; `render_pdf_page` returns `"PDF rendering is deferred in GPUI migration"`.
- No document screen/state/config/settings/info/presets/batch panels/save-page-outputs in `gpui-app/src/app/*` and `gpui-app/src/ui/*`.
- `gpui-app/src/ui/icons.rs` already exposes `CompressoIconName::Document` (`document.svg`).
- GPUI app uses `gpui-kit 0.13` with the **`gpui-fast`** backend; `MediaKind` exhaustive matches exist across `app/mod.rs`, `app/batch_screen.rs`, etc.
- GPUI i18n embeds all 16 locale JSONs from `src/i18n/locales/*.json`; new keys must be added to all 16 locales.

## 3. PDF viewer plan — adapt `gpui-pdf` (MIT)

**Upstream:** `gpui-pdf 0.8.3` (MIT) — pure-Rust GPUI PDF viewer built on `hayro 0.9`.
- Source is essentially one `lib.rs` (~3,005 lines, ~108 KB).
- Normal deps: `gpui-pre ^0.3.12`, `hayro ^0.9`, `image ^0.25`, `log ^0.4`.
- Optional features: `markup` (`kurbo`), `search` (implies markup), `forms` (`lopdf`).
- Provides: off-thread read/parse/page measurement, page-virtualized scrolling with bounded memory (CPU+GPU eviction), DPI/zoom-aware rendering, zoom/fit/page navigation, keyboard shortcuts, theme-reactive `PdfStyle`, password unlock, outline/links, texture `release()`.

### Why fork/adapt rather than depend directly

`gpui-pdf` depends on **`gpui-pre`** types. Our app uses `gpui-kit 0.13` with feature `gpui-fast`, which re-exports **`gpui-fast`** types. They are different crates/types and cannot be mixed (an `Entity<PdfView>` from `gpui-pre` cannot sit in a `gpui-fast` element tree).

### Fork strategy

1. Vendor the upstream source into `gpui-app` (e.g. `gpui-app/src/ui/pdf_viewer/` as a module, or a small local crate under `gpui-app/`), keeping the MIT header and a copy of the license.
2. Retarget imports from `gpui` (`gpui-pre`) to `gpui_kit` / `gpui_fast` (alias at module root if convenient).
3. Fix any `gpui-fast` API drift found by `cargo check` (the code uses ordinary GPUI APIs: `Entity`, `Render`, `Window`, `Context`, `div`, `img`, `canvas`, `RenderImage`, `Hsla`, pointer/keyboard events).
4. Add only the small patches CompressO needs (below). Keep upstream's rendering/virtualization core intact so future fixes can be synced by diff.
5. Add `gpui-pdf` MIT attribution to `THIRD_PARTY_NOTICES.md` / `LICENSES/`. It is compatible with the app's AGPL-3.0 license.

### Feature selection

Start with `gpui-pdf` default features (no `search`/`markup`). `forms` can be enabled later if desired — `lopdf` is already required by the PDF compression backend, so it adds no new dependency. Text search/selection is not in Tauri's PDF viewer, so it is out of scope for parity.

### CompressO patches to the fork

- **Current page event/getter** — `PdfEvent` currently only has `LockChanged`, `LoadFailed`, `FieldClicked`. Add a current-page change event/getter so `PageSelection` can sync `currentPreviewPage` and show the current-page marker.
- **Per-page rotation** — support rotation overrides for page renders/overlay (Tauri applies `config.pageRotations` on the preview when page selection is enabled; backend applies the same deltas on compression/export). Apply the rotation after/inside hayro rasterization (see `render_hayro_page_at_dpi` in Tauri `document.rs` for the 90/180/270 handling).
- **Jump/fit request API** — upstream has `go_to_page`, `fit_width`, `fit_page`, `set_zoom`, `zoom_in/out`, `reset_zoom`; wire them to sidebar tile clicks/double-clicks and output preview changes.
- **CompressO chrome** — replace/adapt upstream's header controls with the Tauri-style viewer chrome:
  - bottom floating page pill: prev/next, editable page input, `/ total`, zoom − / percentage reset / +;
  - resizable viewer width via left/right drag handles (min 340, default fit full page height, manual resize disables auto-fit);
  - keyboard: arrow left/right pages, Cmd/Ctrl `+`/`-`/`0` zoom; trackpad pinch / Cmd-wheel zoom;
  - `PdfStyle` mapped from CompressO light/dark tokens; document pages stay light in both themes.
- **Loading/error/fallback** — keep loading placeholders, show fallback thumbnail while loading if available, show a clear error state (existing document icon/fallback) if `LoadFailed`; keep password unlock prompt if it maps cleanly (optional parity bonus).
- **Lifecycle** — call `release(window, cx)` before dropping a viewer when switching media/closing output preview to free GPU atlas textures. Swap/rebuild viewer when preview path changes (original vs compressed output), preserving/restoring state per CompressO behavior.

### Tauri PDF parity checklist

- [x] Virtualized scrolling; correct whole-document scrollbar; pages sized from PDF dimensions before rasterization.
- [x] Zoom 50–250% in 25% steps; fit width/page; crisp re-render at display scale; old bitmap stays visible while re-rendering.
- [x] Page navigation: prev/next, editable page number, keyboard arrows/PageUp/PageDown/Home/End.
- [x] Left/right resize handles; auto-fit-to-height until user manually resizes.
- [x] Keyboard shortcuts and trackpad pinch/wheel zoom.
- [x] Page rotation overlay from `config.pageRotations` when `shouldSelectPages` is active.
- [x] `jumpToPageRequest` from page tiles / double-click; `onPageChange` updates `currentPreviewPage`.
- [x] Preview source switches to saved/compressed output after compression when available; fallback thumbnail shown while loading.
- [x] Light page background/card, rounded corners, shadow, loading state, error fallback.
- [~] No memory/GPU texture leaks when switching media or closing viewer (release lifecycle wired; long soak test still recommended).

## 4. Office files (DOCX / PPTX / XLSX)

### Behavior

- **No preview, no renderer.** Display a centered document icon (`CompressoIconName::Document`) + extension badge (`DOCX` / `PPTX` / `XLSX`) in the preview area, like audio's icon treatment.
- **Batch cards**: document icon + extension badge in the thumbnail slot (no embedded thumbnail background). Stats row uses **Pages** (`DocumentBasicInfo.page_count`) instead of duration/dimensions.
- **Compression**: fully supported through `ooxml.rs`:
  - output stays same format; extension selector locked/disabled to `Same as input`;
  - quality / lossless / target size / image DPI / grayscale / strip metadata / strip thumbnails / strip annotations / metadata fields;
  - no page selection/rotation/split/merge (hidden/disabled for Office);
  - result/output save/copy/reveal/history work normally; compressed output still shown with document icon.
- **Inspection/import**:
  - `inspect_ooxml` gives `DocumentBasicInfo` (`page_count`, `image_count`, `pdf_version` = app/format label, etc.) and metadata.
  - No PDF thumbnail render; no embedded `docProps/thumbnail` extraction needed for preview (out of scope unless we later want a batch-card background).
- **Info modal**: container tab (path, file name, format, mime, size, pages, embedded images) + metadata tab (from `get_ooxml_metadata`); page size / PDF version shown only where applicable.
- **Encrypted/password Office files**: surface the backend error `"Encrypted or password-protected Office files cannot be compressed."` on compression, matching Tauri.

### PDF-only controls to gate for Office

- `PageSelection` (select/reorder/rotate/split), `MergePdfs`, extension selector (locked to same-as-input), strip bookmarks (hidden for Office in Tauri), target-size/split gating.
- Quality/lossless/target size, image DPI, grayscale, strip metadata/thumbnails/annotations, metadata fields remain.

## 5. Backend migration plan

### 5.1 Dependencies (`gpui-app/Cargo.toml`)

Add exact Tauri versions for parity:
- `hayro = "0.9.0"`
- `lopdf = "0.47.0"`

Already present in `gpui-app`: `image = "0.25"`, `zip = "=2.3.0"` (deflate), `flate2 = "1"`, `sha2 = "0.10"`, `nanoid`, `serde`, `serde_json`, `tokio`, `log`.
Update `THIRD_PARTY_NOTICES.md` / `LICENSES/` for hayro/lopdf (Tauri already used them; ensure notices cover the GPUI binary too) and for vendored `gpui-pdf` (MIT).

### 5.2 Port `core/document.rs`

Port from `src-tauri/src/core/document.rs` (~2,900 lines) into `gpui-app/src/core/document.rs`:
- Replace Tauri types: `tauri::AppHandle` → `crate::core::host::AppHandle`, `tauri::Listener`/runtime/listen → existing `crate::core::host` equivalents (`runtime()`, `listen_any`, `watch_cancel` — verify host parity, add missing helper from Tauri host if needed).
- Keep/core functions:
  - `read_pdf_metadata`, `inspect_pdf`, `inspect_and_render_pdf_for_import`, `render_pdf_thumbnail`, `render_pdf_page_at`;
  - `compress_pdf_file`, target-size loop, split pages, `export_pdf_to_images` (uses `ImageCompressor` — exists in `gpui-app/src/core/image.rs`), `merge_pdf_files`, `merge_pdf_files_to_target`;
  - `compress_document` async entry, `document_output_extension`, OOXML dispatch to `ooxml`.
- Adapt filesystem/asset helpers: `ensure_assets_dir`/`get_file_metadata` from `gpui-app/src/sys/fs.rs`, `app_cache_dir`/paths as used by existing core ports.
- Keep cancellation semantics (`CANCELLED`), partial cleanup of split/page outputs, progress callbacks.
- Port all Tauri unit tests in `document.rs` into `gpui-app` tests (adjust paths/fixtures as needed).

### 5.3 Port `core/ooxml.rs`

Port `src-tauri/src/core/ooxml.rs` into `gpui-app/src/core/ooxml.rs` (mostly standalone):
- `is_ooxml_extension`, `office_conversion_error`, `inspect_ooxml`, `get_ooxml_metadata`, `compress_ooxml_file`, metadata rewrite/strip helpers, target-size DPI/quality search.
- Uses `crate::core::domain` document structs; keep exact structs/serde camelCase.
- Port Tauri's OOXML unit tests (synthetic docx/pptx/xlsx packages).

### 5.4 Domain / contract / presets

- `core/domain.rs`: already has `DocumentBasicInfo`, `DocumentTargetSize`, `DocumentMetadataConfig`, `DocumentCompressionConfig`, `DocumentCompressionProgress`, `DocumentPageOutput`, `DocumentCompressionResult`, `MediaCompressionProgress::Document`, `MediaCompressionResult::Document` — verify fields match Tauri exactly, add any missing (e.g. `page_outputs`, metadata, grayscale, page rotations, split).
- `core/contract/spec.rs`:
  - add `DOCUMENT_IMAGE_OUTPUT_FORMATS = ["png","jpg","jpeg","webp","avif"]`;
  - `DOCUMENT_OUTPUT_FORMATS = ["pdf", ...images]`;
  - `DOCUMENT_INPUT_EXTENSIONS = ["pdf","docx","pptx","xlsx"]`;
  - add `is_document_image_format`, `DOCUMENT_METADATA_KEYS`, document contract defaults/schema/capabilities aligned with Tauri (`documentDpiPresets`, `documentTargetSizeMB`, `documentImageDpi`, document metadata fields if present in Tauri contract).
- `core/contract/translate.rs` / `validate.rs`: verify/align document contract ↔ preset mappings with Tauri (fields: format, compression quality/lossless/targetSize, stripMetadata, imageDpi, grayscale, selectedPages, metadata, strip extras). Add validation tests.
- `core/presets.rs` / presets UI: document preset support (`Standard` + user document presets, `documentPresetFields`: `convertToExtension`, `isLossless`, `quality`, `imageDpi`, `grayscale`, `shouldUseTargetSize`, `targetSizeInKB`, `shouldStripMetadata`, `stripAnnotations`, `stripBookmarks`, `stripThumbnails`, plus output/filename behavior). Persist/load via existing presets store; default preset id mapping already partly present (`default_preset_ids.document`).
- Target-size default heuristic for document UI: port `estimateDefaultDocumentTargetSizeKB(sizeInBytes, imageCount)` from Tauri `document-settings/document/TargetSize.tsx` as a tested pure Rust helper.

### 5.5 Probe / import

`core/probe.rs`:
- Add `MediaKind::Document`; `from_extension` checks `DOCUMENT_INPUT_EXTENSIONS` (`pdf`, `docx`, `pptx`, `xlsx`); label `"Document"`.
- `is_supported_media`/`collect_media_paths` automatically cover documents once extensions are in spec.
- `probe_media` document branch (before ffprobe):
  - PDF: `inspect_pdf` + first-page thumbnail via hayro → cached PNG in app cache (same 360 px long-side convention as Tauri import); set `document_info`, width/height from thumbnail or page size.
  - Office: `inspect_ooxml` → `document_info`, no thumbnail (`thumbnail_path = None`).
  - Set `width`/`height` from thumbnail dimensions or page dimensions for layout; never run ffprobe/ffmpeg for documents.
- Extend `ProbedMedia` with document fields (`document_info: Option<DocumentBasicInfo>`, maybe document metadata cache/state as needed; UI config kept separately like video/image config).

### 5.6 Batch / queue / save pipeline

- `core/batch.rs`: replace deferred document branch with document compression on the Document lane:
  - call ported `compress_document` with `DocumentCompressionConfig`;
  - emit progress `MediaCompressionProgress::Document` and completion `MediaCompressionResult::Document`;
  - cancellation + pause-before-next-item behavior; failed document logged/omitted like other lanes (batch cancellation semantics consistent).
- `core/queue_runner.rs`:
  - finish document preparation (already mostly there): parse preset/contract fields including metadata, grayscale, strip extras, selected pages, page rotations/split where applicable; document output extension rules (Office same format; PDF `-`/pdf/images);
  - call compression, collect `file_metadata` + `page_outputs`;
  - save split-page/image-page outputs individually (each has own `DocumentPageOutput { index, original_page, file_name, file_path, thumbnail_path, file_metadata }`), preserve folder structure, never overwrite, retry/partial handling;
  - history entries with `mediaType: "document"`, contract, outputs list; drop queue/watched folder/CLI result handling;
  - merge PDFs batch path: when batch is all PDFs (2+) and `mergePdfs` enabled, merge with `merge_documents` semantics (page edits/rotations/selected pages applied before merge) → single PDF output.
- `core/session.rs`: verify document progress/completion branches (already present in gpui port) work with real results/page outputs; status/dock progress unchanged.
- `sys/cli_ops.rs`:
  - `inspect_single_file` document branch → metadata + `DocumentBasicInfo` for PDF/OOXML (and PDF thumbnail path maybe as Tauri does);
  - implement `render_pdf_page` using hayro (`render_pdf_page_at`) returning the same JSON shape as Tauri (`type: "pdfPage"`, `path`, ...; overwrite app-cache preview file semantics) instead of deferred error;
  - document compression already flows through queue/CLI once queue runner is wired.
- `sys/cli_server.rs` / `sys/cli_settings.rs` / `sys/watch_folders.rs`: verify document extension acceptance (`pdf/docx/pptx/xlsx`), rendered inspect/renderPdfPage messages, media_type mapping.
- `app/batch_screen.rs` and `app/mod.rs`: wire document item config builder equivalent of Tauri `getMediaItemConfig` document branch (documentId, path, convertToExtension, lossless, quality, imageDpi, grayscale, strip flags, metadata, selectedPages, pageRotations, splitPages, targetSize); merge PDFs batch option; save page outputs/auto-save/history.

## 6. Frontend / UI migration plan (GPUI)

### 6.1 State & types

- Extend `ProbedMedia`/state to add document config + info (or add `document_ui_config.rs` mirroring `video_ui_config.rs` / `image_ui_config.rs`):
  - `DocumentUiConfig` fields matching Tauri `DocumentConfig`: `convert_to_extension`, `is_lossless`, `quality`, `image_dpi` (default 150; `None` = original), `grayscale`, `should_use_target_size`, `target_size_in_kb` (default 1000), `should_strip_metadata` (default true), `strip_annotations`, `strip_bookmarks`, `strip_thumbnails`, `metadata` (title/author/subject/keywords), `should_select_pages`, `selected_pages`, `page_order`, `page_rotations`, `split_pages`, `merge_pdfs`, `preset_id`, `preset_skipped_fields`, plus dirty flag.
  - Per-media ephemeral state: `current_preview_page` (1-based), `jump_to_page_request { page, seq }`, compressed `page_outputs` list (matching `DocumentPageOutputItem`: index, original_page, pathRaw/path, thumbnailPath, file_name, size, isSaving/isSaved/savedPath).
  - Batch common config: `common_document_config`; propagate to non-dirty media; batch resolution/preset semantics consistent with existing video/image/audio batch patterns.
- Add document default preset/config initialization, preset apply/pick/describe/save parity with Tauri `-presets.ts` (including preset output overrides and `preset_skipped_fields`).
- Active single screen routing: `len == 1` document → new `document_screen.rs`; batch mixed/single-kind handling.

### 6.2 New/changed GPUI files (suggested)

| File | Purpose |
| --- | --- |
| `gpui-app/src/core/document.rs` | Ported PDF/OOXML document compression/inspect/merge/export (from Tauri `core/document.rs`) |
| `gpui-app/src/core/ooxml.rs` | Ported OOXML inspect/compress/metadata (from Tauri `core/ooxml.rs`) |
| `gpui-app/src/core/contract/spec.rs` etc. | Document extensions/output formats/contract/presets parity |
| `gpui-app/src/core/probe.rs` | `MediaKind::Document`, document probing/thumbnail |
| `gpui-app/src/core/batch.rs`, `queue_runner.rs`, `session.rs` | Document lane/queue/outputs/save/history |
| `gpui-app/src/sys/cli_ops.rs` | Real document inspect + `renderPdfPage` |
| `gpui-app/src/ui/pdf_viewer/*` | Forked/adapted `gpui-pdf` (MIT) retargeted to `gpui-kit`/`gpui-fast` + CompressO patches |
| `gpui-app/src/app/document_screen.rs` | Single document screen (PDF viewer / Office icon + settings tabs + info modal) |
| `gpui-app/src/app/document_ui_config.rs` | Document config state, preset helpers, page range parsing/rotation/reorder logic + tests |
| `gpui-app/src/ui/document_info.rs` or inside `document_screen.rs` | Container + metadata info modal/tab |
| `gpui-app/src/app/mod.rs` | Import/probe, active screen routing, save/history/redo/drop/tray hooks, shortcuts |
| `gpui-app/src/app/batch_screen.rs` | Documents filter, cards, batch document settings, customize-one, merge PDFs, outputs |
| `gpui-app/src/ui/icons.rs` / `assets` | Existing `Document` icon reused; extension badge styling |
| `gpui-app/src/i18n.rs` + `src/i18n/locales/*.json` | Document keys (reuse existing Tauri translations where present; add any new keys to all 16 locales; run `pnpm i18n:check`) |

### 6.3 Single document screen

**PDF:**
- Left preview area: `PdfViewer` (forked viewer) sized/behaving like Tauri `PdfViewer`; when compressed successfully, preview saved/compressed output; fallback to thumbnail/loading; error state.
- Right settings panel: `PresetSelector(media_type = document)` + tabs:
  - **Document** tab: CompressionQuality (quality slider 1–100 with low/medium/high labels, lossless switch, target-size toggle + stepper KB/MB), Image Dpi select (Original / Printer 300 / Ebook 150 / Screen 72), Grayscale switch, Page Selection (switch, select all/unselect all, rotate left/right, range input, numbered tile grid with current-page marker/rotation degrees, drag reorder, split switch, target-size gating), Merge PDFs (batch all-PDF only, PDF output), Extension select (Same as input, PDF, PNG/JPG/JPEG/WEBP/AVIF; image output disables target size/merge), Others tab (strip thumbnails/annotations/bookmarks, metadata strip switch + title/author/subject/keywords fields).
  - Settings disabled while compressing/completed/loading, same as Tauri.
- Info modal/tab: `DocumentInfo` container + metadata tabs. Container: full path (code/truncate), file name, format (extension uppercase; PDF), mime, size, Pages, Page size (`round(widthPt) × round(heightPt) pt`), Embedded images (if >0), PDF version (`PDF {version}`). Metadata lazily fetched on tab open via `read_pdf_metadata`.
- Output preview: after compression, if `page_outputs` exist (split PDFs or PDF→images), use `PreviewDocumentPages`-style grid/single preview:
  - cards like batch/clip cards with filename, original page #, size, extension;
  - preview PDFs with `PdfViewer` (single page), images with GPUI `Image`;
  - copy/reveal/close actions; ESC closes single preview;
  - per-page save/retry on manual save; auto-save behavior matches Tauri `-save.ts`.
  - Otherwise preview the compressed PDF via `PdfViewer`.
- Bottom/metadata row: pages count, output size summary, save/copy/reveal etc. mirror existing video/image screens and Tauri `PreviewSingleMedia`.

**Office (DOCX/PPTX/XLSX):**
- Left preview area: centered document icon + extension badge card (`CompressoIconName::Document`, 104 px style/scaled to GPUI token; badge `DOCX`/`PPTX`/`XLSX` pill using primary tint); no viewer, no thumbnail render. Optionally show filename/size/pages summary consistent with Tauri layout.
- Right settings panel: same document settings tabs, but:
  - Extension select disabled showing `Same as input` (Office files only saved in their own format; `office_conversion_error` enforced backend).
  - Page Selection, Merge PDFs, Split hidden/disabled; strip bookmarks hidden.
  - Target-size mode available (unless lossless); default target-size heuristic uses `sizeInBytes` + `imageCount`.
  - Others: strip thumbnails/annotations, metadata strip + four metadata fields.
- Info modal: container tab (path/name/format/mime/size/Pages/Embedded images; PDF version shows app/format label) + metadata from `get_ooxml_metadata`.
- No PDF/image output preview; after compression show document icon + output summary/actions, `page_outputs` always none.

### 6.4 Batch screen

- Filter tabs: include Documents when any loaded document; label `batch.label_documents` already exists in i18n.
- Card thumbnail slot: PDF first-page thumbnail if available else document icon + extension badge; Office always document icon + extension badge. Stats row: `Pages` = `document_info.page_count` (instead of duration/dimensions); input/output size; completion stats and `−X% smaller` like other cards.
- Card overlays/progress: standard remove/customize/pencil/double-click; compressing veil + progress percent from Document progress; target-size round pill; completed border; copy/compare/folder overlays as applicable (no compare for docs, no clips/preview grid inside card; outputs open preview maybe page-output grid).
- Batch settings panel:
  - accordion includes Document Settings when documents present (or direct panel when single kind/filtered);
  - shared `common_document_config` with propagation to non-dirty items; customize-one opens single document screen with Reset/Apply/Close;
  - batch merge PDFs option only when ≥2 PDFs and PDF output, disables split and clears customized split state; merge behavior in batch run.
- Mixed batches: Documents compress concurrently on document lane along with video/audio/image; progress/completion routed by media id; pause/cancel semantics.

### 6.5 Save / history / queue / tray / watched folders / CLI

- Main window auto-save/manual save: single output or page outputs (split/image export) with per-page save state/retry; never overwrite (existing `getAvailablePath`/`move_file`); replace-original opt-in; clipboard copy; output size summary.
- History: record document batches/results (`mediaType: "document"`, extensions, pages, contract); history redo/open-with-same-settings for documents should create document media with document contract/preset config (GPUI history redo currently handles video/image/audio; extend).
- Tray/drop-zone/queue: documents already recognized in drop queue skip/planning code (`planning.rs` has document preset ids, watch folder settings have document preset); ensure `drop_queue.rs`/watch filters include docx/pptx/xlsx, queue results save split page outputs, history entries `dropQueue`/`watchedFolder`/`commandLine`.
- CLI/MCP: `compresso` compress with document files/contracts, `renderPdfPage`, inspect returns document basicInfo/metadata; GPUI client/server parity with Tauri.

### 6.6 i18n

- GPUI `i18n.rs` embeds `src/i18n/locales/*.json`; add any missing document keys to `en.json` and all 15 other locales (Tauri already has most document keys; reuse them). Use `t()`/`t_or()`/`t_fmt()`; run `pnpm i18n:check` and `make -C gpui-app i18n-check` (if present).

## 7. Implementation order (slices)

### S0 — `gpui-pdf` fork spike (de-risk first)

- [x] Vendor `gpui-pdf 0.8.3` source into `gpui-app` (MIT attribution/license copy in `LICENSES/gpui-pdf/` + `THIRD_PARTY_NOTICES.md`).
- [x] Retarget imports from `gpui-pre` to `gpui_kit`/`gpui_fast`; fix compile drift.
- [x] Render a sample PDF in a minimal GPUI view: scroll, zoom, page nav, DPI sharpness, theme, memory boundedness, `release()` cleanup.
- [x] Record compile fixes and confirm approach; product UI wired.

### S1 — Backend ports + contract/probe

- [x] Add `hayro`, `lopdf` deps; port `core/document.rs` and `core/ooxml.rs` (with unit tests).
- [x] Extend `domain.rs`, `contract/{spec,translate,validate}.rs`, `presets.rs` for documents (all 4 inputs, PDF+image outputs, metadata/strip fields, document presets).
- [x] Extend `probe.rs` with `MediaKind::Document`; probe/inspect/thumbnails; update all exhaustive matches across GPUI app.
- [x] `sys/cli_ops.rs` document inspect + `render_pdf_page`; update CLI/watch filters if needed.

### S2 — Compression pipeline

- [x] Wire document lane in `core/batch.rs`; progress/completion/errors/pause/cancel.
- [x] Complete `queue_runner.rs` document execution, outputs, split/page-output save, history, merge PDFs.
- [x] Session/status/dock progress for documents; main-window config builder + save/history/redo plumbing.
- [x] Backend tests: PDF inspect/compress/lossless/target/split/export images/merge/rotation/selected pages/cancel; OOXML inspect/compress/target/grayscale/DPI/strip/metadata/encrypted error/format lock.

### S3 — PDF viewer integration

- [x] Adapt forked viewer into product module with CompressO patches: current page event/getter, per-page rotation, jump/fit API, CompressO chrome (bottom pill, resize handles, keyboard/pinch), loading/fallback/error, `release()` lifecycle.
- [x] Wire viewer to single document screen state (preview source switching, page sync, rotation overlay, output preview).

### S4 — Document screens + settings + presets

- [x] `DocumentUiConfig`, defaults, state, batch propagation, dirty tracking, document contract builder.
- [x] `document_screen.rs` PDF: viewer + document settings tabs + info modal + output page grid/preview.
- [x] PresetSelector/preset apply/save/describe/export JSON for document presets.
- [~] i18n keys (16 locales) + `pnpm i18n:check` (all document/preset keys added to all 16 locales; repo-wide check still reports pre-existing unrelated missing GPUI keys).

### S5 — Office icon-only + batch + outputs

- [ ] Office single screen: icon + extension badge, Office settings subset, info modal, no preview. **(Deferred per scope; backend is ported and `DOCUMENT_INPUT_EXTENSIONS` stays PDF-only until enabled.)**
- [x] Batch cards/filter/panel/customize-one/mixed batches; merge PDFs; batch documents settings.
- [x] Page output grid/save/retry, main save/copy/reveal flows, history updates.

### S6 — Shell integration + acceptance

- [x] Drop zone/tray queue/watched folders/CLI/MCP documents end-to-end (CLI inspect/renderPdfPage/compress/one-shot contracts live-verified; watched folders share the same queue_runner path).
- [~] Redo-from-history with document contract (contract/history plumbing present; live redo smoke pending).
- [~] Full test/verification checklist below; side-by-side smoke vs Tauri (PDF flows smoked live; long-soak/memory and visual pixel-diff pending).

## 8. Verification checklist

Per repo guidance and GPUI migration practice:

1. `cd gpui-app && cargo check` (and `cargo test`; `cargo clippy` for touched Rust).
2. `pnpm i18n:check` if locale JSONs touched; `make -C gpui-app i18n-check` if available.
3. If any Tauri JS/TS files touched (none planned; reference only): `pnpm tsc:check`, `pnpm exec biome check .`.
4. Manual smoke in debug GPUI app (`gpui-app/target/debug/CompressO`):
   - Import single PDF, multi-page PDF, portrait/landscape PDF, scanned PDF, rotated-page PDF, large (100+ page) PDF.
   - PDF viewer: scroll, zoom in/out/reset/fit, keyboard shortcuts, pinch/wheel, resize handles, page jump, page counter, rotations, preview after compression, split pages grid, export to PNG/JPG/WEBP/AVIF, merge PDFs batch, target size, lossless, grayscale, DPI, metadata edit/strip, save/copy/reveal/history.
   - Import DOCX/PPTX/XLSX: icon + extension badge, no preview, info modal metadata, quality/lossless/target size/DPI/grayscale/strip/metadata fields; compress; output icon + save/copy/reveal/history; extension locked; PDF-only settings hidden; encrypted Office error.
   - Batch: mixed video/image/audio/document mixed batch; Documents filter; PDF/Office cards; batch settings propagation; customize one; pause/cancel; save all; split output save/retry.
   - Queue/tray/watched folder/CLI: drop folder with mixed docs; `compresso` compress document contract; `renderPdfPage` inspect; history entries.
   - Memory/leak check: switch between PDFs/images/videos repeatedly; close document screen; verify no GPU texture growth/leak.
5. Side-by-side with Tauri 5.0.0 for PDF viewer controls/layout/settings and Office icon/settings parity.

## 9. Risks / watch items

- **`gpui-fast` port drift** — `gpui-pdf` targets `gpui-pre 0.3.12`; API differences may need small fixes. Mitigate by vendoring only the viewer core and testing in S0.
- **Hayro PDF edge cases** — encrypted/exotic PDFs may fail or render differently than pdfjs (same backend hayro used for Tauri thumbnails/page export). Keep clear load-error/fallback state; optionally keep upstream password unlock.
- **GPU texture lifecycle** — must call `PdfViewer::release` on drop; verify no leaks when swapping preview paths/media.
- **Page rotation parity** — ensure preview rotation deltas match backend PDF compression/export rotation (clockwise 90/180/270 applied consistently).
- **Office contract/settings parity** — Tauri shows some dead page controls for Office; GPUI intentionally gates them (documented decision). Ensure contract/preset serialization still accepts/ignores Office incompatible fields without breaking Tauri-compatible contracts.
- **Large PDFs / page images** — keep `PdfView` virtualization and pixel/clamping behavior (hayro 6000px cap used in export; viewer uses DPI×zoom quality with memory bounds).
- **Binary size** — expected small increase (`gpui-pdf` source ~108 KB + hayro/lopdf pure Rust already part of Tauri backend; no Typst/LibreOffice/WebView/JS assets).
- **License/notices** — add MIT `gpui-pdf` license and update third-party notices; hayro/lopdf are already in Tauri dependency set.

## 10. Out of scope (explicit)

- DOCX/PPTX/XLSX rendered preview / office layout engine / embedded thumbnails.
- Embedded webview (WKWebView/WebView2/WebKitGTK), `pdfjs-dist`, `@p10node/office-engine`, `office2pdf`/Typst, LibreOffice.
- PDF text search/selection/highlighting/forms filling (upstream optional features; not in Tauri parity; can revisit later — `lopdf` is already available if `forms` display is later wanted).
- OCR, PDF editing/signatures.
