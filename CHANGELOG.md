# Changelog

### 5.0.0

Features:

- **Linux packages** — Fedora and Arch Linux users can install CompressO and its CLI from RPM and Pacman packages. Updates to these installations go through the system package manager.
- **macOS** — The native menus follow your language and include window controls and Check for Updates. Menu-bar-only login and CLI jobs can start without opening the main window. The Mac app includes the CLI.
- **Document compression and presets (GPUI)** — Compress PDF, DOCX, PPTX and XLSX files in the editor, Drop Zone, watched folders, CLI and MCP. Keep the original format or export to PDF, PNG, JPG, JPEG, WebP or AVIF. Save quality, lossless mode, target size, DPI, grayscale and cleanup settings in a document preset.
- **Split into separate PDFs** — Save `settings.modify.split` in a document preset to export every page of each input as its own PDF. Choose quality or lossless mode. Use `--document-preset` in the CLI or `documentPreset` in MCP.
- **One-shot document exports** — Use `settings.modify.pages` and `settings.modify.rotate` to edit one rendered document, or `settings.merge` to combine documents into one PDF in input order. Custom metadata values remain one-shot.
- **PDF Page Tools**: Select page ranges, drag pages into a new order, rotate pages, and save the selection as one PDF, one PDF per page, or a merged PDF across a batch. Export pages as PNG, JPG, WebP or AVIF images, with page thumbnails and a read-only PDF viewer.
- **Document Metadata**: Edit a document's title, author, subject and keywords, and see its page count, page size, embedded images and PDF version in its info panel.
- **Central Rust `core` & True Headless CLI/MCP**: Presets (`presets.json`), domain settings (`settings.json`), watched folders, JSON Contract planning/validation, target-size math, naming templates, and queue execution now live centrally in the Rust `core` backend rather than inside a hidden WebView. Running `compresso` or `compresso mcp` while CompressO is closed spawns `--background` with **zero WebViews** (`WebKit` / `WebView2` / `WebKitGTK` are never loaded) and exits cleanly once idle.
- **CLI & MCP Settings Parity**: Read and update persistent CompressO domain settings directly from `compresso settings get [<key>]` / `compresso settings set <key>=<value>...` and MCP `get_settings` / `update_settings`.
- **Background Detach & Reattach (`active-session.json`)**: Closing the main window mid-compression tears down the WebView while `core` finishes encoding in the background. Reopening CompressO (via the Dock icon on macOS or relaunching on Windows/Linux) reattaches directly to the live session, or restores the completed Save / Compare / Clips view from `active-session.json` when Auto-Save is off. If detached work finishes while closed with unsaved outputs, the close confirmation offers **Quit** or **Open App**; trying to close after reopening prompts immediately (`Quit` / `Go Back`) without closing the window.
- **Unified Multi-Lane Background Queue**: Tray drops, watched folders, clipboard monitoring, and CLI/MCP compressions share Rust's 3-lane background runner (1 video, 1 audio, 1 image concurrently) with watched folders running headlessly even when the tray popover is closed.
- **History "Reopen With Same Settings"**: Compression history now records each run's JSON Contract snapshot so eligible entries in **Settings → History** can be reopened into the editor with their exact saved settings (showing a disabled button with tooltip when the original file is missing). **Reopen**, **Original**, and **Output** row actions use compact icon-only buttons.
- **Video & Image Watermarking**: Add image watermarks directly onto videos and images (except SVG output) with an interactive live preview editor — drag to reposition, drag corner handles to resize, and adjust size, opacity, and saturation across PNG, JPEG, WebP, SVG, AVIF, JXL, HEIC/HEIF, BMP, TIFF, and GIF watermarks. Videos also support animated anti-theft patterns (**Random Jump**, **Smooth Bounce**, **Corner Hop**, and **Flash / Pulse** with speed/interval, Start from center, and Randomize seed, automatically bounded within cropped/transformed frames and supporting animated GIF watermarks), a draggable crop-style active boundary frame (**Reset boundary** to restore full frame), and a multi-segment **Watermark** timeline track alongside **Trim** when both are enabled to show watermarks only in chosen time ranges. Images support static watermarks composited in full-color RGBA across raster, HDR, GIF, SVG-to-raster, and Target Size pipelines. Both `settings.video.watermark` and `settings.image.watermark` are supported as one-shot fields in CLI `--contract` and MCP `compress`.
- **Preview Audio Mute Toggle (`M`)**: Added a preview-only mute/unmute toggle button in the single-media preview header (and **`M`** keyboard shortcut) without changing compression output settings.
- **Trim `C` Split Shortcut**: Press `C` in the video trim timeline editor to split the segment at the current cursor position, with updated timeline control instructions across all 16 languages.
- **Compact Time Scrubber**: A pill-sized time scrubber appears over the video timeline when it is hovered or focused, in both the main video preview and the trim editor. Type a time, or drag either side of the rounded glass field to scrub with increasing speed the farther you drag. In trim, start and end fields for the selected track appear with it, and the Instructions button stays visible at the top right.

