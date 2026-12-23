<div align="center">
  <img width="112" height="112" src="assets/branding/app-icon-dark.png" alt="CompressO logo">
  <h1>CompressO</h1>
  <p>Compress video, images, audio and documents on your computer.</p>
  <a href="https://github.com/codeforreal1/compressO/releases">Downloads</a> ·
  <a href="CHANGELOG.md">What's new</a> ·
  <a href="BUILDING.md">Build from source</a>
</div>

CompressO is a free, open-source desktop app for macOS, Windows and Linux.
Version 5 uses Rust and GPUI. Media processing runs locally with bundled tools.
You can work offline, including video and audio playback on Linux.
Checking for updates requires a connection.

## Compress your first file

1. Drop a file or folder into the main window. Select an output format or keep the input format.
2. Pick a preset or adjust the settings. Use **Quality** to control fidelity or **Target Size** to fit a file limit where supported.
3. Start compression. Preview the result and save it. Open **Settings → Output** to configure automatic saving, filenames and how to handle larger results.

| Media | What you can do |
| --- | --- |
| Video | Trim, crop, change speed, choose a codec, split into clips or extract audio. |
| Images | Resize, convert, add a watermark and compare the result with the original. |
| Audio | Change the format, bitrate, channels and volume. Enable **Denoise Voice** for speech in audio or video recordings. It runs offline and converts each processed track to 16 kHz mono. |
| PDF | Compress embedded images, reorder and rotate pages, split into files, merge PDFs or export pages as PNG, JPEG, WebP or AVIF. |
| Word, PowerPoint and Excel | Compress DOCX, PPTX and XLSX files in their original format or export to PDF or page images. Office rendering is in beta. Check layout-sensitive exports against the original. |

For example, choose **PDF** output for a presentation, enable **Modify Pages** and enter
`8-5, 2, 1` to export six pages in that order. Enable **Split** for one PDF per page.
You can save Split in a document preset. Page selections, order and rotation stay with the file.

## Install

Choose a file from [GitHub Releases](https://github.com/codeforreal1/compressO/releases).
The examples use 5.0.0. Substitute the version you downloaded and run commands from the download directory.

### macOS

Open the disk image and drag CompressO to Applications. Choose `aarch64.dmg` for Apple silicon
or `x64.dmg` for Intel. The app is not notarized and macOS may display a warning.

To install with Homebrew, run `brew install --cask codeforreal1/tap/compresso`.
For an existing Homebrew installation, run `brew upgrade --cask codeforreal1/tap/compresso`.

### Windows

Run `CompressO_5.0.0_x64.exe` on 64-bit Windows. Open a new terminal after installation
to use the `compresso` command.

### Linux

Choose one x86-64 package. The package manager installs the required system libraries.
The Arch `-aur.tar.gz` file contains a build recipe. For a local installation use the compiled package below.

| Distribution | Install the downloaded package |
| --- | --- |
| Debian or Ubuntu | `sudo apt install ./CompressO_5.0.0_amd64.deb` |
| Fedora | `sudo dnf install ./CompressO_5.0.0_x86_64.rpm` |
| Arch Linux | `sudo pacman -U ./compresso-bin-5.0.0-1-x86_64.pkg.tar.zst` |

For a portable installation, make the AppImage executable and launch it.

```sh
chmod +x CompressO_5.0.0_amd64.AppImage
./CompressO_5.0.0_amd64.AppImage
```

### First launch and upgrades

On first launch, let CompressO unpack and verify its bundled tools.
When upgrading from 4.x, keep the old app data in place. CompressO looks for your
settings, saved presets, default choices and watched folders. Existing native settings
and presets take precedence. The import leaves the old web storage intact.

## Automate repeat jobs

- **Drop Zone** runs jobs from the menu bar or system tray. Linux requires a desktop panel with StatusNotifier support. Clipboard watching is available on macOS and Windows.
- **Watched folders** process new files while CompressO runs. Choose presets with an automatic save location for unattended jobs.
- **History** lets you review results and reopen eligible jobs when the input is still available.

### Command line

On macOS and AppImage, open **Settings → CLI & AI Agents → Install**.
Windows and Linux packages install the command automatically. You can also run
`./CompressO_5.0.0_amd64.AppImage --cli` with CLI arguments.

The CLI uses the desktop app's queue, presets and output settings.
Export a JSON contract from the editor as `web.json` to try these examples.

```sh
compresso inspect clip.mov
compresso contract schema video
compresso clip.mov --contract=web.json --cpu-threads=4
compresso contract schema document
compresso presets list --media-type=document
compresso watch list
compresso queue list --json
compresso history --limit=10
compresso logs --tail=50
```

Use `compresso contract schema` with `video`, `image`, `audio` or `document` to see supported settings.
Use `compresso presets create web.json` to save a reusable contract as a preset.
One-shot contracts can also include file-specific options such as document page edits.

### MCP server

Add this entry to a client that supports MCP over standard input and output.
The client must be able to find `compresso` on its PATH. Connected agents can
submit jobs and manage presets, settings and watched folders.

```json
{
  "mcpServers": {
    "compresso": { "command": "compresso", "args": ["mcp"] }
  }
}
```

## Development and license

Run `make dev` from the repository root to start CompressO or `make gallery` to explore the components.
See the [GPUI development guide](BUILDING.md) for dependencies, build commands and tests.
When reporting a problem, include the app version, OS, file type and steps to reproduce it.
Review logs for private filenames and paths before sharing them.

CompressO is licensed under [AGPL-3.0](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md)
for bundled software and licenses.
