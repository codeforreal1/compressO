import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { closeSync, mkdtempSync, openSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { updaterFiles } from './assets.mjs'

const [releasePath, manifestPath] = process.argv.slice(2)
const release = JSON.parse(readFileSync(releasePath, 'utf8'))
const repository = process.env.GITHUB_REPOSITORY
assert.equal(release.draft, true)
assert.equal(String(release.id), process.env.DRAFT_ID)

// Download by staging asset ID. Final version URLs still point to the
// previous release or return 404 until the draft is published.
function download(name, output = 'pipe') {
  const asset = release.assets.find((item) => item.name === name)
  assert.ok(Number.isSafeInteger(asset?.id), `Missing staged asset: ${name}`)
  return execFileSync(
    'gh',
    [
      'api',
      '-H',
      'Accept: application/octet-stream',
      `repos/${repository}/releases/assets/${asset.id}`,
    ],
    { stdio: ['ignore', output, 'inherit'] },
  )
}

const manifest = download('latest.json')
assert.ok(
  manifest.equals(readFileSync(manifestPath)),
  'Staged latest.json differs from generated manifest',
)
const files = updaterFiles(JSON.parse(manifest.toString()), repository)
const dir = mkdtempSync(join(tmpdir(), 'compresso-update-'))
try {
  const path = join(dir, 'download')
  for (const { name, sidecar, signature } of files) {
    process.stdout.write(`Verifying ${name}\n`)
    assert.equal(
      download(sidecar).toString().trim(),
      signature,
      `Signature mismatch for ${name}`,
    )
    const fd = openSync(path, 'w')
    try {
      download(name, fd)
    } finally {
      closeSync(fd)
    }
    execFileSync(
      'scripts/verify-updater/target/release/verify-updater',
      [path],
      {
        input: signature,
        stdio: ['pipe', 'inherit', 'inherit'],
      },
    )
  }
} finally {
  rmSync(dir, { recursive: true })
}
