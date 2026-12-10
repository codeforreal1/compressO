# PM DIRECTIVE v45 — TRAY QUEUE POPOVER + DOCUMENT SETTINGS + FINAL DEB — 2026-12-10 15:23 (Legion Bot, project lead, PM light check)

v44 verified complete by PM: (1) Deb refresh DONE (105-deb-v43.png):
both releases rebuilt sequential (backend 63,111,344B, GPUI
76,652,736B), deb 114,700,828B Installed-Size 375036KB, extracted
GPUI alone self-spawned backend, tools ready from bundle, e2e 1/1.
(2) Chapters DONE (106-chapters.png): BEFORE-noticed additive
"chapters" inspect field via existing get_chapters + ffprobe
chapter_tags=title parser fix; 3 chapters live in Full Info.
(3) Preparation DONE (107-preparation.png): hello ToolStatus drives
non-blocking panel (verifying->extracting 51%->ready, clears).
(4) Sweep#8 DONE: tests 5/5+5/5, INDEX 0-missing (178+32).
Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1. NOTE: v44 deb predates
items 2-3 code (chapters/prep) — final deb refresh is item 3 here,
so it ships everything through v45.

Worker stopped clean. PM decision: CONTINUE. Order (gate each,
timestamped checkpoints progress.md + pm-ledger.md, absolute paths):

1. TRAY QUEUE POPOVER: the real queue surface is the tray popover
   (v35 note); GPUI has only the full Queue screen. Implement a
   compact queue popover panel in the GPUI main window (header
   button toggles it; shows live queue rows, paused state,
   Pause/Resume controls wired to existing bridge ops, close on
   re-click/Escape/outside-click as GPUI allows). Live-proof with
   a real queued/running job (mid-job paused-waiting state like
   v29 shot 95): popover shows the row + controls work.
   Screenshot 108-tray-queue.png. Linux-only: no system tray icon
   (post-linux skip, logged).
2. DOCUMENT SETTINGS (grayscale/modify-pages): v36 found core
   DocumentCompressionConfig has grayscale/modify fields but NO
   preset-contract surface. Investigate the bridge compress path
   for PDFs first. Wire grayscale end-to-end ONLY if the core
   compress honors it (additive CliJob field BEFORE-noticed if
   needed, mirroring trim/tracks/chapters; absent=unchanged).
   Proof: compress sample PDF with grayscale ON vs OFF, render
   output pages via hayro, pixel-stat proof (ON = neutral chroma).
   Modify-pages: implement only if a simple existing core path
   exists (investigate first); otherwise log the exact gap.
   Screenshot 109-doc-settings.png.
3. FINAL DEB REFRESH (through v45): rebuild backend release +
   GPUI release (gpui-app cwd nightly), sequential jobs=2; rebuild
   deb (usr/bin both binaries + sidecars + usr/lib/CompressO/
   tool-bundle); record size/Installed-Size. Extract clean,
   launch extracted GPUI ALONE (DISPLAY=:0, isolated XDG):
   self-spawn, tools ready from bundle, inspect chaptered.mp4
   (chapters now in payload from the DEB backend), tiny e2e 1/1,
   Preparation panel clears, SIGTERM quit ps-clean.
   Screenshot 110-deb-v44.png. NO dpkg -i/sudo/install.
4. CONSOLIDATION SWEEP #9: gpui cargo test + backend plain tests
   (counts), INDEX updated (108/109/110 mapped, integrity
   0 missing), HANDOVER v45 block, PACKAGING.md update, report v45.
   Backend diff inventory: additive+BEFORE-noticed only (01:24).

Stop only when 1-4 done or items 1-2 hit documented blockers.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling choice. Rules: one gentle build at a time,
GPUI builds from gpui-app cwd (nightly), DISPLAY=:0 on launches,
Linux-only, no installs/sudo/commits/deletes, preview OFF,
sound muted.
