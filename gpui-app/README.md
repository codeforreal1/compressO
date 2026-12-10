# CompressO GPUI spike (`compresso-gpui-spike`)

This is the **GPUI migration spike** for CompressO: a brand-new, standalone
Rust binary crate that prototypes the existing React + Tauri UI on
[GPUI Kit](https://gpui-kit.com) (`gpui-kit = "0.13"`, i.e. the
`gpui-component` styled layer, which re-exports GPUI and `gpui-base`).

It is deliberately **separate from `src-tauri/`**:

- No code from the Tauri backend is modified, linked, or called. The Tauri
  command names in `src/tauri/commands/` are a read-only spec for the
  `adapter` trait stub in `src/adapter.rs`; there are **no backend calls**.
- The existing React app under `src/` is also untouched. This crate only
  reads its theme (`tailwind.config.ts`, `src/global.css`) and layout shape
  (`src/routes/(root)/`) as reference.
- The only dependency is `gpui-kit`. Everything else is dummy in-memory data.

## Run / check (verified working 2026-12-10 01:21, exit 0)

Toolchain: this crate pins **nightly** (`rust-toolchain.toml` in this
directory only — the repo-root 1.95.0 pin for `src-tauri` is untouched).
gpui-kit 0.13 backends (gpui-pre *and* gpui-fast) use unstable
`drop_guard` (rust#144426), unavailable on stable 1.95.0, so stable
cannot compile either backend. Features are trimmed:
`gpui-kit = { version = "0.13", default-features = false, features =
["gpui-fast", "component", "assets", "x11"] }`, and
`[profile.dev] debug-assertions = false` is kept.

Link note (this machine): `libxkbcommon-x11.so` dev symlink is absent
(runtime `.so.0` only). `local-libs/` holds symlinks to the system
runtime libraries; builds need:

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cd gpui-app   # cwd matters: rustup proxy selects this crate's nightly pin
CARGO_BUILD_JOBS=2 nice -n 10 cargo check
RUSTFLAGS="-L $PWD/local-libs" CARGO_BUILD_JOBS=2 nice -n 10 cargo build
RUSTFLAGS="-L $PWD/local-libs" CARGO_BUILD_JOBS=2 nice -n 10 cargo run
```

First window paint can take ~1 min on a cold HDD (fontconfig/Vulkan
init); the window has no title and covers the screen on this display.
Screenshots proving all five tabs + interactions:
`../docs/gpui-migration/screens/after/01-main.png` …
`07-dialog-open.png`. Full evidence chain (Attempts A/B + C1–C3):
`../docs/gpui-migration/progress.md`.

## Layout

| File | Purpose |
| --- | --- |
| `src/main.rs` | App entry: `gpui_kit::application().with_assets(...).run(...)`, window wiring, screen tabs |
| `src/theme.rs` | CompressO dark palette/radius/spacing mapped onto GPUI Kit `Theme` |
| `src/adapter.rs` | `CompressoAdapter` trait stub mirroring Tauri command names (no calls) |
| `src/i18n.rs` | English strings by key, copied from `src/i18n/locales/en.json` (read-only) |
| `src/screens.rs` | Main compression screen skeleton + dummy media list |
| `src/components.rs` | Component proof page (Button/Checkbox/Switch/Slider/Select/Dialog/Tabs/List/Notification) |
| `src/settings.rs` | Settings + presets strip skeleton |
| `src/queue.rs` | Drop-queue / history list skeleton |
| `src/timeline.rs` | Timeline canvas spike (dummy rows/blocks/playhead) — see docs plan |

Progress, blockers and the morning report live in
`../docs/gpui-migration/progress.md`.
