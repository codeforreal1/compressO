# Changelog

### 5.0.0-beta.3

- Video **Target Size** now chooses the bitrate, resolution and frame rate automatically. It ignores the Quality slider and Lossless toggle. Switching back to **Quality** restores your previous settings.
- Batch exports now use the latest sidebar settings for video, audio, images and documents, including **Target Size**, **Speed**, **Lossless** and **Strip File Dates**. Individually customized files keep their own settings.
- Saving a desktop preference no longer undoes changes made through the CLI, MCP or Drop Zone. This fixes a case where **Move original files to Trash** could turn back on.
- Hiding the menu bar or system tray icon pauses **Watch clipboard**. When you show the icon again, Drop Zone skips anything copied while it was hidden.
- Turning **Copy output to clipboard** back on now remembers your **Include batch outputs** choice.
- Fixed an issue on macOS where hardware-encoded H.264 and HEVC videos could stay nearly the same size even after you lowered **Quality** or resolution. **Target Size** still uses bitrate controls.
- Fixed hardware encoding ignoring the **CPU thread limit** for decoding and filtering. The limit applies separately to each stage, so total CPU usage can vary.
- Single and batch video progress now shows a **CPU** or **GPU** badge. If hardware encoding is unavailable, CompressO shows one notice per job or batch and switches to CPU encoding while keeping your selected codec and resolution.

### 5.0.0-beta.2

- Fixed **Copy** showing success while leaving an older item on the clipboard. You can copy compressed files, individual clips and document pages from single and batch views. If the copy fails, CompressO shows an error.
- **Drop Zone** ignores files that CompressO copies to the clipboard. Watched folder jobs leave the clipboard unchanged.
- Fixed **Target Size** resetting while you cleared the field or typed a decimal. You can now enter values such as `0.5 MB` and `1.5 MB`. The minimum for a video depends on its duration and audio settings.
- Video presets, the CLI and MCP now accept fractional targets below 1 MB, down to `0.1 MB`.

### 5.0.0-beta.1

**CompressO now runs on GPUI on macOS, Windows and Linux.** The new desktop app has a native Rust interface and uses bundled FFmpeg for video and audio previews.

**The Linux AppImage download is about 65% smaller.** It went from 202 MB in 4.3.0 to about 71 MB in a recent 5.0 test build, saving roughly 131 MB per download. The AppImage no longer needs to ship WebKit for playback. It still includes the compression tools for offline use.

#### Upgrading from 4.x

- On first launch, CompressO imports settings, saved presets, default preset choices and watched folders from the previous app. It leaves the original WebStorage intact and keeps existing native settings and presets.
- The first launch also extracts and verifies a fresh copy of the compression tools locally. Later launches reuse that copy. If preparation fails, open the app to retry or view the logs.
- Future in-app updates download in the background. Choose **Restart** in the notification, beside Settings on the home screen, or in Settings → About when you’re ready.

#### Audio and video

- Video previews use hardware scaling when available and fall back to software scaling when needed. On Windows and Linux, compatible videos now use NV12 to reduce the amount of data transferred per frame. Preview scaling leaves export resolution unchanged.
- Linux now plays audio directly through PipeWire when available. If PipeWire is unavailable or stops responding during playback, CompressO switches to ALSA. Native PipeWire playback works without the `pipewire-alsa` plugin.
- Audio waveforms now line up with playback more accurately, including near the end of a file. The timeline also captures quick adjustments to trim handles.
- Fixed stretched previews when switching between a still frame and playback in a resized window.
- After compression, the player shows the finished video. **Compare** is available for images only.
- The Quality slider now sets the same bitrate for audio files and audio extracted from video across the main window and background queue. Custom bitrate and target size take priority.
- Turn on **Denoise Voice** in the Audio tab to reduce background noise in speech recordings. It runs offline, processes audio in mono at 16 kHz, and may suppress music and sound effects. Save it in a preset or set `settings.audio.denoiseVoice` in a video or audio contract. Progress includes decoding, noise removal and encoding. You can cancel during any of these stages.

#### Documents

