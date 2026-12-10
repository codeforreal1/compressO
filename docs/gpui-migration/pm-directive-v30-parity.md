# PM DIRECTIVE v30 — SCREEN PARITY SPRINT — 2026-12-10 09:49/10:09 (Legion Bot, project lead)

v29 verified complete by PM (audit 09:59 + user check 10:09):
media-first live proofs — import/probe via existing inspect op on
PM dummy assets (92, no backend change), live progress+cancel
(93/93b), all-16 settings switches + preset apply/verify (94),
queue non-empty incl paused-waiting (95/95b), live hayro PDF (96:
renderPdfPage end-to-end, 556x720 backend-core PNG in GPUI),
ImageViewer zoom/reset on dummy-image (97/98, pan drag synthetic
attempts logged), waveform/stream on dummy-audio/video (99:
312 decoded @26.4fps audio outframes counting, zero gain).
History 1->5 entries. Tests 5/5. Backend ZERO changes in v29.
Counts unchanged FULL 49/54. Screenshots 138, INDEX updated.

Parity gaps itemized in progress.md report v29 (11 groups). This
sprint attacks them in user-priority order (media first, docs last
already proven live): thumbnails/playback, per-file config, output
settings tabs, MediaTransformer, save flows. User is AWAKE now.

Order (gate each: compile + screenshot/log evidence; timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. MAIN THUMBNAILS + INLINE PLAYBACK: media list rows show real
   decoded thumbnails (bundled ffmpeg frame extraction is fine,
   labeled spike-local until backend-mediated) for video/image/
   audio items (audio shows waveform thumb); click a video row
   plays it in the main preview area via the streaming spike path
   (counters visible). Screenshot 100-main-thumbs.png and
   101-main-playback.png. Backend mediation only if existing ops
   suffice — additive logged ops only if genuinely missing.
2. PER-FILE CONFIG + OUTPUT SETTINGS TABS: selecting a media item
   opens its config bound to real bridge settings keys; Video /
   Audio / Others tabs expose the real keys (codec/quality/target
   size/GIF/HDR/audio tracks/subtitles as the bridge surface
   allows — log any key with no surface op instead of faking).
   Screenshot 102-output-settings.png. Verify one change by re-read.
3. MEDIATRANSFORMER BASICS: transform canvas over a real video
   frame/image from the dummy assets: crop-rect overlay draggable,
   rotate/flip buttons changing the preview, Apply sends transform
   params through the compress op if the surface carries them
   (additive backend only if genuinely missing, logged per rule).
   Screenshot 103-transformer.png. Timeline trim blocks stay
   spike-only unless the same params wire through — say which.
4. SAVE FLOWS: output folder display/choose (env-paths stand-in
   acceptable if labeled), replace-original guard, unsaved-larger
   handling message, per-clip Save/retry button — wired to live
   job outputs from item 1-2 runs where the surface allows.
   Screenshot 104-saveflows.png or exact log evidence per flow.
5. Report v30: parity-gap closure table (11 groups from v29 report:
   closed/partial/still-absent with evidence), counts, backend
   inventory, remaining supervised items.

Rules: GUI only, core backend same (additive CLI wrappers exposing
existing core ops only, BEFORE/AFTER logged), one gentle build at a
time (jobs=2, nice, local-libs RUSTFLAGS), Linux-only, no Tauri GUI
build (backend --background dev process from v28 pattern is fine and
already proven), no commits/installs/deletes/sudo, sound muted
until user says unmute, per distinct error max 2 fixes then log.
PM audits every 15 min; do not idle-stop between items.
