# PM DIRECTIVE v35 — PARITY SURFACES 2 — 2026-12-10 11:53 (Legion Bot, project lead)

v34 verified complete by PM (light check 11:53): event-sink trait +
constructor parameterization DONE — cargo-gc check EXIT 0 (3 fix
rounds logged), plain-host tests 4/4 PASS (constructors+sink+
resolvers without Tauri), rust.build EXIT 0, gpui-app build EXIT 0,
LIVE e2e re-verified (25,202B byte-identical, history 23->24).
Plugin inventory written (fs/dialog/log/os/updater/autostart/
single-instance/window-state = Tauri-shell-only; clipboard GPUI-
needed-later; asset protocol + preview server drop-at-cutover).
Honestly remaining coupled: cancel-by-event listeners + dynamic-
range inspect_source Tauri-only on plain hosts (guarded errors).
Counts unchanged FULL 49/54. Backend diff = stage1 resolver files
+ stage2 event/constructor files, per-file justified in progress.md.

You stopped for PM audit — decision: CONTINUE. User awake.
Reference spec: screens/before-real/ref-* (32 files) + parity diff
table in progress.md. GUI only, core backend same, preview OFF.

Order (gate each: compile + screenshot vs ref; timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. SETTINGS DIALOG PARITY: search box + sidebar pages (General/
   Output/Presets/Watch/CLI+AI/History/About/Credits) with grouped
   sections matching ref-13/14*, wired to existing bridge settings
   surface (all-switches typed read/write from v29/v12 — log any
   key with no surface op instead of faking). Screenshot
   114-settings-dialog.png (+115-settings-watch.png if watch UI
   differs). Theme/language/accent + CPU-core slider from ref-13.
2. COMPLETED/QUEUE SURFACES: completed cards with output sizes/
   % smaller, footer totals, Saved state, copy/compare/folder
   actions (ref-15/16), compare opens the completed single.
   Wire to real job outputs from live runs (backend retained
   history now 24+ entries). Screenshot 117-completed-cards.png.
3. TRANSFORMER PARITY: letterbox canvas, corner drag handles,
   aspect chips Free/1:1/4:5/9:16/16:9/4:3, rotate/flip/fullscreen
   icons, Straighten slider (ref-05) — upgrade v30 enum-rect spike
   to free-rect crop w/ handles; Apply sends params through the
   live compress path, verify output dims via ffprobe.
   Screenshot 118-transformer-parity.png.
4. COUPLING STAGE 3 (only if 1-3 green): event-listener abstraction
   for cancel-by-event + inspect_source parameterization so plain
   hosts have no Tauri-only guards in those two paths; tests +
   cargo-gc check + live e2e re-verify. If API absent, log exact
   evidence and keep documented partial — do not fake.
5. Report v35: parity diff updated per surface (match/differ),
   counts, backend inventory additions with justifications,
   remaining supervised items.

Rules unchanged: one gentle build at a time (jobs=2, nice, local-
libs RUSTFLAGS; backend checks via cargo-gc on 1.95), Linux-only,
no Tauri GUI build (backend --background isolated XDG pattern from
v28/v29 fine), no commits/installs/deletes/sudo, backend only
additive+logged if required, sound muted, preview OFF, per distinct
error max 2 fixes then log + move on.
