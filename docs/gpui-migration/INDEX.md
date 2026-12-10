# GPUI migration spike — INDEX

Overnight GPUI Kit spike recreating the CompressO UI in a new
top-level crate (`gpui-app/`), built fork-by-fork under PM
directives v1-v21 on branch `gpu-migration` (no commits). This
file maps every screenshot to what it proves and collects the
final accounting. Canonical logs: `progress.md` (morning reports
v12-v21 + PTS design doc) and `pm-ledger.md` (timestamped attempts).

## Screenshot map (`screens/after/`, 219 files at v59)

| File(s) | Proves |
|---|---|
| 00-root.png | Boot/root window + ToolPreparation gate area (Phase 0/M2) |
| 01-main.png, 08-main-v2.png | Main compress screen skeleton (dummy data) |
| 02-components.png, 09-components-v2.png | Component proof: Button/Input/Switch/Progress/Checkbox/Slider/Dialog |
| 03-settings.png, 17-settings-bridge.png | Settings screen; bridge probe fallback status |
| 04-queue.png, 10-queue-v2.png, 18-queue-bridge.png, 24-queue-live.png | Queue/History screen; bridge-or-dummy rows; live pause/clear ops |
| 05-timeline.png, 11-timeline-v2.png, 13-timeline-drag.png, 14-timeline-v3.png | Timeline canvas iterations: scrub, block drag, edge resize |
| 06-compress-running.png | Simulated compress state machine running |
| 07-dialog-open.png | Dialog/Notification primitive open |
| 12-video-frame.png | VideoPlayer offline ffmpeg-frame spike (bundled ffmpeg frames) |
| 15-select.png / 15-select-open.png / 15-select-picked.png | Real Select dropdown open + pick |
| 16-pdf.png, 21-pdf-hayro.png, 26-pdf-live.png | PdfViewer spike: gs renders, hayro bridge button + honest error path |
| 19-timeline-text.png, 25-timeline-glyphs.png, 33-timeline-ruler.png | Canvas glyph text (paint_glyph), ruler labels 0-100s, real waveform |
| 20-video-stream.png, 23-video-texture.png | Streaming prototype v1: pipe -> PNG -> RenderImage textures |
| 22-components-batch.png | Batch v8 components |
| 27-components-batch2.png, 27b-popover-open.png, 27c-tooltip.png | Skeleton/Separator/Kbd/Tag/Popover/Tooltip-button/Avatar/Badge/Spinner/Radio/Accordion batch |
| 28-table.png | Table (minimal TableDelegate, dummy rows) |
| 29-batch3.png, 29b-colorpicker-open.png | Combobox-as-AutoComplete, DatePicker, ColorPicker popup, Stepper |
| 30-settings-write.png, 36-settings-read.png, 40-settings-full.png | Bridge async settings write/read (debounced, fallback-applied); full typed mirror all switches |
| 31-video-fullrate.png, 37-video-audioclock.png, 41-video-masterclock.png, 49-video-final.png | Streaming measures: 93.6fps free-run; audio-clock visual (-34.5s); master-clock (-411ms); 60s final (5506 @90.2fps, -503ms) |
| 32-pdf-pages.png, 38-pdf-multipage.png, 42-pdf-zoompages.png | PDF multipage sidebar/zoom persistence across tabs |
| 34-menu.png, 34b-context-menu.png, 35-batch4.png | Menu open, ContextMenu open, Pagination/Calendar/BarChart batch |
| 39-batch5.png | TimeField/TextArea/NumberInput/LineChart/PieChart; AppMenuBar partial (nothing renders in-window on Linux) |
| 43-batch6a.png, 43b-theme-light.png, 43c-inftooltip.png, 43d-batch6a-interactions.png | Batch6A: Icon sizes, live ThemeSwitcher dark+light, InfoTooltip bubble, Gliding/Unit/Animated interactions |
| 44-batch6b.png, 44-batch6b-sheet.png, 44b-link-queue.png, 44d-settinglink-settings.png | Batch6B: Sheet open, ErrorBoundary caught state, Link/SettingLink navigation |
| 45-compare.png, 46-imageviewer.png, 46b-imageviewer-reset.png | CompareSlider drag 50->72%; ImageViewer zoom/pan + Reset shot |
| 47-markdown-code.png, 52-editor.png, 54-editor-highlight.png | Markdown TextView (heading/list/code fence); Editor viewport fix; tree-sitter-rust syntax colors + folding |
| 48-office-placeholder.png | OfficeViewer polished placeholder + open-externally status |
| 50-slidingpanels.png (=50a), 50b-slidingpanels-settings.png | SlidingPanels both states (animated slide, settled stills) |
| 51a-togglesection-open.png, 51b-togglesection-closed.png (=51-togglesection.png) | ToggleSection open->closed after .content() root-cause fix |
| 53-pdf-scroll.png | PDF scroll container at default zoom (build62 pattern) |
| 55a-gliding-left.png, 55b-gliding-mid.png, 55-gliding.png | GlidingToggle thumb Left -> mid-slide -> Right |
| 56-animatednumber.png, 56b-animatednumber-lag.png | AnimatedNumber tween: lag proof (display 5 while target 6) + settled |
| 57-scrollshadow.png, 67-scrollshadow-dynamic.png, 67b-scrollshadow-bottom.png | ScrollShadow static gradients (57); dynamic via occlude+ScrollHandle (67: internal scroll, fades by offset) |
| 58-errorboundary.png | Simulated caught state (no kit boundary facility — v15 search logged) |
| 59-video-1080p.png, 65-video-native.png, 66-video-native2.png, 68-video-native3.png | 1080p measures: scaled 79.7fps/blank10; native 21.9fps/blank180; zip-conversion 28.6fps/blank13; buffer-return rerun 27.0fps/blank206 (variance) |
| 60-animatedlabel.png, 60b-animatedlabel-settled.png | AnimatedLabel vertical slide transition (mid + settled) |
| 61-impactpop.png | ImpactPop mid-pop (text-size swell; no Div scale API) |
| 62-unitswitch.png, 62b-unitswitch-mid.png | UnitSwitch animated thumb MB->KB (mid + settled) |
| 63-codechip.png | Code chip copy affordance: Check icon + "copied" after real clipboard write |
| 69-video-singleproc.png | Single ffmpeg (pipe:1 video + fd3 s16le audio): 1783 @27.0fps, drift -555ms [0,+629], held/dropped 0 |
| 70-layout.png, 71-dashedborder.png, 75-dashedborder-full.png | Layout slots + collapse; DashedBorder strips-era (71) superseded by full canvas perimeter path (75) |
| 72-waveform-zoom.png | AudioWaveform zoom 3.4x + drag pan (offset 107px, viewport filled) |
| 76-timeline-keys.png | Timeline keyboard: Space play (215 frames), arrows scrub (see ledger values) |
| 79-timeline-snap.png | Snap toggle on: playhead 29.33s = frame 704/24 exact; cpal outframes visible |
| 80-video-audioclock2.png | Audio-position clock measurement: probe drift -587ms [0,+629], outdrift +760ms (gate attempt starved — see progress design doc) |
| 81-pdf-pages-distinct.png | PDF sidebar thumbnails per page + Page1 480px retained after P2/P3 visits |
| final-main.png, final-components.png, final-settings.png, final-queue.png, final-timeline.png, final-video.png, final-pdf.png, final-office.png | v21 regression sweep: every tab fresh on build70e, no visual regressions vs earlier shots |

