// Reuse NSIS upgrade identity, associations and PATH hooks without building
// the Tauri application. Only the native GPUI executable enters this target.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const target = 'x86_64-pc-windows-msvc'
const staging = path.join(root, 'gpui-app/target/nsis-staging')
const release = path.join(staging, target, 'release')
const exe = path.join(root, 'gpui-app/target', target, 'release/CompressO.exe')
const read = (file) =>
  JSON.parse(fs.readFileSync(path.join(root, file), 'utf8'))
const { version } = read('package.json')
assert.equal(process.platform, 'win32')
assert.equal(read('src-tauri/tauri.conf.json').version, version)
assert.equal(read('src-tauri/tool-bundle/manifest.json').target, target)
execFileSync(
  path.join(root, 'src-tauri/binaries', `compresso-cli-${target}.exe`),
  ['--help'],
)
const name = `CompressO_${version}_x64-setup.exe`
const config = {
  bundle: {
    windows: { webviewInstallMode: { type: 'skip' } },
    resources: { '../THIRD_PARTY_NOTICES.md': 'THIRD_PARTY_NOTICES.md' },
    createUpdaterArtifacts: false,
  },
}
fs.mkdirSync(release, { recursive: true })
const staged = path.join(release, 'compressO.exe')
fs.copyFileSync(exe, staged)
const installer = path.join(release, 'bundle/nsis', name)
fs.rmSync(installer, { force: true })
execFileSync(
  process.execPath,
  [
    'node_modules/@tauri-apps/cli/tauri.js',
    'bundle',
    '--ci',
    '--target',
    target,
    '--bundles',
    'nsis',
    '--config',
    JSON.stringify(config),
  ],
  {
    cwd: root,
    stdio: 'inherit',
    env: { ...process.env, CARGO_TARGET_DIR: staging },
  },
)
assert.ok(
  fs.readFileSync(exe).equals(fs.readFileSync(staged)),
  'NSIS input changed',
)
const out = path.join(root, 'gpui-app/target/release/bundle/nsis')
fs.mkdirSync(out, { recursive: true })
fs.copyFileSync(installer, path.join(out, name))