Enhancements:

- **Mutually Exclusive Preview Editors & Cleaner Trim Track**: Opening Watermark, Trim, or Transform/Crop now automatically closes any other active editor across Video, Image, Audio, and Document panels; removed redundant draggable start/end edge handles from the video trim track.
- **Seeking While Playing**: Clicking or dragging the trim timeline, scrubbing a time field, or typing a **Jump to** time now pauses the preview for the seek and resumes playback afterwards, so the video lands at the chosen time instead of being pulled back by playback progress.
- **Compact Timelines**: The preview player's timeline uses a shorter ruler and waveform row, and the trim editor's timeline is shorter too, with the same horizontal scale. Scrubbing stays as precise while both take less vertical space.
- **Linux Video Previews**: When video previews are off, the main preview area no longer shows a time scrubber for a video that cannot play. The trim editor keeps its timeline and scrubber, since trimming still works without video playback.
- **Target Size Results**: When a target size could not be reached, the reason now shows in a warning icon beside the output size instead of a line of text under the result.
- **Batch Tabs Follow the Batch**: A batch shows the filter tabs and the batch settings only for the kinds of media it holds, and hides the tabs when there is only one kind.
- **Office Document Previews**: Word, PowerPoint and Excel previews stay light in both app themes, so spreadsheet cells and text stay readable. Spreadsheet previews hide the formula bar, and the preview controls are translated in all 16 languages.
- **PDF Page Preview Polish**: Page and clip cards and the Modify Pages panel use the app's glass hairline edge, strengthened over the tinted window in either theme, and the page shown in the PDF preview is marked with a small dot under its number instead of a boxed number.
- **Faster Batch Import, Encoding & Target Size**:
  - Consolidated video/audio import probing into a single `ffprobe` pass (`inspect_video_for_import`) paired with bounded-concurrency batch loading (`4` workers), cached parallel hardware-encoder probing (`hardware-encoders-cache.json`), and debounced atomic `history.json` background writes.
  - Added parallel image compression (`Lane::Image`) for batches and the background drop queue (bounded by the CPU thread limit).
  - Sped up Target Size pre-estimation (single parallel `ffprobe` pre-probe across samples, skipped throwaway `+faststart`, and tighter sample budgets) and CPU Target Size encoding with 2-pass VBR (`libx264`, `libx265`, `libvpx-vp9`, `mpeg4`), indeterminate progress while estimating, and automatic single-pass fallback, plus per-scale image source reuse and byte-ratio interpolated search.
  - Isolated per-card state subscriptions and virtualized batch grid rows (`> 24` items) to keep large drops responsive while compressing or scrolling.
- **Reject Animated WebP Inputs**: Rejects animated `.webp` inputs on drop/import and in the background queue (while keeping static `.webp` support) to avoid grid lag and unsupported animated input processing.
- **Local development tooling**: Added a dev-only Makefile, cargo-gc runner, and twig worktree workflow to keep local Cargo build directories small. GitHub Actions and release builds are unchanged.
- **Developer Tooling Cleanup**: Moved the Node test suite into `tests/`, converted `scripts/generate-latest-json` to plain ESM JavaScript, and removed the project-local T3 Code `t3.json` worktree layout. T3 now uses its built-in worktree creation; app behavior and release builds are unchanged.
- **Website Cleanup**: Removed unreferenced legacy images from the marketing site asset folder. No page or build behavior changed.
- **Background WebView Throttling Disabled**: The main, tray popover, and tool preparation windows now keep their webview timers and event handlers running while hidden, minimized, or occluded. macOS uses WKWebView's background throttling policy and Windows passes the equivalent WebView2 browser flags; Linux has no WebKitGTK equivalent, but its queue and compressions already run in Rust independently of the webview.

Bug Fixes:

