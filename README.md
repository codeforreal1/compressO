<div align="center">
  <div align="center">
   <img width="150" height="150" src="public/app-icon-dark.png" alt="Logo" />
  </div>
	<h1 align="center">CompressO</h1>
	<p align="center">
		Compress any video/image/audio into a tiny size.
    </p>
    <i align="center">
		CompressO (🔉 pronounced like "Espresso" ) is a free and open-source video/image/audio compression app.
    </i>
    <br />
    <p align="center">
		Available for <strong>Linux</strong>, <strong>Windows</strong> & <strong>MacOS</strong>.
    </p>
    <br />
	<div>
  <a href="https://github.com/codeforreal1/compressO/releases">
    <img alt="Linux" src="https://img.shields.io/badge/-Linux-yellow?style=flat-square&logo=linux&logoColor=black&color=orange" />
  </a>
  <a href="https://github.com/codeforreal1/compressO/releases">
    <img alt="Windows" src="https://img.shields.io/badge/-Windows-blue?style=flat-square&logo=windows&logoColor=white" />
  </a>
  <a href="https://github.com/codeforreal1/compressO/releases">
    <img alt="macOS" src="https://img.shields.io/badge/-macOS-black?style=flat-square&logo=apple&logoColor=white" />
  </a>
</div>
	    <br />

</div>
<div align="center">
    <img src="public/screenshot.png" alt="Screenshot" height="500" style="border-radius: 16px;" />
</div>

