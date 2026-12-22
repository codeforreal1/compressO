#!/usr/bin/env node
/**
 * Build a standalone macOS release CompressO.app bundle and .dmg installer
 * from `gpui-app/` (with app icon, Info.plist, file associations, and bundled
 * compression tools in Contents/Resources/tool-bundle/).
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
  fail(
    `--target must be aarch64-apple-darwin or x86_64-apple-darwin, got: ${requestedTarget}`,
  )
}

if (process.platform !== 'darwin') {
  fail('build-gpui-mac.mjs can only run on macOS.')
}

const hostArch = process.arch === 'arm64' ? 'aarch64' : 'x86_64'
const arch = requestedTarget ? requestedTarget.split('-')[0] : hostArch
const targetTriple = requestedTarget || `${hostArch}-apple-darwin`
const dmgArch = targetTriple.startsWith('aarch64') ? 'aarch64' : 'x64'
const isCrossBuild = targetTriple !== `${hostArch}-apple-darwin`
const version = PKG.version || '5.0.0'

function fail(message) {
  process.stderr.write(`${message}\n`)
  process.exit(1)
}

function log(message) {
  process.stdout.write(`${message}\n`)
}

function run(cmd, cmdArgs, opts = {}) {
  log(`> ${cmd} ${cmdArgs.join(' ')}`)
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
  run('node', ['scripts/build-cli.mjs'], {
    cwd: ROOT,
    env: {
      ...process.env,
      TAURI_ENV_TARGET_TRIPLE: targetTriple,
      TAURI_ENV_DEBUG: 'false',
    },
  })
  const cargoArgs = ['build', '--locked', '--release', '--bin', 'CompressO']
  if (isCrossBuild) cargoArgs.push('--target', targetTriple)
  run('cargo', cargoArgs, { cwd: GPUI_DIR })
}

const releaseBin = isCrossBuild
  ? path.join(GPUI_DIR, 'target', targetTriple, 'release', 'CompressO')
  : path.join(GPUI_DIR, 'target', 'release', 'CompressO')
if (!fs.existsSync(releaseBin)) {
  fail(`Release binary not found at ${releaseBin}`)
}

if (!fs.existsSync(ICON_ICNS)) {
  fail(`App icon not found at ${ICON_ICNS}`)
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
for (const name of ['tinyoffice', 'tempfile']) {
  fs.cpSync(
    path.join(ROOT, 'LICENSES', name),
    path.join(resourcesDir, 'LICENSES', name),
    {
      recursive: true,
    },
  )
}

// Copy executable
const appExe = path.join(macosBinDir, 'CompressO')
fs.copyFileSync(releaseBin, appExe)
fs.chmodSync(appExe, 0o755)

const cliExe = path.join(macosBinDir, 'compresso-cli')
fs.copyFileSync(
  path.join(ROOT, 'src-tauri', 'binaries', `compresso-cli-${targetTriple}`),
  cliExe,
)
fs.chmodSync(cliExe, 0o755)
for (const binary of [appExe, cliExe]) {
  run('lipo', [binary, '-verify_arch', arch === 'aarch64' ? 'arm64' : 'x86_64'])
}

// Copy app icon
fs.copyFileSync(ICON_ICNS, path.join(resourcesDir, 'icon.icns'))

// Copy compressed lrzip tool-bundle (~25 MB) into Contents/Resources/tool-bundle/
// (extracted on first run by tool_bundle.rs with SHA-256 verification)
run('ditto', [TOOL_BUNDLE_DIR, bundleOutDir])
fs.rmSync(path.join(bundleOutDir, '.DS_Store'), { force: true })
fs.rmSync(path.join(bundleOutDir, '.gitkeep'), { force: true })
log(`Bundled lrzip tool-bundle into Contents/Resources/tool-bundle/`)

// Keep in sync with the input contract (checked by macos_file_associations_match_contract).
const supportedExts = [
  'mp4',
  'mov',
  'mkv',
  'webm',
  'avi',
  'ts',
  'mts',
  'm2ts',
  'm4v',
  'png',
  'jpg',
  'jpeg',
  'webp',
  'gif',
  'svg',
  'avif',
  'bmp',
  'tiff',
  'tif',
  'heic',
  'heif',
  'jxl',
  'mp3',
  'm4a',
  'wav',
  'flac',
  'ogg',
  'opus',
  'aac',
  'm4b',
  'aiff',
  'aif',
  'wma',
  'oga',
  'mp2',
  'pdf',
  'docx',
  'pptx',
  'xlsx',
]

const extXml = supportedExts
  .map((e) => `          <string>${e}</string>`)
  .join('\n')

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
run('plutil', ['-lint', path.join(contentsDir, 'Info.plist')])
run('codesign', ['--force', '--deep', '--sign', '-', appDir])
run('codesign', ['--verify', '--deep', '--strict', appDir])
if (!isCrossBuild) run(cliExe, ['--help'], { stdio: 'ignore' })
log(`\nBuilt app bundle: ${appDir}`)

// 3b. Emit updater tarball (`CompressO_<version>_<arch>.app.tar.gz`) matching latest.json
const updaterTarGzName = `CompressO_${version}_${dmgArch}.app.tar.gz`
const updaterTarGzPath = path.join(macosOutDir, updaterTarGzName)
fs.rmSync(updaterTarGzPath, { force: true })
run('tar', ['-czf', updaterTarGzPath, '-C', macosOutDir, 'CompressO.app'])
log(`Built updater archive: ${updaterTarGzPath}`)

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
  log(`\nBuilt DMG installer: ${dmgPath}`)
}