Numbers intentionally absent: 73, 74 (optional quit shot — log
evidence used instead), 77, 78 (zero-copy closed documented, no
shot per directive).

## PM directives (all in this directory)

- `overnight-task.md` (v1), `overnight-task-v2.md`,
  `overnight-task-v3-platform-skip.md` (Linux-only)
- `pm-directive-v4-toolchain.md` (nightly for gpui-app only),
  `pm-directive-v5-rustc.md` (PM-supplied rustc tarball)
- `pm-directive-v6-next-steps.md` ... `pm-directive-v21-continue.md`
  (v6-v21, one file each, listed in directory)

## Final accounting (54 components in src/components)

- FULL 49/54 (91%): 42 strict/mapping primitives + custom-full
  (ThemeSwitcher, CompareSlider, ImageViewer, SlidingPanels,
  GlidingToggle, AnimatedNumber, AnimatedLabel, ImpactPop,
  UnitSwitch, Code, ScrollShadow-dynamic, Layout,
  DashedBorder, AudioWaveform viewer) — see progress.md v18/v21.
- PARTIAL 4: ErrorBoundary (simulated; no upstream facility),
  Timeline (canvas + keyboard + snap deepened, stays partial),
  VideoPlayer (prototype; native/single-proc measured),
  PdfViewer (Ghostscript spike; live hayro pair blocked).
- PLACEHOLDER 1: OfficeViewer (48).
- BLOCKED 0. Touched 54/54.

## Backend diff inventory (src-tauri, unchanged since v8)

- `src-tauri/src/sys/cli_server.rs` +16 and
  `src-tauri/src/sys/cli_ops.rs` +38: additive `renderPdfPage`
  CLI message wrapping existing `core::document::
  render_pdf_thumbnail` (v8, logging per 01:24 rule in both logs;
  compile-verified 02:24 via `make rust.check`).