- **Split PDFs Are Quality-Only**: A target size is one output's size, so it can no longer be combined with **Split Into Separate PDFs**. Turning split on switches the PDF to quality and hides the target-size option; contracts and queued presets that ask for both are rejected with a clear message instead of silently compressing at a hidden quality.
- **Merge PDFs With Target Size**: **Merge PDFs** combined with a target size now compresses the single merged PDF to fit the target. Before, each input was fitted separately and the merged file was their sum.
- **Merge PDFs Takes Precedence Over Split**: Enabling **Merge PDFs** now clears and ignores split for the batch's PDFs, so every PDF is compressed whole (with its page selection/rotation) and merged instead of split PDFs being silently left out. The split switch is disabled with an explanation while merge is on.
- Fixed **Merge PDFs** still merging after the batch output format was changed to an image (e.g. WebP), which produced a merged PDF instead of page images. Changing the batch extension now applies to customized PDFs too, and choosing an image format clears target size and merge for the batch.
- Fixed PDF page-image previews showing broken thumbnails after saving: the page cards and the batch card now point at the saved files instead of the cache files that were moved away.
- Fixed the Output Settings panel crashing with **“Rendered fewer hooks than expected”** when media was removed from a batch until one remained; hooks now run in the same order in the batch and single-media views.
- Fixed the background queue (drop zone, watched folders, tray and CLI) saving only the first page of a PDF exported to images or split into separate PDFs; every page is now saved as its own file, named `<name> - Page <n>`. The CLI now reports the real number of saved files and lists each one, for PDF pages and split video clips alike.
- Fixed closing the main window during a split-PDF or page-image compression saving only the first page when it finished in the background: every page is saved, the reopened session shows all of them, and history records one entry with the page count.
- Fixed the target-size note for PDFs and Office files calling them images: it now says “document”, translated in all 16 languages.
- Fixed Linux video previews and WebKitGTK rendering by defaulting `WEBKIT_DISABLE_DMABUF_RENDERER=1` (overridable), routing Tauri v2 `asset.localhost` URLs through the local `VideoServer`, and surfacing clear GUI/no-display diagnostics when launched from headless SSH sessions.
- Fixed CLI `--json` progress reporting so percentage progress emits consistently during headless compressions.
- Fixed reattached batch compressions resetting back to the home page on cancellation (preserving partial completed outputs for **Save Media** when set to **Ask every time**), ensured closing the main window prompts **Media not saved** (**Quit** / **Go Back**) whenever unsaved outputs exist across macOS, Windows, and Linux, and enforced CPU thread limits cleanly across decoding, filters, `libx265` (`pools`), `libsvtav1` (`lp`), and Target Size retries.
- Fixed exporting and copying a single PDF's JSON contract dropping its **Modify Pages** settings: page selection, order, rotation and splitting now travel in `settings.modify`, and reopening a saved compression restores them in the Modify Pages panel. A contract whose pages do not exist in the PDF (for example page 15 of a 10-page file) is rejected instead of applying page changes to the wrong pages.
- Fixed **Settings → History** showing one row per output file when a compression produced several: video clips and split or page-image PDFs now get a single row per compression, naming the first output and totaling its size, with a `3 clips` / `3 pages` hint; existing per-clip rows are merged when the history loads.
- **GPUI Video Screen Polish**: consolidated transport controls into the timeline toolbar (play/pause, mute/unmute, ±3s seek, Space/M/arrow shortcuts), moved media details into a single-line header with hover tooltips on icon buttons and detail values, made the preview fill the available space with smooth rounded corners, removed the loaded-media toast, and hid the settings gear outside the home page. Also fixed macOS linking of the GPUI app (Linux-only `prctl` calls guarded).
- **GPUI Image Compare & Preview**: fixed the image before/after compare view leaving the input or output side blank while capped previews were pending or missing by falling back to the source/output files, and removed the extra image preview zoom lightbox and button.
- **GPUI Timeline Time Scrubber**: ported the Tauri 5.0 pill time scrubber into the center of the GPUI timeline transport bar, revealed on timeline hover. Type a time (`75`, `1:15`, `01:02:03.5` — Enter/blur commits, Escape cancels) to jump directly, or drag either side handle with elastic acceleration (playback pauses while scrubbing and resumes after). Includes the `drag-horizontal` icon and `trim.jumpTo` / `player.scrubber` translations in all 16 locales, plus lazy 30-second waveform chunk loading (visible chunk + one prefetch, disk-cached) instead of decoding the whole file up front.
- **GPUI Compression Experience**: replaced the plain progress line with a living-frame treatment in the preview box — lazily extracted frames crossfade at the timestamp being encoded under a dimmed overlay, with a giant percentage whose glyphs fill bottom-to-top in the primary color — and the header/timeline bars smoothly collapse away during compression and return afterwards (output preview swaps in when done). Cancel is now the same two-step confirm as Tauri (arms "Confirm Cancel" for 5s), extracted frames are deleted when compression ends or is cancelled, and completion/cancellation toasts were removed. Also fixed the Media Info `{{number}}` placeholders leaking into Subtitles/Chapter headings, and grouped the timeline component files under `ui/timeline/`.
- **GPUI PDF Support**: ported the document backend (PDF and OOXML) and PDF CLI/MCP contract paths to the native GPUI app. Added a native hayro PDF viewer with zoom, page navigation, resize handles, page rotation and page selection; single-PDF settings, presets, metadata info, split/image-page outputs, merge PDFs, batch Documents tab and settings; single-page output preview header and batch-style page-output grid; shared video-style compression progress overlay; and a memory-cached viewer with a 512 MiB LRU budget that releases pages when the PDF closes. Also includes the circular main-window progress ring around the tray CompressO logo and MCP document tool descriptions.

