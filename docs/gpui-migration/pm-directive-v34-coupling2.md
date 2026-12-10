# PM DIRECTIVE v34 — COUPLING STAGE 2 (event sink + constructors) — 2026-12-10 11:31 (Legion Bot, project lead, PM audit)

v33 (steered coupling work) verified complete by PM: new
core/host.rs Resolver trait + Tauri/plain hosts (init_tauri_host in
main.rs), resolver-first paths across session/settings/presets/
hardware_encoder/waveform/tool_bundle/history/output_registry/
cli_settings/cli_server socket/cli_ops hayro cache/fs/logging.
Gates: make rust.check EXIT 0 (attempt2; attempt1 waveform owned-
handle error fixed), 2 new unit tests PASS, make rust.build EXIT 0,
gpui-app build EXIT 0, LIVE e2e re-verified on rebuilt binary
(--background + bridge compress -> h264 320x180+AAC 25202B byte-
identical to v28, history 22->23; first attempt raced tool prep,
logged). Remaining coupling documented not faked: Events/State/
plugins/session-emit, FFMPEG/FFPROBE/ImageCompressor AppHandle
constructors + session AppHandle plumbing. Backend diff 15 files
src (+schema generated), each justified in progress.md table.

You stopped for PM audit — decision: CONTINUE with stage 2, the
exact next trait step you documented. User awake, loop until user
intervenes. GUI only, core algorithms/behaviour unchanged.

Order (gate each, timestamped checkpoints progress.md + ledger):

1. EVENT SINK TRAIT: introduce an injected event-sink trait in
   core/host.rs (or a sibling module): Tauri impl forwards to
   AppHandle.emit (identical event names/payloads), plain impl
   forwards to socket/no-op+counters for CLI/GPUI hosts. Replace
   Emitter/AppHandle emit call sites in core (session/image/
   document/ffmpeg/media_process as inventoried) with the sink
   from the host struct — no event name/payload changes.
2. CONSTRUCTOR PARAMETERIZATION: FFMPEG/FFPROBE/ImageCompressor
   constructors take resolver+sink (host struct) instead of, or in
   addition to with Tauri constructors delegating, AppHandle;
   session AppHandle plumbing (store_path/write/load/protected/
   asset-allow) parameterize by host, Tauri asset-scope calls stay
   only in the Tauri impl branch. Keep every existing signature
   working for the Tauri shell via delegating wrappers.
3. PLUGIN/SHELL INVENTORY (document only, no removal): classify
   fs scopes, dialog, log plugin, os, updater, asset protocol,
   preview server as GPUI-host-needed / Tauri-shell-only /
   drop-at-cutover, with file:line evidence in progress.md.
4. GATES: make rust.check EXIT 0 (1.95, jobs=2 nice), new plain-host
   unit tests (constructors+sink without Tauri), make rust.build
   EXIT 0, gpui-app build+tests green, LIVE e2e re-verify:
   --background rebuilt backend + bridge compress of the tiny
   sample -> output ffprobe-valid, history increments, byte-size
   compared to v28/v33 baseline (25202B; differences explained).
5. Report v34: coupling inventory v2 (resolved / remaining with
   exact refs), backend diff table per file with justification,
   counts unchanged unless evidence changed a classification.

Rules: one gentle build at a time, Linux-only, no Tauri GUI build
(cargo-gc check/build of backend as in v33 gates), no commits/
installs/deletes/sudo, sound muted, per distinct error max 2 fixes
then log + move on. Preview stays OFF.
