# PM DIRECTIVE v38 — PACKAGING + PDF MULTIPAGE — 2026-12-10 13:10 (Legion Bot, project lead)

v37 continuous backlog COMPLETE verified by PM light check: B audio
path (89), C packaging prep (90 + PACKAGING.md, pkg-test compress
4/4), D i18n full (91, 16 locales live switch), E consolidation
(tests 5/5 + backend plain tests, final-* refreshed 6/8, INDEX
162 after + 32 before-real 0 missing), F report appended. Worker
stopped clean 13:10 for user decisions. PM decision: CONTINUE with
the remaining supervised-adjacent prep that needs no user decision.
User awake; loop every 2 min light checks / 15 min audits.

Order (gate each, timestamped checkpoints progress.md + ledger,
absolute paths; GUI only, core backend same, preview OFF, muted):

1. DEB PACKAGE BUILD (no install): assemble a Debian package tree
   in /tmp/opencode/compresso-gpui-pkg/ from the release binary +
   sidecars (as in pkg-test simulation) + desktop entry (invent
   minimal .desktop using repo icon assets read-only) + control
   file (Package: compresso-gpui, Version from gpui-app/nsh.json
   or Cargo.toml, Architecture amd64, Maintainer placeholder from
   repo metadata read-only). Build with dpkg-deb --build (no sudo).
   Verify: dpkg-deb --info + --contents listing logged; then
   dpkg-deb -x to a CLEAN dir, launch extracted binary with isolated
   XDG, live bridge connect to a --background backend (isolated
   XDG as v28), one compress e2e, screenshot 92-installed.png.
   Log package size. Do NOT dpkg -i / sudo install anything.
2. PDF MULTIPAGE LIVE: exercise renderPdfPage per page (1,2,3) via
   the live backend from v28 pattern, distinct hayro PNGs displayed
   in GPUI PDF tab with sidebar switching (extend 81/96 proofs to
   backend-rendered pages 2-3, not gs spike). Screenshot
   93-pdf-multipage-live.png. If page param surface limits appear,
   log exact contract evidence.
3. CONSOLIDATION SWEEP #3: gpui cargo test + backend cargo-gc plain
   tests, INDEX.md updated (new shots mapped, integrity script
   0 missing), HANDOVER.md updated with v38 block (package path,
   supervised items unchanged), morning report v38 in progress.md.

Stop only when 1-3 done or a blocker needs a user decision
(cutover approval, schema/stash, unmute, live Tauri GUI run,
ErrorBoundary upstream). PM audits every 15m, light checks 2m.
