# PM DIRECTIVE v58 — FRESH-CLONE REPRODUCIBILITY + DEB FROM CLONE — 2026-12-10 19:06 (Legion Bot, project lead, PM light check)

v57 verified complete by PM: (1) Product nav DONE (141/142): tray
toggle duplicated into product header row (Pause flip + backend
logs + Esc), populated gear x3 roots -> Settings -> Back, both
proven live in product mode. (2) Acceptance rerun DONE (143):
env-unset extracted deb, ALL steps pass (auto-import, tray Pause
holding lane before Process, gear->Settings->autostart isolated
->Back->Process 1/1 25202B completed card). v56 findings CLOSED.
(3) Deb DONE (144): 114,987,848B, extract Exec e2e 25202B,
xdotool-close exit 1458ms watchdog reap ps-clean.
(4) Sweep#21 DONE: tests 5/5+5/5, INDEX 0-missing (217+32),
backend diff vs HEAD none. Counts FULL 50/54, PARTIAL 3,
PLACEHOLDER 1.

Worker stopped clean. PM decision: CONTINUE (user: keep working).
The remaining engineering surface is now supervised decisions
only, so this round verifies the pushed branch stands alone:
a fresh clone must build and package without the worked-in tree.
Order (gate each, timestamped checkpoints, absolute paths):

1. FRESH CLONE COMPLETENESS: clone the pushed branch over SSH
   (git@github.com:codeforreal1/compressO.git, branch
   gpui-migration) into /tmp/opencode/clone-v58 (depth 1 is fine;
   record exact command + HEAD sha). Verify tracked-tree
   completeness from the CLONE only: gpui-app sources + Cargo.lock
   + rust-toolchain.toml (nightly pin) + local-libs symlinks
   resolve, src-tauri/tool-bundle + bin sidecars present,
   restored HDR fixture present at src-tauri/tests/fixtures/
   image-hdr/gain-map.jpg, docs/gpui-migration INDEX count.
   List ANY gap precisely (file the main tree has that clone
   lacks, excluding gitignored target/node_modules).
2. BUILD FROM CLONE: in the clone only — GPUI debug build
   (gpui-app cwd, nightly pin, RUSTFLAGS local-libs from clone)
   + GPUI release build + backend rust.check (root 1.95 pin) +
   backend plain tests 5/5 + gpui cargo test 5/5. Sequential,
   jobs=2, nice. Exact commands + EXIT codes logged. No cargo
   clean in the main tree; clone target dirs are throwaway.
3. DEB FROM CLONE: assemble the deb from the CLONE'S binaries
   following PACKAGING.md layout (usr/bin both binaries + 10
   sidecars from clone src-tauri/bin + usr/lib/CompressO/
   tool-bundle from clone), rebuild, record size/Installed-Size
   delta vs v57 deb. Extract clean, launch via Exec line
   (env COMPRESSO_GPUI_PRODUCT=1 ... %F tiny1s): self-spawn,
   auto-import, e2e 1/1 25202B, window-close exit (xdotool
   destroy path on :0, watchdog) <=5s ps-clean. Screenshot
   145-clone-deb.png. No dpkg -i/sudo. Clone dir stays in /tmp
   (do not commit clone outputs; only docs/screenshots to repo).
4. CONSOLIDATION SWEEP #22: counts from item 2 builds as the
   test evidence (do not re-run needlessly), INDEX updated
   (145 mapped, integrity 0 missing), HANDOVER v58 block
   (clone-verified statement + any gaps), PACKAGING.md clone
   note if deb changed, report v58. Backend diff vs HEAD
   inventory in report (expect gpui-app+docs only, plus the
   fixture already committed by PM in v51 checkpoint).
   PM handles commits/pushes to gpui-migration.

Stop only when 1-4 done or items hit documented blockers (clone
auth/network fail = log exact error, fall back to local
`git clone /home/niraj/Documents/compressO` and say so plainly
in the report — that still proves tracked completeness vs the
pushed HEAD sha, just not the network path).
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), backend cargo-gc 1.95, DISPLAY=:0 + XDG_RUNTIME_DIR +
XDG_CURRENT_DESKTOP=KDE on launches, Linux-only, no installs/
sudo/commits/deletes by worker (clone under /tmp is fine),
preview OFF, sound muted. Branch gpui-migration.
Portal services ACTIVE (v48 fix); leave them active.
