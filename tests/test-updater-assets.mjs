import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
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

test('release notes use the matching Homebrew cask for every command', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'compresso-notes-'))
  t.after(() => rmSync(dir, { recursive: true }))
  mkdirSync(join(dir, '.github'))
  copyFileSync('.github/release-template.md', join(dir, '.github/release-template.md'))
  mkdirSync(join(dir, 'scripts', 'verify-updater'), { recursive: true })
  const script = join(dir, 'scripts/release-notes.mjs')
  copyFileSync('scripts/release-notes.mjs', script)
  copyFileSync('scripts/version.mjs', join(dir, 'scripts/version.mjs'))
  copyFileSync('scripts/verify-updater/assets.mjs', join(dir, 'scripts/verify-updater/assets.mjs'))
  for (const [version, token] of [['5.0.0-beta.1', 'compresso@beta'], ['5.0.0', 'compresso']]) {
    writeFileSync(join(dir, 'Cargo.toml'), `[workspace.package]\nversion = "${version}"`)
    writeFileSync(join(dir, 'CHANGELOG.md'), `### ${version}\nRelease notes\n`)
    const body = execFileSync(process.execPath, [script], {
      cwd: dir, encoding: 'utf8', env: { ...process.env, VERSION: version },
    })
    assert.doesNotMatch(body, /-aur\.tar\.gz/)
    assert.match(body, /-x86_64\.pkg\.tar\.zst/)
    const install = `brew install --cask codeforreal1/tap/${token}`
    assert.deepEqual(body.match(/^brew .+$/gm), [
      install,
      `brew upgrade --cask codeforreal1/tap/${token}`,
      `brew uninstall --cask --force ${token}`,
      install,
    ])
  }
})
