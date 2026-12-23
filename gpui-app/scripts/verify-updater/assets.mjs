import assert from 'node:assert/strict'

// Validate the mapping as well as the signatures. A correctly signed Intel
// archive would still be the wrong download for an Apple silicon Mac.
export function updaterFiles({ version, platforms }, repository) {
  const prefix = `CompressO_${version}`
  const expected = {
    'darwin-aarch64': `${prefix}_aarch64.app.tar.gz`,
    'darwin-x86_64': `${prefix}_x64.app.tar.gz`,
    'windows-x86_64': `${prefix}_x64.exe`,
    'linux-x86_64': `${prefix}_amd64.AppImage`,
    'linux-x86_64-appimage': `${prefix}_amd64.AppImage`,
    'linux-x86_64-deb': `${prefix}_amd64.deb`,
    'linux-x86_64-rpm': `${prefix}_x86_64.rpm`,
    'linux-x86_64-arch': `compresso-bin-${version.replaceAll('-', '_')}-1-x86_64.pkg.tar.zst`,
  }
  assert.deepEqual(Object.keys(platforms).sort(), Object.keys(expected).sort())
  const files = new Map()
  for (const [platform, name] of Object.entries(expected)) {
    const { url, signature } = platforms[platform]
    assert.equal(
      url,
      `https://github.com/${repository}/releases/download/${version}/${name}`,
    )
    assert.ok(signature?.trim(), `Empty signature for ${name}`)
    const sidecar =
      name.endsWith('.rpm') || name.endsWith('.pkg.tar.zst')
        ? `${name}.updater.sig`
        : `${name}.sig`
    if (files.has(name)) {
      assert.equal(
        files.get(name).signature,
        signature.trim(),
        'Conflicting AppImage signatures',
      )
    }
    files.set(name, { name, sidecar, signature: signature.trim() })
  }
  return [...files.values()]
}
