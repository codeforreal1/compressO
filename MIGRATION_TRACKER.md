# GPUI Migration Tracker

Living status artifact for the Tauri → GPUI parity migration on branch
`5.0.0`. Update the checkboxes in the same commit that lands the work.
PDF and Office implementation notes are in [DOCUMENTS.md](docs/DOCUMENTS.md).

Legend: `[x]` done & verified · `[~]` done, cleanup/verification pending ·
`[ ]` not started · `Blocked` waiting on an external decision/branch.

## Open beta bugs

- [ ] **Open with CompressO — Allow new files to replace saved results.** Opening files from Finder or File Explorer currently shows “Cannot be added” even after all compressed outputs have been saved.
  - Allow the incoming selection to replace the current single file or batch once every output is saved. Leave saved files on disk untouched.
  - If any output remains unsaved, including in a partially saved batch, keep the current selection and show the warning.

- [ ] **Video preview — Right-clicking to copy a frame fails.** The app shows “Failed to copy frame to clipboard”.
  - Reproduce during playback and while paused. Check frame capture, image decoding and clipboard writing separately. Verify that pasting into an image editor inserts the selected frame.

## 5.0.0-beta.3 settings audit

- [x] **Settings safety.** Desktop edits update only the selected preference. Verified on macOS that CLI changes to Trash, CPU, hardware acceleration and file naming survive desktop edits. Regression tests cover writes before the desktop receives a settings change.
- [x] **Batch settings.** Verified lossless PNG pixels, WAV speed and title, and original modification dates on two PNGs, two WAVs and two PDFs. Checked history and repeated the mixed batch after Reconfigure. Tests cover customized cards and switching from one file to a batch.
- [x] **Clipboard output.** Verified on macOS that turning automatic copying off and back on preserves an opt-out from copying batch outputs.
- [~] **Drop Zone clipboard monitoring.** Hiding the icon suspends monitoring while preserving the preference. Automated tests cover hidden copies and changes during a read. Verify with a disposable system clipboard on macOS, Windows and supported Linux desktops. Check startup with the icon hidden, hide and show it during monitoring, and confirm only new copies are staged or queued.

## 5.0.0-beta.2 fixes

- [~] **P0 — Copy compressed media on macOS.** Single files, batch cards, clips, document pages and Drop Zone now use a shared file writer. Watched folders and CLI jobs skip automatic copying. The macOS pasteboard test verified single and multiple files, missing-file handling and the change count used to ignore our own writes.
  - Still verify pasting into Finder and a file-accepting chat after automatic and manual saves. Check Drop Zone with Watch Clipboard enabled and test Windows and Linux clipboard behavior.

- [~] **P0 — Decimal Target Size input.** The shared stepper preserves drafts while editing and normalizes on Enter or blur. The video contract accepts targets from 0.1 MB. Duration and audio settings can raise the minimum. Parsing and preset round-trip tests passed.
  - Check typing speed, clearing the field and entering `0.5` and `1.5` MB on a short video in single and batch views. Verify that the estimate, unit switch and saved preset agree.

## Before stable release

