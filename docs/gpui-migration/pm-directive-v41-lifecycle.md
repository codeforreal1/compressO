# PM DIRECTIVE v41 — PACKAGED LIFECYCLE — 2026-12-10 13:35 (Legion Bot, project lead, PM light check)

v40 verified complete by PM: (1) deb refreshed 68,363,640B
(+19,508 vs v38), extract-launch e2e 4/4, screenshot 96-installed-v40.
(2) Office native-text DONE (97-office-text.png): zip 2.3.0 from
local cache (pinned =2.3.0 after resolver grabbed 2.6.1 first,
final build 0 downloads), extract_docx_paragraphs zip->document.xml
-> <w:t> scan, 6 paragraphs displayed labeled text-only; slice-index
panic on first click fixed + Python-mirror verified. Soffice bundle
estimate ~350M (275M lib + 75M share) logged for user decision.
(3) Sweep#4 DONE: gpui tests 5/5, backend plain tests 5/5, INDEX
0 missing (168 after + 32 before-real), HANDOVER v40 + PACKAGING
addendum. Backend diff unchanged in v40 (gpui-app + docs only).
Counts FULL 49/54 unchanged.

Worker stopped clean for user decisions. PM decision: CONTINUE with
the last feasible unsupervised integration item — packaged lifecycle.
User awake, loop until user intervenes. Order (gate each, timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. BACKEND SUPERVISION IN GPUI-APP: on startup, if the bridge socket
   is unreachable, gpui-app spawns the backend binary (--background,
   isolated XDG_DATA_HOME inherited from env or its own app-data
   default matching bridge.rs resolution) located exe-relative
   (same dir as the gpui binary, as in pkg-test layout), waits for
   socket hello, then connects. If a backend is already running
   (holder pattern from v28), reuse it — never spawn a second.
   Log spawn/reuse decision + pids in the spike status line.
2. CLEAN QUIT REAPING: on window close / Simulate-quit, terminate
   AND reap the spawned backend (SIGTERM, wait, SIGKILL fallback),
   plus existing PDEATHSIG backstop verified not orphaned. Prove:
   launch packaged-layout binary alone (no pre-started backend),
   it self-spawns backend, compress one tiny sample e2e, quit,
   ps shows no gpui/backend/ffmpeg strays within 5s. Screenshot
   98-lifecycle.png (running state) + log evidence in progress.
3. CONSOLIDATION SWEEP #5: gpui cargo test + backend plain tests
   (counts), INDEX updated (98 mapped, integrity 0 missing),
   HANDOVER v41 block (lifecycle behavior, supervised items),
   report v41 in progress.md. Backend diff inventory: gpui-app
   only expected; any backend change additive+logged only.

Stop only when 1-3 done or a blocker needs a user decision.
Supervised items remain untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, live Tauri GUI run (dual-app pair
already proven v39), ErrorBoundary upstream, OfficeViewer bundling
choice. Rules: one gentle build at a time (jobs=2, nice, local-libs
RUSTFLAGS; backend via cargo-gc 1.95 if rebuilt), Linux-only, no
installs/sudo/commits/deletes, preview OFF, sound muted.
