# PM DIRECTIVE v32 — 1:1 MAIN-SCREEN PARITY — 2026-12-10 11:04 (Legion Bot, project lead)

Reference capture COMPLETE (verified by PM): real app (debug binary
+ vite :3001, fresh isolated ref-run XDG) captured 32 files
ref-01..16b into screens/before-real/, app+vite killed clean (port
closed, no orphans), video previews verified OFF twice (settings
toggle ref-13 + socket enableVideoPreviews=false), completion sound
OFF socket-verified. Poster frame shows in single view on Linux;
no live playback. Assets imported via native GTK dialog (mouse
nav; staged copies in ~/ref-assets/). Parity diff table is in
progress.md "Reference capture + parity diff" — USE IT as spec.

User is awake. This directive starts the 1:1 port proper: match the
REAL main-screen surfaces first (everything else second). GUI only,
core backend same, preview stays OFF, sound muted.

Order (gate each: compile + side-by-side screenshot vs ref-*;
timestamped checkpoints progress.md + pm-ledger.md, absolute paths):

1. EMPTY STATE: centered dashed dropzone + gear/settings entry
   bottom-left on main (ref-01), replacing top-strip dropzone;
   persistent tab bar only where real app has it. Screenshot
   110-parity-empty.png next to ref-01 in report.
2. BATCH LIST CARDS: card grid with real decoded thumbnails,
   remove X, pencil/edit, stats footer, filter tabs
   All/Videos/Images/Audio/Documents (ref-08/10/11). Audio card
   placeholder+icon parity (real app has no waveform thumb there —
   match real, do not keep our invented waveform thumb on cards).
   Screenshot 111-parity-batch.png.
3. SINGLE VIEW: poster preview (Linux still, preview OFF) + info
   strip + "View Full Info" entry opening the info panel with
   tabs Container/Video/Audio/Subtitles/Chapters/Metadata
   (ref-02/ref-07*) populated from bridge inspect/probe data.
   Screenshot 112-parity-single.png + 112b-parity-fullinfo.png.
4. OUTPUT SETTINGS: segmented Quality/Target controls, slider,
   per-feature toggles WITH Save pills gating inline feature
   sections (Codec/HDR/Resolution/Transform/Trim/Speed/FPS as in
   ref-02..06), preset reset icon. Wire keys via existing bridge
   contracts from v30 (no backend change expected; additive only
   if genuinely missing + logged). Screenshot 113-parity-output.png.
5. Parity diff v32 update in progress.md: per-surface match/
   differ vs ref-01..08, remaining diffs for settings/queue/
   completed/transformer/trim surfaces (next directives).

Rules: one gentle build at a time (jobs=2, nice, local-libs
RUSTFLAGS), Linux-only, no Tauri build (ref app/vite are STOPPED —
do not relaunch unless a missing reference angle is documented),
no commits/installs/deletes/sudo, backend additive+logged only if
required, sound muted, preview OFF always, per distinct error max
2 fixes then log + move on.