- Compress PDF, DOCX, PPTX and XLSX files. Keep the original format or export Office documents to PDF or page images. Office previews are in beta. Check layout-sensitive exports against the original.
- Navigate and zoom through PDFs, select ranges, reorder and rotate pages, or export individual pages to PNG, JPEG, WebP or AVIF. Descending ranges such as `8-5, 2, 1` reverse the selected pages.
- Split PDF output into separate files or merge a batch of PDFs. Split can be saved in a preset. Page selections, order and rotations stay specific to each file. Changing an option preserves the selected output format.
- Use document presets in the editor, Drop Zone, watched folders, CLI and MCP. One-shot contracts can specify page edits and metadata for a single job.
- If only some pages save successfully, retry the remaining pages in the editor or queue. Discarding unsaved pages leaves the files you already saved in place.

#### Editing and automation

- Compare compressed images with the original, add image watermarks and scrub through video using the timeline or a typed time. Press `M` to mute preview audio without changing the export.
- See the estimated output size during video and audio compression when using **Target Size**.
- History shows the number and combined size of clips or exported pages. Older clips from the same job now appear together in one entry.
- Reopen a file from History with its saved settings, including individual files from a batch. New entries remember metadata edits, custom video thumbnails, subtitles and watermarks. Keep the original file and any linked assets available.
- Turn off **Strip Metadata** to keep existing audio and video tags. Edit or remove individual fields, including creation time in UTC. Reverting a preset clears those edits.
- **Others → Strip File Dates** is on by default, so compressed files get fresh dates as before. Turn it off to preserve the original modification date and, where supported on macOS and Windows, the creation date. Merged files always get fresh dates.
- Export a single file’s settings as JSON for the CLI or MCP, including video watermark timing and movement bounds. Saved presets and shared batch exports leave out per-file edits and asset paths.
- During batch compression, see the overall percentage and how many files are finished. Cancelled files have a separate count.
- When a single file gets smaller, click the savings summary to see the output. The preview header, Media Info and folder button follow the selected file. Right-click the folder button to locate the original when available.
- View more file details at once in the larger Media Info dialog. It adapts to smaller windows.
- Read and update supported settings through the CLI and MCP. Background jobs from the Drop Zone, watched folders and CLI share the compression queue.
- Choose a UI scale in Settings → General or leave it on Automatic to follow the platform default.

#### Reliability and localization

- Opening CompressO again during first-run setup now sends files to the same window. This fixes a bug that could make the video preview flicker between two sizes after changing UI scaling.
- History waits for you to save or discard unsaved results before opening another file. This includes batches and partially saved clips or PDF pages.
- **Move original files to Trash** now applies even when the output name, format or folder changes. If you used the old replacement setting, CompressO asks you to confirm the broader behavior. Originals stay in place until all outputs are saved. Merged files keep their originals.
- Cancelling a large image conversion to SVG stops tracing and removes temporary output without retrying the conversion.
- When CompressO stays running in the background, reopen the main window to return to your active job or unsaved results.
- Cache cleanup now protects open media, active jobs and unsaved outputs, including pages waiting for a save retry.
- Local logs now record crashes and unexpected exits. CompressO rotates logs at 5 MiB and keeps up to four archives.
- Expanded translations for settings, media details, history and save messages across all 16 supported languages.

#### Desktop changes

- **Drop Zone** — Pin the Drop Zone and drag its top bar to move it anywhere on your desktop. On Linux desktops where it stays pinned automatically, use the close button to dismiss it.
- **Linux** — Added Fedora RPM and Arch Linux packages alongside DEB and AppImage. The Arch package lists `pipewire-alsa` and `pulseaudio-alsa` as optional ways to route ALSA playback through your desktop audio server.
- **Linux** — Turn on **Watch clipboard** to add copied media files and images to the Drop Zone. This option appears on X11 with XFixes and on Wayland desktops that support clipboard monitoring. You can still paste manually with **Ctrl+V**.
- **Linux** — Open the Drop Zone from a compatible system tray. On GNOME with AppIndicator, choose **Drop Zone** from the tray menu. Window placement depends on the desktop.
- **Linux** — CompressO now draws a compact, draggable title bar with window controls when the desktop lets apps manage their own window decorations.
- **macOS and Windows** — Added frosted backgrounds to floating controls and batch summaries. Dropdowns and popovers can extend beyond the window edge.
- **Windows** — Upgrading from 4.x now correctly reuses the existing installation folder when the saved path contains quotes. This keeps the desktop app and CLI on the same version. Silent uninstall is also supported.
- **Windows** — Integrated the window controls into the app and fixed console windows appearing during video playback and seeking.
- **macOS** — Native application menus follow the selected language. Login and CLI launches can run without opening the main window.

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
