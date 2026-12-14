#!/usr/bin/env node
/**
 * Build a standalone macOS release CompressO.app bundle and .dmg installer
 * from `gpui-app/` (with app icon, Info.plist, file associations, and bundled
 * compression tools in Contents/Resources/bin/).
 *
 * Usage:
 *   node scripts/build-gpui-mac.mjs [--skip-build] [--no-dmg]
 *                                   [--target aarch64-apple-darwin|x86_64-apple-darwin]
 *
 * Without --target the host architecture is built natively. With --target
 * the given arch is cross-built (cargo --target + matching tool-bundle via
 * prepare-tools' TARGET env + matching Swift slice) and packaged as its
 * own per-arch DMG, mirroring the Tauri per-arch release artifacts.
 * Cross-building x86_64 on Apple silicon needs:
 *   rustup target add x86_64-apple-darwin
 */

import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const __dirname = path.dirname(fileURLToPath(import.meta.url))
const ROOT = path.resolve(__dirname, '..')
const GPUI_DIR = path.join(ROOT, 'gpui-app')
const TOOL_BUNDLE_DIR = path.join(ROOT, 'src-tauri', 'tool-bundle')
const ICON_ICNS = path.join(ROOT, 'src-tauri', 'icons', 'icon.icns')
const PKG = JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8'))

const argv = process.argv.slice(2)
const args = new Set(argv)
const skipBuild = args.has('--skip-build')
const noDmg = args.has('--no-dmg')
const targetFlagIdx = argv.indexOf('--target')
const requestedTarget = targetFlagIdx >= 0 ? argv[targetFlagIdx + 1] : null
if (
  requestedTarget !== null &&
  !['aarch64-apple-darwin', 'x86_64-apple-darwin'].includes(requestedTarget)
) {
  console.error(
    `--target must be aarch64-apple-darwin or x86_64-apple-darwin, got: ${requestedTarget}`,
  )
  process.exit(1)
}

if (process.platform !== 'darwin') {
  console.error('build-gpui-mac.mjs can only run on macOS.')
  process.exit(1)
}

const hostArch = process.arch === 'arm64' ? 'aarch64' : 'x86_64'
const arch = requestedTarget
  ? requestedTarget.split('-')[0]
  : hostArch
const targetTriple = requestedTarget || `${hostArch}-apple-darwin`
const dmgArch = targetTriple.startsWith('aarch64') ? 'aarch64' : 'x64'
const isCrossBuild = targetTriple !== `${hostArch}-apple-darwin`
const version = PKG.version || '5.0.0'

const BUNDLED_TOOLS = [
  'compresso_ffmpeg',
  'compresso_ffprobe',
  'compresso_gifski',
  'compresso_pngquant',
  'compresso_jpegoptim',
  'compresso_cjxl',
  'compresso_djxl',
  'compresso_heif-enc',
  'compresso_heif-dec',
]

function run(cmd, cmdArgs, opts = {}) {
  console.log(`> ${cmd} ${cmdArgs.join(' ')}`)
  execFileSync(cmd, cmdArgs, { stdio: 'inherit', ...opts })
}

// 1. Ensure deduplicated lrzip tool-bundle is built for this target (~25 MB vs 143 MB raw)
const manifestPath = path.join(TOOL_BUNDLE_DIR, 'manifest.json')
let needsToolBundle = !fs.existsSync(manifestPath)
if (!needsToolBundle) {
  try {
    const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'))
    if (manifest.target !== targetTriple) needsToolBundle = true
  } catch {
    needsToolBundle = true
  }
}
if (needsToolBundle) {
  // prepare-tools selects its target via TARGET env (pinned per-target
  // sidecars + cross-built lrzip decompressor).
  run('node', [path.join(ROOT, 'scripts', 'prepare-tools.mjs')], {
    cwd: ROOT,
    env: { ...process.env, TARGET: targetTriple },
  })
}

// 2. Build GPUI release binary (PROFILE=release enables cfg(compresso_release) -> com.compresso.app)
if (!skipBuild) {
  const cargoArgs = ['build', '--release']
  if (isCrossBuild) cargoArgs.push('--target', targetTriple)
  run('cargo', cargoArgs, { cwd: GPUI_DIR })
}

const releaseBin = isCrossBuild
  ? path.join(GPUI_DIR, 'target', targetTriple, 'release', 'CompressO')
  : path.join(GPUI_DIR, 'target', 'release', 'CompressO')
if (!fs.existsSync(releaseBin)) {
  console.error(`Release binary not found at ${releaseBin}`)
  process.exit(1)
}

if (!fs.existsSync(ICON_ICNS)) {
  console.error(`App icon not found at ${ICON_ICNS}`)
  process.exit(1)
}