### Install
Download installers📦 for the specific platform can be accessed from the [releases](https://github.com/codeforreal1/compressO/releases) page.

<strong>Installer Info:</strong>

- Debian and Ubuntu users can install the `.deb` package.
- Fedora users can install the `.rpm` package with DNF.
- Arch Linux users can install the `compresso-bin` package with Pacman.
- The `.AppImage` is a portable download for x86-64 Linux.
- `CompressO_aarch64.dmg` : For Macbooks with Apple Silicon Chips
- `CompressO_x64.dmg` : For Macbooks with Intel Chip
- `CompressO_x64.msi`: Windows 64 bit

#### Fedora and Arch Linux

Download the package for your distribution from [Releases](https://github.com/codeforreal1/compressO/releases). In the download directory, run the matching command with the downloaded filename.

```sh
# Fedora
sudo dnf install ./CompressO_5.0.0_x86_64.rpm

# Arch Linux
sudo pacman -U ./compresso-bin-5.0.0-1-x86_64.pkg.tar.zst
```

For upgrades, download the newer package and repeat the same command. A local installation does not add a package repository. To uninstall, use `sudo dnf remove compresso` or `sudo pacman -R compresso-bin`.

<strong>Homebrew: MacOS only!</strong>
```
brew install --cask codeforreal1/tap/compresso
```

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


### CLI & AI agents
CompressO can compress media from a terminal with the `compresso` command, and AI agents can use it through its MCP server. The app does the compression with your presets and output settings, as if the media was dropped on it.
The command is available:

- macOS: Settings > CLI & AI Agents > Install (or run `/Applications/CompressO.app/Contents/MacOS/compressO` with arguments)
- Windows: added to the PATH by the installer (open a new terminal after installing)
- Linux packages for Debian, Fedora and Arch install the CLI automatically. For AppImage, use Settings > CLI & AI Agents > Install or run `CompressO.AppImage --cli`.

MCP server (stdio), for agents such as Claude, with these tools: `compress`, `list_presets`, `get_preset`, `create_preset`, `update_preset`, `delete_preset`, `set_default_preset`, `get_contract_schema`, `validate_contract`, `get_capabilities`, `inspect_media`, `get_history`, `clear_history`, `get_queue`, `manage_queue`, `get_logs`, `clear_cache`, `about`, `cancel_compression`, `list_watched_folders`, `add_watched_folder`, `update_watched_folder` and `remove_watched_folder`.
```json
{ "mcpServers": { "compresso": { "command": "compresso", "args": ["mcp"] } } }
```

Create presets or run one-shot compressions with **CompressO JSON contracts** (`video`, `image`, `audio`), limit CPU threads per job, or inspect files and capabilities from the terminal:
```bash
compresso contract schema video
compresso presets create web.json
compresso presets update "Web" patch.json
compresso clip.mov --contract=web.json --cpu-threads=4
compresso capabilities
compresso inspect clip.mov
compresso queue list
compresso history --limit=10
compresso cache clear
compresso logs --tail=50
compresso about
```

| Scope | Fields |
| --- | --- |
| **Preset + One-shot** | `format`, `compression` (`quality` / `targetSize` / `lossless` / `none`), `speed`, `metadata.mode` (`strip`/`keep`), `video.codec`, `resolution`, `fps`, `transform`, `hdr`, `audio` (`volumePercent`, `codec`, `channels`, `bitrateKbps`), `clips`, `svg`, `output` |
| **One-shot only** (single file or batch) | `settings.metadata.set` (tag values), `settings.video.thumbnail`, `settings.subtitles` |
| **Not in contract** | Per-file `trim`, free pixel crop, `straighten` tilt, exact `width × height`, audio track selection |

Watched folders can also be managed from the terminal:
```bash
compresso watch list
compresso watch add ~/Downloads/photos --video-preset="2 clips"
compresso watch update <id or folder> --enabled=0
compresso watch remove <id or folder>
```
New media in a watched folder is compressed with its presets while CompressO runs.


### Tech

This app is created using [Tauri](https://tauri.app/), a Rust🦀 framework for building a cross-platform desktop app. It uses [React](https://react.dev) powered by [Vite](https://vite.dev/) as a frontend layer. The compression is done entirely by 3rd part tools like [FFmpeg](https://ffmpeg.org/), [pngquant](https://pngquant.org/), [jpegoptim](https://github.com/tjko/jpegoptim), [gifski](https://gif.ski/), etc. using platform specific standalone binaries.
The app works completely offline and no any network requests is made to/from the app(except for built-in app updates).

### Building
Make sure [Rust](https://rust-lang.org/) & [Node.js](https://nodejs.org/) toolchains are installed.

Local Development:
- Start Tauri server
```
pnpm tauri:dev 
```
- Start Vite server:
```
pnpm vite:dev
```

Production Build:
```
pnpm tauri:build
```

### Screenshots
<details>
<summary>
  <strong> 
 	View app screenshots
  </strong>
</summary>
	<img src="https://github.com/user-attachments/assets/f89d3c18-20fd-4359-937b-d4f0c2a4a3f8" width="100%" alt="Compression Output" loading="lazy" />
	<img src="https://github.com/user-attachments/assets/49f95db6-5e9e-4abf-bc7f-54dd3f0ae534" width="100%" alt="Trim/Split feature" loading="lazy" />
	<img src="https://github.com/user-attachments/assets/b96fcd4b-1d02-4394-9dd7-419cb4568234" width="100%" alt="Batch Compression" loading="lazy" />
	<img src="https://github.com/user-attachments/assets/d86dae45-60c9-4d54-b7b2-98674105103a" width="576" alt="Vide/Audio Config" loading="lazy" />
	<img src="https://github.com/user-attachments/assets/f7877316-ab91-4f08-9b4d-e2bb21cc8d5a" width="576" alt="App Settings" loading="lazy" />
	<img src="https://github.com/user-attachments/assets/b7367803-c336-4eca-a8e3-cf53044340df" width="576" alt="Subtitle Embed" loading="lazy" />
	<img src="https://github.com/user-attachments/assets/23bdeb17-5fb1-4376-84ed-61a0712e7aea" width="576" alt="Metadata Update" loading="lazy" />
	<img src="https://github.com/user-attachments/assets/61559ad7-cd2c-46cf-925f-ae189db0599c" width="576" alt="About" loading="lazy" />
</details>

### FAQs
<details>
<summary>
  <strong> 
  MacOS: "CompressO" is damaged and can't be opened. You should move it to trash. 
  </strong>
</summary>
<img src="assets/image.png" width="300" />
<p>
  This error is shown by Apple to gatekeep app developers from using their apps unless it's signed by Apple after paying $100/year fee. The message is completely misleading since the app is not damaged at all. Since this is a free app, I'm not going to go Apple's route just to appease them to make people trust my app. Here's a simple solution for this issue. Open your terminal and run the command:
</p>

```
xattr -cr /Applications/CompressO.app
```
<p>
  This error will not show if you install the app via Homebrew.
</p>
<p>
  If you don't feel comfortable applying the above solution, you can simply move the app to trash (which also means you cannot use CompressO on your Mac).
</p>
</details>
<details>
<summary>
  <strong>MacOS: "CompressO" cannot be opened because developer cannot be verified.</strong>
</summary>
<img src="assets/image-1.png" width="300" />
<p>
  This error is essentially the same as FAQ 1. Apple just displays a different message to warn users about unverified developers. Please refer to the solution in FAQ 1:
</p>
<pre><code>
xattr -cr /Applications/CompressO.app
</code></pre>
<p>
  This error will not show if you install the app via Homebrew.
</p>
<p>
  If you don’t want to run the command, you can right-click the app and select "Open" to bypass the warning, or move the app to trash.
</p>
</details>

<details>
<summary>
  <strong>Windows: Microsoft Defender SmartScreen prevented an unrecognized app from starting. Running this app might put your PC at risk.</strong>
</summary>
<img src="assets/image-2.png" width="500" />
<p>
  This happens because you downloaded the Windows installer from an outside source. Windows Defender warns you before running any unknown app. You can safely install CompressO by clicking "More Info" and then selecting "Run Anyway".
</p>
</details>

<details>
<summary>
  <strong>Linux: AppImage crashes on launch or displays white screen </strong>
</summary>
<p>
    Try setting `WEBKIT_DISABLE_DMABUF_RENDERER=1` or `WEBKIT_DISABLE_COMPOSITING_MODE=1` if app crashes on launch or displays a blank screen.
</p>
</details>

### License 🚨

The project is licensed under <a href="./LICENSE">AGPL 3.0</a>

This project bundles and uses third-party software. For complete third-party notices, licenses, and attributions, please see [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md).
