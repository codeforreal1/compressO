# PM DIRECTIVE v44 — DEB REFRESH (v43 CODE) + CHAPTERS + PREPARATION — 2026-12-10 15:01 (Legion Bot, project lead, PM light check)

v43 verified complete by PM: (1) Dropdowns rest DONE (102):
HDR/Speed/FPS/audio selects + reset_cfg SelectState sync,
live-validated twice. (2) PDF hayro default DONE (103): auto-render
on tab open, page2 distinct, GS fallback-only toggle. PM CONFIRMED
14:53: PdfViewer FULL (default-path live proof clean; grayscale/
modify-pages are compress options, not viewer). Counts now:
FULL 50/54, PARTIAL 3 (ErrorBoundary/Timeline/VideoPlayer),
PLACEHOLDER 1 (OfficeViewer), BLOCKED 0. (3) Single polish DONE
(104): Full Info pill, Close-only documented vs ref-08b, Tracks
wired via BEFORE-noticed additive CliJob.selectedAudioTracks,
ffprobe both directions (off=video-only, on=h264+aac). (4) Sweep#7
DONE: tests 5/5+5/5, INDEX 0-missing (175+32). Backend diff v43 =
additive tracks wiring only — gate PASS. NOTE: the v42 deb
(114,630,940B) does NOT contain v43 code (backend tracks field +
GPUI dropdowns/PDF-default/polish) — refresh is item 1.

Worker stopped clean. PM decision: CONTINUE. Order (gate each,
timestamped checkpoints progress.md + pm-ledger.md, absolute paths):

1. DEB REFRESH WITH v43 CODE: rebuild backend release (cargo-gc
   make rust.build.release, jobs=2 nice — sequential with GPUI),
   rebuild GPUI release FROM gpui-app cwd (nightly pin; root-cwd
   1.95 failure must not recur), refresh /tmp deb layout (usr/bin
   compressO + compresso-gpui + sidecars + usr/lib/CompressO/
   tool-bundle), rebuild deb, record size + Installed-Size.
   Extract clean, launch extracted GPUI ALONE (isolated XDG,
   DISPLAY=:0 in launch env): self-spawn backend, tools ready
   from deb bundle, tiny e2e 1/1, SIGTERM quit ps-clean.
   Screenshot 105-deb-v43.png. NO dpkg -i/sudo/install.
2. CHAPTERS TAB: create a chaptered test file in /tmp (ffmpeg
   metadata chapters via bundled ffmpeg), inspect via bridge and
   check whether the inspect payload carries chapters. If yes,
   wire the Full Info Chapters tab to list them live (name/start/
   end). If the payload lacks chapters but backend probe parses
   them internally, additive BEFORE-noticed payload field is
   allowed (mirror trim/tracks pattern, absent=None/empty safe).
   If neither, document the exact missing key and stop item 2.
   Screenshot 106-chapters.png (chaptered file) or gap log.
3. PREPARATION SURFACE: the real app gates on ToolPreparation
   (tool verification/extraction) before the main UI; GPUI today
   only shows status text. Read the React ToolPreparation surface
   (read-only) + ref captures, then implement the GPUI equivalent
   state: while backend hello reports tools not-ready, show a
   preparation panel (progress + phase text from hello payload)
   that clears on ready:true; non-blocking for other tabs.
   Live-proof with a fresh isolated XDG (tools extraction takes
   ~1-2 min in v42 runs — screenshot during verifying phase):
   107-preparation.png, then ready transition logged. If the
   hello payload lacks phase/progress granularity, show what it
   does carry and log the gap — no faked progress.
4. CONSOLIDATION SWEEP #8: gpui cargo test + backend plain tests
   (counts), INDEX updated (105/106/107 mapped, integrity
   0 missing), HANDOVER v44 block (deb v43 size, chapters/prep
   outcomes, counts), PACKAGING.md deb-size update, report v44.
   Backend diff inventory: additive+BEFORE-noticed only (01:24).

Stop only when 1-4 done or items 2-3 hit documented contract
blockers. Supervised items untouched: cutover approval, dpkg
install, schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling choice. Rules: one gentle build at a time,
GPUI builds from gpui-app cwd (nightly), DISPLAY=:0 on every
backend/GPUI launch, Linux-only, no installs/sudo/commits/deletes,
preview OFF, sound muted.
