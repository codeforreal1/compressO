# Offline tool bundles

Release builds ship one target-specific compressed archive containing the platform's tools. The platform binaries in `bin/` remain tracked. Packaging
copies them into a temporary directory; it never signs, replaces, or removes the originals.

macOS, Windows, and Linux use `tools.tar.lrz` with a bundled lrzip executable for their respective
platforms. Rust retains XZ extraction support for existing bundles and other targets.
No download or administrator access is needed when the app starts.

## Building

Run `node scripts/prepare-tools.mjs`. It selects `TARGET` or defaults to the Rust host target.
For a standalone packaging run, set `TARGET` explicitly when preparing another architecture.

Build prerequisites are Node, Rust, and the normal platform build tools. Added image codecs are
checked-in prebuilt executables, verified by SHA-256; see [image-codecs.md](image-codecs.md).
No Python installation is required for codec or archive preparation.
The isolated Rust helper in `scripts/tool-archive/` creates deterministic TAR/XZ archives using
the same TAR and statically linked XZ libraries as the app. It builds for the host architecture,
even when packaging tools for a different target, and is never included in the app download.
Cargo caches its build under `target/tool-archive/`.
On macOS and Linux, the first packaging run downloads checksum-pinned lrzip 0.7.3,
LZ4 1.10.0, and LZO 2.10 source archives. `scripts/build-lrzip.mjs` compiles them privately under
`.toolchain-cache/<target>/`. On macOS it uses macOS 11 as the deployment target and
static LZ4/LZO linking. Only Apple system libraries remain dynamically linked. This avoids Homebrew binaries
silently raising the minimum supported OS. Cached sources/builds make subsequent builds offline.
Use a native macOS runner for each architecture, as configured in the release workflow.

Linux builds use a matching native GNU/Linux runner (Ubuntu 22.04 for releases). Install
`build-essential binutils perl zlib1g-dev libbz2-dev` in addition to the normal GPUI build
dependencies. The helper links fully statically, including the distribution's zlib/bzip2 static
libraries and the privately built LZ4/LZO. Its ELF architecture is verified, and packaging rejects
any shared-library dependency or runtime interpreter. No system `lrzip` installation is needed.
Linux builds omit macOS deployment/architecture flags and CPU-specific tuning. Only the matching
helper and LRZIP archive ship in both the `.deb` and AppImage; no second XZ archive is included.

Every newly prepared LRZIP archive is extracted with the exact bundled helper into a directory
with spaces and Unicode characters. The complete decoded TAR SHA-256 must match the original
before packaging succeeds. A normal Linux extraction uses absolute paths, matching app startup;
Windows uses relative paths as described below. Cached, hash-verified bundles skip this work.

Windows x64 uses the supplied `lrzip-0.651.1-x86_64-ucrt64.exe`, preserved as
`bin/compresso_lrzip-x86_64-pc-windows-msvc.exe`. Build its archive on Windows: this
exact executable creates and then extracts the complete archive during packaging, and the
round-trip TAR hashes must match before packaging succeeds. This catches runtime dependencies,
unsupported options, archive incompatibility, and extraction failures before shipping. Windows
archives are never produced with the newer macOS helper. Packaging does not modify the checked-in tools.

`LICENSES/lrzip-windows/SOURCE.json` pins the supplied helper's SHA-256, release provenance, and
matching source archive checksum. Its import table lists Windows system/UCRT DLLs, with no MSYS,
LZO, LZ4, or MinGW runtime DLL imports. The license is bundled with the app, and CI includes
`tool-sources/lrzip-windows-v0.651-1.tar.gz` under `toolchains/` in the combined
dependency-source release download.
The helper is copied to `tool-bundle/bootstrap/lrzip.exe`, verified against the embedded manifest
at extraction time, and launched without an additional console window.

The older Windows helper receives only ASCII relative filenames. Rust copies the verified archive
into the writable staging directory, and LRZIP runs there with `tools.tar.lrz` as input and
`tools.tar` as output. This avoids passing canonical Windows resource paths (`\\?\...`)
to the port's older C file APIs. The temporary archive copy is removed before installation is
completed. The build-time round-trip check uses the same relative-path strategy.

On macOS, tools are copied and signed **before** their hashes and archive are generated.
`APPLE_SIGNING_IDENTITY` selects the release identity; local builds use ad-hoc signing. The helper
is signed with the same identity. Production Developer ID signing/notarization must still be
validated on a clean Mac; a local ad-hoc build does not establish Gatekeeper acceptance.

Generated files live in `tool-bundle/` and are ignored by Git except `.gitkeep`.
Original media tool licenses remain bundled. Helper license texts and source metadata are
included alongside the archive. The matching source archives and helper build script are packaged
separately in `.toolchain-cache/toolchain-sources-<target>.tar.gz`; CI preserves these archives
inside `CompressO_<version>_dependency-sources.tar.gz`, linked as **Dependency sources** in the
release description. The combined download covers every release target and includes checksums,
notices, and build instructions. See [dependency-sources.md](dependency-sources.md). Linux also
includes the distribution's zlib/bzip2 copyright and license notices.

Run `make dmg` for a local macOS build. Unpackaged development builds use
the checked-in binaries. Test first-launch extraction with a packaged build.

## Startup and repair

The packaged app reads the manifest in its tool bundle and verifies the extracted
tools before use. GPUI stores its tools under
`app_data_dir()/tools/<target>/gpui-v1-<archive-sha256>/`. First launch on a
4.x profile prepares a fresh copy. The compressed archive stays in the app
for offline repairs.

Rust checks the archive/helper hashes, extracts to a staging directory, rejects unexpected TAR
paths, links, duplicate entries, and wrong file sizes, then checks every extracted tool hash.
It writes the completion marker and renames the staging directory into place only after success.
An interrupted staging directory is cleared on retry. Missing files, changed bytes, missing execute
permissions, and missing completion markers trigger full re-extraction on the next launch.

## Verification

```bash
cargo test --locked --manifest-path scripts/tool-archive/Cargo.toml
cargo test --locked --bin CompressO core::tool_bundle::release_bundle_round_trip -- --ignored --exact
cargo test --locked --bin CompressO core::image_codecs::tests -- --ignored
```

For manual release testing, open the built application, observe preparation on first launch, quit,
and reopen to check fast reuse. With the app stopped, remove one file **from the extracted data
directory**, then launch again to verify repair. Never remove or edit the originals in
`bin/`. Test an actual media compression after repair. Windows, Linux, Intel macOS, and
Developer ID notarization require their native release checks.
