import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { generate } from '../scripts/winget.mjs'

const installer = Buffer.from('test installer')
const digest = createHash('sha256').update(installer).digest('hex')
const asset = {
  name: 'CompressO_5.0.0_x64.exe',
  state: 'uploaded',
  size: installer.length,
  digest: `sha256:${digest}`,
  browser_download_url: 'https://github.com/codeforreal1/compressO/releases/download/5.0.0/CompressO_5.0.0_x64.exe',
}
const stable = { tag_name: '5.0.0', draft: false, prerelease: false, assets: [asset] }

function output(t) {
  const dir = mkdtempSync(join(tmpdir(), 'compresso-winget-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  return dir
}

test('stable WinGet package matches the per-user NSIS installer', (t) => {
  const root = output(t)
  const dir = generate(stable, installer, root)
  assert.equal(dir, join(root, 'manifests', 'c', 'CodeForReal', 'CompressO', '5.0.0'))
  assert.equal(readdirSync(dir).length, 3)
  const yaml = readFileSync(join(dir, 'CodeForReal.CompressO.installer.yaml'), 'utf8')
  for (const value of [
    'InstallerType: nullsoft', 'Scope: user', '\nProductCode: CompressO\n',
    'Publisher: Code For Real', 'DisplayName: CompressO', 'Architecture: x64',
    asset.browser_download_url, digest.toUpperCase(),
  ]) assert.ok(yaml.includes(value), value)
})

test('WinGet generation rejects drafts, prereleases and non-stable tags', (t) => {
  const root = output(t)
  for (const changes of [
    { draft: true }, { prerelease: true }, { tag_name: '5.0.0-beta.1' }, { tag_name: '5.0.0-rc.1' },
  ]) assert.throws(() => generate({ ...stable, ...changes }, installer, root))
  assert.deepEqual(readdirSync(root), [])
})

test('WinGet requires a matching uploaded Windows asset and SHA-256', (t) => {
  const root = output(t)
  for (const changes of [
    { state: 'new' }, { name: 'wrong.exe' }, { digest: null }, { size: 0 },
    { browser_download_url: 'https://example.org/wrong.exe' },
  ]) assert.throws(() => generate({ ...stable, assets: [{ ...asset, ...changes }] }, installer, root))
  assert.throws(() => generate(stable, Buffer.alloc(installer.length), root), /checksum mismatch/)
  assert.deepEqual(readdirSync(root), [])
})
