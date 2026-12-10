# PM DIRECTIVE v31 — REFERENCE UI CAPTURE — 2026-12-10 10:36 (Legion Bot, project lead)

User authorized opening the current app for before-UI reference
(release build or website .deb). PM already tested at 10:35: existing
debug binary src-tauri/target/debug/compressO launches isolated
(fresh XDG_DATA_HOME=/tmp/opencode/ref-xdg) but shows "Could not
connect to localhost" without the vite dev server; PM killed it
cleanly (pid 567799). v30 is COMPLETE (report in progress.md:
thumbs/playback 100/101, config tabs 102, transformer 103, save
flows 104 w/ Retry-saved mp3; bridge cache-path blocker logged;
history 5->22; tests 5/5; backend diff unchanged).

VIDEO PREVIEW RULE (user, 10:36): preview is broken on Linux and
must be checked on Mac first — keep it OFF. Fresh isolated profile
defaults it off; VERIFY the setting value in the profile before
capturing the video/timeline surfaces and log it. Never enable it.

Task: capture the REAL current UI as 1:1 reference:
1. Start vite dev server alone (AGENTS.md: pnpm, node via fnm path
   already on this machine; port 3001 per AGENTS.md). Wait for ready.
2. Launch existing debug binary isolated (fresh
   XDG_DATA_HOME=/tmp/opencode/ref-xdg2 XDG_CONFIG_HOME=
   /tmp/opencode/ref-config2, DISPLAY=:0). Screenshot wait until
   real UI renders (not the localhost error window).
3. Capture ref-*.png into docs/gpui-migration/screens/before-real/
   for: main window empty, main with PM dummy assets imported
   (/tmp/opencode/media-test/*), per-file config/output tabs,
   timeline/video tab (preview OFF), settings all pages, presets,
   queue/history, image viewer, pdf tab, office tab if reachable.
   Use xdotool clicks/keys; log navigation blockers honestly.
4. Verify in the fresh profile that video-preview setting is OFF
   (settings store/file or UI state) and log the literal value.
5. Kill app+vite cleanly by PID, ps-verify no strays (keep the
   long-running `compresso mcp` process untouched — not yours).
6. Write parity-diff list in progress.md: per GPUI final2-* shot,
   match/differ vs ref-* (layout, spacing, tokens, missing states),
   prioritized fix list for the 1:1 pass. Update INDEX.md.
Fallbacks if vite+debug path fails twice: segmented .deb download
from GitHub releases (git remote/README for URL), dpkg-deb -x to
/tmp (NO sudo install), run extracted binary isolated. Release
Tauri build only as last resort (log decision).
Rules: GUI only, core backend same (backend --background isolated
XDG as in v28/v29, holder pattern), one gentle process at a time,
sound muted, no commits/installs/deletes/sudo, timestamped logs.
