# PM DIRECTIVE v4 — 2026-12-10 00:18 (Legion Bot, project lead)

User correction received: do NOT wait for the user. When there is an
error, the PM decides. This directive overrides the overnight-task
"no installs" constraint ONLY as specified below. All other boundaries
stand: no changes under src-tauri/ or existing React src/, new work
only in gpui-app/ + docs/gpui-migration/, no commits/push, no sudo/apt,
no deletions, workload rules unchanged (one build at a time,
CARGO_BUILD_JOBS=2, nice -n 10, pauses, checkpoint progress.md +
pm-ledger.md after every attempt with timestamps).

## Blocker being decided

gpui-kit 0.13.0's default `gpui-pre` backend (0.3.16) does not compile
on stable rustc 1.95.0: unconditional unstable `drop_guard`
(rust#144426) in gpui-pre/src/app.rs. Attempt 1 (debug_assertions fix)
and attempt 2 both documented in progress.md.

## Decision ladder — try in order, stop only when one compiles

### A. GPUI Fast backend + trimmed features (FIRST, no install)
Read the local gpui-kit 0.13.0 Cargo.toml in the cargo registry source
to confirm exact feature names. Switch gpui-app to:
`gpui-kit = { version = "0.13", default-features = false, features = ["gpui-fast", "component", "assets", "x11"] }`
(adjust x11/feature list only if reading the local Cargo.toml proves a
name wrong — record the change). Keep `[profile.dev]
debug-assertions = false`. Run the identical gentle `cargo check`.
GPUI Fast is Longbridge's own backend intended to build without the
unstable gpui-pre snapshot; if it compiles on 1.95.0, this is the
permanent tonight path and the dependency tree should shrink too.

### B. Nightly toolchain for gpui-app ONLY (if A fails on unstable features)
- `rustup toolchain install nightly --profile minimal` (user-local
  rustup; this is the ONE install the PM authorizes tonight).
- Add `gpui-app/rust-toolchain.toml` with `channel = "nightly"`.
  Do NOT touch the repo-root rust-toolchain.toml (1.95.0 for src-tauri
  stays exactly as pinned). Verify with `git diff --stat` that the
  root pin is untouched.
- Re-run the same gentle `cargo check` (path ~/.cargo/bin/rustup will
  select nightly automatically inside gpui-app/).

### C. First-compile fixes (after A or B compiles the dependencies)
Expect blind-written API errors in gpui-app/src/*.rs. Fix them
iteratively from the local registry sources (docs.rs/local source is
truth, not memory). PM rule change for this phase: the two-failure
stop now applies per distinct error, not globally — fix, recheck,
checkpoint each attempt with timestamp + exact error in progress.md.
Stop only if the SAME error survives two different fixes.

## After first green compile

1. `cargo check` exit 0 recorded with timestamp in progress.md AND
   pm-ledger.md. M1 gets credited ONLY then.
2. Build/run the window headlessly as far as possible and take AFTER
   screenshots on DISPLAY=:0 into docs/gpui-migration/screens/after/
   (wake display with xset dpms force on / xdotool as needed; sound is
   muted machine-wide tonight, keep it muted).
3. Continue milestones in order (component proof already written —
   verify it renders; main screen; settings; queue). Linux-only (v3)
   still applies. Timeline/Video/PDF/Office still last.
4. Morning report updated: toolchain decision + evidence, compile
   status, screenshot paths, remaining first-compile fixes.

## Reporting

Append to pm-ledger.md (PM will audit at 01:10 and 07:00):
timestamp, attempt letter (A/B/C), exact command, result, elapsed.
Do not wait for the user at any point. If A and B both fail, write the
blocker with both exact errors and stop — that is a legitimate PM
outcome, not a question for the user.
