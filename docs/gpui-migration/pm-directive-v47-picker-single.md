# PM DIRECTIVE v47 — PORTAL PICKER + SINGLE-INSTANCE + DEB — 2026-12-10 16:09 (Legion Bot, project lead, PM light check)

v46 verified complete by PM: (1) Folder recursive import DONE
(111-folder-import.png): COMPRESSO_IMPORT_FOLDER env stand-in
(honestly labeled; portal picker unproven headless), std-fs walk
37-ext filter, 4 supported of 6 backend-verified. (2) Open-with +
clipboard DONE (112-openwith.png): argv auto-import live, no
single-instance refusal (second window opens), clipboard via
read_from_clipboard proven with real Dolphin Ctrl+C. (3) Deb
refresh DONE (113-deb-v46.png): GPUI release rebuilt, backend
release reused hash-evidenced (src-tauri diff empty), deb
114,804,104B, extracted alone self-spawn e2e 1/1 25202B ps-clean.
(4) Sweep#10 DONE: tests 5/5+5/5, INDEX 0-missing (184+32).
Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1. v46 = gpui-app+docs
only, src-tauri zero.

Worker stopped clean. PM decision: CONTINUE (user 16:07: keep
working, don't wait for me). Order (gate each, timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. PORTAL PICKER IMPORT: gpui-fast prompt_for_paths exists
   (Linux = ashpd portal). Wire the folder/file Import controls
   to the portal picker as the primary path, keeping the v46
   env stand-ins as labeled fallback when the portal errors or
   is unavailable. Live-proof on DISPLAY: click import, portal
   dialog appears (screenshot 114-picker.png), pick the nested
   test folder (or a file) -> bridge inspect rows appear.
   If the portal service is absent/fails in this desktop, capture
   the exact error, keep the stand-in, and log the gap — no fake.
2. SINGLE-INSTANCE FORWARDING: today a second launch opens a
   second window. Implement GPUI single-instance: first launch
   listens on a per-user unix socket (XDG_RUNTIME_DIR preferred,
   documented fallback); a second launch sends its argv import
   paths to the first instance and exits; the first instance
   imports them via the existing bridge path (window focus/raise
   only if the GPUI API offers it — log if not). Live-proof:
   first instance running, launch second with dummy-image.png ->
   second exits quickly, first instance imports (backend
   Inspected log + row), ps shows ONE gpui process.
   Screenshot 115-single-instance.png.
3. DEB REFRESH (through v47): rebuild GPUI release (gpui-app cwd
   nightly); backend release only if backend source changed
   (else reuse with hash+diff evidence as v46). Deb rebuild,
   extract clean, extracted GPUI ALONE self-spawn e2e 1/1,
   SIGTERM ps-clean. Screenshot 116-deb-v47.png. No dpkg -i.
4. CONSOLIDATION SWEEP #11: gpui cargo test + backend plain tests
   (counts), INDEX updated (114/115/116 mapped, integrity
   0 missing), HANDOVER v47 block, PACKAGING.md if deb changed,
   report v47. Backend diff vs HEAD: additive+BEFORE-noticed
   only (01:24); PM handles commits/pushes to gpui-migration.

Stop only when 1-4 done or items hit documented blockers.
Remaining PARTIAL/PLACEHOLDER (ErrorBoundary upstream, Timeline
sustained-only, VideoPlayer muted, OfficeViewer bundling) and
supervised items (cutover, dpkg install, schema/stash, unmute)
stay untouched. Rules: one gentle build at a time, GPUI builds
from gpui-app cwd (nightly), DISPLAY=:0 + XDG_RUNTIME_DIR on
launches, Linux-only, no installs/sudo/commits/deletes by worker,
preview OFF, sound muted.
