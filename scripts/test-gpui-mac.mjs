// Run against a packaged macOS release with a fresh, disposable Tauri profile.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const bin = path.join(
  root,
  'gpui-app/target/release/bundle/macos/CompressO.app/Contents/MacOS',
)
const profile = fs.mkdtempSync('/tmp/compresso-mac-')
const env = {
  ...process.env,
  HOME: profile,
  XDG_RUNTIME_DIR: profile,
  XDG_CONFIG_HOME: profile,
  XDG_DATA_HOME: profile,
  COMPRESSO_DATA_DIR: profile,
  // If the isolated app exits, never fall back to a LaunchServices launch.
  COMPRESSO_APP: path.join(profile, 'no-fallback'),
}
const write = (file, data) =>
  fs.writeFileSync(path.join(profile, file), JSON.stringify(data))
const read = (file) =>
  JSON.parse(fs.readFileSync(path.join(profile, file), 'utf8'))
function cli(...args) {
  return JSON.parse(
    execFileSync(path.join(bin, 'compresso-cli'), [...args, '--json'], {
      env,
      encoding: 'utf8',
      timeout: 90000,
    }),
  )
}

let app
try {
  const webkit = path.join(
    profile,
    'Library/WebKit/com.compresso.app/WebsiteData/Default/Origin/LocalStorage',
  )
  fs.mkdirSync(webkit, { recursive: true })
  const prefs = {
    cpuThreadLimit: '3',
    showMenuBarIcon: 'false',
    copyBatchOutputToClipboard: 'false',
    outputFilePrefix: 'legacy-',
    saveLocation: 'sameFolder',
    dropZoneImagePresetId: 'previous',
    watchedFolders: JSON.stringify([
      {
        id: 'legacy',
        path: profile,
        isEnabled: false,
        presetIds: { image: 'previous' },
      },
    ]),
    presets: JSON.stringify({
      schemaVersion: 1,
      defaultPresetIds: { image: 'previous' },
      presets: [
        {
          id: 'previous',
          name: 'Previous preset',
          mediaType: 'image',
          settings: { quality: 71 },
        },
      ],
    }),
    language: 'de',
    theme: 'light',
    primaryColor: '#112233',
    tintedWindow: 'true',
    tintOpacity: '68',
  }
  const rows = Object.entries(prefs).map(
    ([key, value]) =>
      `('${key}',X'${Buffer.from(value, 'utf16le').toString('hex')}')`,
  )
  execFileSync(
    '/usr/bin/sqlite3',
    [
      path.join(webkit, 'localstorage.sqlite3'),
      `CREATE TABLE ItemTable(key TEXT PRIMARY KEY,value BLOB); INSERT INTO ItemTable VALUES ${rows.join(',')};`,
    ],
    { env },
  )
  write('history.json', [
    {
      id: 'old',
      completedAt: 1000,
      mediaType: 'image',
      source: 'main',
      originalPath: path.join(profile, 'legacy.png'),
    },
  ])
  const input = path.join(profile, 'sample.png')
  const out = path.join(profile, 'out')
  fs.mkdirSync(out)
  fs.copyFileSync(path.join(root, 'src-tauri/icons/128x128.png'), input)

  app = spawn(path.join(bin, 'CompressO'), ['--background'], {
    env,
    stdio: 'inherit',
  })
  const socket = path.join(profile, 'cli.sock')
  for (
    let i = 0;
    i < 300 && !fs.existsSync(socket) && app.exitCode === null;
    i++
  )
    await delay(100)
  assert.ok(
    fs.existsSync(socket),
    'Expected a CLI socket in the temporary profile',
  )
  assert.ok(
    cli('presets', 'list').presets.some(
      (p) => p.name === 'Previous preset' && p.isDefault,
    ),
  )
  assert.equal(cli('history', 'list').entries[0].id, 'old')
  assert.equal(cli('settings', 'get', 'cpuThreadLimit').value, 3)
  assert.equal(
    cli(
      'compress',
      input,
      `--output=${out}`,
      '--skip-larger-outputs=0',
      '--replace-original-files=0',
    ).status,
    'ok',
  )
  assert.equal(fs.readdirSync(out).length, 1)
  for (let i = 0; i < 150 && app.exitCode === null; i++) await delay(100)
  assert.equal(
    app.exitCode,
    0,
    'Background app should exit after the CLI disconnects',
  )
  assert.equal(read('history.json').length, 2)
  assert.equal(read('webstorage-v1.complete'), 1)
  const { settings } = read('settings.json')
  assert.equal(settings.cpuThreadLimit, 3)
  assert.equal(settings.copyBatchOutputToClipboard, false)
  assert.equal(settings.outputFileNameTemplate, 'legacy-{name}')
  assert.equal(settings.dropZoneImagePresetId, 'previous')
  assert.equal(settings.watchedFolders[0].presetIds.image, 'previous')
  assert.equal(read('presets.json').defaultPresetIds.image, 'previous')
  const ui = read('ui_preferences.json')
  assert.equal(ui.language, 'de')
  assert.equal(ui.theme, 'light')
  assert.deepEqual(ui.primaryColor, [17, 34, 51])
  assert.equal(ui.tintedWindow, true)
  assert.equal(ui.tintOpacity, 68)
} finally {
  if (app?.exitCode === null) app.kill()
  fs.rmSync(profile, { recursive: true, force: true })
}
