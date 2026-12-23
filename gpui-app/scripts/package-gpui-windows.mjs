import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { version } from './version.mjs'

const root = fileURLToPath(new URL('../', import.meta.url))
const target = 'x86_64-pc-windows-msvc'
const read = (p) => JSON.parse(fs.readFileSync(path.join(root, p), 'utf8'))
assert.equal(read('tool-bundle/manifest.json').target, target)
const cli = path.join(root, 'binaries', `compresso-cli-${target}.exe`)
if (process.platform === 'win32') execFileSync(cli, ['--help'])
const out = path.join(root, 'target/release/bundle/nsis')
fs.mkdirSync(out, { recursive: true })
const installer = path.join(out, `CompressO_${version}_x64-setup.exe`)
fs.rmSync(installer, { force: true })

// Generate the Open With entries from the same list as the Linux packages.
const extensions = read('packaging/file-associations.json').flatMap((a) => a.ext)
const include = [`!define VERSION "${version}"`]
for (const action of ['Register', 'Unregister']) {
  include.push(`!macro ${action}Extensions`)
  for (const ext of extensions) {
    assert.match(ext, /^[a-z0-9]+$/)
    include.push(`  !insertmacro ${action}Extension "${ext}"`)
  }
  include.push('!macroend')
}
// Only uninstall resources that this installer owns, even in a custom folder.
include.push('!macro RemoveResources')
function cleanup(dir) {
  for (const item of fs.readdirSync(path.join(root, dir), { withFileTypes: true })) {
    const file = dir + '\\' + item.name
    if (item.isDirectory()) cleanup(path.join(dir, item.name))
    else include.push(`  Delete "$INSTDIR\\${file.replaceAll('/', '\\')}"`)
  }
  include.push(`  RMDir "$INSTDIR\\${dir.replaceAll('/', '\\')}"`)
}
cleanup('LICENSES')
cleanup('tool-bundle')
include.push('!macroend')
fs.writeFileSync(path.join(out, 'config.nsh'), include.join('\n') + '\n')
execFileSync('makensis', ['packaging/windows/installer.nsi'], { cwd: root, stdio: 'inherit' })
assert.ok(fs.statSync(installer).size > fs.statSync(cli).size)
