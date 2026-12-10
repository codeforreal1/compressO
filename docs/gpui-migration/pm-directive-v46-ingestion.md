# PM DIRECTIVE v46 — INGESTION (FOLDER IMPORT + OPEN-WITH) + DEB REFRESH — 2026-12-10 15:55 (Legion Bot, project lead, PM audit)

v45 verified complete by PM: (1) Tray queue popover DONE
(108-tray-queue.png): header toggle overlay, live rows, Pause/
Resume wired (backend log), Esc/outside close proven. (2) Document
settings DONE (109-doc-settings.png): BEFORE-noticed additive
contract pass-through (spec/validate/translate grayscale +
selectedPages nullables, queue_runner parse; absent=unchanged);
grayscale pixel proof chroma 65.228 -> 0.000 neutral, modify-pages
1-page output proven. (3) Final deb DONE (110-deb-v44.png): both
releases rebuilt, deb 114,807,080B Installed-Size 375192KB,
extracted GPUI alone self-spawned backend, chapters live from deb
payload, e2e 1/1 = 25202B, SIGTERM ps-clean. (4) Sweep#9 DONE:
gpui 5/5, backend plain 5/5, contract 8/8, INDEX 0-missing
(181+32). Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1.
Branch renamed by PM to gpui-migration (was gpu-migration typo);
GitHub pushed through 995678e, remote verified.

Worker stopped clean. PM decision: CONTINUE with the remaining
ingestion gaps from the v29 parity list (folder recursive import,
open-with/clipboard ingestion — tray/preparation now done v44/v45).
Order (gate each, timestamped checkpoints progress.md +
pm-ledger.md, absolute paths):

1. FOLDER RECURSIVE IMPORT: GPUI main gets an "Import folder"
   control. Investigate what picker GPUI/gpui-component offers;
   if none usable headless, use the established env-paths stand-in
   pattern HONESTLY LABELED in UI (folder path env var ->
   recursive walk in gpui-app with std fs, supported-extension
   filter mirroring backend media types, then existing bridge
   inspect op). Live-proof: nested test folder in /tmp with
   video/image/audio + an unsupported file -> inspected count
   matches supported files only, rows appear in batch list.
   Screenshot 111-folder-import.png. Backend diff: none expected.
2. OPEN-WITH (argv ingestion): launching the GPUI binary with
   file path argv(s) imports them (in addition to env paths),
   matching the real app's open-with behavior as far as the
   bridge surface allows. Investigate single-instance behavior
   first (if a second launch is refused/forwarded, document it
   and wire what is reachable). Live-proof: launch packaged-layout
   binary with a file arg -> inspected row present.
   Screenshot 112-openwith.png (or documented blocker with exact
   log evidence). Clipboard ingestion: only if a GPUI clipboard
   read API exists in the used gpui version — check local source;
   if absent, log the exact gap, do not fake it.
3. DEB REFRESH (through v46): rebuild backend release + GPUI
   release (gpui-app cwd nightly) sequential jobs=2 — only if
   item 1/2 changed gpui-app/backend code; otherwise state deb
   unchanged from v45 with evidence (binary hashes/mtimes).
   If rebuilt: deb refresh + extract-alone self-spawn e2e 1/1 +
   SIGTERM ps-clean. Screenshot 113-deb-v46.png (or unchanged log).
4. CONSOLIDATION SWEEP #10: gpui cargo test + backend plain tests
   (counts), INDEX updated (111/112/113 mapped, integrity
   0 missing), HANDOVER v46 block, PACKAGING.md if deb changed,
   report v46. Backend diff inventory vs HEAD: additive+
   BEFORE-noticed only (01:24 rule).

Stop only when 1-4 done or items hit documented blockers.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling choice. Rules: one gentle build at a time,
GPUI builds from gpui-app cwd (nightly), DISPLAY=:0 on launches,
Linux-only, no installs/sudo/commits/deletes (PM handles git
pushes), preview OFF, sound muted. NOTE: branch is gpui-migration.
