# PM DIRECTIVE v52 — WINDOW STATE + SHORTCUTS + TRAY INVESTIGATION — 2026-12-10 17:34 (Legion Bot, project lead, PM light check)

v51 verified complete by PM: (1) HDR fixture FIXED: gain-map.jpg
restored exact historical blob (deleted collaterally in 278d780,
added 7be3e3e), test untouched; full suite 105 passed / 0 failed /
9 ignored EXIT0 (was 104/1/9). (2) Autostart DONE (125): GPUI XDG
toggle (no backend bridge surface exists) ON creates validated
compresso-gpui.desktop in isolated config, relaunch load-state ON,
OFF removes; real user autostart untouched. (3) Deb refresh DONE
(126-deb-v51.png): GPUI release rebuilt, backend reused sha,
deb 114,905,004B, extract Exec launch auto-import e2e 25202B
ps-clean. (4) Sweep#15 DONE: gpui 5/5, backend plain 5/5, INDEX
0-missing (198+32). Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1.
Tracked backend diff vs HEAD: zero (fixture is untracked asset).

Worker stopped clean. PM decision: CONTINUE (user: keep working).
Order (gate each, timestamped checkpoints, absolute paths):

1. WINDOW STATE PERSISTENCE: the real app restores window
   size/position (Tauri window-state). Implement equivalent in
   gpui-app: persist bounds (+ last screen if cheap) to an XDG
   config json on close/resize-move (debounced, like the settings
   write pattern), restore via WindowOptions on launch when
   present. Proof: launch, resize/move window via xdotool to a
   distinctive geometry, quit cleanly, relaunch -> geometry
   restored (xdotool getwindowgeometry compare, screenshot
   127-window-state.png). If gpui 0.13 cannot set initial bounds
   or report geometry, document the exact API gap with source
   refs and stop item 1 (no fake). Default spike behavior with
   no saved state must remain unchanged.
2. KEYBOARD SHORTCUTS AUDIT + WIRE TOP GAPS: grep the React
   src/ keybinding surface (read-only) and list real-app global
   shortcuts; diff against GPUI's current bindings (cmd-q quit,
   Esc popover close, Space/arrows timeline). Wire the missing
   ones that map onto EXISTING gpui actions (candidates to
   verify from source, not assume: import files/folder, open
   settings, clear list, pause/resume queue, compress/process).
   Each wired shortcut needs a live xdotool key proof (UI/backend
   log effect). Screenshot 128-shortcuts.png. Document every
   unmapped binding with its reason (platform-only, no handler,
   or intentionally skipped). Backend diff: none expected.
3. SYSTEM TRAY INVESTIGATION (timeboxed): check gpui-fast 0.1.22
   local source for StatusNotifier/tray APIs. If a real tray API
   exists: implement Linux tray icon with queue-status tooltip +
   Open/Quit menu (in-window popover from v45 stays), live proof
   (icon visible in panel area screenshot 129-tray.png, Quit
   exits + backend reaped). If no tray API exists: stop after
   documenting absence with file:line refs — NO hand-rolled
   D-Bus StatusNotifier watcher hack.
4. DEB REFRESH + SWEEP #16: rebuild GPUI release if gpui-app
   changed (gpui-app cwd nightly); backend release only if
   backend non-test code changed (else reuse sha evidence).
   Deb rebuild, extract alone via Exec line (product env + %F):
   self-spawn, auto-import, e2e 1/1, SIGTERM ps-clean, screenshot
   130-deb-v52.png. Then sweep: gpui test + backend plain tests
   (counts), INDEX updated (127/128/129/130 mapped as applicable,
   integrity 0 missing), HANDOVER v52 block, PACKAGING.md if deb
   changed, report v52. Backend diff vs HEAD inventory in report.
   PM handles commits/pushes to gpui-migration.

Stop only when 1-4 done or items hit documented blockers.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), backend cargo-gc 1.95, DISPLAY=:0 + XDG_RUNTIME_DIR +
XDG_CURRENT_DESKTOP=KDE on launches, Linux-only, no installs/
sudo/commits/deletes by worker, preview OFF, sound muted.
Branch gpui-migration. Portal services ACTIVE (v48 fix); the
restored HDR fixture at src-tauri/tests/ is committed by PM.
