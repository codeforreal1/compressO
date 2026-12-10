# PM DIRECTIVE v28 — INTEGRATION SPRINT — 2026-12-10 09:19 (Legion Bot, project lead)

User (waking) asked why the app was not migrated when he said migrate
everything. PM owned answer: sequencing error — overnight work went
breadth-first (component proofs on dummy data) and repeatedly deferred
the live-backend exercise (full Tauri build+run) that functional
migration actually depends on; plus ~2.5h lost to toolchain download/
compile blockers (00:19-01:10) and a self-imposed no-Tauri-build rule.
This directive corrects the sequence: INTEGRATION FIRST now, while
the user is awake to supervise. User standing authorization: full
machine access, PM decides without waiting (00:18), backend may be
touched where genuinely required+logged (01:24).

Everything from v27 standby state carries over: gpui-app builds green
on nightly (its own pin; root 1.95.0 untouched), release+debug binaries
proven, bridge client mock-tested with DummyAdapter fallback, counts
FULL 49/54 PARTIAL 4 PLACEHOLDER 1.

## Order

1. LIGHTEST LIVE BACKEND PATH (investigate first, timebox 20 min):
   read src-tauri/src/main.rs + sys/cli_server.rs (read-only) and
   AGENTS.md commands. Determine the lightest way to run the real
   bridge server the gpui-app client speaks to:
   - if a standalone CLI/server binary or cargo target exists
     (e.g. the `compresso` CLI or an mcp/cli mode), build/run THAT
     (gentle: CARGO_BUILD_JOBS=2, nice, local-libs RUSTFLAGS as needed);
   - else full `pnpm tauri:dev` (dev identifier per AGENTS.md),
     logged with progress checkpoints every build stage.
   Record: exact command, socket path, hello handshake evidence.
   Do NOT touch the running kiosk dashboard or user apps beyond the
   dev instance this spawns (dev identifier/data dir per bridge.rs).
2. LIVE READ PATH: gpui-app bridge against the live socket —
   Settings switches show REAL values, Queue shows REAL history/
   queue data (or empty-with-live-label if genuinely empty).
   Screenshot 89-live-settings.png + 90-live-queue.png, labeled live.
3. LIVE WRITE PATH: one reversible settings write + one queue action
   (pause/resume/clear on a dummy entry) through the bridge against
   the live backend; verify by re-reading. Log before/after values.
4. END-TO-END COMPRESS: compress ONE small real file through the
   GPUI UI path (generate a 1s test clip with bundled ffmpeg into
   /tmp, or reuse an existing tiny sample) via bridge/backend;
   verify output file exists + ffprobe it. If the existing CLI
   surface lacks a compress message, ADDITIVE backend command is
   authorized under the 01:24 rule — BEFORE-notice in progress.md
   + pm-ledger.md with justification, then gh compile evidence
   (cargo-gc check), then the live run. Screenshot 91-live-compress.png.
5. Report v28: live-vs-mock evidence table per operation, backend
   diff inventory (justified additions only), remaining gaps to a
   functional replacement (audio output, hayro live is item 2/4
   already exercised if step 2-4 required the backend running,
   packaging/platform shell), updated counts ONLY if evidence changed.

Rules: one gentle build at a time (jobs=2, nice, pauses), Linux-only,
no commits/installs (rustup nightly gpui-app pin already in place;
no new toolchains), no sudo/apt, no deletions, sound stays muted
until user says unmute (backend/GUI sounds from the dev run: keep
system mute as-is), timestamped checkpoints in progress.md +
pm-ledger.md, per distinct error max 2 fixes then log + move on.
PM audits every 15 min; user is awake supervising.
