# GPUI migration — Phase 0 inventory

Generated from branch `5.0.0` before creating `gpu-migration`. Backend (Rust compression core) is out of scope and must not be modified.

## Components in src/components (by size, lines of TS/TSX)

| Component | Files | Lines |
|---|---:|---:|
| VideoPlayer | 1 | 652 |
| PdfViewer | 1 | 611 |
| OfficeViewer | 1 | 390 |
| Slider | 1 | 335 |
| AudioWaveform | 2 | 292 |
| Timeline | 2 | 235 |
| StepperInput | 1 | 195 |
| Icon | 2 | 147 |
| Modal | 2 | 141 |
| ColorPicker | 1 | 120 |
| ThemeSwitcher | 1 | 112 |
| GlidingToggle | 1 | 106 |
| Layout | 4 | 105 |
| DashedBorder | 1 | 93 |
| CodeBlock | 1 | 91 |
| SlidingPanels | 1 | 91 |
| AnimatedNumber | 1 | 85 |
| Switch | 1 | 79 |
| AnimatedLabel | 1 | 78 |
| InfoTooltip | 1 | 76 |
| UnitSwitch | 1 | 68 |
| ToggleSection | 1 | 66 |
| ImpactPop | 1 | 60 |
| ShortcutHint | 1 | 59 |
| Button | 1 | 58 |
| Image | 1 | 52 |
| Select | 1 | 52 |
| ErrorBoundary | 1 | 50 |
| Drawer | 1 | 49 |
| Dropdown | 1 | 49 |
| Title | 1 | 40 |
| Tabs | 1 | 35 |
| TextInput | 1 | 35 |
| Popover | 1 | 34 |
| SettingLink | 1 | 34 |
| Markdown | 1 | 33 |
| NumberInput | 1 | 31 |
| Toast | 1 | 30 |
| Card | 1 | 28 |
| AutoComplete | 1 | 25 |
| Tooltip | 1 | 24 |
| Divider | 1 | 22 |
| TextArea | 1 | 22 |
| Progress | 1 | 20 |
| ScrollShadow | 1 | 17 |
| CompareSlider | 1 | 14 |
| ImageViewer | 1 | 13 |
| Accordion | 1 | 12 |
| Badge | 1 | 12 |
| Checkbox | 1 | 12 |
| Code | 1 | 12 |
| DatePicker | 1 | 12 |
| Spinner | 1 | 12 |
| Link | 1 | 10 |

Total component folders: 54. Files importing @heroui/react: 62. Files importing framer-motion: 49.

## Files using framer-motion

