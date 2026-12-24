<div align="center">
  <img width="150" height="150" src="assets/branding/app-icon-dark.png" alt="CompressO logo" />
  <h1>CompressO</h1>
  <p>Compress any video/image/audio into a tiny size.</p>
  <i>CompressO (🔉 pronounced like "Espresso") is a free and open-source video/image/audio compression app.</i>
  <p>Available for <strong>Linux</strong>, <strong>Windows</strong> &amp; <strong>macOS</strong>.</p>
  <br />
  <a href="https://github.com/codeforreal1/compressO/releases">
    <img alt="Linux" src="https://img.shields.io/badge/-Linux-yellow?style=flat-square&logo=linux&logoColor=black&color=orange" />
  </a>
  <a href="https://github.com/codeforreal1/compressO/releases">
    <img alt="Windows" src="https://img.shields.io/badge/-Windows-blue?style=flat-square&logo=windows&logoColor=white" />
  </a>
  <a href="https://github.com/codeforreal1/compressO/releases">
    <img alt="macOS" src="https://img.shields.io/badge/-macOS-black?style=flat-square&logo=apple&logoColor=white" />
  </a>
  <br /><br />
  <img src="assets/gallery/screenshot.png" alt="CompressO preview showing a video compressed from 229 MB to 14 MB" height="500" />
</div>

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

Download installers📦 for the specific platform can be accessed from the [releases](https://github.com/codeforreal1/compressO/releases) page.

### macOS

Choose `aarch64.dmg` for Apple silicon or `x64.dmg` for Intel. Open the disk image and drag CompressO to Applications.

**Install with Homebrew**

```sh
brew install --cask codeforreal1/tap/compresso
```

To update an existing Homebrew installation, run `brew upgrade --cask codeforreal1/tap/compresso`.

> [!NOTE]
> By using CompressO, you acknowledge that it's not [notarized](https://developer.apple.com/documentation/security/notarizing_macos_software_before_distribution).
>
> Notarization is a "security" feature by Apple.
> You send binaries to Apple, and they either approve them or not.
> In reality, notarization is about paying $100 annual fee to Apple and building the app/binaries the way they want it.
>
> This is a free & open-source app. Paying the annual fee and notarizing the app to appease Apple is not feasible.
>
> The [Homebrew installation script](https://github.com/codeforreal1/homebrew-tap/blob/main/Casks/compresso.rb) is configured to
> automatically delete `com.apple.quarantine` attribute, that's why the app should work out of the box, without any warnings like 
> "CompressO is damaged and can't be opened. You should move it to trash." that Apple show as a gatekeeper.

### Windows

On 64-bit Windows, run the installer ending in `_x64.exe`. Open a new terminal after installation
to use the `compresso` command.

### Linux

Choose one x86-64 package. The package manager installs the required system libraries.
The Arch `-aur.tar.gz` file contains a build recipe. For a local installation use the compiled package below.

Run these commands from your download folder. Replace `VERSION` with the version shown in the downloaded filename.

| Distribution | Install the downloaded package |
| --- | --- |
| Debian or Ubuntu | `sudo apt install ./CompressO_VERSION_amd64.deb` |
| Fedora | `sudo dnf install ./CompressO_VERSION_x86_64.rpm` |
| Arch Linux | `sudo pacman -U ./compresso-bin-VERSION-1-x86_64.pkg.tar.zst` |

For a portable installation, make the AppImage executable and launch it.

```sh
chmod +x CompressO_VERSION_amd64.AppImage
./CompressO_VERSION_amd64.AppImage
```

## CLI

On macOS and AppImage, open **Settings → CLI & AI Agents → Install**.
Windows and Linux packages install the command automatically. You can also run
`./CompressO_VERSION_amd64.AppImage --cli` with CLI arguments.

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

In CLI and MCP contracts, **Strip File Dates** defaults to `true`. Set `settings.stripFileDates` to `false` in a preset or one-shot contract to keep the original modification date and, where supported, creation date. This is independent of embedded metadata. Merged files always get fresh dates.

## MCP server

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

## Tech

CompressO is written in [Rust](https://www.rust-lang.org/)🦀 and uses [GPUI](https://github.com/longbridge/gpui-fast) through [GPUI Kit](https://crates.io/crates/gpui-kit) for its native desktop interface.
It bundles [FFmpeg](https://ffmpeg.org/) for video and audio, [gifski](https://gif.ski/) for GIFs,
and [pngquant](https://pngquant.org/) and [jpegoptim](https://github.com/tjko/jpegoptim) for images.
[DPDFNet](https://github.com/ceva-ip/DPDFNet) removes background noise from speech.
[Hayro](https://github.com/LaurenzV/hayro) renders PDFs, [lopdf](https://github.com/J-F-Liu/lopdf) edits them,
and [tinyoffice](https://github.com/OuterSpacee/tinyoffice) handles Office previews and PDF export. The app works completely offline and no any network requests is made to/from the app(except for built-in app updates).

## Development

Run `make dev` from the repository root to start CompressO or `make gallery` to explore the components.
See the [development guide](BUILDING.md) for dependencies, build commands and tests.
When reporting a problem, include the app version, OS, file type and steps to reproduce it.
Review logs for private filenames and paths before sharing them.

## FAQs

<details>
<summary><strong>macOS says “CompressO” is damaged and can’t be opened. Should I move it to the Trash?</strong></summary>

<img src="assets/gallery/macos-damaged.png" width="300" alt="macOS alert offering to move CompressO to the Trash" />

Move that copy to the Trash. A damaged app may be incomplete or have been modified.
Download a fresh disk image for your Mac from [GitHub Releases](https://github.com/codeforreal1/compressO/releases)
or install with [Homebrew](#macos). If the warning persists, leave the app closed and
[report the issue](https://github.com/codeforreal1/compressO/issues) with your macOS version and the installer filename.

</details>

<details>
<summary><strong>macOS can’t open “CompressO” because the developer cannot be verified.</strong></summary>

<img src="assets/gallery/image-1.png" width="300" alt="macOS alert that the developer cannot be verified" />

CompressO is not notarized. If you trust the source and have verified that the app is intact,
try opening it once, then go to **System Settings → Privacy &amp; Security → Open Anyway**.
Follow [Apple’s instructions](https://support.apple.com/en-us/102445) to confirm.
If the alert says the app is damaged, follow the previous answer instead.

</details>

<details>
<summary><strong>Windows says “Windows protected your PC” when I run the installer.</strong></summary>

<img src="assets/gallery/image-2.png" width="500" alt="Microsoft Defender SmartScreen warning about an unrecognized app" />

[Microsoft Defender SmartScreen](https://learn.microsoft.com/en-us/windows/security/operating-system-security/virus-and-threat-protection/microsoft-defender-smartscreen/)
can warn about a new installer with little download history. Select **More info** to review the file details.
Check that the installer came from [GitHub Releases](https://github.com/codeforreal1/compressO/releases)
and matches the version you selected. If you’re unsure, choose **Don’t run**.

</details>

<details>
<summary><strong>Linux AppImage crashes on launch or shows a blank window.</strong></summary>

Run the [AppImage from a terminal](#linux) to see the startup error. If it mentions Vulkan,
check that your graphics driver and Vulkan runtime are installed. If it reports a missing library,
try the DEB, RPM or Arch package for your distribution so the package manager can install dependencies.

If the problem continues, [open an issue](https://github.com/codeforreal1/compressO/issues)
with your distribution, GPU, display session (Wayland or X11) and terminal output. Remove private paths before posting.

</details>

## License

This project is licensed under [AGPL 3.0](LICENSE).

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for third-party software, licenses and attributions.
