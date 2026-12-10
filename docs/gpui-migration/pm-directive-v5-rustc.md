# PM DIRECTIVE v5 — 2026-12-10 ~01:01 (Legion Bot, project lead)

Situation on worker resume: the nightly rustup install (Attempt B,
started 00:19:37) was stuck at ~20-35 KB/s single-connection through
the Fastly CDN (TCP cwnd=4 at ~92ms RTT). PM decision: stop waiting.

PM has ALREADY done, verified:
- Downloaded rustc-nightly-x86_64-unknown-linux-gnu.tar.xz (84,435,956
  bytes) via 16 parallel range requests in 311s.
- sha256 = 7e686385ca0c23bd75c9017c76158a145c7a0ae5f61e71e6e73727abab18a7aa
  — matches the official manifest xz_hash exactly.
- File at /tmp/opencode/rustc-nightly.tar.xz.
- cargo + rust-std nightly components already installed by rustup
  (~/.rustup/toolchains/nightly-x86_64-unknown-linux-gnu has bin/cargo
  and lib/rustlib std). Only rustc was missing.

PM is NOW: killing the rustup install (its partial rustc download is
superseded — do NOT restart `rustup toolchain install nightly`), then
extracting the verified tarball with:
  tar -xJf /tmp/opencode/rustc-nightly.tar.xz \
    -C ~/.rustup/toolchains/nightly-x86_64-unknown-linux-gnu \
    --strip-components=2
(tar layout verified: <top>/<rustc>/bin|lib|etc)

ON RESUME, worker:
1. Check bin/rustc exists in the nightly toolchain dir and
   `rustup run nightly rustc --version` succeeds. If extraction is
   still running/incomplete when you resume, WAIT and re-check (do not
   restart the download, do not run cargo check against a partial
   toolchain). If rustc binary is missing after extraction completed,
   re-extract from the verified tarball above — do not re-download.
2. Write gpui-app/rust-toolchain.toml with channel = "nightly" ONLY.
   Verify repo-root rust-toolchain.toml untouched (git diff).
3. Run the identical gentle cargo check:
   CARGO_BUILD_JOBS=2 nice -n 10 cargo check --manifest-path gpui-app/Cargo.toml
   (Attempt A gpui-fast trimmed features + debug-assertions=false stay.)
4. Record result with timestamp in progress.md AND pm-ledger.md.
   Then continue v4 step C (first-compile fixes) / after-screenshots.
Boundaries unchanged: no src-tauri/ or existing src/ changes, no
commits, no further installs, Linux-only (v3), sound stays muted.
