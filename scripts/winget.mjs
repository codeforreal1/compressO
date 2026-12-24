// Generate a reviewable winget-pkgs directory. This never submits a pull request.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

const id = 'CodeForReal.CompressO'
const repo = 'https://github.com/codeforreal1/compressO'
const schema = '1.28.0'

export function manifests(version, sha256) {
  assert.match(version, /^\d+\.\d+\.\d+$/, 'WinGet accepts stable CompressO versions only')
  assert.match(sha256, /^[a-f0-9]{64}$/i)
  const header = (kind) => `# yaml-language-server: $schema=https://aka.ms/winget-manifest.${kind}.${schema}.schema.json

PackageIdentifier: ${id}
PackageVersion: ${version}`
  return {
    [`${id}.yaml`]: `${header('version')}
DefaultLocale: en-US
ManifestType: version
ManifestVersion: ${schema}
`,
    [`${id}.locale.en-US.yaml`]: `${header('defaultLocale')}
PackageLocale: en-US
Publisher: Code For Real
PublisherUrl: https://codeforreal.com/
PublisherSupportUrl: ${repo}/issues
PackageName: CompressO
PackageUrl: https://compresso.codeforreal.com/
License: AGPL-3.0
LicenseUrl: ${repo}/blob/${version}/LICENSE
ShortDescription: Compress videos, images, audio and documents offline.
ReleaseNotesUrl: ${repo}/releases/tag/${version}
ManifestType: defaultLocale
ManifestVersion: ${schema}
`,
    [`${id}.installer.yaml`]: `${header('installer')}
InstallerType: nullsoft
ProductCode: CompressO
Scope: user
UpgradeBehavior: install
Commands:
- compresso
AppsAndFeaturesEntries:
- DisplayName: CompressO
  Publisher: Code For Real
  ProductCode: CompressO
Installers:
- Architecture: x64
  InstallerUrl: ${repo}/releases/download/${version}/CompressO_${version}_x64.exe
  InstallerSha256: ${sha256.toUpperCase()}
ManifestType: installer
ManifestVersion: ${schema}
`,
  }
}

export function generate(release, installer, output) {
  assert.equal(release.draft, false, 'Draft releases are not eligible')
  assert.equal(release.prerelease, false, 'Prereleases are not eligible')
  const version = release.tag_name
  const hash = createHash('sha256').update(installer).digest('hex')
  const files = manifests(version, hash)
  const name = `CompressO_${version}_x64.exe`
  const asset = release.assets.find((a) => a.name === name)
  assert.ok(asset && asset.state === 'uploaded' && asset.size > 0, 'Missing Windows installer')
  assert.equal(asset.browser_download_url, `${repo}/releases/download/${version}/${name}`)
  assert.equal(asset.size, installer.length)
  assert.equal(asset.digest, `sha256:${hash}`, 'Installer checksum mismatch')
  const dir = join(output, 'manifests', 'c', 'CodeForReal', 'CompressO', version)
  mkdirSync(dir, { recursive: true })
  for (const [file, content] of Object.entries(files)) {
    writeFileSync(join(dir, file), content, { flag: 'wx' })
  }
  return dir
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, , metadata, installer, output] = process.argv
  console.log(generate(JSON.parse(readFileSync(metadata, 'utf8')), readFileSync(installer), output))
}
