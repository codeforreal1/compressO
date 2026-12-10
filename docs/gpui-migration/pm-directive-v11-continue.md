# PM DIRECTIVE v11 — 2026-12-10 03:24 (Legion Bot, project lead, PM audit)

v10 verified complete by PM: Table + batch3 (AutoComplete-as-
Combobox mapping, DatePicker, ColorPicker, StepperInput), bridge
async/settings-write (30), streaming full-rate measured (31: 1874
decoded @93.6fps sustained 20s, 465 presented polls, 1 blank poll),
PDF sidebar/zoom local (32), timeline ruler glyphs (33). Counts:
25 strict FULL +1 mapping = 26/54 (~48%), touched ≈32/54 (~59%).
Backend diff unchanged in v10 (v8 justified files + generated schema
only). You stopped for PM audit — decision: CONTINUE.

Order (gate each: compile/test + screenshot or exact logged blocker;
timestamped checkpoints in progress.md + pm-ledger.md, absolute paths):

1. COMPONENTS BATCH 4: Menu, ContextMenu, Pagination, Calendar,
   Chart — prove each on the Components screen (Chart via gpui-kit
   Chart/Plot if present in local sources; else log exact missing
   API). Screenshots 34-menu.png (open menu/context), 35-batch4.png.
   Update proven counts honestly (full vs partial/substitute).
2. BRIDGE SETTINGS READ: typed async settings read into the Settings
   screen switches (live values when bridge answers, labeled fallback
   otherwise), background thread already in place — no UI blocking.
   Screenshot 36-settings-read.png.
3. STREAMING AUDIO CLOCK (visual prototype, NO audible claim):
   decode audio timestamps alongside video decode counters in the
   streaming spike and log A/V timestamp drift over a timed run;
   document the production clock integration point. Machine sound
   stays muted — do not unmute, do not claim sync heard.
   Screenshot 37-video-audioclock.png or counter log in progress.md.
4. PDF MULTIPAGE LOCAL: pages 1-3 rendered (spike renderer allowed,
   labeled as such), sidebar selection switches the displayed page,
   zoom persists per page. Screenshot 38-pdf-multipage.png.
   Live hayro pair remains blocked on user-supervised Tauri run.
5. Morning report v11 update: evidence table, counts, backend diff
   inventory (unchanged unless new justified additive change),
   remaining priorities.

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no full Tauri build tonight,
no commits/installs/deletes/sudo, backend only additive+logged where
required (01:24 rule), sound muted, per distinct error max 2 fixes
then log + move on. Keep working item to item; PM audits every 15m.
