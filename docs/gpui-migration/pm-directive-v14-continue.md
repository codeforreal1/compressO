# PM DIRECTIVE v14 — 2026-12-10 04:42 (Legion Bot, project lead, PM audit)

v13 verified complete by PM: Batch6A (43/43b/43c/43d), Batch6B (44/
44b/44c/44d), Compare (45), ImageViewer (46), Markdown/Code (47),
Office placeholder (48), streaming final (49: 5506 frames @90.2fps,
1346 polls, blank 1, drift -503ms). Accounting: FULL 36/54 (67%),
PARTIAL 16, PLACEHOLDER 1 (OfficeViewer), BLOCKED 1 (SlidingPanels
only untouched). Touched 53/54 (98%). Backend unchanged in v13.
You stopped for PM audit — decision: CONTINUE on remaining honest
gaps. User asleep, loop until user intervenes.

Order (gate each: compile + screenshot or logged blocker; timestamped
checkpoints in progress.md + pm-ledger.md, absolute paths):

1. SLIDINGPANELS (only untouched component): custom gpui-app
   implementation — horizontal sliding panels with a switch control,
   animated transition if gpui animation APIs allow (else instant
   switch, said honestly). Screenshot 50-slidingpanels.png showing
   both panel states if feasible (two shots 50a/50b).
2. TOGGLESECTION COLLAPSE FIX: you classified partial because close
   clicks showed no collapse. Diagnose from local sources (state
   binding vs click target), fix, prove open->closed screenshot
   51-togglesection.png (two states). If root cause is gpui-kit
   behaviour, log exact API evidence and keep partial honestly.
3. IMAGEVIEWER RESET SHOT + EDITOR VIEWPORT: capture ImageViewer
   Reset behavior (46b-imageviewer-reset.png); fix Editor first-
   line-above-viewport issue and apply a syntax-highlight theme
   if local gpui Editor APIs allow (screenshot 52-editor.png).
   Log exact API limits if theme application is not exposed.
4. PDF SCROLL CONTAINER: add overflow scroll to the PDF screen
   (same pattern as build62 Components fix) so zoom framing is a
   choice not a workaround; verify Page 3 view scrolls.
   Screenshot 53-pdf-scroll.png.
5. STREAMING STATS WORDING: fix stale "PNG textures" label to the
   actual texture path wording (trivial, same edit batch as video
   screen if touched; do not rebuild solely for this if item 1-4
   builds already cover the file — include in next build).
6. Morning report v14 update: FINAL accounting toward 54/54 —
   every component classified with evidence pointer, counts,
   backend diff inventory, user-decision items (generated schema
   file, stash@{0}, live hayro Tauri-run supervision).

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required
(01:24 rule; none expected), sound muted, per distinct error max 2
fixes then log + move on. Keep working item to item.
