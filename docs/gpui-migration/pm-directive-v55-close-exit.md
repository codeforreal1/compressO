# PM DIRECTIVE v55 — WINDOW-CLOSE TRUE EXIT + DEB — 2026-12-10 18:22 (Legion Bot, project lead, PM light check)

v54 verified complete by PM: (1) Updater DONE (134): additive
checkForUpdate bridge op (BEFORE-noticed 18:06, cli_ops+cli_server
+33) wrapping existing check_update; real configured endpoint;
live available=false current=5.0.0 honest UI. (2) Nested-WM close
retest PARTIAL, honestly logged: Xvfb :99 + kwin_x11 — WM close
destroyed window + backend SIGTERM'd (cleanup delivered) but
GPUI process alive >15s with zero windows; cx.quit() insufficient
in this build. Exit<=5s criterion NOT met; needs follow-up beyond
concede-and-log (item 1 here). Nested killed by PID, :0 untouched.
(3) Deb refresh DONE (135): both releases rebuilt (backend sha
a1d77679...), deb 114,914,612B, extract Exec e2e 25202B ps-clean.
(4) Sweep#18 DONE: tests 5/5+5/5, INDEX 0-missing (206+32),
backend diff = the +33 additive op only. Counts FULL 50/54,
PARTIAL 3, PLACEHOLDER 1.

Worker stopped clean. PM decision: CONTINUE (user: keep working).
Order (gate each, timestamped checkpoints, absolute paths):

1. WINDOW-CLOSE TRUE EXIT: investigate gpui-fast 0.1.22 quit
   semantics in local source (App::quit impl, where should_close
   callbacks run, zero-window loop behavior, any app-quit hook).
   Implement a close path that ACTUALLY exits: after stream-kill +
   reap_spawned_backend + window-state save (existing order),
   quit via the mechanism the source proves — if cx.quit() from
   the should_close context demonstrably cannot exit the loop,
   use the minimal reliable equivalent (e.g. scheduling quit on
   the main context, or std::process::exit(0) AFTER reap+save,
   with the tradeoff explicitly commented/logged). Proof under
   the v54 nested setup (Xvfb :99 + kwin_x11, :0 never touched):
   launch product GPUI (self-spawned backend child verified),
   real WM close -> GPUI process exits <=5s, spawned backend
   reaped, ps-clean in nested session, window-state.json saved;
   relaunch on :99 restores bounds. Screenshot 136-close-exit.png
   (pre-close state) + ps/timing evidence in log. If exit still
   cannot be achieved without process::exit, that is acceptable
   ONLY with reap+save proven before it and the limitation
   documented in HANDOVER.
2. DEB REFRESH (through v55): rebuild GPUI release from gpui-app
   cwd (nightly) if gpui-app changed; backend release only if
   backend non-test code changed (else reuse sha256+diff
   evidence). Deb rebuild, extract alone via Exec line (product
   env + %F tiny file): self-spawn, argv auto-import, e2e 1/1,
   then WINDOW-CLOSE exit proof in the extracted run too if the
   nested harness from item 1 can be reused cheaply (otherwise
   SIGTERM cleanup stated honestly). Screenshot 137-deb-v55.png.
   No dpkg -i/sudo. Nested :99 cleanup by PID afterwards.
3. CONSOLIDATION SWEEP #19: gpui cargo test + backend plain tests
   (counts), INDEX updated (136/137 mapped, integrity 0 missing),
   HANDOVER v55 block (close-exit mechanism + tradeoff),
   PACKAGING.md if deb changed, report v55. Backend diff vs HEAD
   inventory in report. PM handles commits/pushes to gpui-migration.

Stop only when 1-3 done or item 1 hits a documented dead end
(API proof that no in-process quit exists -> process::exit route
or final blocker log with source refs). Supervised items
untouched: cutover approval, dpkg install, schema/stash,
real-audio unmute, ErrorBoundary upstream, OfficeViewer
bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), backend cargo-gc 1.95 if touched, DISPLAY=:0 +
XDG_RUNTIME_DIR + XDG_CURRENT_DESKTOP=KDE on launches, nested
Xvfb only on spare display numbers (kill by PID after), Linux-only,
no installs/sudo/commits/deletes by worker, preview OFF, muted.
Branch gpui-migration. Portal services ACTIVE (v48 fix).
