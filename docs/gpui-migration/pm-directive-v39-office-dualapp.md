# PM DIRECTIVE v39 — OFFICE CONVERTER + DUAL-APP LIVE PAIR — 2026-12-10 13:16 (Legion Bot, project lead, PM light check)

v38 verified complete by PM: deb package built (66MB
/tmp/opencode/compresso-gpui_0.1.0_amd64.deb) + extract-launch
verified (92-installed.png, UI compress from extracted binary),
PDF multipage LIVE all pages backend hayro distinct (93:
p1 preview.png d21d1d0d, p2 -p1.png 660ca000, p3 -p2.png 6d6b6373),
sweep#3 clean (tests gpui 5/5 + backend plain 5/5, INDEX 164+32
0 missing, HANDOVER v38 block, PACKAGING deb addendum). Worker
stopped clean for user decisions. PM decision: CONTINUE with the
remaining feasible unsupervised items; genuinely supervised items
stay listed, do not execute them.

Order (gate each, timestamped checkpoints progress.md + ledger,
absolute paths):

1. OFFICE CONVERTER PROTOTYPE: check converter availability WITHOUT
   installing anything (`which soffice libreoffice pandoc` + bundled
   tools inventory). If LibreOffice present: generate a minimal
   .docx/.odt sample (from text via available tooling, in /tmp),
   convert headless to PDF, render page 1 through the existing PDF
   hayro/img path in the GPUI Office tab (labeled spike converter).
   Screenshot 94-office-converted.png. If no converter present:
   log exact absence + options table (bundle soffice vs native
   renderer vs open-externally) in HANDOVER update, keep placeholder.
2. DUAL-APP LIVE PAIR: launch the real Tauri app (vite dev server +
   existing debug binary, FRESH isolated XDG as in reference capture,
   video preview verified OFF) AND gpui-app against the SAME live
   backend socket; from GPUI PDF tab exercise renderPdfPage live
   (the Tauri GUI process is the backend host/context), screenshot
   95-dualapp.png showing both windows or GPUI result with backend
   log lines proving the call. Kill BOTH apps + vite cleanly by PID,
   ps-verify no orphans, user's compresso mcp untouched. If dual-
   instance/refusal occurs, log exact error and fall back to the
   v38 CLI-backend evidence (already proven) — do not force it.
3. CONSOLIDATION: gpui cargo test + backend plain tests re-run
   (counts logged), INDEX.md updated for 94/95 (integrity script
   0 missing re-run), HANDOVER v39 block (converter outcome,
   dual-app outcome, supervised items unchanged list).

Rules unchanged: one gentle build/process at a time (jobs=2, nice,
local-libs RUSTFLAGS for gpui builds), Linux-only, no installs/
sudo/dpck -i, no commits/deletes, GUI only (core backend same;
additive CLI only if genuinely required+logged), preview OFF,
sound muted, per distinct error max 2 fixes then log + move on.
Stop only when 1-3 done or a blocker needs a user decision.
