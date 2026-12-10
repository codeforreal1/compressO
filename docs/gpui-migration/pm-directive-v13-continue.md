# PM DIRECTIVE v13 — 2026-12-10 04:11 (Legion Bot, project lead, PM audit)

v12 verified complete by PM: batch5 PASS (39: TimeField, TextArea,
NumberInput-stepper mapping, Line/PieChart; AppMenuBar partial -
nothing renders in-window on Linux gpui-fast, documented), bridge
settings-full PASS (40, typed ALL switches, 600ms debounced async
write-back, tests 3/3, no backend change), PTS master-clock PASS
(41: drift bounded -411ms/15s vs -34.5s free-run, held/dropped 0,
~89fps, visual only muted), PDF per-page zoom PASS (42). Counts:
34 strict +2 mappings = 36/54 (~67%), touched ≈43/54 (~80%).
Backend diff unchanged in v12. You stopped for PM audit — CONTINUE.

Order (gate each: compile/test + screenshot or logged blocker;
timestamped checkpoints progress.md + pm-ledger.md, absolute paths):

1. FINAL COMPONENTS BATCH A (from remaining untouched list):
   Icon (real gpui-kit icon set, multiple sizes), ThemeSwitcher
   (switch theme live in-window, screenshot both states in one
   shot or two shots), GlidingToggle, AnimatedNumber,
   AnimatedLabel, InfoTooltip, UnitSwitch, ShortcutHint.
   Screenshots 43-batch6a.png (+ 43b-theme-dark/light if needed).
2. BATCH B: Sheet/Drawer, ScrollShadow, Title, SettingLink, Link,
   Code, ErrorBoundary (render a caught-boundary state), ToggleSection,
   ImpactPop. Screenshot 44-batch6b.png (open sheet state if feasible).
3. COMPARE + IMAGE VIEWER: CompareSlider drag between two images;
   ImageViewer zoom/pan interaction basics + reset. Screenshots
   45-compare.png, 46-imageviewer.png (before/after zoom if driven).
4. MARKDOWN + CODE: Markdown via gpui-kit TextView (headings/list/
   code fence rendering deepened vs earlier smoke) and CodeBlock via
   Editor/read-only code view with syntax highlight. Screenshot
   47-markdown-code.png.
5. OFFICEVIEWER PLACEHOLDER STATE: polished placeholder panel with
   open-externally affordance (no native render claim), screenshot
   48-office-placeholder.png. Live hayro Tauri pair stays blocked-
   documented (user-supervised run) — do not build Tauri.
6. STREAMING FINAL MEASURE: 60s run with master-clock + texture
   path, log decoded/presented/blank counts and fps; screenshot
   49-video-final.png. Audio remains documented-only (muted).
7. Morning report v13 update: FINAL inventory accounting — every
   one of the 54 components classified full/partial/placeholder/
   blocked with evidence pointer; backend diff inventory; remaining
   priorities for user-supervised phase.

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required,
sound muted, per distinct error max 2 fixes then log + move on.
Keep working item to item; PM audits every 15 min.