Upgrade note:

- Open CompressO once after updating to migrate existing `localStorage` presets and domain settings into `presets.json` and `settings.json` (your original `localStorage` entries remain intact).

### 4.3.0

Features:

- **CompressO JSON Contract (CLI, MCP & UI)**: Describe video, image, and audio compression settings with a typed, versioned JSON contract (`compresso contract schema <type>`, `compresso contract validate <file|->`). Create, inspect, merge-patch/replace, delete, and set default presets from the CLI (`compresso presets get|create|update|delete|default`) or MCP (`get_contract_schema`, `validate_contract`, `get_preset`, `create_preset`, `update_preset`, `delete_preset`, `set_default_preset`), or pass `--contract=<file|->` (`videoContract` / `imageContract` / `audioContract` in MCP `compress`) for one-shot compression of single files or batches (with optional one-shot-only `metadata.set`, `video.thumbnail`, and `subtitles`). Export any loaded media or batch configuration as a `.json` contract from Output / Batch Settings (with a toast button to show the saved file in Finder / File Explorer), copy/export any preset contract in Settings → Presets, and create presets directly with **New from contract**. Existing v1 presets migrate non-destructively while keeping legacy storage intact.
- **Expanded CLI & MCP Parity**: Limit CPU encoding threads per job with `--cpu-threads=<n>` (`cpuThreads` in MCP `compress`), probe media (`compresso inspect` / `inspect_media`), check CPU/hardware-encoder/tool capabilities (`compresso capabilities` / `get_capabilities`), inspect/control the queue (`compresso queue` / `get_queue`, `manage_queue`), read or clear history (`compresso history` / `get_history`, `clear_history`), safely clear temporary cache when idle (`compresso cache clear` / `clear_cache`), read logs (`compresso logs` / `get_logs`), and view app version/links/credits (`compresso about` / `about`). All CLI and MCP calls and errors are logged with `[cli]` / `[mcp]` tags, and Settings → CLI & AI Agents → **View Examples** includes dividers and examples for all new commands.
- **CLI & MCP watched folders**: List, add, update (enable/disable and choose the presets for videos, images and audio) and remove watched folders with `compresso watch ...`, or through the same tools in `compresso mcp`. Changes appear in Settings immediately, and new files in an enabled folder are compressed with its presets while CompressO runs. Removing a watched folder never deletes its files.
- **Add Audio to Videos**: Attach audio files to a video from its Audio settings, including videos without sound. Added audio starts at the beginning of the video, is cut when longer than the video, and a shorter file leaves the rest of the video silent. Added tracks count as kept tracks, so the video's original tracks can be unselected.
- **Clips**: Split a compressed video into a chosen number of equal clips, the default, or by their length in seconds or minutes with the Total clips / Timed clips switch. Each clip is cut from the finished output with a stream copy, so trim, speed, Target Size, HDR, audio, subtitles and a custom thumbnail are kept, and nothing is encoded again. Finished clips appear as batch-style cards with copy and show-in-folder actions, and double-clicking a card plays that clip in a read-only preview. The result shows the original video size and the total size of all clips. Clips settings can be saved in video presets. No clip can be shorter than 1 second, and the clip length must be shorter than the video.
- **Maximum CPU cores**: Limit how many CPU cores FFmpeg uses when it encodes on the CPU, in Settings → General. All available cores are used by default, and hardware acceleration is not affected.
- **File naming templates**: Format saved file names with prefixes, suffixes, and tokens (`{name}`, `{date}`, `{time}`, `{preset}`) in Settings → Output, in preset outputs, and via `--filename-template` / `filenameTemplate` in the CLI and MCP server. Leave empty to keep the original name. Existing prefix settings migrate automatically.

Enhancements:

- Double-clicking a video in a batch opens it: its settings before compression, like the pencil button, or its single-video preview once compressed.
- The CLI settings section is now called **CLI & AI Agents**.
- The **Clips** and **Custom Thumbnail** settings moved from the Video tab to the Others tab, keeping the Video tab focused on encoding and output.
- Performance settings (hardware acceleration, the CPU core limit, and the target-size CPU fallback) moved from Settings → Output to Settings → General, above Sleep.
- The maximum CPU cores slider now shows **All (14)** at the maximum and just the number for a limited value.
- Video preset summaries now include the preset’s clip mode: **2 clips** for count-based clips, or **Timed clips** for time-based clips.
- Portrait and vertical videos now preview at the correct size, centered in the player with the timeline and file details below them. The video also fills its frame in clip previews and before/after compares, and clip previews show the clip number with a copy button that matches the folder button.

