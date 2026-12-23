# Working on CompressO

CompressO is a native Rust desktop app using GPUI. The desktop workspace lives at the
repository root. Read README.md for the product, BUILDING.md for setup, CHANGELOG.md for
release notes and MIGRATION_TRACKER.md for open verification work. The Astro site in
`website/` has its own pnpm dependencies and deployment workflow.

## Commands

Use the toolchain selected by rust-toolchain.toml. Release scripts and checks use Node
from .node-version with built-in modules. Enable the repository checks with
`git config --local core.hooksPath .githooks`. Fix hook failures without bypassing them.

```sh
make dev
make gallery
make check
make test
make clippy
make i18n-check
node --test tests/test-dependency-sources.mjs tests/test-updater-assets.mjs
cargo test --locked --manifest-path scripts/verify-updater/Cargo.toml
```

Run the relevant checks and smoke-test changed interactions. For UI work check single
and batch editing, navigation, saving, cancellation and any affected automation paths.
Keep dev servers separate. Run the website with `pnpm --dir website dev`. Port 3002
belongs to the separate Iris project.

## Local worktrees

Use twig. From the main checkout run `git twig list`, then
`git twig new -b <branch> ../compressO-<slug> HEAD`. Never use `git worktree add`.
If twig is unavailable, stop and report it. Do not reuse another agent's checkout.
Only run `git twig remove <path>` after work is committed or merged and the checkout
is clean. Ask before removing another agent's worktree.

## Code map

- `src/main.rs` starts the native app. `src/app/` owns the media screens, editing,
  main window, preparation window, batch view and Drop Zone.
- `src/ui/` contains the shared components, settings, PDF viewer, player and timeline.
  Read sibling components before changing a screen. Reuse the existing visual system,
  theme, motion, components, icons, spinners and toasts. The gallery is development only.
- `src/core/` contains probes, contracts, planning, compression, tool preparation,
  queue and session state, settings, history and migration. `crates/dpdfnet/` runs voice denoising.
- `src/sys/` contains platform services, updating, the local CLI server and file operations.
  `crates/cli/` implements the command line and MCP clients. Keep the CLI, MCP, Drop Zone,
  watched folders and main window on the same contract and queue behavior.
- `src/core/ui_migration.rs` and its modules import existing 4.x data. Preserve the legacy
  storage paths and schema compatibility even after the desktop rewrite.
- `src/macos/` and `swift-library/` provide the native Apple bridges. Keep platform
  behavior conditional. Verify Windows and Linux behavior on their own platforms.

## Invariants

1. Translate every user-visible string using the helpers in `src/i18n.rs`. Update the
   English key and all 15 other JSON catalogs in `assets/locales/` together. Preserve
   interpolation and plural forms. Run `make i18n-check` and check layout and language
   changes including native menus.
2. Stay offline. Only the existing update check and download require network access.
   Never add telemetry, runtime tool downloads or remote assets.
3. Use bundled tools exclusively through `src/core/tools.rs`, `tool_bundle.rs` and the
   media process wrappers. Track child processes and stop them on cancellation or quit.
   Keep long work off the UI thread and clean up listeners. Use existing logging for
   diagnostics and localized toasts for users. Remove temporary debugging.
4. Skip attached pictures when selecting video streams. Use FFprobe `V:0` and FFmpeg
   `[0:V:0]`. Preserve intentional cover art handling for audio files.
5. Keep presets and defaults aligned with `src/core/contract/`. Keep per-file settings
   separate. Check changes in single mode, batch defaults, per-item overrides, JSON
   export and history restoration. Honor the user's chosen output format.
6. Never silently overwrite files. Resolve collisions safely and preserve dropped folder
   structure. Move originals to Trash only with explicit opt-in and after all required
   outputs are safely saved. Keep merge inputs, partial saves and retryable clips safe.
   Protect unsaved results when changing selections, reopening history and quitting.
7. Preserve queue and watch-folder safety. Wait for incoming files to settle, avoid
   reprocessing generated outputs and record correct history for each source.
8. Keep production `com.compresso.app` and development `com.compresso.dev` distinct.
   Do not change the production identifier or updater key.

## Packaging

The version comes from `[workspace.package]` in Cargo.toml. Update the workspace lockfile,
matching changelog section and release notes together. See .github/workflows/release-build.yml
and BUILDING.md for the platform matrix and build order. Keep release checks blocking and
test the unpublished draft installers before publishing.

Keep pinned binaries in `bin/` and matching offers in `tool-sources/` intact unless the
task explicitly concerns packaging. Do not hand-edit generated files under `target/`,
`binaries/`, `tool-bundle/`, `.toolchain-cache/`, generated Swift bridges or website build
output. Keep hashes, LICENSES/ and THIRD_PARTY_NOTICES.md current with bundled dependencies.
