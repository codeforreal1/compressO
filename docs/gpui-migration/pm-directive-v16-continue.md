# PM DIRECTIVE v16 — 2026-12-10 05:14 (Legion Bot, project lead, PM audit)

v15 verified complete by PM: Editor highlight PASS (tree-sitter-rust
confirmed in gpui-kit 0.13.0 Cargo.toml:207, enabled gpui-app only,
+5 crates, 54-editor-highlight.png; CodeBlock PARTIAL->FULL),
GlidingToggle custom PASS (55/55b mid-thumb), AnimatedNumber PASS
(56/56b lag proven), ScrollShadow custom-static PASS (57),
ErrorBoundary DONE-documented (0 hits across gpui-fast/component/base
sources, stays PARTIAL simulated), 1080p streaming PASS (59: 4865
frames @79.7fps, blank 10, drift -501ms, texture scale still 320x180,
muted no sync claim). Counts: FULL 42/54 (78%), PARTIAL 11,
PLACEHOLDER 1, BLOCKED 0. Backend unchanged in v15. CONTINUE.

Order (gate each: compile + screenshot or logged blocker; timestamped
checkpoints progress.md + pm-ledger.md, absolute paths):

1. PARTIALS DEEPEN BATCH:
   a. AnimatedLabel — true text transition between values (not pulse
      only): crossfade/slide/tween via local gpui animation APIs.
      Screenshot 60-animatedlabel.png (mid-transition if drivable).
   b. ImpactPop — scale/pop animation on trigger (not pulse only).
      Screenshot 61-impactpop.png mid-animation if drivable.
   c. UnitSwitch — animated segmented control with sliding indicator
      (reuse GlidingToggle pattern), units from the real screens.
      Screenshot 62-unitswitch.png.
   d. Code — real inline code chip component (styled, copy affordance
      visual) replacing the chip substitute; Editor still covers
      blocks. Screenshot 63-codechip.png on Components screen.
   Each that hits a genuine missing-API wall after 2 distinct fixes:
   log exact evidence, keep PARTIAL honestly, move on.
2. SCROLLSHADOW DYNAMIC: drive gradient opacity from actual scroll
   offset if local gpui scroll APIs expose it; else keep static and
   log the API gap with source references. Screenshot 64-
   scrollshadow-dynamic.png only if dynamic achieved.
3. STREAMING NATIVE TEXTURE: present decoded frames at NATIVE
   resolution texture (not 320x180 upscale) for the 1080p clip;
   measure presented fps / blank polls / drift over 60s run vs v15
   baseline (79.7fps decode, blank 10). Screenshot
   65-video-native.png. Muted, no audio-sync claim; audio clock
   integration point stays documented.
4. Morning report v16 update: recount FULL/PARTIAL with evidence per
   changed component, backend inventory (unchanged expected),
   remaining user-supervised items unchanged list.

Rules unchanged: one gentle build at a time (CARGO_BUILD_JOBS=2,
nice, RUSTFLAGS local-libs), Linux-only, no Tauri build, no commits/
installs/deletes/sudo, backend only additive+logged if required,
sound muted, per distinct error max 2 fixes then log + move on.
ErrorBoundary: no further work (documented no-API). Keep item-to-
item momentum; PM audits every 15 min.