- src/components/AnimatedLabel/index.tsx
- src/components/AnimatedNumber/index.tsx
- src/components/AudioWaveform/index.tsx
- src/components/GlidingToggle/index.tsx
- src/components/ImpactPop/index.tsx
- src/components/Modal/modal.animation.ts
- src/components/ShortcutHint/index.tsx
- src/components/SlidingPanels/index.tsx
- src/components/UnitSwitch/index.tsx
- src/routes/(root)/index.tsx
- src/routes/(root)/ui/CustomizeMediaOnBatchActions.tsx
- src/routes/(root)/ui/DragAndDropFiles.tsx
- src/routes/(root)/ui/ImageInfo.tsx
- src/routes/(root)/ui/MediaConfig.tsx
- src/routes/(root)/ui/MediaThumbnail.tsx
- src/routes/(root)/ui/OutputOptions.tsx
- src/routes/(root)/ui/OutputSizeSummary.tsx
- src/routes/(root)/ui/PreviewBatchMedia.tsx
- src/routes/(root)/ui/PreviewClips.tsx
- src/routes/(root)/ui/PreviewDocumentPages.tsx
- src/routes/(root)/ui/PreviewSingleMedia.tsx
- src/routes/(root)/ui/StartCompression.tsx
- src/routes/(root)/ui/VideoInfo.tsx
- src/routes/(root)/ui/app-settings/Presets.tsx
- src/routes/(root)/ui/app-settings/SettingsLayout.tsx
- src/routes/(root)/ui/output-settings/PresetSelector.tsx
- src/routes/(root)/ui/output-settings/document-settings/document/CompressionQuality.tsx
- src/routes/(root)/ui/output-settings/document-settings/document/PageSelection.tsx
- src/routes/(root)/ui/output-settings/document-settings/others/Metadata.tsx
- src/routes/(root)/ui/output-settings/image-settings/image/CompressionQuality.tsx
- src/routes/(root)/ui/output-settings/image-settings/image/Dimensions.tsx
- src/routes/(root)/ui/output-settings/image-settings/image/SvgConfig.tsx
- src/routes/(root)/ui/output-settings/video-settings/audio/AudioBitrate.tsx
- src/routes/(root)/ui/output-settings/video-settings/audio/AudioChannels.tsx
- src/routes/(root)/ui/output-settings/video-settings/audio/AudioCodec.tsx
- src/routes/(root)/ui/output-settings/video-settings/audio/AudioTracks.tsx
- src/routes/(root)/ui/output-settings/video-settings/others/Metadata.tsx
- src/routes/(root)/ui/output-settings/video-settings/others/Subtitles.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/Clips.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/CompressionPreset.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/CustomThumbnail.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/Dimensions.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/FPS.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/Speed.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/VideoCodec.tsx
- src/routes/webviews/tray/index.tsx
- src/ui/DropZoneIsland/index.tsx
- src/ui/ToolsPreparation/index.tsx
- src/utils/animation.ts

## Files importing @heroui/react

- src/components/Accordion/index.tsx
- src/components/AutoComplete/index.tsx
- src/components/Badge/index.tsx
- src/components/Button/index.tsx
- src/components/Card/index.tsx
- src/components/Checkbox/index.tsx
- src/components/Code/index.tsx
- src/components/ColorPicker/index.tsx
- src/components/DatePicker/index.tsx
- src/components/Divider/index.tsx
- src/components/Dropdown/index.tsx
- src/components/Image/index.tsx
- src/components/Link/index.tsx
- src/components/Modal/index.tsx
- src/components/NumberInput/index.tsx
- src/components/Popover/index.tsx
- src/components/Progress/index.tsx
- src/components/ScrollShadow/index.tsx
- src/components/Select/index.tsx
- src/components/ShortcutHint/index.tsx
- src/components/Spinner/index.tsx
- src/components/Switch/index.tsx
- src/components/Tabs/index.tsx
- src/components/TextArea/index.tsx
- src/components/TextInput/index.tsx
- src/components/Tooltip/index.tsx
- src/providers/UIProvider.tsx
- src/routes/(root)/ui/CustomizeMediaOnBatchActions.tsx
- src/routes/(root)/ui/DocumentInfo.tsx
- src/routes/(root)/ui/ExitMedia.tsx
- src/routes/(root)/ui/ExportContractButton.tsx
- src/routes/(root)/ui/ImageInfo.tsx
- src/routes/(root)/ui/MediaConfig.tsx
- src/routes/(root)/ui/PreviewClips.tsx
- src/routes/(root)/ui/VideoInfo.tsx
- src/routes/(root)/ui/app-settings/CommandLine.tsx
- src/routes/(root)/ui/app-settings/General.tsx
- src/routes/(root)/ui/app-settings/Output.tsx
- src/routes/(root)/ui/app-settings/PresetChoiceSelect.tsx
- src/routes/(root)/ui/app-settings/PresetOutputFields.tsx
- src/routes/(root)/ui/app-settings/Presets.tsx
- src/routes/(root)/ui/output-settings/-index.tsx
- src/routes/(root)/ui/output-settings/PresetSelector.tsx
- src/routes/(root)/ui/output-settings/document-settings/-index.tsx
- src/routes/(root)/ui/output-settings/document-settings/document/Extension.tsx
- src/routes/(root)/ui/output-settings/document-settings/document/ImageDpi.tsx
- src/routes/(root)/ui/output-settings/document-settings/document/MergePdfs.tsx
- src/routes/(root)/ui/output-settings/document-settings/document/PageSelection.tsx
- src/routes/(root)/ui/output-settings/image-settings/-index.tsx
- src/routes/(root)/ui/output-settings/image-settings/image/Extension.tsx
- src/routes/(root)/ui/output-settings/video-settings/-index.tsx
- src/routes/(root)/ui/output-settings/video-settings/audio/AudioBitrate.tsx
- src/routes/(root)/ui/output-settings/video-settings/audio/AudioChannels.tsx
- src/routes/(root)/ui/output-settings/video-settings/audio/AudioCodec.tsx
- src/routes/(root)/ui/output-settings/video-settings/audio/AudioTracks.tsx
- src/routes/(root)/ui/output-settings/video-settings/others/Subtitles.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/BatchResolution.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/Extension.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/FPS.tsx
- src/routes/(root)/ui/output-settings/video-settings/video/VideoCodec.tsx
- src/ui/Dialogs/AlertDialog.tsx
- src/ui/VideoTrimmerTimeline/index.tsx

