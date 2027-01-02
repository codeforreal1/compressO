# Building the CompressO desktop app

The desktop binary is `CompressO`. Its Rust🦀 entry point is
[src/main.rs](src/main.rs). The desktop app manages the main window, Drop Zone, queue
and local CLI server. The [CLI and MCP client](crates/cli) connects to that server.
Run the following commands from the repository root. Cargo, the packaging scripts and the CLI share the
version in `[workspace.package]` in [Cargo.toml](Cargo.toml).

## Prerequisites

Install Rust🦀 with rustup. It selects the [repository toolchain](rust-toolchain.toml) automatically.
Packaging and translation checks use [Node.js](.node-version) built-in modules.
No JavaScript package installation is required.

- macOS builds need Xcode 26 or newer with Swift 6.2.
- Windows builds need the MSVC C++ build tools and Windows SDK. Install NSIS 3 and put `makensis` on PATH for packaging.
- On Debian or Ubuntu, install the Linux development libraries below. Run the app in a graphical session with a working graphics driver.

```sh
sudo apt install build-essential binutils pkg-config perl zlib1g-dev libbz2-dev \
  libssl-dev libasound2-dev libpipewire-0.3-dev libdbus-1-dev libfreetype6-dev libfontconfig1-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-randr0-dev \
  libxcb-util-dev libxcb-xkb-dev libwayland-dev libvulkan1
```

Linux playback tries the system PipeWire library first and falls back to ALSA. The build requires PipeWire headers. The installed app can run without PipeWire.

## Run and test

To enable the repository's pre-commit checks in a fresh clone, run
`git config --local core.hooksPath .githooks`. The hook checks translation
coverage and compiles the workspace with the locked dependencies.
The Astro website maintains its own dependency tree inside `website/`.


```sh
cargo run --locked --bin CompressO
cargo build --locked -p compresso-cli
cargo test --locked --workspace
cargo clippy --locked --bin CompressO
cargo run --locked --features gallery --bin CompressO -- --gallery
node scripts/check-translations.mjs
node scripts/check-i18n.mjs
node --test tests/test-dependency-sources.mjs tests/test-updater-assets.mjs
```

On macOS and Windows, append `blur` to the gallery command to open the side-by-side blur comparison.

Development builds resolve the [bundled tools](bin) for the current platform.
Keep the pinned files intact. See [tool bundles](docs/tool-bundles.md).

### Compression regression tests

Run `make test-compression` to see measured output sizes and encoder choices.
The equivalent Cargo command is `cargo test --locked --workspace compression_regression -- --nocapture`.
The tests generate media offline, encode it in temporary profiles, then inspect
the resulting files. The workspace tests include these checks on every release
runner. A failure blocks the release build.

When fixing a compression bug, reproduce the failure in the
[regression suite](src/core/queue_runner/compression_regression.rs) and check the
neighboring modes with the same input. Include the actual file size, streams or
decoded content in the assertions where possible. Hardware requests can fall
back to software. Check the reported encoder modes before claiming hardware
coverage. Test the packaged UI and platform integrations separately.

## Where to make changes

| Directory | Responsibility |
| --- | --- |
| [src/app](src/app) | Window state, media editors, preview and save flows |
| [src/ui](src/ui) | Shared components, timeline, document viewer and settings |
| [src/core](src/core) | Compression, contracts, queue, tool resolution and migration |
| [src/sys](src/sys) | OS integration, history, logs and CLI server |
| [Locales](assets/locales) | Desktop translations |

## Packaging

On macOS run `make dmg` or `make dmg.intel`. On a native x64 Linux or Windows
host, run the following in Bash with the release toolchain installed.

```sh
export TARGET=x86_64-unknown-linux-gnu # x86_64-pc-windows-msvc on Windows
node scripts/prepare-tools.mjs
node scripts/build-cli.mjs
cargo build --locked --release --target "$TARGET" --bin CompressO
case "$TARGET" in
  *windows*) node scripts/package-gpui-windows.mjs ;;
  *linux*) bash scripts/package-gpui-linux.sh ;;
esac
```

Packages land in `target/release/bundle`. All platforms use
[the file association list](packaging/file-associations.json). The release job
uses [Minisign](scripts/verify-updater) with the existing signing secrets and
checks downloaded files against the app's pinned public key. Keep the production
application identifier and updater key unchanged. Test fresh installs and
upgrades on each platform before publishing.

### Homebrew publication

The [release listener](.github/workflows/update-homebrew.yml) runs when a release
is published on GitHub, including a prerelease published from a draft. Draft builds
alone do nothing. The listener dispatches the exact tag to the
[tap workflow](https://github.com/codeforreal1/homebrew-tap/actions/workflows/update-compresso.yml).
Stable tags such as `5.0.0` update `compresso` and its versioned copy. Prereleases
such as `5.0.0-beta.1` update only `compresso@beta`. Other tag formats fail closed.

Before the first publication, land the tap workflow on its default branch and
include the listener in the release commit. Create a fine-grained GitHub token
restricted to `codeforreal1/homebrew-tap` with **Actions → Read and write**.
Save it as the Actions repository secret `HOMEBREW_TAP_TOKEN` in
`codeforreal1/compressO`. Rotate it before expiry. The tap uses its own
`GITHUB_TOKEN` to commit the casks.

Publish the draft in the GitHub UI. A workflow publishing with the built-in
`GITHUB_TOKEN` will not trigger this release listener. Check the tap run for
completion after dispatch. To recover from a missed or failed update, run
**Update CompressO** manually in the tap with the exact tag and matching Beta
checkbox. Leave **Beta** unchecked for stable releases.

### WinGet for Windows stable releases

The [Prepare WinGet manifests workflow](.github/workflows/winget.yml) runs on
published stable releases or manually for an exact published stable tag. It checks
the public x64 installer against GitHub's SHA-256 digest, then produces a
`winget-<version>` artifact. Drafts and prereleases are excluded. No additional
token is needed to prepare the files. This workflow does not submit them.

Before submitting, extract the artifact in a clean Windows test VM. From the
extracted directory, substitute the stable version for `VERSION` and run:

```powershell
$manifest = ".\manifests\c\CodeForReal\CompressO\VERSION"
winget validate --manifest $manifest
winget install --manifest $manifest --silent
winget list --name CompressO
```

Local manifest installation requires administrator approval for the WinGet
`LocalManifestFiles` setting. Verify the app launches, open a new terminal to
check `compresso --version`, and test upgrades and uninstall in the VM.
Submit the version directory in a pull request following the
[WinGet submission guide](https://learn.microsoft.com/en-us/windows/package-manager/package/winget-validation).
Only advertise the install command after the package is accepted and indexed.
