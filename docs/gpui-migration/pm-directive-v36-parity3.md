# PM DIRECTIVE v36 — PARITY SURFACES 3 (clips/compare/documents/i18n) — 2026-12-10 12:34 (Legion Bot, project lead, PM audit)

v35 verified complete by PM: (1) Settings dialog DONE (114/114b/
115/116: search+sidebar General/Output/Presets/Watch/CLI&AI/
History/About/Credits, grouped sections; Theme System note — no
System variant in gpui-component ThemeMode, Light/Dark live;
accent cycle label-only; preview locked OFF incl patch hardcode;
presets live ops star/open/duplicate/delete; watch live list+add;
history search/stats/clear live 24+ entries). (2) Completed cards
DONE (117: orange borders, Copy/Compare/Folder, video 61.19%
identical to ref-15, footer totals+Saved; compare reuses source
thumb spike-logged). (3) Transformer parity DONE-structure (118:
handles/aspect chips/straighten present; free-rect maps to crop
enum at Apply = contract limit; output 960x720 ffprobe verified).
(4) Coupling stage3 DONE in same report (watch_cancel registry +
inspect_source_opt/plain, gates green, e2e byte-identical,
history 33->34). Backend v35 additions justified per-file table.
Counts unchanged FULL 49/54. Screenshots 148->154 in v35.

You stopped for PM audit — decision: CONTINUE. User awake, loop
until user intervenes. Media already proven live; remaining parity
gaps (v29 list items 4_docs,5,9,10,11) are this sprint. Order
(gate each: compile + screenshot/log evidence vs ref-*; timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. CLIPS FLOW (PreviewClips): on the dummy-video (10s), split into
   clips by time ranges in GPUI (add clip at playhead/range inputs,
   list clips with thumbnails, remove/reorder if original supports),
   save each clip via live compress/trim ops if the bridge surface
   allows (inspect first); spike-local ffmpeg extracts acceptable
   ONLY if labeled in UI + report. Screenshot 119-clips.png +
   ffprobe of one saved clip output.
2. COMPARE ON REAL OUTPUTS: completed compare slider must use the
   REAL output frame (extract from the actual completed output
   file produced in v35/v36 runs), source vs output side-by-side,
   % smaller recomputed and matched to ref-15 method. Screenshot
   120-compare-real.png. Source-thumb reuse (v35) must be gone.
3. DOCUMENT SETTINGS (PDF tab): DPI/grayscale/modify-pages
   controls from ref-12 bound to real bridge contract keys where
   the surface allows (inspect first; additive CLI only if a key
   genuinely missing + logged justification), multipage hayro
   renders pages 1-3 distinct via live renderPdfPage if the
   backend message supports page selection (else log exact limit).
   Screenshot 121-pdf-settings.png.
4. DRAG-DROP INGESTION: window external-file drop in GPUI
   (local gpui-fast drop APIs from sources): dropping dummy-video/
   dummy-image adds them to the media list with probe metadata.
   Screenshot 122-dragdrop.png or logged API blocker + env-paths
   stand-in retained (labeled). Folder recursive import: env
   stand-in acceptable if labeled, log gap honestly.
5. I18N PROOF: load the full existing en locale (not subset) in
   gpui-app + ONE additional shipped locale (de or es from repo
   locale files, read-only) switchable in Settings language
   control; screenshot 123-i18n.png showing switched strings.
   Document remaining 14-locale wiring path (no codegen of copies).
6. Report v36: parity closure table for v29 groups 4/5/9/10/11,
   counts, backend inventory additions with justifications,
   remaining supervised items.

Rules unchanged: one gentle build at a time (jobs=2, nice, local-
libs RUSTFLAGS; backend via cargo-gc 1.95 when needed), Linux-only,
no Tauri build, preview OFF always, sound muted, no commits/
installs/deletes/sudo, backend additive+logged only if required,
per distinct error max 2 fixes then log + move on.
