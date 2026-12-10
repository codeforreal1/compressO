# PM DIRECTIVE v53 — WINDOW-CLOSE QUIT FIX + CLI COPY BUTTONS — 2026-12-10 17:47 (Legion Bot, project lead, PM light check)

v52 verified complete by PM: (1) Window state DONE (127): bounds
persist to $XDG_CONFIG_HOME/compresso-gpui/window-state.json
(debounced poll + save on should_close), restore via
WindowOptions; proof 900x650@120,90 -> relaunch 900x650@122,90.
Found en route: cmd-q binding inert (fixed item 2), and
windowclose leaves gpui-fast running with zero windows
(pre-existing — item 1 here). (2) Shortcuts DONE (128): React
audit (Ctrl+, settings, PDF Ctrl+=/-/0+Left/Right, Esc closes,
seek arrows; no Ctrl+O/Delete/Enter-process globals); wired
Ctrl+,/Esc-root/Ctrl+Q quit (process-exit proof), PDF paging,
Ctrl+= zoom step-d proof; unmapped tabled in Report v52.
(3) Tray DONE as documented absence: zero
statusnotifier|tray|appindicator hits across gpui-fast/-linux/
-platform/gpui-kit (notifications only); no hack attempted.
(4) Deb+sweep#16 DONE (130-deb-v52.png): deb 114,906,568B,
extract Exec e2e 25202B ps-clean, tests 5/5+5/5, INDEX 201+32.
Counts FULL 50/54, PARTIAL 3, PLACEHOLDER 1. Backend diff zero.

Worker stopped clean. PM decision: CONTINUE (user: keep working).
Order (gate each, timestamped checkpoints, absolute paths):

1. WINDOW-CLOSE QUIT FIX: closing the GPUI window currently
   leaves the process running windowless (v52 evidence), and the
   spawned backend relies on PDEATHSIG. Fix in gpui-app: on last
   window close, save window state, run the existing
   reap_spawned_backend hook, then quit the app (cx.quit or the
   gpui-fast equivalent — investigate the API; if prevention
   semantics exist, preserve should_close=false flow). Proof:
   launch (spawned backend child verified), xdotool windowclose
   -> GPUI process exits <=5s AND backend reaped, ps-clean with
   NO SIGTERM; window-state.json updated; relaunch restores
   bounds. Screenshot 131-window-close.png (pre-close state) +
   log/ps evidence. Backend diff: none expected.
2. CLI & AI COPY BUTTONS: the Settings CLI & AI Agents page is
   static reference text (v35). Wire real Copy buttons for the
   MCP config snippet(s) shown there using gpui-fast's clipboard
   write API (investigate existence/signature in local source
   first). Proof: click Copy -> status "copied" + verify by
   reading the X11 clipboard back externally (xclip -o or
   wl-paste if present; else xdotool/xprop evidence) matching
   the displayed snippet exactly. Screenshot 132-cli-copy.png.
   If no clipboard-write API exists, document the gap with
   source refs and stop item 2 — do not shell out to xclip from
   app code as a substitute without logging that as a deviation
   for PM (it would be a product decision, not a silent hack).
3. DEB REFRESH (through v53): rebuild GPUI release if gpui-app
   changed (gpui-app cwd nightly); backend release only if
   backend changed (else reuse sha256+diff evidence). Deb
   rebuild, extract alone via Exec line (product env + %F):
   self-spawn, auto-import, e2e 1/1, then WINDOW-CLOSE quit
   (not SIGTERM): process exits + backend reaped ps-clean.
   Screenshot 133-deb-v53.png. No dpkg -i/sudo.
4. CONSOLIDATION SWEEP #17: gpui cargo test + backend plain tests
   (counts), INDEX updated (131/132/133 mapped, integrity
   0 missing), HANDOVER v53 block, PACKAGING.md if deb changed,
   report v53. Backend diff vs HEAD inventory in report.
   PM handles commits/pushes to gpui-migration.

Stop only when 1-4 done or items hit documented blockers.
Supervised items untouched: cutover approval, dpkg install,
schema/stash, real-audio unmute, ErrorBoundary upstream,
OfficeViewer bundling, Timeline/VideoPlayer partials.
Rules: one gentle build at a time, GPUI builds from gpui-app cwd
(nightly), backend cargo-gc 1.95 if touched, DISPLAY=:0 +
XDG_RUNTIME_DIR + XDG_CURRENT_DESKTOP=KDE on launches, Linux-only,
no installs/sudo/commits/deletes by worker, preview OFF, muted.
Branch gpui-migration. Portal services ACTIVE (v48 fix).
