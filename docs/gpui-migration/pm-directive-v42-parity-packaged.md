# PM DIRECTIVE v42 — UI PARITY REST + BACKEND-IN-DEB — 2026-12-10 13:49 (Legion Bot, project lead, PM light check)

v41 verified complete by PM: (1) backend supervision DONE
(98-lifecycle.png): ensure_backend reuse-or-spawn exe-relative,
holder conn + PDEATHSIG + parked probe thread, self-spawn
ppid-verified, tiny e2e 1/1 via spawned backend. (2) Clean quit:
SIGTERM -> PDEATHSIG reap, ps clean <5s; WM window-close gestures
do not reach GPUI surface (hook code-present, logged honestly).
(3) Sweep#5 DONE: tests 5/5 + 5/5, INDEX 0 missing (169+32),
HANDOVER v41, PACKAGING addendum. Backend diff unchanged in v41
(gpui-app + docs only). Gap logged: v38/v40 deb does NOT yet ship
the compressO backend binary in usr/bin, so an installed package
cannot self-spawn until then. Counts FULL 49/54 unchanged.

Worker stopped clean. PM decision: CONTINUE — user asked at 13:39
whether anything is needed from him for UI parity; answer given:
no, parity differs are worker-closeable against the 32 ref captures.
Order (gate each, timestamped checkpoints progress.md +
pm-ledger.md, absolute paths):

1. REAL TRIMMER IN SINGLE VIEW (ref-06 parity): investigate the
   per-file trim contract first (report what exists in CliJob/
   ValidateContract before coding). If contract supports trim
   start/end, wire the single-view trimmer (orange range bar on a
   ruler + Instructions, matching ref-06 structure) into the Main
   single screen — not only the Timeline-tab spike — and prove
   live: set trim, compress, ffprobe output duration matches the
   trimmed range. Screenshot vs ref-06 (99-trimmer-single.png).
   If contract lacks trim, STOP item 1 at the documented gap
   (exact missing key) — no faked control.
2. DROPDOWN SELECTS IN OUTPUT SETTINGS: replace the v32 cycle
   buttons with real dropdown selects (proven SearchableList/
   Select pattern from components page) for Codec / Resolution /
   extension-type pickers in single output settings, values live
   via bridge, Save-on-dirty pills preserved. Screenshot
   100-dropdowns.png vs ref-02. Honest differs logged.
3. BACKEND-IN-DEB + INSTALLED SELF-SPAWN PROOF: build the backend
   release binary gently (cargo-gc, 1.95.0 pin, jobs=2, nice;
   measure size — debug ~540MB is NOT shippable), add it
   exe-relative as usr/bin/compressO to the /tmp deb layout
   (NO dpkg -i, no sudo, no install), rebuild deb, record size +
   Installed-Size. Extract to clean dir, launch extracted GPUI
   ALONE (no pre-started backend, isolated XDG): it must
   self-spawn the extracted backend, tiny e2e compress 1/1,
   quit -> ps clean. Screenshot 101-installed-lifecycle.png.
4. CONSOLIDATION SWEEP #6: gpui cargo test + backend plain tests
   (counts), INDEX updated (99/100/101 mapped, integrity
   0 missing), HANDOVER v42 block, PACKAGING.md deb-size update,
   report v42 in progress.md. Backend diff inventory: any backend
   change additive+BEFORE-noticed+justified only (01:24 rule);
   gpui-app+docs expected otherwise.

Stop only when 1-4 done or items 1-2 hit a documented contract
blocker. Supervised items remain untouched: cutover approval,
dpkg install, schema/stash, real-audio unmute, ErrorBoundary
upstream, OfficeViewer bundling choice. Rules: one gentle build
at a time (jobs=2, nice, local-libs RUSTFLAGS for gpui-app),
Linux-only, no installs/sudo/commits/deletes, preview OFF,
sound muted (no auto-unmute).
