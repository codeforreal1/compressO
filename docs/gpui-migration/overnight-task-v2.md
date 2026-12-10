# Overnight GPUI migration task — v2 (expanded scope, user approved 22:43)

This supersedes the stopping rule in overnight-task.md milestone 6.
Everything else in overnight-task.md still applies: hard boundaries
(no src-tauri/ changes, no existing React src/ changes, new code only in
gpui-app/ and docs/gpui-migration/), workload rules (one build at a time,
CARGO_BUILD_JOBS=2, nice -n 10, pauses, load checks, stop after 2 repeated
failures on the same step, checkpoint progress.md after every milestone),
no commits/push/installs/deletes.

## Expanded instruction from the user

- Do EVERYTHING you can, not only the skeleton. Do not wait for the user;
  make sensible defaults and record them in progress.md.
- Keep going past the milestone-5 skeleton until you hit a genuine
  blocker or a stop condition. Then write the morning report.
- Before/after screenshots: save into docs/gpui-migration/screens/
  (before/ and after/). "Before" = current compressO UI as-is. Only do
  this if it does not require a second heavy build running at the same
  time as cargo; a light vite dev server on its own is acceptable when no
  cargo build is running, otherwise document why a before-shot was not
  possible and rely on theme/source parity. "After" = screenshots of the
  running GPUI window (DISPLAY=:0 is set; xdotool/import are available;
  the display may be DPMS-off — wake it with xdotool mousemove or
  `xset dpms force on` under DISPLAY=:0).
- Browser/weblikeness: webfetch/docs.rs/GitHub docs for GPUI Kit API are
  encouraged. No GUI browser automation is required.

## Order after the skeleton compiles

1. Wire interactivity with dummy data: buttons toggle real local state,
   file list rows selectable/checkable, virtual list scrolls smoothly,
   Compress button state machine (idle/running/paused) simulated.
2. Settings screen skeleton + presets strip, using gpui-component
   Settings/Form controls where they fit.
3. Queue/history list screen skeleton (DataTable or VirtualList).
4. i18n: load/compose strings from the existing locale data read-only
   (do not edit locale files); English fallback is acceptable tonight,
   document which keys are wired.
5. Adapter trait: expand the stub in milestone 5 into a trait whose
   methods mirror the Tauri command names from src/tauri/commands/,
   with request/response structs copied by shape (read-only). No calls
   into src-tauri code from gpui-app.
6. Only after 1-5 compile and run: Timeline spike — a GPUI canvas/entity
   drawing rows + draggable action blocks + playhead over a waveform
   strip (dummy data). VideoPlayer: document a frame-decode spike plan
   (ffmpeg -> textures) in docs; prototype only if time remains and the
   core still compiles. PdfViewer/OfficeViewer: placeholder panel +
   written plan only.
7. Morning report in progress.md: % of inventory components migrated
   (checklist against phase0-inventory.md), what compiles/runs, exact
   blockers, screenshot paths, next steps.

Realism note: full parity including video playback is not expected
tonight. Maximise migrated components/screens; never destabilise a
compiling gpui-app to reach for Timeline/Video.

## Addendum v3 (23:07, user via PM)
Linux-only tonight: skip macOS/Windows menu bar, tray/status, and platform window features. Defer to tomorrow. See overnight-task-v3-platform-skip.md.
