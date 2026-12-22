# Building the CompressO desktop app

The version 5 desktop binary is `CompressO`. Its Rust entry point is
[src/main.rs](src/main.rs). The GPUI app owns the main window, Drop Zone, queue
and local CLI server. The separate [CLI and MCP client](../src-tauri/cli)
connects to that server. The React and Tauri code remains in the repository
for migration work.

## Prerequisites

Install Rust with rustup. Run Cargo **inside gpui-app** so rustup selects
[this crate's nightly toolchain](rust-toolchain.toml). The repository root
pins a separate stable toolchain for the CLI. For repository scripts, use
the Node version in [.node-version](../.node-version) and pnpm.

- macOS builds need Xcode 26 or newer with Swift 6.2.
- Windows builds need the MSVC C++ build tools and Windows SDK.
- On Debian or Ubuntu, install the Linux development libraries below. Run the app in a graphical session with a working graphics driver.

```sh
sudo apt install build-essential binutils pkg-config perl zlib1g-dev libbz2-dev \
  libssl-dev libasound2-dev libdbus-1-dev libfreetype6-dev libfontconfig1-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-randr0-dev \
  libxcb-util-dev libxcb-xkb-dev libwayland-dev libvulkan1
```

## Run and test

From the repository root, install the JavaScript dependencies for the project scripts.
Build the CLI if you want to exercise terminal or MCP workflows.

```sh
pnpm install --frozen-lockfile
node scripts/build-cli.mjs
cd gpui-app
cargo run --locked --bin CompressO
```

Development builds can resolve bundled tools from [src-tauri/bin](../src-tauri/bin).
Use the pinned binaries for your target. The app does not require a Vite server.

```sh
# Inside gpui-app
cargo test --locked --bin CompressO
cargo clippy --locked --bin CompressO
cargo run --locked --features gallery --bin CompressO -- --gallery

# From the repository root
cd ..
pnpm i18n:check
node gpui-app/scripts/check-i18n.mjs
```

## Where to make changes

| Directory | Responsibility |
| --- | --- |
| [src/app](src/app) | Window state, media editors, preview and save flows |
| [src/ui](src/ui) | Shared components, timeline, document viewer and settings |
| [src/core](src/core) | Compression, contracts, queue, tool resolution and migration |
| [src/sys](src/sys) | OS integration, history, logs and CLI server |
| [Shared locales](../src/i18n/locales) | Translations used by both interfaces |

## Packaging

Follow the [release workflow](../.github/workflows/release-build.yml) for the exact
target, environment variables and build order. It prepares the verified tool bundle
with [prepare-tools.mjs](../scripts/prepare-tools.mjs) and builds the platform
packages using the [macOS](../scripts/build-gpui-mac.mjs),
[Windows](../scripts/package-gpui-windows.mjs) and
[Linux](../scripts/package-gpui-linux.sh) scripts. Test packaged builds on a clean
profile and with a copy of 4.x data before publishing.
