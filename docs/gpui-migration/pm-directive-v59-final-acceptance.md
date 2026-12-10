# PM DIRECTIVE v59 — FINAL ACCEPTANCE + TEST-DRIVE DOCS (STANDBY) — 2026-12-10 19:59 (Legion Bot, project lead, PM light check)

v58 verified complete by PM: (1) Fresh SSH clone OK (no fallback):
HEAD d39832f identical, tracked lists identical (1275 files),
symlinks resolve, HDR fixture present; sole gap clone
tool-bundle/ = .gitkeep only (generated archive untracked).
(2) Builds FROM CLONE all EXIT 0: GPUI debug 5m03s, GPUI release
12m56s sha 94488acc, backend rust.check 2m17s, plain tests 5/5,
gpui tests 5/5. (3) Deb FROM CLONE DONE (145-clone-deb.png):
prepare-tools.mjs in-clone EXIT0 (manifest identical to main),
backend release EXIT0 sha 8360bf1f, deb 114,996,136B (+8,288),
extract Exec launch self-spawn + argv auto-import (after worker
corrected its own wrong tiny1s path vf/ vs media-test/) e2e
25202B, close-exit 1536ms ps-clean. (4) Sweep#22 DONE: INDEX
0-missing (218+32). Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1.
Main-tree diff: docs + shot 145 only.

Worker stopped clean. PM assessment: unsupervised engineering is
exhausted — everything remaining is a supervised user decision
(cutover/dpkg install, OfficeViewer bundling route, audio
unmute, schema/stash, ErrorBoundary upstream) or upstream/API
absence (system tray, GPUI ErrorBoundary facility). This round
is therefore FINAL ACCEPTANCE + test-drive documentation, then
standby. Order (gate each, timestamped checkpoints, absolute
paths):

1. USER TEST-DRIVE READINESS: from the CURRENT pushed HEAD,
   verify the exact artifact the user will test: the deb at
   /tmp/opencode/compresso-gpui_0.1.0_amd64.deb (v58 clone deb,
   source = HEAD). Extract to a fresh dir/XDG, launch via the
   .desktop Exec semantics (product env unset is fine now —
   packaged default; %F tiny file), confirm: product window,
   auto-import, compress 1/1 saved, window-close exit <=5s
   (xdotool destroy/watchdog path on :0), ps-clean, portal
   services still active (report state, do not change them).
   Screenshot 146-final-acceptance.png. Also record the exact
   user test-drive commands (extract + launch line) verbatim
   for HANDOVER — no installs, no dpkg -i.
2. HANDOVER TEST-DRIVE SECTION: prepend a concise top section
   to HANDOVER.md for the returning user: what to run (exact
   commands from item 1), what works today (50/54 FULL summary,
   self-contained deb, product mode default, portal/single-
   instance/autostart/clipboard), known gaps with reasons
   (Office placeholder + bundling options/costs, muted
   VideoPlayer + unmute decision, Timeline sustained-only,
   ErrorBoundary upstream, tray no-API, window-close proof
   scope), and the 5 supervised decisions as explicit questions
   with their options/costs where known (deb install, Office
   route ~350MB soffice vs native-text, schema/stash, unmute).
   Keep it factual; no new claims beyond ledger evidence.
3. STANDBY INVENTORY: verify and record final machine state:
   no spike/backend/ffmpeg/session processes, portal units
   active (list them + the v48 set-environment/unmask state
   still in effect with revert commands from HANDOVER),
   sound still muted (Master off), disk usage of targets/
   clone dirs (sizes only, delete nothing), git status clean
   except PM logs, GitHub remote HEAD == local HEAD.
   Screenshot not required; inventory table in Report v59.
4. CONSOLIDATION SWEEP #23: gpui cargo test + backend plain tests
   (counts; full suite status from v51 105/0/9 stands unless
   touched), INDEX updated (146 mapped, integrity 0 missing),
   HANDOVER top section from item 2, report v59 (final summary
   suitable for the user's return). Backend diff vs HEAD
   inventory in report (expect docs only). PM handles
   commits/pushes to gpui-migration.

Stop after 1-4 and standby: do NOT invent new feature rounds.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time (tests only expected),
DISPLAY=:0 + XDG_RUNTIME_DIR + XDG_CURRENT_DESKTOP=KDE on
launches, no installs/sudo/commits/deletes by worker (clone
cleanup only under /tmp/opencode if needed, by PID/dirname
exact), preview OFF, sound muted. Branch gpui-migration.