Bug Fixes:

- Fixed watched folders added or changed through the CLI or MCP sometimes being added twice, or no longer receiving new files after a duplicate was removed. The command bridge now asks one window for the whole change, and the watcher keeps a single watch per folder path when the same folder is sent again.
- Fixed the update download percentage jumping back and forth. Progress now moves forward only, is emitted once per percentage point instead of for every downloaded chunk, and only one update can be downloaded at a time.
- Fixed videos with embedded cover art failing to preview, compress, trim, or convert to GIF with **No output**. Some MP4s, such as those from X/Twitter, carry a 0×0 attached picture as the first video stream; CompressO now selects the actual video stream instead of the cover art.
- Fixed clips from a preset being ignored by the drop zone and watched folders: the preset did split the video, but only the first clip was saved. Every clip is now saved, counted in the queue, recorded in History, and cleaned up when its item is cleared.
- Fixed **Replace original files** not replacing the original when converting to a different format. Originals are now matched by folder and file name without the extension, and Reconfigure and queue retry stay disabled when the original was moved to the Trash.
- Fixed file sizes on Windows appearing larger than in Windows Explorer. Sizes in the app and CLI now use 1024-based units on Windows to match Explorer, while keeping 1000-based units on macOS and Linux.

### 4.2.0

Bug Fixes:

- Fixed CompressO crashing on Windows when adding, dragging or dropping an image. Image analysis no longer overflows the Windows IPC stack while the image is loading.
- Fixed dragging or dropping files onto the Windows system tray popover doing nothing. Native file drops are registered again when the popover is created, so dropped media reaches the drop zone.

### 4.1.0

Features:

- **HDR Boost**: Give SDR images HDR brightness with an intensity slider from 1× to 8×, on macOS, Windows and Linux. Available for PNG and JPEG XL output, and on macOS 15 and later also for JPEG, with an info icon explaining when another format is selected. HDR JPEGs include a gain map and a standard SDR rendition for compatible viewers.
- **Remove HDR**: Convert HDR images, including HDR photos with a gain map, to SDR for standard brightness and wider format compatibility, on macOS, Windows and Linux. On macOS 15 and later, HDR photos saved as JPEG keep their HDR when Remove HDR is off. Image settings detect the original's dynamic range and show the matching control. Both HDR settings, including boost intensity, can be saved in image presets and used with Target Size.
- **Video HDR**: HDR videos, including iPhone HDR and Dolby Vision videos, now stay HDR when compressed, using H.265 when the codec is automatic. **Remove HDR** converts them to SDR with proper tone mapping, and **HDR Boost** gives SDR videos HDR brightness from 1× to 8×. Both work on macOS, Windows and Linux and can be saved in video presets.
- **CLI & AI agents**: Compress media from a terminal with the `compresso` command, using your presets and output settings, as if the media was dropped on the app: videos, images, audio files and folders, with a preset per media type, an output folder (or, for one file, an output file whose extension converts it to that format), and output settings for one command. `--json` and exit codes make it scriptable, and `compresso mcp` lets AI agents such as Claude compress media through MCP. CompressO runs in the background while it compresses, and the media shows in the queue and history. Install the command in Settings > CLI on macOS and with the AppImage; the Windows installer and the Linux package add it.
- **Straighten**: Tilt photos, videos and animated GIFs slightly, by up to 45 degrees either way, to level a horizon or fix a crooked shot. The Straighten slider is in the transform editor, under the rotate and flip buttons. The crop stays inside the tilted picture, so no empty corners are added, and rotating or flipping keeps the straightened result.

Bug Fixes:

- Fixed compressed HDR videos showing banding and wrong brightness, and HDR videos looking washed out in GIFs, thumbnails and H.264 output; they are now converted to SDR where the format cannot store HDR.
- Fixed supported PQ and HLG HDR JPEG XL images failing to open or recompress. PNG and JPEG XL output retain their HDR color information.
- Fixed copied outputs that are not saved yet being pasted under a generated name; they are now pasted under the name they would be saved with, including the preset's file name prefix.
- Fixed watched folders missing media in subfolders, in folders moved into them, and in files put back or replaced under a name that was already compressed.
- Fixed the Linux AppImage closing at start with "Could not create default EGL display" on recent distributions, such as Ubuntu 26.04 and Fedora 44.
- Fixed videos compressed with hardware acceleration on macOS coming out larger than their originals. Outputs now stay smaller than the original, H.264 files come out about as small as without hardware acceleration, and H.265 Target Size no longer goes over the chosen size.

### 4.0.0

Features:

- **Target Size**: Compress videos, images and audio to a chosen file size, such as 10 MB for an email or a chat app. For videos, CompressO estimates the size before compressing, keeps the resolution where it can and compresses again in rounds until the video fits; every attempt is kept, so another one can be chosen under the result. Images get the highest quality that fits, and are made smaller only when needed. Audio gets the bitrate that fits, in the chosen format.
- **Much Smaller App Size**: The app size is now about 45 to 50 MB, down from around 75 to 80 MB, even though CompressO does far more than before. The compression tools are packed in one compressed archive and unpacked on the first launch, which shows its progress.
- **Drop Zone**: Drop or paste media on the menu bar (macOS) or the system tray (Windows) to compress it without opening the app. It can compress automatically, and the queue can be paused, stopped and tried again. Each file shows how much smaller it became.
- **Watch Folder**: Choose folders, such as screen recordings or downloads, whose new media is compressed automatically with their presets. Files made by CompressO are never compressed again.
- **Compression History**: See every compression in Settings, with the space saved in total, and search it by name, folder or preset. Each original and output can be shown in its folder.
- **Presets**: Save video, image and audio settings as presets, each with its own save location and file name prefix, choose the default preset for new media and manage presets in Settings.
- **Languages**: CompressO is now available in Simplified and Traditional Chinese, Russian, Spanish, Portuguese, German, French, Japanese, Korean, Polish, Turkish, Italian, Indonesian, Vietnamese and Hindi, chosen in Settings.
- **Audio Compression**: Compress audio files, and extract the audio of videos.
- **Hardware Acceleration**: Compress videos faster with the graphics card (Settings, under Output).
- **Faster AV1**: AV1 videos are compressed much faster.
- **Saving**: Save automatically to a chosen folder or next to the originals, keep the folder structure of dropped folders, skip outputs that are larger than the original, replace the original files and copy outputs to the clipboard.
- **Startup**: Open CompressO at login, optionally in the menu bar or system tray only.
- **Batch Improvements**: Add more media to a selection, pause a batch, set one resolution for all videos and choose any video codec for mixed batches. Videos, images and audio are compressed side by side, so images and audio no longer wait for videos.
- **Transform Previews**: See rotations, flips and crops live, also for videos and animated GIFs, and keep them in presets.
- **New Formats**: Support for JPEG XL, HEIC, AVIF, BMP, TIFF, M4V, MTS, M2TS and TS.
- **Audio Waveforms**: See the waveform of audio files and of the sound of videos in previews and on the trim timeline. It can be turned off in Settings.
- **System Theme**: CompressO follows the light or dark appearance of the system by default, and changes along with it. Light or Dark can still be chosen in Settings.
- **Completion Sound**: Play a sound when a compression completes.
- **Keep Awake**: Prevent the computer from sleeping while compressing.
- **Redesigned Settings**: Settings are now a dialog with a sidebar and a search field, available from the app menu and with Cmd/Ctrl + comma. Messages that mention a setting link to it.
- **Keyboard Shortcuts**: Start and cancel a compression with Cmd/Ctrl + Shift + Enter, and reconfigure with Cmd/Ctrl + Shift + R. Escape exits to the home screen, asking first when the output is not saved. Holding Cmd/Ctrl shows the shortcuts on the buttons.
- **New Logo**: A new CompressO logo and app icon.

Enhancements:

- The app asks before quitting while media is being compressed or is not saved yet.
- Disabled settings explain why they are disabled.
- A tinted window and an accent color can be chosen in Settings.
- HEVC videos can be previewed and played on macOS.
- Photos with an EXIF orientation are shown upright.
- Log files are kept by date, and can be opened from Settings.
- Video previews on Linux can be turned on in Settings.
- Modern images, such as AVIF and HEIC, are previewed directly when the system supports them.
- Update notes show what changed in every version since the installed one, and the changelog can be opened from Settings, under About.
- The compression tools are checked when the app starts, and repaired when they are damaged.
- Target Size explains why it cannot be used for some formats, such as GIF, and compressing waits until another format or Quality is chosen.
- Reconfigure is not offered once compressed files have replaced their originals, as the originals were moved to the Trash.
- Media from the drop zone that cannot be saved next to its original, such as a file in a read-only folder, is saved in the app's own folder instead.

Bug Fixes:

- Fixed the progress of videos with a custom speed.
- Fixed batches stopping when a single file fails.
- Fixed saving next to files on network drives.
- Fixed showing saved files in their folder on Windows.
- Fixed a crash when a file is opened while the app launches.
- Fixed audio playback and video previews on Linux.
- Fixed the window flashing briefly after animations on Windows.
- Fixed a crash with some images on Windows.
- Fixed the app becoming unresponsive when the system denies access to a file.
- Fixed copying, pasting and showing files in their folder on Linux.
- Fixed the crop shape picked right before saving a transform being lost.
- Fixed converting images to WebP on some systems.
- Fixed compressing JPEG images on some Intel Macs.
- Fixed play buttons, drop zone outlines and the selected settings page being hard to see in light mode.

