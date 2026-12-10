# PM DIRECTIVE v51 — HDR FIXTURE DIAGNOSIS + AUTOSTART SETTING — 2026-12-10 17:22 (Legion Bot, project lead, PM light check)

v50 verified complete by PM: (1) Plain-host test isolation FIXED
(tests-only host.rs #[cfg(test)] 29+/41-, shared Once host):
cargo-gc test plain 3 consecutive runs 5/5 EXIT0. Full suite
104 passed / 1 failed / 9 ignored — sole failure pre-existing:
gain_map_jpeg_keeps_its_sdr_rendition ENOENT on untracked/absent
fixture tests/fixtures/image-hdr/gain-map.jpg (fails standalone,
file untouched). (2) Product desktop launch DONE (123): .desktop
Exec=env COMPRESSO_GPUI_PRODUCT=1 compresso-gpui %F validated
EXIT0, simulated Exec auto-import live. (3) Deb refresh DONE
(124-deb-v50.png): binaries reused sha-evidenced (tests-only
backend diff), deb 114,902,460B, extract Exec launch e2e 1/1
25202B ps-clean. (4) Sweep#14 DONE: gpui 5/5, INDEX 0-missing
(196+32). Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1.

Worker stopped clean. PM decision: CONTINUE (user: keep working).
Order (gate each, timestamped checkpoints, absolute paths):

1. HDR GAIN-MAP FIXTURE: diagnose why tests/fixtures/image-hdr/
   gain-map.jpg is absent (git history/ls-files, .gitignore, LFS?)
   and what the test actually requires of the fixture. If a valid
   gain-map JPEG can be generated with the bundled tools already
   in tree (cjxl/cjpegli/exiftool sidecars) within 2 attempts,
   generate it, commit-ready as a test asset (note: PM commits),
   and prove the single test + full suite green. If generation
   needs an original sample not present on this machine, STOP:
   document the exact requirement (format/properties/size) for
   the user to supply, leave the test failing as pre-existing,
   and do NOT weaken/ignore/delete the test. Backend production
   code untouched either way; test-asset-only change if any.
2. STARTUP (AUTOSTART) SETTING: Settings > General Startup is
   currently a no-surface note (v35). Investigate first whether
   a backend settings key / autostart plugin state exists and is
   patchable via the bridge; wire the toggle to the real surface
   if so. If no backend surface, implement the Linux-standard
   user-level file directly in gpui-app: toggle ON writes
   $XDG_CONFIG_HOME/autostart/compresso-gpui.desktop (Name,
   Exec=<absolute current_exe path>, Type=Application,
   X-GNOME-Autostart-enabled=true), OFF removes it; state shown
   from the file's existence on load. Proof live: toggle ON ->
   file exists + desktop-file-validate EXIT0; toggle OFF ->
   removed. Screenshot 125-autostart.png. Backend diff: none
   expected unless a settings key already exists (then additive
   pass-through BEFORE-noticed only if genuinely required).
3. DEB REFRESH (through v51): rebuild GPUI release if gpui-app
   changed (gpui-app cwd nightly); backend release only if
   backend non-test code changed (else reuse sha256+diff
   evidence; fixture asset alone does not change the binary).
   Deb rebuild, extract alone via Exec simulation (product env
   + %F file): self-spawn, auto-import, e2e 1/1, SIGTERM
   ps-clean. Screenshot 126-deb-v51.png. No dpkg -i/sudo.
4. CONSOLIDATION SWEEP #15: gpui cargo test + backend plain tests
   (counts; full suite result + the 1 fixture failure status
   from item 1 stated plainly), INDEX updated (125/126 mapped,
   integrity 0 missing), HANDOVER v51 block, PACKAGING.md if
   deb changed, report v51. Backend diff vs HEAD inventory in
   report. PM handles commits/pushes to gpui-migration.

Stop only when 1-4 done or items hit documented blockers.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), backend cargo-gc 1.95, DISPLAY=:0 + XDG_RUNTIME_DIR +
XDG_CURRENT_DESKTOP=KDE on launches, Linux-only, no installs/
sudo/commits/deletes by worker, preview OFF, sound muted.
Branch gpui-migration. Portal services remain ACTIVE (v48 fix).
