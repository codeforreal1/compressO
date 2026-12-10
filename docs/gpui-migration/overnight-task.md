# Overnight GPUI migration task

You are working in /home/niraj/Documents/compressO on branch `gpu-migration`
(created from `5.0.0`). The user is asleep; work autonomously until the
morning milestone below is usable, then stop and write the morning report.
Do not ask questions.

## Hard boundaries

- Do NOT modify anything under `src-tauri/` (backend) or the existing React
  app under `src/`. New work goes in a NEW top-level `gpui-app/` crate and
  in `docs/gpui-migration/`.
- Do NOT touch the compression engines, sidecars, queues, history, tray,
  updater, or any Rust core logic. The Tauri command names in
  `src/tauri/commands/` and `src-tauri/src/tauri_commands/` are a READ-ONLY
  spec for a future adapter trait; do not edit them.
- No git commits, no push, no branch switching. Leave changes in the
  working tree on `gpu-migration`.
- No apt/system installs, no sudo, no deleting files.
- Cargo dependencies from crates.io are allowed only inside
  `gpui-app/Cargo.toml` (gpui-kit). Nothing else gets installed.

## Base choice (already researched)

Use GPUI Kit: dependency `gpui-kit = "0.13"` (the `gpui-component` styled
layer, which also re-exports GPUI and `gpui-base`). Drop down to
`gpui-base`/raw GPUI elements only where a styled component cannot do the
job. Do NOT use `gpui-shell`. Read docs/gpui-migration/phase0-inventory.md
first. Rust: cargo is at ~/.cargo/bin/cargo; toolchain is pinned 1.95.0 by
rust-toolchain.toml. Export PATH="$HOME/.cargo/bin:$PATH" in every shell
command.

## Workload rules (keep the machine gentle overnight)

This machine has a spinning HDD — disk I/O is the bottleneck, not CPU.

- ONE build at a time. Never run cargo builds in parallel, and never run
  cargo and pnpm/node builds at the same time.
- Limit parallelism: `CARGO_BUILD_JOBS=2` for every cargo command.
- Run builds at low priority: prefix with `nice -n 10`.
- Between builds, pause briefly (sleep 20) so the disk can settle.
- Never `cargo clean`. The gpui-app/target directory may grow; disk space
  is plentiful (~830 GB free).
- After each finished build, check `uptime` and the CPU/temp summary if
  quickly available; if load average climbs above ~6, wait 120s before
  the next build.
- If the same build error fails twice, STOP retrying that step, write the
  exact error into progress.md, and move to the next independent step.
- Update docs/gpui-migration/progress.md after EVERY milestone (what was
  done, exact commands run, results, blockers). The morning report is
  judged from this file.

## Milestones, in order

1. Spike crate: create `gpui-app/` (binary crate, edition 2021) depending
   on `gpui-kit = "0.13"`. README in gpui-app/ explaining it is the GPUI
   migration spike, separate from src-tauri. Get `cargo check` passing
   with CARGO_BUILD_JOBS=2. If system libraries are missing, document the
   exact missing libs in progress.md and continue with milestones that do
   not need a full compile (code written, check deferred).
2. Hello window: minimal GPUI Kit window using gpui_kit::init and
   open_window patterns from the gpui-kit README/docs, dark theme, a
   Label, a primary Button, a TextInput, a Switch, and a progress bar —
   i.e. prove Button/Input/Switch/Progress from gpui-component render.
   Keep any platform code Linux-guarded where needed.
3. Theme module: a `theme` module in gpui-app mapping compressO's current
   dark palette/radius/spacing (look at tailwind.config.ts and existing
   theme usage read-only) onto GPUI Kit Theme/ThemeColor as far as the API
   allows. Document what could not be matched.
4. Component proof page: one screen inside the spike window assembling,
   bottom-up: Button variants, Checkbox, Switch, Slider, Select/
   Combobox, Dialog opener, Tabs, a virtualized List with ~1000 dummy
   rows, Notification/Toast trigger. This is the "component level" proof.
5. Main screen skeleton: recreate the layout shape of compressO's main
   compression screen (read the React routes read-only) using only
   gpui-component primitives: dropzone area (DashedBorder-style), file
   list, format/quality controls, Compress button. Dummy data only; a
   clearly-marked `adapter` trait stub mirroring Tauri command names,
   with NO backend calls.
6. Morning report: finish progress.md with: milestone status table,
   build results, blockers, what is usable this morning, and the exact
   next steps (Timeline/VideoPlayer/PdfViewer/OfficeViewer plan).

Stop after milestone 6 or after two repeated failures on the same step.
Do not start the Timeline/VideoPlayer work tonight.