### 3.0.0

Features:

- **Image Compression Support**: Comprehensive image compression for JPEG, PNG, WebP, and GIF formats with quality controls and optimization options.
- **Image Transformations**: Full transformation support for images including crop, rotate, flip, and dimension adjustments.
- **SVG Conversion**: Convert SVG files to PNG, JPEG, or WebP formats with advanced settings for raster to SVG conversion.
- **Video to GIF Conversion**: Convert videos to animated GIFs with customizable quality and FPS settings.
- **GIF Compression**: Compress animated GIFs while maintaining quality and reducing file size.
- **Cross-Container Image Conversion**: Convert between different image formats (JPEG, PNG, WebP, GIF) seamlessly.
- **Output Comparison Slider**: Compare original and compressed images/videos with an interactive before/after slider.
- **In-App Updater**: Built-in updater to notify and download new releases automatically within the application.
- **Video Speed Control**: Adjust video playback speed for faster preview and review.
- **Image Metadata Preservation**: Preserve EXIF and other metadata when compressing images.
- **Full Image Information View**: View detailed information about image files including dimensions, format, EXIF metadata, etc.

Enhancements:

- **Linux Video Playback**: Implemented local axum server to serve video assets on Linux, enabling video playback that was previously unsupported on WebGTK.
- **Improved Compression Settings**: Enhanced compression settings UI with better controls and options for both video and image compression.
- **Better Output Stats Display**: Improved the display of compression statistics showing before/after file sizes and savings percentage.
- **Advanced SVG Support**: Added support for converting large SVG files to PNG for thumbnail rendering and better compatibility.
- **Piped Process Support**: Refactored media processing to support piped commands, enabling more complex transformation workflows.
- **Central Process Executor**: Implemented central process executor using builder pattern for better process management and error handling.
- **Subtitle Handling**: Improved subtitle embedding with better preservation of language and title metadata.
- **Metadata Stripping**: Enhanced metadata stripping functionality with more granular controls.
- **New Brand Identity**: Updated logo and app icon across all platforms.
- **Batch Compression**: Extended batch compression settings to fully support image compression alongside video compression.

Bug Fixes:

- Fixed dimension calculation issue during image crop operations.
- Fixed output path display after media is saved.
- Fixed FPS not being properly applied during GIF conversion.
- Fixed subtitle embedding issues for multiple container formats.