- `src-tauri/gen/schemas/linux-schema.json` +42: GENERATED by
  tauri-build during that check; left as-is for user review.
  Pre-session `stash@{0}` ("pre-gpu-migration: linux-schema.json
  local modification") still exists — DO NOT pop blindly.
- No other src/ or src-tauri/ changes. No commits/push.
  Branch `gpu-migration` from `5.0.0`.

## Toolchain / build notes for whoever runs this next

- gpui-app pins nightly via `gpui-app/rust-toolchain.toml`
  (repo root stays 1.95.0); build from `gpui-app/` cwd.
- Link needs local symlinks: `RUSTFLAGS="-L
  /home/niraj/Documents/compressO/gpui-app/local-libs"`.
- One gentle build at a time: `CARGO_BUILD_JOBS=2 nice -n 10`.
- Tests: `cargo test --manifest-path Cargo.toml bridge:: --
  --nocapture` (5 passed at v21 sweep; full suite = same 5).
- Media fixtures in /tmp/opencode/vf/ (stream60/stream1080/tone/
  sample3.pdf); bundled ffmpeg path in progress.md.

## Supervised items for the user

1. Live hayro Tauri run: build+run the real app together with
   gpui-app to exercise renderPdfPage end-to-end (backend
   compile-verified; gpui client mock-tested 5/5).
2. Schema/stash decisions: generated linux-schema.json
   keep/restore; stash@{0} pop-or-drop.
3. Real audio output: cpal zero-gain counters spike-proven;
   unmute/unity-gain is a product decision. Production
   streaming per v19 design doc in progress.md (single-process
   PTS master ready; needs PTS queue for out-clock gating,
   child-pid registry for BOTH dual children or single-proc
   standard, buffer reclaim only if gpui exposes it).
4. ErrorBoundary needs an upstream gpui facility (none in
   0.13 sources searched).

## v22 additions (2026-12-10 07:17)

| File(s) | Proves |
|---|---|
| 82-video-ptsqueue.png | PTS-queue presentation (nearest-to-probe-clock, drop behind-clock): decoded 1706 @ 28.0fps, displayed 1445, blank 17, dropped 261 (decode surplus over 24fps cadence), held 0, drift -520ms [0,+629], outdrift +1683ms (ring backlog) |
| 83-pdf-keyzoom.png | PDF keyboard zoom: focused Page 2, `plus`/`plus`/`minus` keys -> 420px retained per-page after visiting Page 1 |
| (log-only, no shot) | Simulate-quit + dual-PID registry proof 06:39 (v20) and SIGTERM reaping proofs 07:16-07:17 (single + dual, ps-clean <4s); PDEATHSIG getppid race guard on all three spawns |

Counts unchanged in v22: FULL 49/54, PARTIAL 4
(ErrorBoundary, Timeline, VideoPlayer, PdfViewer),
PLACEHOLDER 1, BLOCKED 0. PTS queue + PDEATHSIG race
guard deepen VideoPlayer measurement path (still a
prototype, muted, no sync claim).

## v23 additions (2026-12-10 07:33)

| File(s) | Proves |
|---|---|
| 84-video-paced.png | Backpressure pacing (queue depth 36->12 hysteresis): decoded 1733 @ 28.4fps, displayed 1447, blank 16, dropped 286, outdrift +2062ms — mechanism engaged, long-run neutral (presentation-cadence bound) |
| 85-video-outgate.png | Out-position gate retry with PTS queue: displayed 1451, blank 11, held 56, dropped 83, outdrift +250ms (gate bound), loop boundary crossed cleanly after epoch fix (attempt 1 froze at old-segment tail: displayed 1348 but outdrift +57407ms garbage) |
| final2-main.png, final2-components.png, final2-settings.png, final2-queue.png, final2-timeline.png, final2-video.png, final2-pdf.png, final2-office.png | Regression sweep #2 on build72d: all 8 surfaces, no visual regressions vs final-* (spot-verified main/timeline/video/office in full) |

Counts unchanged in v23: FULL 49/54, PARTIAL 4,
PLACEHOLDER 1, BLOCKED 0. Backend unchanged.

## v24 additions (2026-12-10 07:41)

| File(s) | Proves |
|---|---|
| 86-video-cadence.png | 8ms poll cadence + out-gate + pacing: decoded 1479 @ 24.2fps, displayed 1446, blank 347 polls (per-poll counter scales with cadence), held 2919, dropped 32, qmax 36 (high-water bound), outdrift +219ms |
| 50a-slidingpanels-preview.png | (explicit filename for the 50a alias referenced above) Panel A state |

Integrity check (v24): script-verified every `.png` token in
this INDEX against `screens/after/` — 119 referenced before this
addendum, 121 files on disk, 0 missing; after this addendum all
121 files are referenced (50a now spelled out, 86 added).

## v25 additions (2026-12-10 07:58)

| File(s) | Proves |
|---|---|
| 87-video-framecb.png | Frame-callback presentation (request_animation_frame in render): decoded 1462 @ 24.0fps, displayed 1408, blank 10/frame, held 333, dropped 54, outdrift +192ms, loop crossed cleanly |
| 88-pdf-pagekeys.png | PDF keyboard: PageDown/PageUp navigation + `+` zoom on Page 1, 420px retained after keyboard round-trip |

Also see `HANDOVER.md` (same directory) for the waking-user
handoff: proven state, exact supervised commands (live hayro
run, schema/stash decision with recommendation, audio unmute
decision), spike runbook, and honest limitations.

## v26 additions (2026-12-10 08:26)

| File(s) | Proves |
|---|---|
| 87-video-framecb.png | Animation-frame presentation (request_animation_frame in render): decoded 1462 @ 24.0fps, displayed 1408, blank 10/frame, held 333, dropped 54, outdrift +192ms |
| 88-pdf-pagekeys.png | PDF keyboard: PageDown/PageUp navigation + `+` zoom, Page 1 retained 420px after keyboard round-trip |
| final3-main.png | Release binary first frame (<=6s from launch): main Compress screen |
| final3-video.png | Release binary streaming counters live (184 frames @ 22.8fps early-run, qmax 38) |

Runbook verification (HANDOVER.md section c executed literally):
toolchain pin (rustc 1.102.0-nightly in gpui-app/), test command
(5 passed), cargo run (UI in ~14s) — all pass; HANDOVER updated
with release numbers (build 12m31s, 71MB vs ~503MB debug).

## v28 additions (2026-12-10, live backend integration)

| File(s) | Proves |
|---|---|
| 89-live-settings.png | LIVE bridge: initial probe "live bridge (protocol 3 ..., preset names: Standard x3)", typed getSettingsConfig applied; Completion sound toggled ON in UI + manual bridge write -> "bridge settings write ok (updated: playCompletionSound,...)"; independent socket re-read confirmed playCompletionSound False->True |
| 90-live-queue.png | LIVE queue: "0 queue + 0 history, bridge: live" (genuinely empty isolated backend); Pause clicked -> "Paused ... bridge queue pause/resume ok", button=Resume; socket getQueue paused=True; backend log "Paused drop queue"; resumed after (paused=False) |
| 91-live-compress.png | LIVE end-to-end compress via GPUI button -> bridge {"type":"compress"} -> real backend: State completed, progress full, button Save; output /tmp/opencode/out/compressO-tiny1s.mp4 (25202 bytes, ffprobe-valid h264 320x180 + AAC); backend log "Completed job ...: 1 done, 0 failed, 0 cancelled"; corroborating status line "live compress done: /tmp/opencode/out/compressO-tiny1s.mp4" captured on Settings screen at 09:37 |

## v29 additions (2026-12-10, integration depth; media priority per 09:49 steer)

| File(s) | Proves |
|---|---|
| 92-live-import.png (overwritten) | Import+probe per media type on PM assets via bridge `inspect`: dummy-video.mp4 1280x720 h264 10.0s, dummy-image [image], dummy-audio.wav pcm_s16le 5.0s, dummy-audio.mp3 mp3 5.0s; "4 file(s) probed live — dummy rows replaced" |
| 93-live-progress.png | Live compress progress: "live compress progress 69% via bridge", bar + Processing/Cancel while 4 files compress |
| 93b-live-cancel.png | Cancel end-to-end: "live compress cancelled via bridge (no output saved)"; backend "4 cancelled" |
| 94-settings-all-live.png | All 16 DomainSettings switches live: patch wrote all 16 keys (backend log + socket re-read); preset Standard(video) applied+verified via getPreset |
| 95-queue-items.png | Queue non-empty completed: 4 queue (done) + 5 history rendered from live refresh |
| 95b-queue-paused.png | Queue mid-job: 8 items (4 done + 4 waiting), Paused state, refreshed during compress op via parallel queue channel |
| 96-pdf-live-hayro.png | Live hayro: "hayro rendered: ~/.cache/com.compresso.app/gpui-hayro-preview.png" (556x720), backend core render via bridge renderPdfPage |
| 97-imageviewer-zoompan.png | ImageViewer on dummy-image.png: Zoom+ 320px->560px (pan drag via xdotool did not land — logged) |
| 98-imageviewer-reset.png | ImageViewer Reset back to 320px (0,0) |
| 99-stream-dummyvideo.png | Video streaming on dummy-video.mp4: decoded 312 @26.4fps, displayed 224, blank 4, audio outframes 466163 (zero-gain muted), qmax 38; real waveform bars from dummy-audio.wav decode on same screen |

## v30 additions (2026-12-10, parity sprint)

| File(s) | Proves |
|---|---|
| 100-main-thumbs.png | Real decoded thumbnails in media rows (video frame, image gradient, audio waveform strips — spike-local bundled-ffmpeg extraction at inspect, labeled) |
| 101-main-playback.png | Inline playback: video row click -> PlayFile streaming in main Preview (frame visible, counters), base contract auto-loaded (getPreset) |
| 102-output-settings.png | Per-file config tabs (Video/Audio/Others) bound to contract keys: quality 50->70%, codec h264, "contract valid via bridge (validateContract)" |
| 103-transformer.png | MediaTransformer: rotate 90° preview re-extracted (transposed frame), crop rect dragged -> 16:9 enum, Apply validated (backend log) |
| 104-saveflows.png | Save flows: output folder (env stand-in labeled), replace-original guard text, unsaved-larger handled via Retry -> "compressO-dummy-audio (1).mp3 — saved" |

## v35 additions (2026-12-10, parity surfaces 2)

| File(s) | Proves |
|---|---|
| 114-settings-dialog.png | Settings dialog: search + sidebar pages, General (Appearance/Preview locked OFF/Startup/Performance), live status strip |
| 114b-settings-presets.png | Presets page: type tabs, live Standard row (star/apply/duplicate/delete wired) |
| 115-settings-watch.png | Watch Folder page: folders header, env stand-in note, live empty list |
| 116-settings-history.png | History page: stats from 24 real backend entries + dated rows |
| 117-completed-cards.png | Completed batch: orange cards, Copy/Compare/Folder, size deltas (% identical to ref-15), footer totals + Saved |
| 118-transformer-parity.png | Transformer: letterbox strips, corner handles, aspect chips (4:3 active), Straighten slider; output verified 960x720 via ffprobe |

## v32 additions (2026-12-10, main-window parity)

| File(s) | Proves |
|---|---|
| 110-parity-empty.png | Empty state + gear vs ref-01 (real Tauri capture) |
| 111-parity-batch.png | Batch cards + filter tabs vs ref-08 |
| 112-parity-single.png | Single poster presentation vs ref-02 |
| 112b-parity-fullinfo.png | Full Info metadata panel vs ref-07/07b/07c |
| 113-parity-output.png | Segmented output settings vs ref-03/04 |

## v36 additions (2026-12-10, parity surfaces 3)

| File(s) | Proves |
|---|---|
| 119-clips.png | Clips: count=2 contract -> live job -> 2 files (5.10s/5.09s ffprobe-verified), clip grid with extracted thumbs |
| 120-compare-real.png | Compare on real saved output: output frame extracted from saved Clip 1 file, divider dragged |
| 121-pdf-settings.png | PDF settings row (DPI/grayscale/modify/compress) + multipage hayro page 2 (additive page field); Compress PDF -> 1126B output live |
| 122-dragdrop.png | Real XDND drag from Dolphin imported dummy-image.png (probe shown); env-paths import retained as labeled stand-in |
| 123-i18n.png | Full en+de embedded locales, live switch to Deutsch (nav/section labels) |

## v37 additions (2026-12-10, continuous backlog B–D)

| File(s) | Proves |
|---|---|
| 89-audio-path.png | B: unity-gain path behind COMPRESSO_AUDIO_GAIN (default 0.0); 1080p 60s run: 23.9fps sustained, outdrift +240ms (v23 baseline +250ms), outframes 2806829, no audible claim |
| 90-packaged.png | C: release binary from /tmp/opencode/pkg-test vs isolated XDG: inspect 4, UI compress 4/4 done, history=4, completed cards (61.19%/20.43% smaller). See PACKAGING.md |
| 91-i18n-full.png | D: all 16 locales embedded; live switcher cycled en->zh-CN->zh-TW->ru->es (Español in-shot: Salida/Historial/Apariencia) |

## Reference captures (`screens/before-real/`, real Tauri app, 32 files)

| File(s) | Shows (real app) |
|---|---|
| ref-01-main-empty.png | Main empty state |
| ref-02-single-video.png, ref-03-video-audio-tab.png, ref-04-video-others-tab.png, ref-05-transform-real.png, ref-06-trim-real.png | Single video: poster, Audio tab, Others tab, real transformer, real trimmer |
| ref-07-fullinfo.png, ref-07b-fullinfo-video.png, ref-07c-fullinfo-audio.png | Full Info panels (video/audio) |
| ref-08-batch.png, ref-08b-batch-video-settings.png, ref-09-image-single.png, ref-10-batch-audio.png, ref-11-audio-single.png, ref-11-batch4.png, ref-11b-audio-trim.png | Batch grid/settings, image single, audio batch/single/trim (Linux trim toggle finding) |
| ref-12-document-single.png | Document (PDF) single |
| ref-13-settings.png, ref-13b-settings-general-lower.png, ref-14-settings-about.png, ref-14-settings-cli.png, ref-14-settings-credits.png, ref-14-settings-credits2.png, ref-14-settings-history.png, ref-14-settings-history2.png, ref-14-settings-output.png, ref-14-settings-presets.png, ref-14-settings-watchfolder.png, ref-14b-settings-output-lower.png | Settings pages: general (x2), about, CLI, credits (x2), history (x2), output (x2), presets, watch folder |
| ref-15-progress.png, ref-16-compare.png, ref-16b-compare-slider.png | Progress with % smaller, compare view + slider |

## v38 additions (2026-12-10, packaging + PDF multipage live)

| File(s) | Proves |
|---|---|
| 92-installed.png | Deb-extracted binary (/tmp/opencode/compresso-gpui-extract/usr/bin/compresso-gpui from compresso-gpui_0.1.0_amd64.deb, 66MB) vs isolated XDG: inspect 4, UI compress 4/4 done, history=4, completed cards. No dpkg -i used |
| 93-pdf-multipage-live.png | Live multipage hayro pages 1-3 via sidebar (page3 "zoom persistence check" in-shot, preview-p2.png); 3 distinct backend PNGs (md5 d21d/660c/6d6b) |

## v39 additions (2026-12-10, office converter + dual-app)

| File(s) | Proves |
|---|---|
| 94-office-converted.png | Office spike converter: LibreOffice headless DOCX->PDF (system soffice, not bundled) -> backend hayro page 1 displayed in GPUI Office panel ("CompressO office spike sample") |
| 95-dualapp.png | Dual-app live pair, both windows: real Tauri app (vite+debug binary, fresh XDG, preview OFF socket-verified) left, GPUI right rendering hayro page 1 against the Tauri-hosted socket |

## v40 additions (2026-12-10, package refresh + office native-text)

| File(s) | Proves |
|---|---|
| 96-installed-v40.png | Fresh deb (68,363,640B, +19,508 vs v38) extracted to clean dir, launched vs isolated XDG: inspect 4, compress 4/4, history=4 |
| 97-office-text.png | Office native-light text: zip-reader DOCX extraction (no soffice at runtime), "extracted 6 paragraphs (text only, no layout fidelity)" displayed in Office tab |

## v41 additions (2026-12-10, packaged lifecycle)

| File(s) | Proves |
|---|---|
| 98-lifecycle.png | Packaged-layout gpui alone self-spawned backend: tiny compress 1/1 done (66950B, history=1 in isolated XDG); status line "backend: spawned pid 708885" captured in /tmp/opencode/v41-settings-status.png; quit via SIGTERM -> PDEATHSIG reaped backend, ps clean <5s |

## v42 additions (2026-12-10, UI parity rest + backend-in-deb)

| File(s) | Proves |
|---|---|
| 99-trimmer-single.png | Real trimmer in single view (ref-06 structure): ruler + orange range bar 00:02.00→00:07.00 (5.00s) + Instructions; live compress ffprobe-verified 5.000000s |
| 100-dropdowns.png | Real Select dropdowns in single output settings: Video codec=hevc, Resolution=720p, Extension select; "contract valid via bridge" (Save pills cleared) |
| 101-installed-lifecycle.png | Deb-extracted GPUI alone self-spawns extracted backend (usr/bin/compressO), tools from deb bundle ready, compress 1/1 saved (61.19% smaller); SIGTERM clean reap |

## v43 additions (2026-12-10, parity polish)

| File(s) | Proves |
|---|---|
| 102-dropdowns-rest.png | HDR/Speed real Selects post-reset (keep/default), second validateContract succeeded live; picks boost+1.5 validated before reset (backend log x2) |
| 103-pdf-hayro-default.png | PDF tab default = backend hayro: auto-render on open (page 1), sidebar Page 2 distinct PNG (md5 660ca000); GS is labeled fallback toggle |
| 104-single-polish.png | Single polish: View Full Info pill inline (ref-02), Tracks toggle deselected (selectedAudioTracks=[] via additive CliJob field; ffprobe-verified no-audio output (12), audio output (13) on re-enable) |

## v44 additions (2026-12-10, deb v43 refresh + chapters + preparation)

| File(s) | Proves |
|---|---|
| 105-deb-v43.png | Deb with v43 code (114,700,828B): extracted GPUI alone self-spawns backend, tools ready from deb bundle, tiny e2e 1/1 saved |
| 106-chapters.png | Full Info Chapters tab live: Intro/Main Feature/Outro with start-end from additive inspect chapters field |
| 107-preparation.png | Preparation panel during fresh-XDG tool extraction: "extracting (51%)" + message + progress bar from hello ToolStatus; clears on ready (after-shot verified) |

## v45 additions (2026-12-10, tray popover + document settings + final deb)

| File(s) | Proves |
|---|---|
| 108-tray-queue.png | Tray queue popover mid-job: header toggle panel over Main, live rows incl. "stream1080.mp4 — compressing (2%)", Pause/Refresh controls, Processing state beneath |
| 109-doc-settings.png | Document settings wired: Grayscale: on + Modify Pages: on (keep page 1 only) + status "(document.selectedPages)"; pixel proof in report (chroma 65.2 -> 0.000) |
| 110-deb-v44.png | Final v45 deb extracted GPUI alone (self-spawned deb backend): Full Info Chapters tab live (Intro / Main Feature 00:03-00:07 / Outro) from deb inspect payload |

## v46 additions (2026-12-10, ingestion + deb refresh)

| File(s) | Proves |
|---|---|
| 111-folder-import.png | Recursive folder import (COMPRESSO_IMPORT_FOLDER env stand-in, labeled): nested /tmp folder -> 4 supported of 6 files inspected, batch rows (clip/photo/song/voice); backend "Inspected 4 (0 unsupported)" |
| 112-openwith.png | Open-with argv: second GPUI launch with a file arg while first instance running (no single-instance refusal/forwarding in spike) auto-imported it against the shared backend socket |
| 113-deb-v46.png | Fresh deb (114,804,104B) extracted alone: GPUI self-spawned backend, tiny1s e2e 1/1 = 25202B saved, SIGTERM ps-clean |

## v47 additions (2026-12-10, portal picker + single-instance + deb)

| File(s) | Proves |
|---|---|
| 114-picker.png | Portal picker primary attempted (ashpd click activates xdg-desktop-portal; journal: GTK backend exits status=1, KDE portal unit masked — no dialog possible here); 15s thread-timeout -> labeled env fallback walked the nested folder, backend "Inspected 4 file(s)", 4 rows. Documented-gap path, no fake dialog |
| 115-single-instance.png | Single-instance forwarding: second launch (dummy-image.png argv) exited 0 in 30ms, first instance imported (backend "Inspected 1"), exactly one gpui process, forwarded row visible |
| 116-deb-v47.png | Deb v47 (114,860,008B) extracted alone: GPUI self-spawned extracted backend, tiny1s e2e 1/1 = 25202B saved, SIGTERM reaped both ps-clean |

## v48 additions (2026-12-10, portal backend fix + argv auto-import)

| File(s) | Proves |
|---|---|
| 117-picker-live.png | Real portal FileChooser dialog ("Open Folder — Portal") after backend fix (unmask kde portal + user env DISPLAY/XDG_CURRENT_DESKTOP + portal restarts); pick of /tmp/opencode/portal-test delivered -> backend Inspected 3, rows shown |
| 118-argv-auto.png | Argv auto-import with NO input (debug, fresh XDG): prep_ready-gated drain lands tiny1s row after tools-ready |
| 119-deb-v48.png | Fresh deb extract-alone run: self-spawned backend, argv no-input import + compress 1/1 = 25202B saved, completed card |

## v49 additions (2026-12-10, product shell + files picker + deb)

| File(s) | Proves |
|---|---|
| 120-product-shell.png | Product shell mode (COMPRESSO_GPUI_PRODUCT=1): no proof tab bar/spike header/prep chrome, Main empty state like ref-01, gear bottom-left |
| 120b-product-off.png | Default mode relaunch: proof tabs + spike header + tray toggle all back (default unchanged) |
| 121-files-picker.png | Portal multi-file pick: Open File dialog -> dummy-video.mp4 + dummy-image.png -> Inspected 2, live probe rows |
| 122-deb-v49.png | Fresh deb extract-alone product mode: self-spawn + argv auto-import, compress 1/1 25202B, completed card 36.39% smaller, clean window |

## v50 additions (2026-12-10, test-flake fix + product desktop launch)

| File(s) | Proves |
|---|---|
| 123-desktop-launch.png | Simulated .desktop Exec (env COMPRESSO_GPUI_PRODUCT=1 compresso-gpui %F) from extracted layout: product window (no proof tabs), argv auto-import tiny1s live-probed, self-spawned backend child |
| 124-deb-v50.png | Deb v50 (114,902,460B) Exec-alone extract launch: auto-import, Process -> 1/1 done, compressO-tiny1s (6).mp4 25202B saved, 36.39% smaller card |

## v51 additions (2026-12-10, HDR fixture + autostart)

| File(s) | Proves |
|---|---|
| 125-autostart.png | Settings > General > Startup toggle ON (orange) + status "open at login: created (.../autostart/compresso-gpui.desktop)"; file validate EXIT0, OFF/later load-state also proven live |
| 126-deb-v51.png | Deb v51 (114,905,004B) extracted, Exec-alone product launch: self-spawn backend, argv tiny1s auto-import, compress 1/1 = 25202B saved (36.39% smaller), SIGTERM ps-clean |

## v52 additions (2026-12-10, window state + shortcuts + tray investigation)

| File(s) | Proves |
|---|---|
| 127-window-state.png | Window bounds persistence: relaunched window restored at 900x650 (xdotool geometry @122,90 vs pre-quit @120,90, +2px WM frame); debounced XDG json + close-save |
| 128-shortcuts.png | Shortcuts: ArrowRight PDF paging to Page 2 (in-shot); session proofs: Ctrl+, -> Settings, Esc -> Main, Ctrl+= zoom 360->420px, Ctrl+Q -> save+quit (process exit) |
| 130-deb-v52.png | Deb refresh: 114,906,568B extract Exec-launch (product env + tiny1s argv), auto-import, compress 1/1 25202B saved 36.39% smaller, SIGTERM ps-clean |
| (129-tray.png — N/A) | Item 3: NO tray API in gpui-fast 0.1.22 (0 hits across gpui-fast/-linux/-platform/gpui-kit); documented absence, no D-Bus hack, no shot |

## v53 additions (2026-12-10, window-close quit + CLI copy)

| File(s) | Proves |
|---|---|
| 131-window-close.png | Pre-close state: product Main at 900x650@120,90 with spawned backend child (pid evidence in ledger); close-proof step itself env-blocked (WM-less session, see Report v53) |
| 132-cli-copy.png | CLI & AI page Copy buttons wired via gpui-fast clipboard API: MCP Copy clicked, status strip "copied: {mcpServers...}"; external X11 readback exact 78B (usage snippet 53B too) |
| 133-deb-v53.png | Fresh deb extract-alone Exec e2e: auto-import tiny1s via %F, compress 1/1 = 25202B saved, completed card |

## v54 additions (2026-12-10, updater + window-close retest + deb)

| File(s) | Proves |
|---|---|
| 134-updater.png | About "Check for updates" wired to bridge checkForUpdate (additive -> existing updater::check_update): live result "Up to date: 5.0.0 is the latest version (checked via bridge)"; backend log available=false current=5.0.0 |
| 135-deb-v54.png | Fresh deb (114,914,612B) extract Exec e2e: self-spawn, argv auto-import, compress 1/1 = 25202B saved, completed card. (Item 2 nested-WM close: partial — window destroyed + backend SIGTERM'd under kwin :99, GPUI zero-window exit >15s; no shot, log-only) |

## v55 additions (2026-12-10, window-close true exit + deb)

| File(s) | Proves |
|---|---|
| 136-close-exit.png | Nested :99 pre-close state (kwin "CompressO" titlebar; Xvfb llvmpipe content renders black — timing/ps/log are the evidence). Decoration close -> exit 874ms, backend reaped, window-state saved; destroy path (xdotool) -> watchdog exit 1278ms |
| 137-deb-v55.png | Fresh deb extract Exec on :0: self-spawned extracted backend, tiny1s argv auto-import, Process -> compressO-tiny1s (10).mp4 25202B saved; close-exit in extracted run proven on :99 (876ms) and :0 watchdog (1282ms) |

## v56 additions (2026-12-10, packaged product default + acceptance)

| File(s) | Proves |
|---|---|
| 138-default-product.png | Packaged-layout default: extracted binary env-unset -> clean product window (no proof tabs/header), self-spawned backend |
| 138b-default-spike-override.png | Override: extracted + COMPRESSO_GPUI_PRODUCT=0 -> spike tabs + Tray queue toggle + spike header back |
| 138c-default-dev-spike.png | Dev default: target/debug binary env-unset -> spike unchanged (tabs, prep box) |
| 139-acceptance.png | Product acceptance completed state: Exec launch, argv auto-import, Ctrl+, Settings autostart-ON (isolated config), Back, Process 1/1 saved 25202B completed card. Tray popover + populated-gear findings in Report v56 |
| 140-deb-v56.png | Deb v56 (114,943,752B) extract-alone Exec e2e 1/1 25202B; close-exit destroy path 1283ms ps-clean (log) |

## v57 additions (2026-12-10, product nav + acceptance rerun)

| File(s) | Proves |
|---|---|
| 141-product-tray.png | Product-mode tray popover (new product header toggle): "(Paused)" mid-job, Resume flip, "bridge queue pause/resume ok" (backend Paused/Resumed drop queue) |
| 142-product-gear.png | Populated product Main gear -> Settings (live bridge, Back row) |
| 143-acceptance2.png | Env-unset extracted-deb acceptance, all steps: Exec launch/auto-import, tray Pause-before-Process lane hold, Resume, 1/1 saved 25202B, gear->Settings autostart isolated, Back -> completed card 36.39% |
| 144-deb-v57.png | Deb through v57 (114,987,848B) extracted Exec run, completed card; close-exit 1458ms ps-clean (log) |

## v58 additions (2026-12-10, fresh-clone reproducibility)

| File(s) | Proves |
|---|---|
| 145-clone-deb.png | Deb assembled entirely from a fresh SSH clone (clone GPUI+backend releases, clone sidecars, clone-generated tool-bundle): Exec-simulation launch, argv auto-import, compress 1/1 = 25202B saved, completed card. Close-exit 1536ms ps-clean (in ledger) |

## v59 additions (2026-12-10, final acceptance)

| File(s) | Proves |
|---|---|
| 146-final-acceptance.png | Current pushed deb (HEAD 202db8a source) product-default launch: argv auto-import, compress 1/1 saved 25202B (compressO-tiny1s (16).mp4), completed card; close-exit 1534ms ps-clean verified around the shot |