## Backend command surface (spec only — do not modify)

Frontend wrappers in src/tauri/commands/:

- src/tauri/commands/app.ts
- src/tauri/commands/cli.ts
- src/tauri/commands/compression.ts
- src/tauri/commands/coreState.ts
- src/tauri/commands/cpu.ts
- src/tauri/commands/document.ts
- src/tauri/commands/dropQueue.ts
- src/tauri/commands/ffmpeg.ts
- src/tauri/commands/ffprobe.ts
- src/tauri/commands/fs.ts
- src/tauri/commands/hardwareEncoder.ts
- src/tauri/commands/history.ts
- src/tauri/commands/image.ts
- src/tauri/commands/media.ts
- src/tauri/commands/presets.ts
- src/tauri/commands/session.ts
- src/tauri/commands/sound.ts
- src/tauri/commands/tray.ts
- src/tauri/commands/updater.ts
- src/tauri/commands/watchedFolders.ts
- src/tauri/commands/waveform.ts
- src/tauri/commands/window.ts

Rust side in src-tauri/src/tauri_commands/:

- src-tauri/src/tauri_commands/app.rs
- src-tauri/src/tauri_commands/compression_status.rs
- src-tauri/src/tauri_commands/core_state.rs
- src-tauri/src/tauri_commands/dock.rs
- src-tauri/src/tauri_commands/document.rs
- src-tauri/src/tauri_commands/drop_queue.rs
- src-tauri/src/tauri_commands/ffmpeg.rs
- src-tauri/src/tauri_commands/ffprobe.rs
- src-tauri/src/tauri_commands/file_manager.rs
- src-tauri/src/tauri_commands/fs.rs
- src-tauri/src/tauri_commands/hardware_encoder.rs
- src-tauri/src/tauri_commands/image.rs
- src-tauri/src/tauri_commands/media.rs
- src-tauri/src/tauri_commands/mod.rs
- src-tauri/src/tauri_commands/server.rs
- src-tauri/src/tauri_commands/sound.rs
- src-tauri/src/tauri_commands/tray.rs
- src-tauri/src/tauri_commands/updater.rs
- src-tauri/src/tauri_commands/window.rs

## Complexity notes

- Hardest: VideoPlayer + Timeline + AudioWaveform cluster (no GPUI video/timeline equivalent; frame decoding + seek/audio sync must be rebuilt).

- Hard: PdfViewer (pdfjs-dist), OfficeViewer (web document rendering) — no GPUI Kit drop-in; do last or open externally initially.

- Medium: Slider, StepperInput, image crop/zoom/compare interactions.

- Everything else (buttons, lists, forms, dialogs, tabs, settings, queue screens) maps to GPUI Kit primitives.


## Chosen base
GPUI Kit `gpui-component` styled layer, themed to compressO; drop to `gpui-base`/raw GPUI only inside Timeline/Video/AudioWaveform. Skip `gpui-shell`.

