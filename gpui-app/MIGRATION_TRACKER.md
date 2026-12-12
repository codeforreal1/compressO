# GPUI Migration Tracker

Living status artifact for the Tauri → GPUI parity migration on branch
`gpui-migration`. Update the checkboxes in the same commit that lands the work.
Last updated: 2026-12-12.

Legend: `[x]` done & verified · `[~]` done, cleanup/verification pending ·
`[ ]` not started · `Blocked` waiting on an external decision/branch.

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
- [x] Strip Metadata: toggle-only (maps to `-map_metadata -1`). No editor
      body — see Deferred.
- [~] Clips in the **main window** only surface the first clip today
      (`CompressionOutput` is single-file; `result.clips` is ignored by the
      single-screen flow). Completed properly by the batch work below
      (PreviewClips for a customized media + per-media clip outputs).

### Timeline

- [x] Wheel/trackpad pan, fixed 80px/sec (no zoom), click-seek preserves
      playing state, scrubber pill hover-reveal only (Tauri `group-hover`),
      no "Scrub time" tooltip on scrub handles.
- [x] Drag cursors scoped: scrubber handles/pill and the playhead hit-zone
      only — never the whole ruler.
- [x] Tests: 115 passed, 0 failed, 7 ignored (full `cargo test` in `gpui-app/`).

## Next: batch video (top priority)

Chosen order: **batch video first**, because the Clips cards/preview reuse the
batch-card machinery, and mixed batches (video + image + audio files) also
require batch mode. Image/audio single screens and mixed-batch polish follow.

### Backend confirmation (already exists — no backend work needed)

- `gpui-app/src/core/batch.rs`: `compress_media_batch(_headless)` runs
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

- [ ] **S1 State model**: per-media config storage (`VideoUiConfig` per
      video/audio media, image config later), `commonConfigForBatchCompression`
      {video, audio}, `selectedMediaIndexForCustomization`, per-media
      `isConfigDirty`, filter tab state, remove-media cleanup (cache/player).
      Route: `len > 1` → batch screen; single video unchanged.
- [ ] **S2 Batch grid/cards**: `PreviewBatchMedia` + `BatchMediaCard` port
      (components exist: Card, Tabs, CircularProgress, ScrollShadow,
      Tooltip). Responsive columns, all overlays/states above, stats rows,
      completed-success layout, clips-count pill.
- [ ] **S3 Batch settings panel**: right panel in batch context bound to the
      common configs (refactor setting rows to a config-source abstraction
      like Tauri's `BatchVideoConfigKeyContext`); preset apply/save against
      the common config; Export contract behavior in batch verified.
- [ ] **S4 Customize-one + PreviewClips**: open single screen for the chosen
      media from a card (existing video screen parameterized by media +
      config), Apply/Reset/Escape flow, dirty propagation; after completion,
      clips preview grid per media (also fixes the single-media clips gap:
      `CompressionOutput` gains clip outputs).
- [ ] **S5 Batch run**: build `Vec<MediaItemConfig>` for all media
      (per-media target-size planning), one `batch_id`, per-card
      progress/completion routing by media id, pause-after-current/resume,
      two-step cancel, summary footer stats, per-item auto-save (incl.
      clips saved individually with `{stem} - Clip N` naming), larger-output
      per-item handling, history recording matching Tauri batch semantics.
- [ ] **S6 Mixed batch**: image config + image settings in batch, filter
      tabs complete (Documents last; lane already exists in backend).

## Remaining after batch

- [ ] Image: single-media screen + image settings parity (transform, HDR,
      target size), then image batch cards use S2 grid.
- [ ] Audio files: single-media parity is mostly the video screen's Audio
      tab; verify audio-only batch cards + lanes in mixed batches (S6).
- [ ] Documents: single + batch (backend lane exists; UI not started).
- [ ] PreviewClips polish: read-only clip player, per-clip save/retry,
      compare slider parity.
- [~] Leftover reported bugs to reproduce/re-test once batch lands:
      timeline missing after compression on the portrait test file
      (intermittent; not reproduced in single mode), audio continuing after
      pause on a compressed output (needs a repro with process inspection).

## Deferred / blocked

- **Watermark** — skipped by decision: the feature is still pending on
  `origin/5.0.0` (not on this branch's base). Domain/engine port was reverted
  rather than left half-wired; revisit when that branch's feature lands.
- **Metadata editor** — intentionally omitted for now (reportedly buggy in
  Tauri; being reworked separately). Strip Metadata is toggle-only.
- **Picker-level file filtering** — gpui-fast `PathPromptOptions` has no
  file-type filter, so audio/subtitle/thumbnail pickers validate the
  extension after picking and toast on mismatch. Revisit if a filterable
  panel API becomes available.

## Verification checklist (per slice)

1. `cargo test` in `gpui-app/` (and `cargo gc check`/`clippy` per repo policy).
2. Live smoke in the debug GPUI app (`gpui-app/target/debug/compresso`):
   add several videos (+ audio/image when mixed), batch-edit a setting,
   customize one media, run a batch with pause/cancel, verify per-card
   progress + completion stats, save paths, clips outputs, history.
3. Compare against the Tauri app side-by-side for card/footer/panel parity.
