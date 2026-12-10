# PM DIRECTIVE v57 — PRODUCT NAV (TRAY OPENER + GEAR) + ACCEPTANCE RERUN — 2026-12-10 18:50 (Legion Bot, project lead, PM light check)

v56 verified complete by PM: (1) Packaged product default DONE
(138/138b/138c): product_mode() explicit env wins; unset ->
sibling compressO backend = product, else spike. Matrix PASS
(extracted unset clean / =0 spike chrome / dev unset spike).
Deb rebuilt early 114,943,752B backend reused. (2) Acceptance
PASS-with-findings (139): Exec launch/auto-import/autostart/
Back/Process/completed all in product mode; FINDINGS: tray
popover toggle lives in !product header (main.rs:2404) so no
product opener exists; gear only in empty_state (screens.rs:625)
so populated product Main has no gear (Ctrl+, works). (3) Deb
DONE (140): extract Exec e2e 25202B, destroy-path close-exit
1283ms, ps-clean. (4) Sweep#20 DONE: tests 5/5+5/5, INDEX
213+32 0-missing. Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1.
Backend diff vs HEAD: none.

Worker stopped clean. PM decision: CONTINUE (user: keep working).
Order (gate each, timestamped checkpoints, absolute paths):

1. PRODUCT-MODE NAVIGATION FIXES (gpui-app only):
   (a) TRAY OPENER: make the tray queue popover reachable in
   product mode — move/duplicate its toggle into a product-
   visible header row (renderer already exists, v45). The
   spike-mode header must look unchanged.
   (b) GEAR IN POPULATED STATE: add the Settings gear to the
   batch/single (populated) Main header/footer in BOTH modes
   consistent with the empty-state gear (same icon/position
   language), opening Settings like today; product Back row
   already returns. Ctrl+, keeps working as-is.
   Proofs in PRODUCT mode (extracted or dev binary with
   COMPRESSO_GPUI_PRODUCT=1): tray popover opens, Pause flips
   to (Paused)/Resume mid-job (backend log), Esc closes;
   gear click -> Settings -> Back to Compress. Screenshots
   141-product-tray.png + 142-product-gear.png.
2. ACCEPTANCE RERUN (extracted deb binary, product mode, one
   continuous run): Exec launch (product env unset now defaults
   product via packaged layout — use env-unset to prove item 1
   of v56 in the acceptance path) + tiny argv auto-import ->
   tray popover Pause/Resume on the running job -> gear ->
   Settings (autostart toggle isolated XDG_CONFIG_HOME) ->
   Back -> Process 1/1 saved -> completed card. Screenshot
   143-acceptance2.png + step logs. Any step that fails gets
   logged exactly; do not fall back to spike mode mid-run.
3. DEB REFRESH (through v57): GPUI release rebuild if gpui-app
   changed (gpui-app cwd nightly); backend release only if
   backend non-test code changed (else reuse sha256+diff
   evidence). Deb rebuild, extract alone via Exec line:
   self-spawn, auto-import, e2e 1/1, window-close exit (use
   the v55-proven :0 xdotool destroy path or nested :99 —
   whichever the existing harness supports; :0 session rules
   apply), ps-clean. Screenshot 144-deb-v57.png. No dpkg -i.
4. CONSOLIDATION SWEEP #21: gpui cargo test + backend plain tests
   (counts), INDEX updated (141/142/143/144 mapped, integrity
   0 missing), HANDOVER v57 block, PACKAGING.md if deb changed,
   report v57 (include the v56 findings closure). Backend diff
   vs HEAD inventory in report. PM handles commits/pushes.

Stop only when 1-4 done or items hit documented blockers.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), backend cargo-gc 1.95 if touched, DISPLAY=:0 +
XDG_RUNTIME_DIR + XDG_CURRENT_DESKTOP=KDE on launches, nested
Xvfb only on spare displays killed by PID, Linux-only, no
installs/sudo/commits/deletes by worker, preview OFF, muted.
Branch gpui-migration. Portal services ACTIVE (v48 fix).
