# PM DIRECTIVE v43 — PARITY POLISH (DROPDOWNS REST + PDF DEFAULT + SINGLE POLISH) — 2026-12-10 14:37 (Legion Bot, project lead, PM light check)

v42 verified complete by PM: (1) Real trimmer in single view DONE
(99-trimmer-single.png): additive CliJob.trimSegments BEFORE-noticed
+ queue_runner 3 sites, drag 2->7s, ffprobe output 5.000000s exact.
(2) Dropdown selects DONE for Codec/Resolution (100-dropdowns.png,
hevc+720p validated live); logged differs: HDR/Speed/FPS/audio
pickers still cycle buttons, reset_cfg does not move dropdown
display. (3) Backend-in-deb DONE (101-installed-lifecycle.png):
backend release 61MB EXIT0, deb 114,630,940B Installed-Size 374836KB
shipping usr/bin/compressO + usr/lib/CompressO/tool-bundle (stale
/usr/lib fallback checksum trap found+fixed), extracted GPUI alone
self-spawned backend, tools ready from deb bundle, e2e 1/1, clean
reap. GPUI release attempt1 failed drop_guard on wrong 1.95 pin,
nightly rerun EXIT0 (logged). (4) Sweep#6 DONE: tests 5/5+5/5,
INDEX 0-missing (172+32). Counts FULL 49/54 unchanged.

Worker stopped clean. PM decision: CONTINUE with the remaining
logged UI-polish differs (user 13:39: no input needed from him for
parity). Order (gate each, timestamped checkpoints progress.md +
pm-ledger.md, absolute paths):

1. DROPDOWN SELECTS REST: replace remaining cycle buttons in single
   output settings (HDR Boost, Speed, FPS, audio codec/bitrate where
   present) with real Selects like item v42.2, AND fix reset_cfg so
   preset reset also moves the Select displays to defaults (sync
   SelectState on reset). Live-proof: pick non-default HDR/Speed,
   reset, displays return to defaults, Validate via bridge after
   each. Screenshot 102-dropdowns-rest.png vs ref-02. Backend diff:
   none expected (gpui-app only).
2. PDF TAB DEFAULT = LIVE HAYRO: the PDF tab still defaults to the
   GS spike render although backend hayro multipage is live-proven
   (v38 pages 1-3, v42 deb bundle). Make the backend hayro render
   (renderPdfPage incl. page selection) the default PDF-tab view;
   keep GS page as a labeled fallback toggle only. Live-proof vs
   isolated backend: page 2 selected by default-path, distinct PNG,
   screenshot 103-pdf-hayro-default.png. Judge PdfViewer accounting
   honestly from that evidence (upgrade only if default-path live
   proof is clean; else stays PARTIAL with reason).
3. SINGLE-VIEW POLISH: (a) View Full Info -> small pill button
   matching ref-02 (currently full-width); (b) batch-customize
   Reset/Apply presence parity if the real surface has them
   (check ref-08b first — implement only what ref shows, Close-only
   otherwise documented); (c) Tracks row: check the inspect/contract
   surface for editable audio-track selection; wire only if a real
   contract key exists, else leave read-only and log the exact gap.
   Screenshot 104-single-polish.png.
4. CONSOLIDATION SWEEP #7: gpui cargo test + backend plain tests
   (counts), INDEX updated (102/103/104 mapped, integrity 0 missing),
   HANDOVER v43 block, report v43 in progress.md. Backend diff
   inventory: gpui-app+docs expected; any backend change
   additive+BEFORE-noticed+justified only (01:24 rule).

Stop only when 1-4 done or an item hits a documented contract
blocker. Supervised items remain untouched: cutover approval,
dpkg install (deb now self-contained), schema/stash, real-audio
unmute, ErrorBoundary upstream, OfficeViewer bundling choice.
Rules: one gentle build at a time (jobs=2, nice, gpui-app cwd =
nightly pin for gpui builds — the v42 root-cwd 1.95 failure must
not recur), Linux-only, no installs/sudo/commits/deletes,
preview OFF, sound muted (no auto-unmute).