// 2. Assemble CompressO.app
const bundleRoot = path.join(GPUI_DIR, 'target', 'release', 'bundle')
const macosOutDir = path.join(bundleRoot, 'macos')
const dmgOutDir = path.join(bundleRoot, 'dmg')
const appDir = path.join(macosOutDir, 'CompressO.app')
const contentsDir = path.join(appDir, 'Contents')
const macosBinDir = path.join(contentsDir, 'MacOS')
const resourcesDir = path.join(contentsDir, 'Resources')
const bundleOutDir = path.join(resourcesDir, 'tool-bundle')

fs.rmSync(appDir, { recursive: true, force: true })
fs.mkdirSync(macosBinDir, { recursive: true })
fs.mkdirSync(resourcesDir, { recursive: true })

// Copy executable
const appExe = path.join(macosBinDir, 'CompressO')
fs.copyFileSync(releaseBin, appExe)
fs.chmodSync(appExe, 0o755)

// Copy app icon
fs.copyFileSync(ICON_ICNS, path.join(resourcesDir, 'icon.icns'))

// Copy compressed lrzip tool-bundle (~25 MB) into Contents/Resources/tool-bundle/
// (extracted on first run by tool_bundle.rs with SHA-256 verification)
run('ditto', [TOOL_BUNDLE_DIR, bundleOutDir])
fs.rmSync(path.join(bundleOutDir, '.DS_Store'), { force: true })
fs.rmSync(path.join(bundleOutDir, '.gitkeep'), { force: true })
console.log(`Bundled lrzip tool-bundle into Contents/Resources/tool-bundle/`)

// Build Info.plist with file associations matching src-tauri/tauri.conf.json
const supportedExts = [
  'mp4', 'mov', 'mkv', 'webm', 'avi', 'ts', 'mts', 'm2ts', 'm4v',
  'png', 'jpg', 'jpeg', 'webp', 'gif', 'svg', 'avif', 'bmp', 'tiff', 'tif', 'heic', 'heif', 'jxl',
  'mp3', 'm4a', 'wav', 'flac', 'ogg', 'opus', 'aac',
  'pdf',
]

const extXml = supportedExts.map((e) => `          <string>${e}</string>`).join('\n')

const infoPlist = `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>CompressO</string>
  <key>CFBundleExecutable</key>
  <string>CompressO</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>com.compresso.app</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>CompressO</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${version}</string>
  <key>CFBundleVersion</key>
  <string>${version}</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.video</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSHumanReadableCopyright</key>
  <string>Code For Real</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Media File</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>CFBundleTypeExtensions</key>
      <array>
${extXml}
      </array>
    </dict>
  </array>
</dict>
</plist>
`

fs.writeFileSync(path.join(contentsDir, 'Info.plist'), infoPlist, 'utf8')

// 3. Ad-hoc codesign so Apple Silicon accepts the bundle cleanly
run('codesign', ['--force', '--deep', '--sign', '-', appDir])
console.log(`\nBuilt app bundle: ${appDir}`)

// 3b. Emit updater tarball (`CompressO_<version>_<arch>.app.tar.gz`) matching latest.json
const updaterTarGzName = `CompressO_${version}_${dmgArch}.app.tar.gz`
const updaterTarGzPath = path.join(macosOutDir, updaterTarGzName)
fs.rmSync(updaterTarGzPath, { force: true })
run('tar', ['-czf', updaterTarGzPath, '-C', macosOutDir, 'CompressO.app'])
console.log(`Built updater archive: ${updaterTarGzPath}`)

// 4. Build compressed DMG with /Applications symlink
if (!noDmg) {
  fs.mkdirSync(dmgOutDir, { recursive: true })
  const dmgName = `CompressO_${version}_${dmgArch}.dmg`
  const dmgPath = path.join(dmgOutDir, dmgName)
  const stageDir = path.join(bundleRoot, '.dmg-stage')

  fs.rmSync(stageDir, { recursive: true, force: true })
  fs.rmSync(dmgPath, { force: true })
  fs.mkdirSync(stageDir, { recursive: true })

  // Use ditto so symlinks, permissions, and code signatures are preserved intact
  run('ditto', [appDir, path.join(stageDir, 'CompressO.app')])
  fs.symlinkSync('/Applications', path.join(stageDir, 'Applications'))

  run('hdiutil', [
    'create',
    '-volname',
    'CompressO',
    '-srcfolder',
    stageDir,
    '-ov',
    '-format',
    'UDZO',
    dmgPath,
  ])

  fs.rmSync(stageDir, { recursive: true, force: true })
  console.log(`\nBuilt DMG installer: ${dmgPath}`)
}
