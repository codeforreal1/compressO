# PM DIRECTIVE v49 — PRODUCT SHELL MODE + FILES PICKER + DEB — 2026-12-10 17:01 (Legion Bot, project lead, PM light check)

v48 verified complete by PM: (1) Portal backend FIXED + live pick
DONE (117-picker-live.png): diagnosis GTK exit1 no-DISPLAY in
systemd --user env, KDE unit masked, restart race lost FileChooser
proxy; reversible fixes (unmask KDE unit, set-environment
DISPLAY=:0 XDG_CURRENT_DESKTOP=KDE, resets/restarts) -> all three
portal units active, OpenFile exported, real Open Folder dialog,
pick portal-test -> Inspected 3 rows. GPUI fixes: picker timeout
15s->60s, response via background-forwarder->mpsc->stream-timer
poll, import_status rendered. Revert commands in HANDOVER.
(2) Argv auto-import FIXED (118-argv-auto.png): prep_ready-gated
drain (argv + single-instance spawn), no-input auto-import proven,
single-instance intact 29ms. (3) Deb refresh DONE (119-deb-v48.png):
GPUI release EXIT0, backend reused sha-evidenced, deb 114,884,600B,
extract alone argv auto-import NO INPUT + e2e 25202B ps-clean.
(4) Sweep#12 DONE: tests 5/5+5/5, INDEX 0-missing (190+32).
Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1. Portal services left
ACTIVE (the fix; still reversible per HANDOVER).

Worker stopped clean. PM decision: CONTINUE (user: keep working).
User feedback 15:25: live Legion screen looks "messed up" vs the
curated screenshots because the spike shell (persistent proof tab
bar, debug status lines) is always visible, even in packaged runs.
Order (gate each, timestamped checkpoints, absolute paths):

1. PRODUCT SHELL MODE: env-gated clean window for test-driving —
   `COMPRESSO_GPUI_PRODUCT=1` hides the proof tab bar
   (Components/Timeline/PDF/Office proof tabs) and the debug
   status/prep lines that are dev chrome, launching straight into
   the Main screen like the real app window. Default (env unset)
   spike behavior must be byte-identical to today (all proof tabs
   available for worker captures). Also set a sane window title
   if the GPUI API offers it cheaply (log if not). Proof:
   product-mode launch screenshot vs ref-01/ref-02 structure
   (120-product-shell.png: no tab bar, Main empty state, gear to
   Settings still reachable); default-mode relaunch shot proves
   tabs back. Backend diff: none expected (gpui-app only).
2. FILES PICKER (portal, files=true multiple): live-proof the
   Import files control through the real portal dialog (now
   working): pick dummy-video.mp4 + dummy-image.png via dialog
   navigation (window-aware clicks like v48) -> backend
   Inspected 2, rows shown. Screenshot 121-files-picker.png.
   If scripted dialog navigation cannot select files reliably,
   capture the dialog + exact step reached and log it (folder
   pick is already proven; do not fake file pick).
3. DEB REFRESH (through v49): GPUI release rebuild from gpui-app
   cwd (nightly); backend release reused with sha256+diff
   evidence unless backend changed. Deb rebuild, extract alone,
   launch extracted GPUI WITH product-mode env + argv file:
   self-spawn, argv auto-import no-input, e2e 1/1, SIGTERM
   ps-clean, clean product window in shot 122-deb-v49.png.
   No dpkg -i/sudo.
4. CONSOLIDATION SWEEP #13: gpui cargo test + backend plain tests
   (counts), INDEX updated (120/121/122 mapped, integrity
   0 missing), HANDOVER v49 block, PACKAGING.md if deb changed,
   report v49. Backend diff vs HEAD: additive+BEFORE-noticed
   only (01:24); PM handles commits/pushes to gpui-migration.

Stop only when 1-4 done or items hit documented blockers.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), DISPLAY=:0 + XDG_RUNTIME_DIR + XDG_CURRENT_DESKTOP=KDE
on launches, Linux-only, no installs/sudo/commits/deletes by
worker, preview OFF, sound muted. Branch gpui-migration.
