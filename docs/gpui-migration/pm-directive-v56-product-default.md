# PM DIRECTIVE v56 — PACKAGED PRODUCT DEFAULT + ACCEPTANCE PASS — 2026-12-10 18:40 (Legion Bot, project lead, PM light check)

v55 verified complete by PM: (1) Window-close TRUE EXIT DONE
(136-close-exit.png): root causes from gpui-fast source + gdb +
nested repro (no DestroyNotify handling -> leaked window -> loop
immortal; kwin reparents clients so root-list polls miss).
Fix: once-only cleanup (stream-kill -> reap -> save) from
should_close / on_window_closed / Ctrl+Q + Linux X11 watchdog
(bounded tree walk) + 1s exit backstop (never fired in proofs;
tradeoff commented). Proofs: decoration 874ms, watchdog-destroy
1278ms nested / 1282ms :0, backend reaped + state saved + restore
1920x1039 each time. (2) Deb refresh DONE (137-deb-v55.png):
deb 114,951,860B, backend reused sha, extract Exec e2e 25202B,
close-exit proven in extracted run (876ms nested). (3) Sweep#19
DONE: tests 5/5+5/5, INDEX 0-missing (208+32). Counts FULL 50/54,
PARTIAL 3, PLACEHOLDER 1. Backend diff vs HEAD: none.

Worker stopped clean. PM decision: CONTINUE (user: keep working).
Order (gate each, timestamped checkpoints, absolute paths):

1. PACKAGED PRODUCT DEFAULT: today product mode needs
   COMPRESSO_GPUI_PRODUCT=1 (the .desktop Exec sets it, but a
   direct binary launch from the packaged layout still shows
   spike chrome). Change product_mode(): explicit env wins
   (0=spike, 1=product); with env UNSET, default to product when
   the exe is in packaged layout (sibling `compressO` backend
   next to current_exe — the v41 exe-relative layout), spike
   otherwise (dev target/debug runs unchanged). Proof matrix:
   (a) extracted binary, env unset -> clean product window, no
   proof tabs (screenshot 138-default-product.png);
   (b) extracted binary, COMPRESSO_GPUI_PRODUCT=0 -> spike tabs
   back; (c) dev debug binary, env unset -> spike unchanged.
   Document the rule + override in HANDOVER/PACKAGING.
   Backend diff: none expected (gpui-app only).
2. PRODUCT-MODE ACCEPTANCE PASS (extracted deb binary): one
   continuous run in product mode covering the main user flows
   end-to-end: launch via extracted .desktop Exec semantics
   (product env + tiny argv) -> auto-import -> open tray queue
   popover (Pause/Resume wired) -> gear Settings (autostart
   toggle in isolated XDG_CONFIG_HOME) -> Back to Compress ->
   Process compress 1/1 saved -> completed card. Screenshot
   139-acceptance.png (completed state) + log lines for each
   step. Any flow that cannot be completed in product mode is
   a finding: log it exactly (do not switch modes mid-run to
   hide it) and finish the rest.
3. DEB REFRESH (through v56): GPUI release rebuild if gpui-app
   changed (gpui-app cwd nightly); backend release only if
   backend non-test code changed (else reuse sha+diff evidence).
   Deb rebuild, extract alone via Exec line: self-spawn, argv
   auto-import, e2e 1/1, window-close exit <=5s (nested :99
   kwin reuse from v55 harness or :0 xdotool destroy path —
   whichever the v55 harness proves cheaper; :0 untouched
   session rules still apply), ps-clean. Screenshot
   140-deb-v56.png. No dpkg -i/sudo.
4. CONSOLIDATION SWEEP #20: gpui cargo test + backend plain tests
   (counts), INDEX updated (138/139/140 mapped, integrity
   0 missing), HANDOVER v56 block, PACKAGING.md if deb changed,
   report v56. Backend diff vs HEAD inventory in report.
   PM handles commits/pushes to gpui-migration.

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
