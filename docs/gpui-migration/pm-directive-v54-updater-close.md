# PM DIRECTIVE v54 — UPDATER SURFACE + WINDOW-CLOSE RETEST — 2026-12-10 18:04 (Legion Bot, project lead, PM light check)

v53 verified complete by PM: (1) Window-close quit fix landed
(cx.quit() in on_window_should_close after stream-kill + reap +
save; both gpui-fast backends source-verified to invoke
should_close on protocol close); xdotool exit proof ENV-BLOCKED
diagnostic-confirmed (WM-less Xorg vt7, no EWMH WM — xdotool
destroys surface bypassing callback; 2 libxcb harnesses same).
Debounce save + restore proven live. (2) CLI copy DONE (132):
gpui-fast clipboard API, both snippets external X11 readback
exact MATCH (53B/78B), no shell-out. (3) Deb refresh DONE (133):
deb 114,897,220B, extract Exec e2e 25202B ps-clean (window-close
step env-blocked as item 1). (4) Sweep#17 DONE: tests 5/5+5/5,
INDEX 0-missing (204+32). Counts FULL 50/54, PARTIAL 3,
PLACEHOLDER 1. Backend diff vs HEAD: zero.

Worker stopped clean. PM decision: CONTINUE (user: keep working).
Remaining unsupervised surface is thin; this round takes the last
two concrete items. Order (gate each, timestamped checkpoints,
absolute paths):

1. UPDATER SURFACE INVESTIGATION + WIRE IF CLEAN: the Tauri app
   has an updater plugin; GPUI About page is static. Investigate
   (read-only first): tauri.conf updater endpoints/pubkey/plugin
   config, backend commands for check_update, and whether any
   bridge/CLI op already exposes an update check. If a clean
   existing surface exists, wire an About-page "Check for updates"
   button to it and live-proof the click (status shows latest
   version found OR an explicit error from the real check —
   either is proof if honestly displayed; no faked versions).
   If no bridge surface exists but a single existing backend fn
   wraps cleanly, an additive CLI op is allowed ONLY with a
   BEFORE notice in pm-ledger.md + progress.md (mirror
   trim/chapters pattern, Tauri behavior unchanged). If the
   updater endpoints are placeholder/unconfigured, STOP: document
   the exact config gap (file:line) and do not invent endpoints.
   Screenshot 134-updater.png if wired; else gap log only.
2. WINDOW-CLOSE RETEST UNDER A REAL WM (nested only, timeboxed):
   the :0 session has no WM, so protocol-close delivery cannot
   be proven there. ONLY if a WM/Xephyr binary already exists on
   this machine, attempt a NESTED throwaway X server (e.g.
   Xephyr :99 + an already-installed WM) running the GPUI spike,
   deliver a real WM close, and prove: process exits <=5s,
   spawned backend reaped, ps-clean. Hard limits: never restart,
   replace, or kill anything on the real :0 session; no installs/
   sudo; nested server on a spare display number only, killed
   after. If no nested path exists, log the final env-blocked
   state (already diagnostic-confirmed in v53) and move on —
   the cx.quit fix stays source-verified for real WM sessions.
3. DEB REFRESH (through v54): rebuild GPUI release if gpui-app
   changed; backend release only if backend non-test code changed
   (else reuse sha256+diff evidence). Deb rebuild, extract alone
   via Exec line (product env + %F): self-spawn, auto-import,
   e2e 1/1, SIGTERM ps-clean (window-close step only if item 2
   nested proof worked). Screenshot 135-deb-v54.png. No dpkg -i.
4. CONSOLIDATION SWEEP #18: gpui cargo test + backend plain tests
   (counts), INDEX updated (134/135 mapped as applicable,
   integrity 0 missing), HANDOVER v54 block, PACKAGING.md if deb
   changed, report v54. Backend diff vs HEAD inventory in report.
   PM handles commits/pushes to gpui-migration.

Stop only when 1-4 done or items hit documented blockers.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), backend cargo-gc 1.95 if touched, DISPLAY=:0 +
XDG_RUNTIME_DIR + XDG_CURRENT_DESKTOP=KDE on launches, Linux-only,
no installs/sudo/commits/deletes by worker, preview OFF, muted.
Branch gpui-migration. Portal services ACTIVE (v48 fix).
