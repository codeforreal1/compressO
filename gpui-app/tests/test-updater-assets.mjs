import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'

import { updaterFiles } from '../scripts/verify-updater/assets.mjs'

test('release verifier matches the generated update manifest and rejects platform swaps', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'compresso-manifest-'))
  t.after(() => rmSync(dir, { recursive: true }))
  mkdirSync(join(dir, 'scripts'))
  for (const path of [
    'scripts/generate-latest-json.mjs',
    'Cargo.toml',
    'scripts/version.mjs',
    'CHANGELOG.md',
  ]) {
    copyFileSync(path, join(dir, path))
  }
  execFileSync(process.execPath, ['scripts/generate-latest-json.mjs'], {
    cwd: dir,
    stdio: 'pipe',
  })
  const manifest = JSON.parse(readFileSync(join(dir, 'latest.json'), 'utf8'))
  const files = () => updaterFiles(manifest, 'codeforreal1/compressO')
  assert.throws(files, /Empty signature/)
  for (const entry of Object.values(manifest.platforms))
    entry.signature = 'fixture'
  assert.equal(files().length, 7)
  assert.equal(
    files().filter(({ sidecar }) => sidecar.endsWith('.updater.sig')).length,
    2,
  )

  const platforms = manifest.platforms
  platforms['linux-x86_64'].signature = 'different'
  assert.throws(files, /Conflicting AppImage signatures/)
  platforms['linux-x86_64'].signature = 'fixture'
  platforms['darwin-aarch64'] = platforms['darwin-x86_64']
  assert.throws(files, assert.AssertionError)
})
