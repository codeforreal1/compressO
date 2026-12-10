# PM DIRECTIVE v48 — PORTAL BACKEND FIX ATTEMPT + ARGV AUTO-IMPORT — 2026-12-10 16:32 (Legion Bot, project lead, PM light check)

v47 verified complete by PM: (1) Portal picker DONE via documented
gap (114-picker.png): prompt_for_paths wired primary; on this
desktop xdg-desktop-portal-gtk exits status=1 and the KDE portal
unit is masked (journal 16:14 exact), so no dialog can appear;
15s timeout -> labeled env fallback live (Inspected 4). Also fixed:
spawn_inspect now queues pending instead of dropping when the
bridge slot is busy. (2) Single-instance DONE (115): second launch
forwarded argv + exited 0 in 30ms, first imported, one process.
(3) Deb refresh DONE (116-deb-v47.png): GPUI release EXIT0
76,852,312B, backend reused hash-evidenced, deb 114,860,008B,
extract alone self-spawn e2e 25202B ps-clean; honest gap logged:
argv auto-import poll did not land the row within ~90s in the
extracted run (button fallback used). (4) Sweep#11 DONE: tests
5/5+5/5, INDEX 0-missing (187+32). Counts FULL 50/54, PARTIAL 3,
PLACEHOLDER 1. Worker diff gpui-app+docs only.

Worker stopped clean. PM decision: CONTINUE (user 16:07 keep
working). Order (gate each, timestamped checkpoints progress.md +
pm-ledger.md, absolute paths):

1. PORTAL BACKEND DIAGNOSIS + REVERSIBLE FIX ATTEMPT: read-only
   diagnosis first (journalctl --user for xdg-desktop-portal-gtk
   exit reason, `systemctl --user status` for plasma kde portal
   unit + xdg-desktop-portal, XDG_CURRENT_DESKTOP value in a real
   session vs worker shells, portals.conf selection). THEN, only
   user-level reversible steps (no sudo, no apt/installs, no
   global config edits): e.g. `systemctl --user unmask` the KDE
   portal unit if masked, `systemctl --user restart
   xdg-desktop-portal`, correct session env only in launch env.
   If a FileChooser backend then responds, prove live: GPUI
   Import folder -> real dialog (screenshot 117-picker-live.png)
   -> pick nested test folder -> backend Inspected rows.
   If it still fails, document the exact remaining chain and
   leave the v47 timeout->env fallback as-is. Record every
   service command + result in progress.md.
2. ARGV AUTO-IMPORT IN PACKAGED RUN: reproduce the v47 extract
   gap: launch extracted GPUI with a file argv, NO mouse/keyboard
   activity, wait through tools-ready + 60s, check Inspected log.
   Diagnose (pending-drain only on render activity? PrepPoll slot
   starvation? tools-ready gating?) and fix so argv imports
   automatically once the bridge is ready (timer-driven drain
   like PrepPoll is the expected shape — your call from evidence).
   Proof: same no-input run imports + row visible; screenshot
   118-argv-auto.png. Keep single-instance forwarding intact
   (re-run the 115-style second-launch check after the fix).
3. DEB REFRESH (through v48): rebuild GPUI release from gpui-app
   cwd if gpui-app changed; backend release only if backend
   changed (else reuse with sha256+diff evidence). Deb rebuild,
   extract alone self-spawn e2e 1/1, argv no-input import check
   in the extracted run, SIGTERM ps-clean. Screenshot
   119-deb-v48.png. No dpkg -i/sudo.
4. CONSOLIDATION SWEEP #12: gpui cargo test + backend plain tests
   (counts), INDEX updated (117/118/119 mapped, integrity
   0 missing), HANDOVER v48 block, PACKAGING.md if deb changed,
   report v48. Backend diff vs HEAD: additive+BEFORE-noticed
   only (01:24); PM handles commits/pushes to gpui-migration.

Stop only when 1-4 done or items hit documented blockers.
Supervised/remaining items untouched: cutover approval, dpkg
install, schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), DISPLAY=:0 + XDG_RUNTIME_DIR on launches, Linux-only,
no installs/sudo/commits/deletes by worker, preview OFF, muted.