### 2.1.1
Enhancements:
- Make configuration settings label font weight bold for better visibility [5fcb190](https://github.com/codeforreal1/compressO/commit/5fcb1903c1f119d55fd54a2ddc43863dafd79f08)

Bug Fixes:
- Fix duration format missing showing hour duration [14f2b0d](https://github.com/codeforreal1/compressO/commit/14f2b0d485f11bc89b8897fe4436a97babfdff2f)
- Fix app About color issues [5fcb190](https://github.com/codeforreal1/compressO/commit/5fcb1903c1f119d55fd54a2ddc43863dafd79f08)

### 2.1.0

Features:
- Subtitle Upload: You can now upload single or multiple subtitle and embed in the final output video. You can upload subtitles from `Others` tab.
- Download Embedded Subtitle from the video: You can also download the embedded subtitles of the video in SRT or VTT format. You can download these subtitles from `Subtitles` tab of the full video info overlay.
- Theme Color: You can customize the color of the app to your liking. The selected color will be applied to everywhere on the app.
- Audio Amplification: You can now amplify the volume up-to 200% of the original audio.
- Capture Current Frame: You can now capture the current frame from the video player and copy it to the clipboard. Just right click on the video player and the context menu will show up to do so.
- Progress % in Dock: MacOS dock icon now shows progress % during processing.

Enhancements:
- Light Mode for Timeline Bar: Video player timeline and trimmer timeline gets light theme mode support.
- Timeline Performance Improvements: Timeline performance has been heavily improved. Earlier it used to show blank spaces due to constant auto-scroll update during video play progress but now it has been updated to only scroll when the cursor goes out of view.
- Metadata improvements: Metadata inputs are now controlled to sync the value properly during batch videos and single video mode. 

### 2.0.0

Features:

- Batch compression.
- Video trim/split functionality.
- Video player for Mac & Windows. Note: Linux WebGTK does not support playing local videos, so this feature is not available on Linux.
- Paste video files from clipboard. Paste a directory from clipboard for batch compression.
- Drag & drop a directory containing videos for batch compression.
- Open video files in CompressO directory from file managers. Just right click and select "Open with CompressO"
- Full video information including video container, video, audio, subtitles, chapters, etc.
- Copy compressed video to clipboard functionality.
- Video codec selection.
- Brand new Audio tab containing:
    - Audio codec selection.
    - Audio track selection.
    - Audio channel manipulation.
    - Audio bit rate manipulation.
    - Audio volume adjustment.
- Video metadata editing (title, artist, album, year, genre, description, comments, synopsis, copyright, creation date, etc.).
- Custom thumbnail for video. The thumbnail shows as a preview on file managers.
- Homebrew support for macOS installation.

Enhancements:

- Revamped UI with tabs for video, audio, and metadata settings.
- Improved slider UI components.
- Thumbnail regeneration for videos on image thumbnail mode.
- Video frame capture for transformations.

Bug Fixes:

- Remove support for 32-bit Windows.
- Windows release builds have been changed to `nsis` from `msi` for better compatibility.
- Fix Linux desktop template file to be more specific. [LINK](https://github.com/codeforreal1/compressO/issues/72)
- Preserve audio tracks when the video contains multiple audio tracks. [LINK](https://github.com/codeforreal1/compressO/issues/23)
- Fix drag & drop issue on Windows.

### 1.4.0
Bug Fixes:

- Fixed drag and drop issue on Windows [646aa54102138cc1b710ae42455a099ffdc78a8f](https://github.com/codeforreal1/compressO/commit/646aa54102138cc1b710ae42455a099ffdc78a8f)

### 1.3.0
Features:

- Brand new geometric transformation that enables ability o crop, rotate, flip, etc. the video. [6bf6e193d4892b2da93caa59a87ff825c35b2b43](https://github.com/codeforreal1/compressO/commit/6bf6e193d4892b2da93caa59a87ff825c35b2b43)
- Ability to change video dimensions (resolution) [37d11f436050eab42c4f619b35cc9707987a26b8](https://github.com/codeforreal1/compressO/commit/37d11f436050eab42c4f619b35cc9707987a26b8)
- Ability to change the FPS of the video [ea8ec436ac09773d9604a45c36cb93239226b778](https://github.com/codeforreal1/compressO/commit/ea8ec436ac09773d9604a45c36cb93239226b778)

Enhancements:

- Revamped UI

### 1.2.0

Features:

- File Drag & Drop support [d744fab04f85f6fd40c59b306486235c171d6fb3](https://github.com/codeforreal1/compressO/commit/d744fab04f85f6fd40c59b306486235c171d6fb3)
- Cancel in-progress compression [ca5bceb9fde92bcbf9c8ef418691e21278aac9e6](https://github.com/codeforreal1/compressO/commit/ca5bceb9fde92bcbf9c8ef418691e21278aac9e6)
- Quality slider to select from low, medium or hight compression quality [b65647ce89082243afad7e83b782200a251c3c10](https://github.com/codeforreal1/compressO/commit/b65647ce89082243afad7e83b782200a251c3c10)

Enhancements:

- Video configuration UI has been revamped to adjust new settings [b65647ce89082243afad7e83b782200a251c3c10](https://github.com/codeforreal1/compressO/commit/b65647ce89082243afad7e83b782200a251c3c10)
- Window size and position persistence. [cf0644c5a6db7cc1e42841dc0d88fb039df3e1d5](https://github.com/codeforreal1/compressO/commit/cf0644c5a6db7cc1e42841dc0d88fb039df3e1d5)

Bug Fixes:

- Window size and position persistence on every restart. https://github.com/codeforreal1/compressO/issues/2
- Accessibility fixes for scaled resolutions [315b26fbf71dcfb4fce93ebe12a78214f332874c](https://github.com/codeforreal1/compressO/commit/315b26fbf71dcfb4fce93ebe12a78214f332874c)

### 1.1.0

Features:

- Ability to mute video. ([5a44b7cb9e77a393bfe117bf79aca8b266d665cd](https://github.com/codeforreal1/compressO/commit/b0e5b60c250c69454fc38c0112c57f7a55f265de))

Enhancements:

- The minimum window height is reduced from 992 to 800 to adjust on smaller screens. ([93b04dc9ff9669b5a1fb9e1e586293aca2689636](https://github.com/codeforreal1/compressO/commit/93b04dc9ff9669b5a1fb9e1e586293aca2689636))

Bug Fixes:

- Fix typo `vide_duration`. ([f73df39f223e023611b0c4e35daf5814edd4af7c](https://github.com/codeforreal1/compressO/commit/f73df39f223e023611b0c4e35daf5814edd4af7c)). Thanks to [mbifulco](https://github.com/mbifulco) for the PR.
- Update Readme to reflect correct windows installer extension. ([6459892acf37db67aab27342aa5dae39d4fc7987](https://github.com/codeforreal1/compressO/commit/6459892acf37db67aab27342aa5dae39d4fc7987)).
