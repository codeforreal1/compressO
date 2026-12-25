// Run from the repository root. With two paths, validate the staged GitHub
// release and updater manifest before replacing a previous draft.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

import { updaterFiles } from './verify-updater/assets.mjs'

const read = (file) => readFileSync(file, 'utf8')
import { version } from './version.mjs'
const archVersion = version.replaceAll('-', '_')
if (process.env.VERSION) assert.equal(process.env.VERSION, version)

const lines = read('CHANGELOG.md').split('\n')
const start = lines.findIndex((line) => line.trim() === `### ${version}`)
assert.ok(start >= 0, `Missing CHANGELOG.md section for ${version}`)
const end = lines.findIndex((line, i) => i > start && /^###\s/.test(line))
const notes = lines
  .slice(start + 1, end < 0 ? undefined : end)
  .join('\n')
  .trim()
assert.ok(notes, 'Empty release notes')
const beta = /-beta\.\d+$/.test(version)
const body = read('.github/release-template.md')
  .replaceAll('{{channel}}', beta ? 'beta' : 'stable')
  .replaceAll('{{cask}}', beta ? 'compresso@beta' : 'compresso')
  .replace('{{betaNotice}}', beta
    ? '**Beta release.** Download the installer below or use Homebrew on macOS. The in-app updater only offers stable releases.\n'
    : '')
  .replace('{{caskNotice}}', beta
    ? 'Switching from stable? Quit CompressO and run `brew uninstall --cask compresso` first. Leave out `--zap` to keep your app data.\n\n'
    : '')
  .replaceAll('{{revision}}', process.env.GITHUB_SHA || 'main')
  .replaceAll('{{version}}', version)
  .replaceAll('{{archVersion}}', archVersion)
  .replace('{{changelog}}', () => notes)
assert.ok(!body.includes('{{'), 'Unresolved release placeholder')

const prefix = `CompressO_${version}`
const downloads = [
  `${prefix}_aarch64.dmg`,
  `${prefix}_x64.dmg`,
  `${prefix}_x64.exe`,
  `${prefix}_amd64.deb`,
  `${prefix}_amd64.AppImage`,
  `${prefix}_x86_64.rpm`,
  `compresso-bin-${archVersion}-1-x86_64.pkg.tar.zst`,
]
for (const name of downloads) {
  assert.ok(body.includes(name), `Release notes must mention ${name}`)
}

const [releasePath, manifestPath] = process.argv.slice(2)
if (!releasePath) {
  process.stdout.write(body)
} else {
  const release = JSON.parse(read(releasePath))
  const manifest = JSON.parse(read(manifestPath))
  assert.equal(release.draft, true)
  assert.equal(release.tag_name, process.env.DRAFT_TAG)
  assert.equal(release.target_commitish, process.env.GITHUB_SHA)
  assert.equal(manifest.version, version)
  assert.equal(manifest.notes, notes)
  const assets = new Set(
    release.assets
      .filter((asset) => asset.state === 'uploaded' && asset.size > 0)
      .map((asset) => asset.name),
  )
  const check = (name) => assert.ok(assets.has(name), `Missing asset: ${name}`)
  for (const name of downloads) check(name)
  check(`compresso-bin-${version}-aur.tar.gz`)
  check(`${prefix}_dependency-sources.tar.gz`)
  check('latest.json')
  for (const { name, sidecar } of updaterFiles(
    manifest,
    process.env.GITHUB_REPOSITORY,
  )) {
    check(name)
    check(sidecar)
  }
}
