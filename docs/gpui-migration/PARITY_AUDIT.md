# CompressO 5.0 release parity review

Reviewed commit `e851463f`. The comparison uses `src/` for UI behavior, `src-tauri/` for backend and CLI behavior, and the then-separate GPUI workspace for the replacement. The upgrade baseline is the published `4.3.0` tag. The historical desktop sources are available at `cd296f77`.

**Recommendation — hold publication for three checks.** Existing users need their settings and presets, a safe way to close the window during compression, and protection against clearing files still in use. The original findings below refer to the reviewed commit. Implementation updates describe the fixes and remaining verification. No installed user profile was modified.

## 1. Preserve existing users’ settings and presets

**Implementation update.** The [native migration](../../src/core/ui_migration.rs) now runs in [startup preparation](../../src/app/preparation.rs) before services start. It reads v1 presets and v2 contracts, fills missing files independently, backs up the CLI snapshot, and marks completion independently of tool extraction. The [Mac smoke test](../../scripts/test-gpui-mac.mjs) now seeds WebStorage directly. The findings below describe the original baseline. Packaged upgrades on all supported systems remain a release check.

**Confirmed migration path.** Commit `a4821d2a` added the Tauri [startup hook](https://github.com/codeforreal1/compressO/blob/cd296f770786d94aaca900bc35e35bb88c054bc3/src/routes/__root.tsx#L58). It [extracts settings and presets](https://github.com/codeforreal1/compressO/blob/cd296f770786d94aaca900bc35e35bb88c054bc3/src/hooks/useCoreStateSync.ts#L173) from the WebView stores and [sends both to Rust](https://github.com/codeforreal1/compressO/blob/cd296f770786d94aaca900bc35e35bb88c054bc3/src-tauri/src/tauri_commands/core_state.rs#L25). Each JSON file is created only if absent. Existing files take precedence independently. That commit is absent from `refs/tags/4.3.0`. A direct upgrade to GPUI skips this React hook. Test both an already-migrated profile and a direct upgrade.

In tag `4.3.0`, `src/stores/presetsStore.ts` writes v2 contracts to WebView localStorage and can also read legacy v1 presets. The settings store uses localStorage too. The CLI has a separate snapshot. The current Tauri branch includes [settings migration](https://github.com/codeforreal1/compressO/blob/cd296f770786d94aaca900bc35e35bb88c054bc3/src-tauri/src/core/settings.rs#L310) and [preset migration](https://github.com/codeforreal1/compressO/blob/cd296f770786d94aaca900bc35e35bb88c054bc3/src-tauri/src/core/presets.rs#L148).

GPUI’s [WebView importer](../../src/core/ui_migration.rs#L17) reads five appearance and language keys. The native [settings](../../src/core/settings.rs#L210) and [preset](../../src/core/presets.rs#L263) loaders can return defaults when the new files are absent. The [CLI snapshot loader](../../src/sys/cli_settings.rs#L25) can read older CLI state. A [settings save](../../src/ui/settings_dialog/mod.rs#L429) can [rebuild that snapshot](../../src/sys/cli_settings.rs#L74) from the new settings and presets. This can leave the UI on defaults and replace the CLI copy. The original WebView data may still exist. The [macOS smoke test](../../scripts/test-gpui-mac.mjs#L65) supplies native JSON files in advance, bypassing this case.

**Release test.** Use isolated copies of actual 4.3.0 profiles on each OS. Include a named preset, default IDs, a custom destination, a watched folder and a non-default preference. Upgrade once via GUI launch and once via CLI launch. Check the UI, CLI, MCP, Drop Zone and watch rule before and after changing only the theme and restarting. Preserve any newer native state. If import fails, retain the old snapshot and provide recovery before writing defaults.

## 2. Preserve the job when the main window closes

**Implementation update.** [GPUI](../../src/app/mod.rs) keeps the live job and its save and history callbacks when the main window closes during compression. Reopening attaches the same entity to the new window. Without a background host, closing prompts for confirmation. Recovery lasts for the lifetime of the process.

**macOS debug smoke test.** In a disposable profile, a video finished with the window closed and saved after reopening. A two-video batch survived closing while paused, reopening, resuming and closing again before completion. Temporary test hooks drove the window actions and provided the save destination. The native picker and packaged builds still need manual checks.

**Original finding.** Tauri [registers and updates the session](https://github.com/codeforreal1/compressO/blob/cd296f770786d94aaca900bc35e35bb88c054bc3/src/routes/%28root%29/-session.ts#L67). GPUI starts batches from [video and audio](../../src/app/mod.rs#L3810), [image](../../src/app/image_screen.rs#L1074), [document](../../src/app/document_screen.rs#L912) and [batch](../../src/app/batch_screen.rs#L1231) screens. No callers of [start_main_session or update_main_session_state](../../src/core/session.rs#L477) were found in GPUI.

With a background host, [close](../../src/app/mod.rs#L1061) can proceed without confirmation. [Completion](../../src/core/session.rs#L1185) returns early without a matching session. The [host window lookup](../../src/core/host.rs#L46) always reports a window present. [Reattachment](../../src/app/mod.rs#L794) reimports existing input paths and does not explicitly restore result paths, edits or progress. Encoding may continue while the user loses access to the result.

**Release test.** Start a long job with manual saving, close to tray and reopen during encoding, then repeat after completion. Check pause, resume, cancel, edited settings, clips, split pages, failed items, save retry and exactly one history entry per intended record. Repeat with auto-save and with no tray host. If full recovery is deferred, require confirmation before allowing the window to discard active work.

## 3. Keep the cache, CLI and queue in sync with the main window

**Implementation update.** The main entity now publishes [status](../../src/core/compression_status.rs) while attached and detached. The tray, CLI, queue, quit prompts and [cache checks](../../src/sys/fs_ops.rs) use it. Both cleanup paths check for active work, imports, open media and unsaved results.

**macOS debug smoke test.** The CLI reported progress, pause, completion and unsaved output. An image queued from the CLI waited behind the paused batch and finished once the batch completed. Cleanup returned `busy` with media open and succeeded after clearing the selection and draining the queue.

**Original finding.** Tauri [publishes main-window state](https://github.com/codeforreal1/compressO/blob/cd296f770786d94aaca900bc35e35bb88c054bc3/src/routes/%28root%29/-compression-status.ts). GPUI’s [shared status](../../src/core/compression_status.rs#L33) begins idle. Its updates come from [session handling](../../src/core/session.rs#L320). No corresponding publication of open media and unsaved results from the GPUI screens was found.

The [cache guard](../../src/sys/fs_ops.rs#L382) relies on those values and a separate queue check. [Clear cache](../../src/ui/settings_dialog/output.rs#L437) can then [delete cache contents recursively](../../src/core/paths.rs#L184). The [CLI](../../src/sys/cli_ops.rs#L296) and [queue runner](../../src/core/queue_runner.rs#L239) also consume this state. A stale idle value could permit cleanup, report incorrect status or start a queued job too soon.

**Release test.** With disposable media, verify cache clearing is blocked while media is open, encoding, paused, queued or awaiting save. Verify the output can subsequently be saved. Check CLI status throughout and confirm queued work waits as intended. After all media is removed and the queue is idle, cleanup should succeed.

## Other differences

| Area | Code comparison | Suggested priority |
| --- | --- | --- |
| Localization | [Settings](../../src/ui/settings_dialog), media info, timeline and save messages use shared locale keys. Both coverage checks pass in 16 locales. | Check long labels and runtime errors in translated builds. |
| History | [History](../../src/sys/history.rs) groups old clip IDs by job and records output counts and total bytes for new jobs. | Test an upgrade with a large history. |
| Metadata | The [audio and video editor](../../src/app/video_screen.rs) supports keeping, replacing and removing individual tags, including creation time in UTC. | Verify each action in the exported file and check that reverting a preset clears per-file edits. |
| Target size | The [progress caption](../../src/ui/components/compression_progress.rs) displayed quality estimates, bitrate limits and retry messages during instrumented macOS runs. | Check visual fit at different UI scales. |
| Image preview | The [GPUI image screen](../../src/app/image_screen.rs#L10) documents the fullscreen toggle as omitted. | Review whether zoom satisfies the release scope. |
| Diagnostics | [Logging](../../src/sys/logging.rs) records panics, native faults and unclean sessions. Rotation and retention have regression coverage. | Verify packaged Windows and Linux fault handling. |
| PDF saves | [Editor](../../src/app/document_screen.rs) and [queue](../../src/core/queue_runner.rs) retry pending pages while preserving saved files. | Test a write failure and retry on a removable drive. |
| Documentation | Updated the [installation guide](../../README.md) and [GPUI build guide](../../BUILDING.md). | Compare package names with the final draft assets. |

## Features present in source and remaining acceptance checks

- [ ] **Before beta** — Check the reported audio waveform rendering issue in audio files and videos with sound. Verify that peaks and quiet sections line up with playback after seeking and resizing the window.

Structural checks found no missing public field names in corresponding compression domain structs and the same 27 distinct Request variants referenced by both CLI servers. Matching field names and handlers alone cannot establish equivalent defaults, validation, serialization or output.

| Area | GPUI evidence | Exercise in the packaged candidate |
| --- | --- | --- |
| Video and audio | [Player](../../src/core/video_player.rs), [editor](../../src/app/video_screen.rs) and [Denoise Voice](VOICE_DENOISE.md) | Check portrait and cover-art MP4, resizing, seek, audio sync, trim, speed, GIF, clips and direct output preview. Cancel denoising during each stage. Check software fallback and Windows console flashes. |
| Images | [Image screen](../../src/app/image_screen.rs) and [encoding](../../src/core/image.rs) | Compare slider, alpha, HDR, metadata, rotation, target size and packaged codecs |
| PDF and Office | [Document screen](../../src/app/document_screen.rs) and [Office rendering](../../src/core/office_preview.rs) | Reverse ranges, rotate, split, merge, image export and native output. Output selection must stay unchanged when toggling an option. |
| Batch and saving | [Batch screen](../../src/app/batch_screen.rs) and [planning](../../src/core/planning.rs) | Mixed formats, per-item overrides, folder hierarchy, naming collisions, larger outputs, partial failure and retry |
| Presets and automation | [Contract](../../src/core/contract/mod.rs), [server](../../src/sys/cli_server.rs) and [shared CLI/MCP](../../cli) | Apply one saved preset per media family via every entry point. Compare format, output count, names, destination and history. Keep page edits specific to the file. |
| Desktop integration | [Tray](../../src/app/tray_window.rs), [watched folders](../../src/sys/watch_folders.rs) and [settings](../../src/ui/settings_dialog/mod.rs) | Fresh extraction, open-with, startup, scaling, shortcuts, tray close/reopen, watcher restart and avoiding output loops |
| Distribution | [Release workflow](../../.github/workflows/release-build.yml) | Test clean install and upgrade on macOS and Windows, plus advertised Linux artifacts including AppImage, DEB, RPM and Arch. Check CLI discovery, tools, launch and updater behavior for each supported path. |

Linux tray behavior depends on the desktop host. Linux tint is deliberately disabled and [clipboard watching is gated](../../src/ui/settings_dialog/drop_zone.rs#L140). Native playback replaces the WebKit-specific controls. Office rendering is approximate. Editing native Office files as if they were fixed PDF pages is outside this release scope.

## Original verification scope

For current results and outstanding release checks, see the [migration tracker](../../MIGRATION_TRACKER.md#50-beta-readiness).

This is a source review with local automated checks. Packaged side-by-side interaction, actual upgrade profiles, updater delivery and OS-specific behavior remain unverified in this pass.

- `cargo test --offline --locked --bin CompressO` — 221 passed, 0 failed, 9 ignored. Seven require matching image codecs, one requires the release tool archive and one exercises OS login registration.
- `node scripts/check-i18n.mjs` — 619 detected GPUI keys present across locales.
- `make i18n-check` — coverage and placeholders passed in all 16 locales.

## Follow-up verification for WebStorage migration

The GPUI suite after the migration change passed 228 tests with 9 ignored. Ten migration tests cover SQLite with WAL, WebView2 LevelDB updates and deletions, both preset formats, missing and pre-existing native stores, retry and the CLI snapshot. The key check now reports 622 GPUI keys.

The macOS debug build passed isolated foreground launch, relaunch with changed native settings, corrupted storage and recovery, and a CLI-first image compression using an imported preset. A temporary import of a copy of an existing macOS WebKit profile also succeeded. The LevelDB fixture ran on macOS. Native Windows and Linux upgrades and the packaged release smoke test are still pending.
