# PM DIRECTIVE v40 — PACKAGE REFRESH + OFFICE NATIVE-TEXT — 2026-12-10 13:25 (Legion Bot, project lead, PM light check)

v39 verified complete by PM: (1) Office converter prototype DONE
(94: soffice present, pandoc absent; DOCX generated via odt->docx
after direct html->docx failed; gpui OfficeConvert bridge op runs
system LibreOffice headless DOCX->PDF then backend hayro renders
p1 in-panel, converted PDF 27K fresh PNG; honestly soffice NOT
bundled). (2) Dual-app live pair DONE (95: vite+Tauri GUI on fresh
isolated XDG hosted backend, preview OFF socket-verified, GPUI
same socket hayro p1 md5 d21d1d0d, both killed by PID ps-clean,
compresso mcp untouched). (3) Consolidation DONE (tests 5/5+5/5,
INDEX 166+32 0 missing, HANDOVER v39). Backend diff unchanged
in v39. Counts FULL 49/54 unchanged.

Worker stopped clean for user decisions. PM decision: CONTINUE
with the two remaining feasible unsupervised items below; all
genuinely supervised items (cutover approval, dpkg -i install,
audio unmute, schema/stash, live Tauri GUI full run, ErrorBoundary
upstream) stay untouched. User awake, loop until user intervenes.

Order (gate each, timestamped checkpoints, absolute paths):

1. DEB REFRESH: rebuild gpui-app release (current source incl.
   v39 OfficeConvert), then rebuild the .deb package in /tmp with
   the FRESH binary + sidecars (same layout as v38 pkg-test;
   dpkg-deb --build, no sudo/install). Verify: dpkg-deb --info +
   --contents logged, extract to a CLEAN dir, launch extracted
   binary isolated XDG, live bridge connect, one compress e2e
   from the extracted layout. Screenshot 96-installed-v40.png.
   Log package size vs v38 66MB and binary size vs 73MB.
2. OFFICE NATIVE-TEXT PROTOTYPE: without soffice at runtime,
   extract text from the v39 sample .docx (zip+xml via a Rust
   zip reader ONLY if that crate is already in the local cargo
   cache; else bounded investigation + logged blocker, no new
   downloads >1 min). Display extracted paragraphs in the GPUI
   Office tab as the native-light path (labeled: text only, no
   layout fidelity). Screenshot 97-office-text.png. Also record
   soffice bundle size estimate (du of system soffice libs, read-
   only) for the user's converter decision in HANDOVER v40 block.
3. CONSOLIDATION SWEEP #4: gpui cargo test + backend plain tests
   (counts logged), INDEX.md updated (96/97 mapped, integrity
   script 0 missing re-run), HANDOVER v40 block (fresh deb path/
   size, office options with soffice size, supervised list),
   report v40 in progress.md + ledger checkpoint. Backend diff
   inventory: unchanged expected (gpui-app + docs only).

Rules: one gentle build at a time (jobs=2, nice, local-libs
RUSTFLAGS), Linux-only, no dpkg install/sudo, no Tauri build, no
commits/installs/deletes, preview OFF, sound muted, GUI only
(core backend same; additive bridge only if genuinely required
and logged), per distinct error max 2 fixes then log + move on.
