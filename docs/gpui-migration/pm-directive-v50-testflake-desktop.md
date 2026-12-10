# PM DIRECTIVE v50 — PLAIN TEST FLAKE FIX + PRODUCT DESKTOP LAUNCH — 2026-12-10 17:13 (Legion Bot, project lead, PM light check)

v49 verified complete by PM: (1) Product shell DONE (120/120b):
COMPRESSO_GPUI_PRODUCT=1 hides proof tabs/header/prep, title
"CompressO", gear+Back proven; default unchanged byte-identical.
(2) Files picker DONE (121): real KDE portal dialog, multi-pick
dummy-video+dummy-image -> Inspected 2. (3) Deb refresh DONE
(122-deb-v49.png): GPUI release EXIT0, backend reused, deb
114,902,428B, extracted product-mode argv auto-import e2e 25202B
ps-clean. (4) Sweep#13 DONE with documented flake: gpui 5/5;
backend plain first run 3/5 (plain_host_resolves_dirs host.rs:411
OnceLock first-wins race + lock-poison cascade :459), rerun 5/5
EXIT0 — v33-era test isolation, no backend diff in v49. INDEX
0-missing (194+32). Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1.

Worker stopped clean. PM decision: CONTINUE (user: keep working).
Order (gate each, timestamped checkpoints, absolute paths):

1. PLAIN-HOST TEST ISOLATION FIX (backend tests only): diagnose
   host.rs test module (OnceLock first-wins plain host + per-test
   installs with different dirs + HOST_TEST_LOCK poison cascade).
   Fix test isolation ONLY (e.g. one shared lazy test host with
   dirs satisfying all tests, or serial single-install pattern)
   with NO production behavior change. Evidence required: cargo-gc
   test plain 3 consecutive runs, each 5/5 EXIT0; plus one full
   run of whatever broader backend test filter you use, counts
   logged. If a production-code change turns out necessary, STOP
   that route: log the exact need (BEFORE-notice territory) and
   keep tests as-is — do not improvise prod changes.
2. PRODUCT DESKTOP LAUNCH: update the deb assembly so the
   installed app launches clean by default: .desktop Exec =
   `env COMPRESSO_GPUI_PRODUCT=1 compresso-gpui %F` (argv goes
   through the v47 single-instance forwarding / v48 auto-import
   paths). Validate the desktop entry (desktop-file-validate if
   present, else exact contents logged). Proof by simulating the
   Exec line from the extracted layout with a file argument:
   product window (no proof tabs), argv auto-import, rows shown.
   Screenshot 123-desktop-launch.png. Spike default (env unset,
   cargo run) must remain unchanged.
3. DEB REFRESH (through v50): rebuild deb with the new .desktop
   (GPUI/backend binaries reused with sha256+diff evidence unless
   item 1 touched non-test backend code — it must not; if it did,
   stop and report). Record size/Installed-Size delta. Extract
   clean; launch via the simulated Exec line (product env + %F
   file) alone: self-spawn, auto-import, tiny e2e 1/1, SIGTERM
   ps-clean. Screenshot 124-deb-v50.png. No dpkg -i/sudo.
4. CONSOLIDATION SWEEP #14: gpui cargo test + backend plain tests
   x3 already in item1 (counts logged, do not re-run needlessly),
   INDEX updated (123/124 mapped, integrity 0 missing), HANDOVER
   v50 block, PACKAGING.md .desktop note, report v50. Backend
   diff vs HEAD: test-module only expected — anything else =
   flag it yourself in the report. PM handles commits/pushes.

Stop only when 1-4 done or items hit documented blockers.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), backend builds cargo-gc 1.95, DISPLAY=:0 +
XDG_RUNTIME_DIR + XDG_CURRENT_DESKTOP=KDE on launches, Linux-only,
no installs/sudo/commits/deletes by worker, preview OFF, muted.
Branch gpui-migration. Portal services left ACTIVE (v48 fix).