- [ ] **P0 — Investigate Windows installer detections [#236](https://github.com/codeforreal1/compressO/issues/236).** [VirusTotal](https://www.virustotal.com/gui/file/7591e2eda2c9f5f7c72858df6cf156f0dd50989dd6464b7c353fb1230713d5ee) showed 9 of 69 detections for the official `CompressO_5.0.0-beta.1_x64.exe`.
  - Both GitHub download paths returned identical bytes. The updater signature verified and all 11 prebuilt tools matched commit `dacdce0a`. These checks establish file identity only.
  - Compare the app, CLI, vtracer and installer components against a clean Windows build. Request Microsoft and Bitdefender reviews and record their findings before clearing the Windows release.

## 5.0 beta readiness

- [x] Move the GPUI desktop workspace to the repository root. The last checkout containing the legacy desktop sources is `cd296f77`. The website builds separately.


The [last successful draft build](https://github.com/codeforreal1/compressO/actions/runs/51357262195) predates the beta version change and Windows installer fixes. Build a fresh candidate before distribution.

- [x] Build the desktop app, CLI/MCP, translations and offline tools from the standalone GPUI workspace. The Apple Silicon DMG and packaged profile migration passed in isolation.
- [ ] Exercise the native NSIS installer on Windows, Linux packaging and signed updates in a fresh draft. Repeat the signed release checks before beta.
- [x] **Audio waveforms on macOS** — Checked speech, silence, short tones, a partial final chunk and a visual watermark. Verified seeking and trim export in the debug UI. All 276 output waveform peaks matched decoded audio within 0.0001. Covered resizing in timeline model tests.
- [ ] **Audio waveforms on Windows and Linux** — Repeat the speech, seek, resize and trimmed output checks in the packaged apps.
- [x] Checked all 16 catalogs and interpolation placeholders. The expanded GPUI scan covers 921 keys, including 140 subtitle language names. Fixed English text in presets, PDF controls, the native file picker, compression errors, queue counts and large-image warnings.
- [ ] Check long labels, tooltips and language switching in the packaged UI. Review runtime errors from external tools separately.
- [x] Align the beta version in the app manifests, lockfiles and changelog. Verify package names and updater handling for the prerelease.
- [ ] Complete the [release checklist](#50-release-checklist) and the [packaged acceptance checks](docs/PARITY_AUDIT.md#features-present-in-source-and-remaining-acceptance-checks). Publish the beta as a manual GitHub prerelease. Keep stable updates separate.

## 5.0 parity update

| Area | Status | Behavior |
| --- | --- | --- |
| Video playback | [~] | Hardware scaling falls back per file. Windows and Linux use NV12 for compatible 8-bit SDR previews. Unsupported formats, seeks and live transforms retain BGRA on those platforms. Video opens the output directly. Compare remains image-only. |
| Progress and saving | [~] | Single-file savings summaries dismiss on click. Batch progress separates completed and cancelled counts. Verify that changing the output name or folder moves the original to Trash only after every output saves, and that merging preserves all inputs. |
| Denoise Voice | [~] | Opt-in offline denoising via the shared contract. Cancellation, progress and track alignment tested with bundled FFmpeg on macOS. [Model tests and benchmarks](docs/VOICE_DENOISE.md) passed on macOS and both ARM64 VMs. Full Windows/Linux media runs remain. |
| History safety | [~] | **Open with same settings** checks the current output and every batch item. An unsaved clip or page blocks reopening even when the group has a saved path. |
| History restoration | [~] | New single-file and batch entries retain each completed file’s settings, including completed items in a cancelled batch. Reopening restores supported audio and video tag edits and removals, video thumbnails, subtitle tracks and watermarks. Image entries restore static watermarks. |
| Preset reset | [~] | Reverting an audio or video preset clears custom tags, explicit removals and per-file assets. Saved presets retain the strip/keep preference. |
| JSON export | [~] | History and single-file export use the same contract builder. The queue and History share the reader in [one_shot.rs](src/core/contract/one_shot.rs). Video watermarks support validated `timeRanges` and `dynamicBounds`. Shared batch exports exclude individual file edits. |
| SVG cancellation | [x] | Both the bundled VTracer executable and the development worker run as tracked children. Cancellation skips the PNG retry and cleans up temporary output. Both paths passed cancellation tests on macOS. |
| Media Info | [~] | Maximum width is 1050 px. Preferred content height is 704 px, or 552 px for Office files on wider windows. Both dimensions shrink to fit the window. |

History stores paths to external assets. Keep the original and referenced files available. Older entries can only restore fields recorded at the time of compression.

**Local verification at `3dec8564`.** The macOS workspace suite passed 298 tests with 10 ignored. Windows and Pop!_OS VMs displayed NV12 frames. The Windows virtual driver rejected D3D11 scaling and software scaling continued playback. On Pop!_OS, maximizing the window before opening a 1670 × 1080 video reproduced the stretch in the earlier build. The corrected build preserved the display ratio during playback and pause.

On the Legion, Intel VA-API scaling worked with temporary render-device access. Playback and seek checks covered H.264, AV1, VP9 and MPEG-2, plus BGRA fallback for full-range H.264, 10-bit HEVC and 4:4:4 FFV1. Physical Windows GPU testing remains open. The 4K AV1 performance issue in the emulated Linux VM still needs profiling before attributing it to a codec.

**Manual checks before publication**

- [ ] Try reopening History with an unsaved batch, a partially saved clip set and a partially saved PDF split. Confirm the current work remains available until saved or discarded.
- [ ] Reopen edited audio, video and image entries, including a customized batch item. Check tag removals, creation time, subtitle language and title, thumbnail, watermark preview, timing and movement bounds. Revert the preset and verify the edits clear.
- [ ] Compare copied and saved one-shot JSON with a CLI or MCP run. Verify reusable presets and shared batch exports contain no per-file asset paths.
- [ ] Cancel a large raster-to-SVG conversion in the packaged app and inspect Media Info on a small window and a large display.

## Done

### Foundation & single-video screen (Phases 1–2)

- [x] Phase 1 right-panel parity: disabled inputs, preset apply/save-as-new/
      update/revert with divergence, Export/Copy JSON contract, redo
      (reconfigure), codec name normalization.
- [x] SaveMedia parity: Save Media / Saving... / Saved states, folder-reveal
      and copy-to-clipboard actions, larger-output handling.
- [x] Smooth animations: 340ms toggle-row bodies (pre-measured), animated
      top margin, 280ms preset-actions width, lossless quality collapse.
- [x] Phase 2 config unification: `VideoUiConfig` mirrors Tauri `VideoConfig`;
      `to_domain_config` mirrors `queue_runner::prepare_video_item`; main
      window compresses through the core `compress_media_batch` engine
      (inside the host Tokio runtime), with target-size planning, trim/speed/
      transform history, HDR Boost/Remove, Dimensions + aspect lock + chips.
- [x] Transform editor: FFmpeg-rendered still preview, draggable crop overlay
      with aspect lock/chips, rotate/flip/straighten, Dimensions sync.
- [x] Living-frame compression progress (slideshow frames, no player during
      encode), two-step confirm cancel, completion sound/auto-save/history.

### Video tab fixes & Audio tab

- [x] Quality slider (step 1, no ticks), codec Select (Default + described,
      container-filtered options), HDR info gating, Target Size panel
      (MB/GB unit switch, dynamic plan helper text).
- [x] Audio tab: volume (outside label, Mute/100%/200% marks), codec, channel
      layout, swap/mono-source, stream list with last-track guard, external
      audio tracks (probe + add/remove). Compact track rows.

### Others tab

- [x] Subtitles: preserve-existing switch, external SRT cards (language list
      ~143 entries, remove), Add Subtitle, AVI/TS unsupported note. Wired to
      the engine (inputs mapped with language/title metadata).
- [x] Custom Thumbnail: filename field, preview, Choose/Clear, WebM/TS/GIF
      gating. Wired to the engine (`attached_pic`).
- [x] Clips (UI + builder + engine): count/time modes, sec/min unit switch,
      top-right label, Tauri warnings, preset round-trip, builder computes
      split duration. Engine forces keyframes at boundaries and splits with
      stream copy; queue/CLI path saves every clip.
- [x] Strip Metadata defaults to on. Turn it off to preserve existing
      tags or edit and remove supported fields, including creation time in UTC.
- [x] Clips in the **main window**: Tauri-style PreviewClips (2026-12-13) —
      batch-style cards (thumbnail + overlay copy/folder pills, Clip N /
      filename / size / time-range footer), responsive 1–4 col grid with
      count header, double-click opens the read-only clip player with
      filename/Clip N/size/range header + Copy/Folder/Close and Escape to
      exit; manual Save with clips prompts a folder and saves each unsaved
      clip (skip-saved retry semantics + partial-failure toast).

### Image (single)

- [x] Single-image screen mirroring the video screen: header with inline
      details (Size/Extension/Dimensions), aspect-fitted preview (no
      fullscreen toggle, per decision), right Output Settings with
      `Image | Others` tabs.
- [x] Image tab: Quality/Target Size card (lossless collapse, KB/MB
      stepper + unsupported warning), HDR Boost/Remove row (gated by the
      portable DR inspection; intensity slider), Resolution (typed W/H +
      chips + revert, follows crop), Transform (editor overlay reusing
      the video transform editor machinery, generalized crop drag),
      SVG scale factor + Advanced SVG settings, Extension select.
- [x] Others tab: Strip Metadata toggle only (same disabling rules as
      Tauri; the image tab has no metadata editor in Tauri either).
- [x] Wired to the core engine: `ImageUiConfig` builder mirrors Tauri's
      `getMediaItemConfig` image branch (HDR operation/lossless forcing,
      target size, dimensions-after-transform); preset apply/save/export
      for image presets; compression via `compress_media_batch` with
      per-image progress, auto-save, history, completion preview swap.
- [x] After completion: Compare switch + before/after slider (original
      left, output right), Show-edits switch for transform previews,
      target-size-not-reached warning, Redo (reconfigure).
- [x] Image Info modal (Container/Color/EXIF tabs, lazy core fetches,
      tab-switch height transition ported from the video modal);
      modal titles removed from BOTH info modals (video "Media Info"
      and image "Image Information") per annotation feedback.
      SVG sources rasterized for preview (and SVG outputs likewise);
      animated WebP rejected at import like Tauri.
- [x] Transform editor DONE on video+image (user-confirmed
      2026-12-13): FFmpeg-still preview with draggable crop rect,
      aspect chips/lock, rotate/flip/expand/straighten, zoom/pan,
      Dimensions sync. The image editor reuses the video editor code
      with generalized crop state.

### Audio (single file)

- [x] Single audio file routed to the video screen in audio-file mode:
      `Audio | Others` tabs only, header details without
      Dimensions/FPS, audio presets (apply/save/update/export),
      Others includes Strip Metadata and the shared metadata editor.
      Video-only watermark, clip, subtitle and thumbnail controls stay hidden.
- [x] Audio tab composition per Tauri: quality/target card (shared
      extracted builder), Trim, Speed, Volume, Codec, Channels,
      Bitrate, audio Extension select (no Tracks section).
- [x] Preview: waveform backdrop (played portion in primary) with
      cover-art and music-icon fallbacks, filling the whole preview
      area edge-to-edge (audio has no dimensions to fit, so its
      boundaries align with the timeline's); [click-to-toggle
      play/pause was added later, replacing the bottom button.]
      new audio-only player mode in `VideoPlayerEngine` (no video
      stream spawn, wall-clock position, seek restarts the stream).
      Probe now extracts cover-art thumbnails for audio files.
- [x] Compression via the shared builder/engine verified live
      (m4a -> m4a through the batch engine, auto-saved).
- [x] Annotation fixes: preview click toggles play/pause (button
      removed); timeline fit-expands very short files (whole-second
      ruler labels only); silent spans paint as a single line in preview
      + timeline waveforms; audio info modal drops Video/Subtitles
      tabs; audio target-size helper uses the planner estimate
      ("About N kbps." + lossless/too-small warnings + size lock);
      nested switches (swap channels, watermark dynamic) use the
      small XS switch; audio codec select's inner label removed;
      bitrate->extension gap normalized to standard section spacing;
      window minimum 900x540 (780x480 was too small to keep the
      settings panel usable; Tauri's was 1080x800) with a settled
      (anti-jitter) in-app clamp, compact 280px right panel below
      1050px window width, responsive home dropzone, and 1280px
      downscaled image previews for fast first paint;
      scrubber field/drag start syncs to the playhead position
      (was stuck at the last jump target, usually 0); audio preview
      fills the whole preview area (edges align with the timeline);
      timeline fit-expands very short files with whole-second ruler
      labels (no sub-second/centisecond labels) and a width-clamped
      end label; playhead hover cursor is
      now ew-resize (same as the scrubber); Volume sits above Trim in
      the audio-file tab; preset action gaps made uniform.
      Thumbnail probe no longer spams ffmpeg errors for cover-less
      audio (gated on a probed picture stream, silenced stdio).
- [x] Annotation fixes (2026-12-12): preview play/pause button removed
      (click anywhere on the preview toggles, like video); timeline
      expands fit-to-width for very short files (px/sec = max(80,
      usable/duration), whole-second ruler labels only — no
      sub-second labels); silent spans paint as a single line in both the preview
      and timeline waveforms; audio info modal drops Video/Subtitles
      tabs (Container/Audio/Chapters/Metadata, matching Tauri);
      bitrate->extension gap normalized to the standard section
      spacing.
- [x] Annotation fixes round 3: portrait/JPEG EXIF photos no longer
      render cropped (probe swaps width/height for quarter-turn EXIF
      orientation; ffprobe side-data added for video); post-compression
      header fully describes the OUTPUT file on image + video screens
      (name, extension, dimensions, folder-reveal target, and Media
      Info target via `info_path` — input before compression, output
      after, retargeted on manual save); size token shows
      `input -> output (-%)` on all single-media screens; bottom
      Saved bar aligned (full-width primary, folder/copy same Md
      size + 20px icons, no shrink at compact widths; preset action
      buttons likewise no-shrink); image compare slider now reaches
      both edges (clamp 0..1). Video compare slider intentionally NOT
      ported (compare is image-only; user decision 2026-12-13).
- [x] Annotation fixes round 4: bottom folder/copy buttons rebuilt
      with the exact preset-section construction (Md, Solid+Default
      light square, 18px icon) so they match the preset + / redo
      squares and align with the Saved button; Compare header switch
      one step smaller (Sm -> Xs 36x18). (Process/Saved/Cancel were
      briefly Sm, reverted to Md at user request — Sm felt too small
      for the main CTAs.)
- [x] Home-screen drag & drop + paste import: OS file drags land via
      `on_drop::<ExternalPaths>` on the root (drag-move shows the
      existing "Drop anywhere" overlay, mouse-exit hides it); Cmd/Ctrl+V
      reads the clipboard (Finder file copies -> ExternalPaths, copied
      image blobs -> temp PNG in cache, text/uri-list paths on Linux),
      skipped while a text control holds focus; both funnel into
      `import_paths` guarded by Tauri's canAddMedia rule (nothing added
      during/after compression, with the addAfterCompression toast).
      Copy icon glyph bumped 18 -> 24 (its viewBox glyph is inset
      vs the folder glyph). Paste verified live (Finder-style file
      clipboard -> audio screen); real Finder drag needs a manual
      mouse check (synthetic cross-app drags unavailable).
- [x] Annotation fixes round 5: preset dropdown right edge aligned
      with the tabs row (animated actions wrapper display:none when
      fully hidden so the flex gap no longer shortens the select);
      filename stays visible at small widths (details still hide
      <1150px) and ✕->folder gap equals folder->info gap there;
      COMPRESSING chip + image "Processing" label removed (the %
      alone remains); bottom folder/copy are local 40px glass
      squares matching the Md CTA height (shared Button untouched);
      keyboard shortcuts per Tauri: ⌘/Ctrl+⇧+Enter starts compression,
      again while compressing arms/confirms cancel, ⌘/Ctrl+⇧+R
      reconfigures (now also on image screen), with the ⌘⇧↵ hint
      revealed on Process/Cancel while ⌘/Ctrl is held. Start +
      reconfigure verified live via synthetic hotkeys.
- [x] Annotation fixes round 6: header filename forced single-line
      at small widths (whitespace_nowrap + shorter truncation);
      ⌘-held tracking moved to ModifiersChangedEvent (⌘ alone fires
      FlagsChanged, not keydown/up, so the hint previously stuck on
      after release); left header gets 6px bottom padding so button
      shadows aren't clipped by the collapsing header wrapper.
- [x] Annotation fixes round 7: "Add more" is now an icon-only button
      with the batch.addMoreTooltip tooltip (drop/paste wording) on
      video + image headers; shortcut hint animates width/opacity
      over 150ms both ways (keyed-state + with_animation, always
      mounted, never animates on first mount) instead of popping;
      preset Select shows a muted "Preset:" prefix inside the trigger
      (new generic Select.trigger_prefix) and the separate label row
      above the dropdown is removed on video + image.
- [x] Tooltip placement rework: pill size estimated from text,
      Top<->Bottom flips when the requested side lacks room in the
      window, Top/Bottom pills centered on the anchor and clamped
      to window margins, Left/Right vertically centered — the pill
      is offset from the anchor and never renders over the hovered
      component (previously Top near the window edge got snapped
      down onto the button/heading).
- [x] Preset-change layout shift fixed: the animated preset-actions
      wrapper now compensates BOTH vertical shadow pads with negative
      margins, so its layout height stays 32px shown or hidden
      (was 40px when shown, pushing everything below down 8px).
      Verified pixel-identical tabs/quality-card positions with the
      actions slid in vs hidden.
- [x] Select labels render inside the trigger by default (component
      level: `.label(...)` becomes the muted in-trigger prefix;
      explicit trigger_prefix still wins) — Extension, subtitle
      Language, watermark Pattern, and settings-dialog selects all
      converted; the redundant "Select Codec:" label removed
      entirely (the Codec toggle already says it).

### Watermark (ported from `origin/5.0.0`)

- [x] Domain: `VideoWatermarkConfig`/`WatermarkBounds` + fields on both
      video and image compression configs (verbatim from 5.0.0).
- [x] Video engine: `prepare_watermark_image`, temp guard, enable-expr
      resolver, `build_watermark_filter` (static + all 4 dynamic modes)
      ported verbatim; input allocation after external audio, chain
      label `prewm` -> overlay -> `outv`; estimate path passes it too.
- [x] Image engine: watermark threaded through
      `compress_image_with_prepared_source` / modern / scale-source /
      HDR-pair paths incl. SVG-source post-overlay branches;
      `apply_spatial_transformations` gains the overlay (RGB format);
      SVG watermark rasterization helpers ported.
- [x] Queue/CLI contracts: `parse_contract_watermark` + one-shot
      parsing for video (dynamic) and image (static) settings.
- [x] UI: shared Watermark section in both Others tabs (after Strip
      Metadata; video gated to single-video with dimensions, image
      gated off SVG output): toggle + Edit/Save, filename field,
      Choose/Change/Clear (post-pick extension validation), Size /
      Opacity / Saturation sliders, dynamic switch + pattern select +
      interval/speed + start-from-center + reroll (video only).
      Preview position drag in edit mode (image box and video preview).
- [x] Verified: core encode test overlays a red watermark onto a
      generated PNG (pixel assertions); filter-builder unit tests
      ported from 5.0.0. 130 tests pass.
- [x] Deferred watermark pieces — DONE 2026-12-13: dynamic boundary-region
      drag (crop-style frame), time-range editing on the timeline overlay
      track (replaced the standalone lane; shared split/bounds/undo with
      trim, ranges sent regardless of trim state), animated dynamic-path
      preview (overlay evaluates the dynamic frame per playhead), SVG
      watermark preview via rasterized PNG in the drag overlay.
- [x] macOS Swift/CoreImage bridge ported (was Phase-5 deferred):
      `swift-bridge` FFI + SwiftPM static lib built by `build.rs`
      (copy of Tauri's build integration, DR functions only);
      `inspect`/`process_with_sdr_base`/`encode_hdr_jpeg` now call
      CoreImage on macOS like Tauri. HDR Boost is enabled for JPEG
      output on macOS 15+ and live-verified (gain-map JPEG out);
      test fixture `gain-map.jpg` ported. Windows/Linux keep the
      portable path (bridge is cfg-macos only).
- [x] Transform editor on video+image: DONE (user-confirmed
      2026-12-13; see Image section above).

### Timeline

- [x] Wheel/trackpad pan, fixed 80px/sec (no zoom), click-seek preserves
      playing state, scrubber pill hover-reveal only (Tauri `group-hover`),
      no "Scrub time" tooltip on scrub handles.
- [x] Drag cursors scoped: scrubber handles/pill and the playhead hit-zone
      only — never the whole ruler.
- [x] Tests: 115 passed, 0 failed, 7 ignored (full `cargo test` at the repository root).

### Session fixes (2026-12-13)

- Watermark visibility: hidden in trimmed-out gaps and outside its time
  ranges in the editor (chrome/handles remain), never shown inside the
  transform editor; watermark editor always previews the transformed
  frame; media header animates away in watermark edit like trim/transform;
  "Show transformations" toggle (trim only) at the left of the timeline
  right toolbar group.
- Directional resize cursors (nwse/nesw/ns/ew) on dynamic watermark
  bounds, static watermark corners, and video/image crop handles.
- Watermark settings controls disabled until an image is chosen
  (enable switch/Edit/Choose stay live). Watermarked encodes get CRF
  headroom (−6, floored at 18) via `quality_to_crf`.
- Waveform output-preview mapping fixed (single + batch): peaks are
  extracted from the file the preview shows, via one derived
  `preview_source()` (path/duration/size/has_audio/is_output);
  transform-preview gating consolidated into `transform_preview_shown()`.
- Batch cancel auto-save parity: items finished before a cancel
  auto-save + history like a completed batch when output mode doesn't
  ask (Tauri `CancelCompression` behavior).
- Menu bar/Dock progress funnel restored: `set_dock_progress` also sets
  the menu-bar title; tray loop prefers main-window progress over the
  drop queue (main wins, queue when idle); `update_compression_status`
  mirrors progress again.
- Batch grid: auto-fit columns from available width (~340px card
  target, 1–8 cols, stretch-to-fill, no dead space); thumbnails 16:9
  from card width; compact 40px stats row with centered info (w_full
  fix); narrow cards (<300px) shrink stat fonts + ellipsis.
- `Select` items: labels ellipsize one line; descriptions wrap to 2
  lines then ellipsis, never crossing the checkmark column.
  "Preserve existing subtitles" switch now Xs.
- PreviewClips parity: Tauri-style cards (batch-card pills incl.
  compare, filename/size/time-range footer), double-click opens the
  read-only player; outer header adapts to the previewed clip
  (name/size/duration/folder/info targets, ✕ hidden, Close button),
  grid header trims to filename | size | "{n} clips"; timeline hidden
  only in grid view and snaps (no height animation) on clips
  transitions to avoid return jitter. Manual Save with clips prompts
  a folder and saves each unsaved clip (skip-saved retry).
- Batch/clips grids share `grid_columns` (auto-fit ~340px target,
  fixed card widths, 16:9 thumbs); narrow batch cards shrink stat
  fonts + ellipsis. Small-width headers keep the before→after size
  token after compression (video + image). `StepperInput` is now
  typeable (clips count/length, target size) via the W/H synced-input
  pattern. Double-click a trim/watermark gap inserts a 0.3s block
  clamped into the gap (Tauri `handleInsertNewAction`).

## Batch implementation and original Tauri reference

### Backend confirmation (already exists — no backend work needed)

- `src/core/batch.rs`: `compress_media_batch(_headless)` runs
  concurrent lanes (Video / Audio / Image / Document), one media at a time
  per lane; a failed media is logged and omitted, cancellation fails/errors
  the batch cleanly.
- Pause between items (`set_batch_paused`), cancel via
  `CancelInProgressCompression { ids: [batchId] }` (child processes killed).
- Progress/completion via `BatchMediaCompressionProgress` and
  `BatchMediaIndividualCompressionCompletion` events; results keyed by media
  id in `MediaBatchCompressionResult`. Target-size retries emit
  `target-size-retry`. The main window already calls this engine with a
  1-item vec — batch is a generalization, not new backend.

### Tauri layout reference (scanned + live-verified 2026-12-12)

Source: `src/routes/(root)/ui/PreviewBatchMedia.tsx`, `MediaConfig.tsx`,
`CustomizeMediaOnBatchActions.tsx`, `PauseCompression.tsx`, `StartCompression.tsx`.

- Layout: left section = batch grid (floating filter tabs top-center:
  All/Videos/Images/Audio/Documents; exit-media button top-left), right
  section = settings ("Batch Settings" title; Export + compression actions
  top-right; Process pinned bottom). Single-media view replaces settings
  title with "Output Settings".
- Grid: 1 col <768px, 2 ≥768, 3 ≥1440, 4 ≥1660; 16px gap; stagger zoom-in
  ≤24 cards, virtualized rows >24 (defer virtualization in GPUI until needed).
- Card: full-bleed thumbnail (180px, 220px on tall viewports; video/music
  glyph overlay for video/audio, document badge fallback), filename below,
  divider, 55px stats row (Input Size / Extension / Duration or Dimensions
  or Pages, muted labels + black values, vertical dividers).
- Card overlays: top-left copy-output / preview-compare / show-in-folder
  (completed+saved states); top-right ✕ remove and bottom-left pencil
  customize (primary-colored when `isConfigDirty`) before compression;
  double-click card = customize. Compressing: black/70 veil + circular
  progress % (spinner for images), target-size round pill, waiting/paused
  pill on queued cards, clips-count pill. Past cards (completed or skipped
  on their lane) get a primary border.
- Completed card stats: `original → curved arrow → output` (primary, bold
  16px) plus `−X% smaller` when positive.
- Summary footer: Media count | Input Size | Add more (pre-compression);
  during compression: completed/total + Size Saved + big circular progress;
  after: Output Size + Size Saved (%); cancelled counts noted.
- Customize-one: pencil/double-click opens the single-media screen for that
  media over the grid with Apply/Close + Reset-to-batch actions
  (`CustomizeMediaOnBatchActions`); Escape = apply (or close after
  completion). Batch edits propagate to non-customized media
  (`normalizeBatchMediaConfig`); per-media `isConfigDirty` drives the pencil.
- Pause: "Pause after current" / Resume (`PauseCompression`) maps to the
  backend batch pause above.

### Implementation slices

- [x] **S1 State model**: per-media config storage (`VideoUiConfig` /
      `ImageUiConfig` per media), `common_video_config` /
      `common_audio_config` / `common_image_config`, `selected_media_index`,
      per-media `is_config_dirty`, filter tab state, remove-media cleanup.
      Route: `len > 1` → batch screen; single media unchanged.
- [x] **S2 Batch grid/cards**: `batch_screen.rs` full-bleed cover cards,
      floating `All/Videos/Images/Audio` filter tabs (only loaded kinds),
      floating top-left Exit button, responsive 1–4 columns, all overlays
      (remove/pencil, compressing veil + CircularProgress/Spinner + Round/
      Waiting/Paused pills, completed orange border + Copy/Compare/Folder
      pills + clips count), 55px stats rows, summary footer.
- [x] **S3 Batch settings panel**: right panel (`Batch Settings`) with
      collapsible `Video Settings` / `Image Settings` / `Audio Settings`
      accordion (or direct panel when filtered/single-kind), presets,
      quality/lossless, Batch Resolution, speed/FPS, audio volume/codec,
      strip metadata, extension — propagating to non-dirty items.
- [x] **S4 Customize-one**: pencil/double-click/Compare opens the existing
      single video/image screen with top-right `Reset` + `Apply` (`Close`
      post-compression), `Escape` to apply, hidden bottom `Process` bar,
      and dirty-state tracking.
- [x] **S5 Batch run**: per-media `MediaItemConfig` builder (with target-size
      planning & image DR), `compress_media_batch`, live `EventBus` progress/
      completion/retry routing, Pause after current / Resume, two-step cancel,
      auto-save & manual Save All (preserving `relative_dir`), completion
      sound, history recording, Redo reconfigure.
- [x] **S6 Mixed batch**: video + image + audio mixed batches live-verified
      side-by-side against Tauri 5.0.0.

## Batch follow-ups and platform parity

- [x] Audio files: single-media screen parity (see Audio above);
      audio-only batch cards + lanes land with mixed batches (S6).
- [x] Image batch cards use the S2 grid (landed with mixed batches S6).
- [x] PDF follow-up (2026-12-20). Reconfigure restores the source batch
      after a merge. Page exports preserve originals and can retry a partial
      save. Single and batch history records retain one-shot edits. The
      batch PDF preset dialog is connected. See the verification notes in
      [DOCUMENTS.md](docs/DOCUMENTS.md#pdf-verification-2026-12-20).
- [x] Office documents (DOCX, PPTX, XLSX) use the shared document settings,
      metadata and output actions. Beta previews use tinyoffice and the native
      PDF viewer. PDF and image exports share the preview layout and page selection, rotation and reordering. PDF outputs support splitting and batch merging. Batch cards retain their SVG icons. Verified
      single and mixed batch compression on macOS with synthetic packages.
      See [Office verification](docs/DOCUMENTS.md#office-verification).
- [~] Documents (PDF): backend (`document.rs`/`ooxml.rs`), fork of `gpui-pdf` with CompressO chrome, single PDF screen/settings/info/presets/page outputs, batch document settings/merge/filter/customize, queue/CLI/MCP inspect/render PDF/contract compression, and i18n keys are implemented. Live-smoked: single PDF viewer/zoom/page jump/rotations/page selection/shift-click/drag reorder, lossless/quality/target/DPI/grayscale/metadata/strip settings, standalone/split/image export outputs, output page grid + single-page preview, auto-save/save state, batch PDF merge + batch settings + mixed-batch Documents filter, CLI inspect/renderPdfPage/compress/one-shot document contracts. Remaining follow-ups: interactive Save All failure recovery, history UI, and screen-reader/visual verification. Review round fixes (2026-12-14): header shows "N pages"; PDF scrollbar slim + viewer/page rounded corners (24/12); compact Tauri-style viewer pill with left/right chevrons and proper bounds; preset actions use the same spring width reveal as video/image (revert-only when only page/outside-preset changes; revert turns off page mode); clickable shared Slider marks (Low/Medium/High) in document/video/image; slide-down animation for Modify Pages; normal-weight compact page-selection toolbar + Reset all; right rotate icon asset; range hint as info-icon tooltip; shift-click hint; Save Document Preset modal title/placeholder/hint/locations localized like Tauri. Second review round: split-page single preview uses single-file header styling (plain filename, #1, size, folder→copy icons on the left, no redundant PDF ext, compact Close); page-output grid reuses the batch auto-fit grid and drops duplicate header/footer summary; PDF compression now shows the shared video progress overlay (indeterminate spinner → animated liquid-fill %, shared `compression_progress` component). Tray header: main-window processing replaces the static busy border around the CompressO logo with a small circular progress ring (indeterminate until % arrives, then determinate arc; tooltip shows the exact %); only tracks the main `CompressoApp`, not CLI/watched-folder/drop-queue work. The shared viewer caches rendered pages in anonymous temporary files (512 MiB per viewer) with a 96 MiB RAM target for full pages and 8 MiB for thumbnails. Visible pages and nearby pages stay resident until they leave the viewing window. Closing the viewer releases the cache.
- [x] PreviewClips polish: read-only clip player with header, per-clip
      save/retry in manual save (see Clips above). Video compare slider
      intentionally skipped (image-only; user decision 2026-12-13).
- [x] Leftover reported playback bugs (verified & hardened 2026-12-14):
      portrait timeline missing after compression was fixed by unmounting
      collapsed bars (avoiding `gpui-fast` height-0 paint culling) and
      hardened with `.flex_shrink_0()` on `header_wrapped`/`timeline_wrapped`;
      audio continuing after pause had a real race where the `cpal` callback
      ignored `generation`/`is_playing` while `tx.send` blocked on the full
      24-chunk channel (~480ms), plus a missing `prev.stop()` before swapping
      `app.video_player` on compression completion — both fixed and covered
      by `pause_kills_ffmpeg_children_and_silences_audio_immediately`.
- [~] Settings audit (2026-12-12, vs Tauri SETTINGS_INDEX): most rows
      wired (General appearance/sound/performance/sleep, all Output,
      Presets, Watched Folders, History). DONE since: tray window wired
      in product app (status item + popover + queue, live menu-bar
      progress); Drop Zone per-type preset selects (video/image/audio/
      document) present. The About page and macOS menu now share the
      updater. The video previews row remains a Linux follow-up.
- [x] Open at Login: real OS registration via `sys/login_item`
      (LaunchAgent plist macOS — dev label in debug, product label in
      release — registry Run key Windows, autostart .desktop Linux;
      `--autostart` arg). Toggle reads OS truth back after writing;
      dialog re-syncs status on every open; macOS needs-approval row
      (launchctl print-disabled) with Open Login Items deep link.
      Roundtrip verified by ignored manual test. Tray-only login starts without
      a main window when the menu bar icon is enabled. Opening files or
      choosing Open App brings up the main window. Crash follow-up: the
      original quit-unexpectedly was our `launchctl bootstrap` on
      enable launching a second instance that died in gpui-fast's
      AppleEvent handling — bootstrap removed (plist-only, plugin
      parity), login item now launches via `/usr/bin/open`, and the
      product entry point gained single-instance forwarding (later
      launches forward paths + focus to the running instance and
      exit; verified terminal↔terminal). Remaining: a launchd/LS
      launch of the *unbundled dev binary* can still wedge/crash in
      gpui-fast's AE path (dev-only context; retest with the packaged
      .app in Phase 5).
- [x] CLI install-state detection parity: CommandLine page re-reads
      `get_cli_install_status` on open, shows the localized
      per-state description (installed/notInstalled/broken/
      unavailable), hides the button when not installable, primary
      Install / glass Remove with busy loading, CANCELLED password
      prompts stay silent. (Install machinery itself already existed.)
- [x] Annotation fixes round 8 (settings side-by-side vs Tauri):
      search-input icon gap widened (sidebar + history);
      filename-template chips tiny single-row; presets page
      "New from contract" label + tighter row gaps; deep-link
      flash highlight on settings rows (primary/15 bg, 1.4s
      fade-hold-fade, generation-keyed) for search results and
      SettingLinks; CLI code blocks symmetric padding + bigger
      copy icon; History: search icon, frosted-glass Clear button
      (danger text, solid red to confirm, normal weight), stats
      labels 12px normal + values medium, localized date in each
      row meta, and per-row "Open with same settings" (redo icon,
      disabled with missing-original tooltip when the input is
      gone) backed by contracts now saved on main-window history
      entries (video/audio/image; queue entries already had them).
      Reopen verified live (dialog closes, original re-imported
      with contract applied). Watched folders confirmed working
      without tray (in-process watcher + core queue at startup)
- [x] Annotation fixes round 9: search-input leading-icon gap
      10px -> 3px (user: smaller, not wider); history stats strip
      cells min-width 0 + nowrap labels (no right-edge overflow);
      history row folder/external buttons are Tauri FileButtons
      (folder reveals ORIGINAL, external reveals OUTPUT, tooltips
      "Original"/"Output"/why-missing, disabled without a path,
      existence checked on click); app window icon set from the
      embedded logo (WindowOptions.icon)

## 5.0 release checklist

- [~] WebStorage import and fresh tool extraction are implemented. Test upgrades from 4.x with the draft installers, including a CLI-first launch and an existing tool bundle. See the [parity audit](docs/PARITY_AUDIT.md) for remaining release checks.
- [x] The earlier draft release build succeeded. CI verifies staged updater signatures before finalizing the draft.
- [ ] Run **Release build** again on the final `5.0.0` commit. The earlier draft predates the latest changes. Keep publication blocked if any platform build or signature check fails.
- [ ] Verify clean installs and upgrades on both Mac architectures, Windows x64, Debian/Ubuntu, Fedora, Arch and AppImage. Check signed updater downloads, CLI discovery and document output.
- [x] Updated [README.md](README.md) for GPUI, first launch, Office previews, Linux tray support, Fedora and Arch installation, and package updates.

- [x] Verified a local 4.3.0 → 5.0.0 WinGet upgrade with the repackaged Windows installer, including the app, CLI and silent uninstall. Repeat with the actual beta installer before publishing.

### After the first stable GPUI release

- [ ] **Refresh the website for the stable release.** Update the site copy, feature descriptions, screenshots and installation instructions to reflect the GPUI app. Add Fedora (`.rpm`) and Arch Linux (`.pkg.tar.zst`) downloads alongside the existing Debian/Ubuntu (`.deb`) and AppImage options. Verify all four Linux links point to the published stable release.
- [ ] **Submit CompressO to WinGet for the first time.** After publishing the stable GitHub release, download the `winget-<version>` artifact, [test the manifests on Windows](BUILDING.md#winget-for-windows-stable-releases) and open a pull request in [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs). The workflow only prepares the files. Skip beta releases.
- [ ] Once Microsoft accepts and indexes the package, verify `winget install --id CodeForReal.CompressO --exact` in a clean Windows VM before adding the command to the README.

### macOS migration test (Apple Silicon)

- [x] Manual DMG upgrade from Tauri 5.0.0 to GPUI 5.0.0. The test moved the two native JSON stores aside to exercise WebStorage import. All seven presets, default selections, four Drop Zone assignments, two watch rules and 17 history entries survived. Verified the CLI backup, migration marker and all ten extracted tool hashes.
- [x] The tester changed the theme after launch. The legacy `enableVideoPreviews` setting reset on save and does not control native playback.
- [x] Rehearsed the Tauri 4.3.0 updater and restart using a local test endpoint on macOS.
- [ ] Verify the final signed artifacts and imported profile separately. The local rehearsal did not exercise public delivery.

## macOS release checks

- The application, File, Edit, View, Window and Help menus use the saved
  language at launch and refresh on language changes. Close Window and
  Command-W share the window close handler.
- Run `make i18n-check`.
  These cover shared locale keys, placeholders, subtitle options, common hardcoded UI labels and copied English phrases.
  Hardcoded text, dynamic keys and visual fit still need manual review.
- `node scripts/build-gpui-mac.mjs` builds the CLI and GPUI app for one
  architecture, checks both binaries, validates Info.plist and the ad hoc
  signature, then creates the updater archive and DMG. The release workflow
  builds Apple Silicon and Intel separately and signs updater archives.
- `node scripts/test-gpui-mac.mjs` runs the packaged app in a temporary
  profile with synthetic WebKit preferences, settings, a preset and history.
  It checks CLI compression, history persistence and background exit.
- Before publishing, test login and Dock reopening in a real user session,
  native menus and translated layouts, Intel hardware and an upgrade from
  an installed previous version using the signed release archive.

## Windows GPUI preview

The macOS checkpoint is `898e9fa7`. The first Windows test used the x64
MSVC development build on Windows 11 ARM64 in VMPal with the Direct3D 11
renderer. The preview runs from a separate directory with the bundled CLI
next to the application and the pinned x64 tools in `bin`.

- From the repository root, build with `cargo build --locked --target x86_64-pc-windows-msvc --bin CompressO`.
  Run Cargo in that directory so it picks up the pinned Rust toolchain and the
  target-specific MSVC flags in `.cargo/config.toml`.
- Run `cargo test --locked --target x86_64-pc-windows-msvc --bin CompressO`.
  With matching pinned codecs, repeat with `core::image_codecs::tests -- --ignored`.
  The OS login registration test is separate because it changes user settings.
- Verified desktop launch, native window controls, opening another file in
  the running instance, video playback, Office preview and slide navigation,
  four-page PowerPoint split via the UI and MCP, and tray close/reopen/quit.
- Verified a real DOCX drop on the pinned popover, XLSX watched-folder
  processing, history sources, and CLI compression and inspection of PNG,
  WAV, MP4, PDF, DOCX, PPTX and XLSX outputs.
- Remaining release checks include a physical x64 Windows machine, hardware
  encoding, mixed-DPI displays, startup at login, and the GPUI installer,
  update and uninstall flows.
- [x] The playback and seek workers use the same console-free Windows child
  process helper as the compression tools. The Windows x64 playback and
  pause/seek tests passed in VMPal. Visual confirmation is still useful.

## Linux desktop and release packaging

- [x] The Drop Zone registers a StatusNotifierItem on desktops with a tray
  host. Activation and context menus depend on the host. Settings can also
  open the Drop Zone. Linux tint is hidden. Tray placement and status-area
  tests passed on the ARM64 Linux VM.
- [~] The Windows installer now uses NSIS directly with the shared associations
  and per-user CLI hooks. A fixture installer compiled on macOS. Test installation,
  upgrade and removal with real Windows binaries in CI, then verify a 4.x upgrade in VMPal.
- [~] Linux packages use a common native application tree for the DEB and
  AppImage. The ARM64 VM exercised the package layout with a test payload
  and the x64 AppImage runtime under QEMU. Native x64 release validation,
  signed upgrades and installer lifecycle tests remain pending.

- [~] Repackage the verified DEB payload for DNF and Pacman with
  `scripts/linux/package-native.sh`. The build needs RPM tools, cpio, bsdtar
  and either makepkg or Docker. The Arch container only sees the generated
  recipe and local DEB and runs without network access. The release includes
  a separate AUR submission archive containing `PKGBUILD` and `.SRCINFO`.
  Publishing to AUR and hosting a DNF repository are separate operations.
  The `.updater.sig` files are for the CompressO manifest. Native RPM and
  Pacman signatures require separate signing keys.
  The ARM64 Linux VM checked the GPUI and CLI payload with fixture tools.
  Fedora 43 and Arch x64 containers installed and removed small test
  payloads. Arch dependency resolution was verified separately. Full
  production x64 desktop testing remains pending.

To reproduce the unsigned packages on a native x64 Windows or Linux host
with the release workflow prerequisites, use Bash from the GPUI workspace.

```bash
export TARGET=x86_64-unknown-linux-gnu # or x86_64-pc-windows-msvc
node scripts/prepare-tools.mjs
node scripts/build-cli.mjs
cargo build --locked --release --target "$TARGET" --bin CompressO
case "$TARGET" in
  *windows*) node scripts/package-gpui-windows.mjs ;;
  *linux*) bash scripts/package-gpui-linux.sh ;;
esac
```

Outputs are in `target/release/bundle`. CI signs the final files
before uploading them and assembling the updater manifest.

## Deferred / blocked

- **Watermark** — DONE (see above; ported from `origin/5.0.0` after the
  earlier skip decision was reversed).
- **Updater verification** — the macOS installer checks the archive
  signature before extraction. Tests exercise corrupt and incomplete
  bundles and a successful replacement in a temporary directory.
  A signed end-to-end upgrade and relaunch still need release testing.
- **Picker-level file filtering — DONE on macOS (2026-12-14)**:
  added native `NSOpenPanel` (`allowedContentTypes`) via
  `swift-library/Sources/swift-library/file_picker.swift` +
  `macos::bridge::open_filtered_file_panel`. Main media picker allows
  **both** folders and supported media extensions (video/image/audio);
  single-file pickers (watermark, thumbnail, subtitle `.srt`, external
  audio) filter strictly by their allowed extensions. Non-macOS falls
  back to `cx.prompt_for_paths` with post-pick extension validation
  (kept as a safety net everywhere).
- **Align with `origin/5.0.0` — DONE**: merged into `gpui-migration` via
  `5fad397` (`0` unmerged commits in `HEAD..origin/5.0.0`). PDF and
  beta Office previews are implemented as described in
  `docs/DOCUMENTS.md`.
- **Mute disabling audio settings — DONE**: when Volume is 0% (and the
  output isn't an audio extraction / media isn't an audio file), the
  Codec / Channels / Bitrate / Tracks inputs are disabled in GPUI too
  (`muted_video` gate in the shared audio sections, `video_screen.rs`);
  the Volume slider itself stays interactive.
- **Window-minimum jitter vs tiling WMs — DONE/FIXED** (user-confirmed
  2026-12-13). Was: ~10–20Hz oscillation between the tiled size and our
  clamp size. `WindowOptions.window_min_size` is set and the settled
  (once-per-episode) in-app clamp is in; no longer tracked as remaining.

## Linux Drop Zone verification

- [ ] Retest dragging on Omarchy with an optimized release build at 200% display scaling. In the debug VM, the Drop Zone moved about half as far as the pointer. Check whether the distance mismatch persists before changing Wayland drag handling.

## README recognition and sponsorship badges

- [ ] Decide how to acknowledge OpenAI’s Codex for Open Source support for CompressO. Check the official wording and badge guidelines before adding it to the README.
- [ ] Review the OSS Club Winter ’27 badge if sponsorship is confirmed. Choose the SVG and README placement. The local badge kit is at `/Users/niraj/Downloads/badges.zip`.
- [ ] Add these badges on website as well.

Saved Markdown for the light badge

```markdown
![OSS Club · Winter ’27](./oss-club-light.svg)
```

## Verification checklist (per slice)

1. `cargo test` at the repository root (and `cargo check` / `cargo clippy`).
2. Live smoke in the debug GPUI app (`target/debug/CompressO`):
   add several videos (+ audio/image when mixed), batch-edit a setting,
   customize one media, run a batch with pause/cancel, verify per-card
   progress + completion stats, save paths, clips outputs, history.
3. Compare against the Tauri app side-by-side for card/footer/panel parity.
