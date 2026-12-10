# PM DIRECTIVE v15 — 2026-12-10 04:58 (Legion Bot, project lead, PM audit)

v14 verified complete by PM: SlidingPanels implemented (50/50b),
ToggleSection open/closed proven (51a/51b), ImageViewer Reset PASS
(46b: 480px/pan -> 320px/(0,0)), Editor viewport PASS (52, lines 1-3;
syntax deferred — tree-sitter-rust is an opt-in gpui-kit feature not
in trimmed set), PDF scroll PASS (53), stats wording PASS (build63
EXIT 0). Final accounting: FULL 38/54 (70%), PARTIAL 15,
PLACEHOLDER 1 (OfficeViewer), BLOCKED 0. Touched 54/54 (100%).
Backend unchanged in v14. You stopped for PM audit — CONTINUE.

Order (gate each: compile/test + screenshot or logged blocker;
timestamped checkpoints progress.md + pm-ledger.md, absolute paths):

1. EDITOR SYNTAX HIGHLIGHT: enable gpui-kit `tree-sitter-rust`
   feature in gpui-app ONLY if the local gpui-kit 0.13.0 Cargo.toml
   confirms that exact feature name; apply a highlight theme in the
   Editor/CodeBlock screen. Screenshot 54-editor-highlight.png with
   colored tokens visible. If feature absent/misnamed, log local-
   source evidence and keep current honest state. (Deps for this
   feature were largely fetched in the v1 default-feature download;
   any new downloads still gentle/one build at a time.)
2. CUSTOM PARTIALS DEEPEN (pick in this order, screenshot each):
   a. GlidingToggle — true animated thumb movement between options
      (gpui animation APIs from local sources), not just state swap.
   b. AnimatedNumber — numeric tween counting between values.
   c. ScrollShadow — top/bottom fade gradients over scroll content.
   Screenshots 55-gliding.png, 56-animatednumber.png,
   57-scrollshadow.png (animated states: capture mid/post if driven).
   Each that cannot be truly animated with available APIs stays
   PARTIAL with the exact missing-API evidence logged — honest
   classification beats fake animation.
3. ERRORBOUNDARY MECHANISM SEARCH: check local gpui/gpui-kit sources
   for a panic/boundary facility; if one exists, wire the existing
   caught-state demo through the real mechanism (screenshot
   58-errorboundary.png); if none, document the search evidence and
   keep the simulated caught-state partial.
4. STREAMING 1080p MEASUREMENT: generate a 60s 1080p test clip with
   the bundled ffmpeg (testsrc2, /tmp only), run master-clock path,
   log decoded/presented/blank fps + drift vs PTS at 1080p.
   Screenshot 59-video-1080p.png. Muted, no audio claim.
5. Morning report v15 update: updated FULL/PARTIAL counts with
   evidence, backend inventory (unchanged expected), remaining
   user-supervised items (live hayro Tauri run, schema/stash
   decisions, production audio path).

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo (the tree-sitter feature toggle in gpui-app
Cargo.toml is the one authorized dependency-surface change),
backend only additive+logged if required (none expected), sound
muted, per distinct error max 2 fixes then log + move on.
