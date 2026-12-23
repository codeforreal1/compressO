// Check literal GPUI lookups, indirect key references and common UI string
// literals. Exclude the development gallery and the static fallback table.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(fileURLToPath(import.meta.url), '..', '..')
const localesDir = join(root, 'assets', 'locales')

function* walk(dir) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) yield* walk(p)
    else if (p.endsWith('.rs')) yield p
  }
}

function flatten(obj, prefix = '', out = {}) {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k
    if (v && typeof v === 'object') flatten(v, key, out)
    else out[key] = v
  }
  return out
}

const used = new Map() // key -> [files]
const english = flatten(
  JSON.parse(readFileSync(join(localesDir, 'en.json'), 'utf8')),
)
let failed = false
const keyRe = /\b(t_or|t_fmt|t|setting_link)\(\s*"([^"]+)"/g
const uiLiteral =
  /\.(?:child|label|title|placeholder|tooltip|description|hint|aria_label|set_title|add_filter|tip)\(\s*"([A-Za-z]+ [A-Za-z][^"\n]*)"/g
for (const file of walk(join(root, 'src'))) {
  const path = relative(root, file).replaceAll('\\', '/')
  if (path.startsWith('src/gallery/') || path === 'src/i18n.rs') continue
  const text = readFileSync(file, 'utf8').replace(/^[ \t]*\/\/.*$/gm, '')
  for (const [, label] of text.matchAll(uiLiteral)) {
    failed = true
    errorLine(`${path}: translate UI text "${label}"`)
  }
  // Some widgets pass keys through option tables before looking them up.
  for (const [, key] of text.matchAll(/"(\w+(?:\.\w+)+)"/g)) {
    if (key in english && !used.has(key)) used.set(key, [path])
  }
  // The subtitle picker constructs its translation key from the track code.
  if (path === 'src/app/video_screen.rs') {
    const list = text.match(/const SUBTITLE_LANGUAGES[^=]*=\s*&\[([\s\S]*?)\];/)
    if (!list) throw new Error('Cannot locate the subtitle language table')
    for (const [, code] of list[1].matchAll(/\(\s*"([a-z]{3})",/g)) {
      if (code !== 'und') used.set(`subtitles.languages.${code}`, [path])
    }
  }
  for (const m of text.matchAll(keyRe)) {
    const [, fn, key] = m
    if (fn !== 't_fmt' && english[key]?.includes('{{')) {
      failed = true
      process.stderr.write(`${relative(root, file)} needs t_fmt for ${key}\n`)
    }
    if (!used.has(key)) used.set(key, [])
    used.get(key).push(relative(root, file))
  }
}

for (const name of readdirSync(localesDir)
  .filter((f) => f.endsWith('.json'))
  .sort()) {
  const locale = flatten(
    JSON.parse(readFileSync(join(localesDir, name), 'utf8')),
  )
  const missing = [...used.keys()].filter((k) => !locale[k]?.trim())
  // A copied English sentence passes key and placeholder checks. Exclude
  // language names (proper nouns) and short labels shared across languages.
  if (name !== 'en.json') {
    for (const [key, source] of Object.entries(english)) {
      if (key.startsWith('subtitles.languages.') || source !== locale[key])
        continue
      const phrase = source.replace(/{{.*?}}/g, '')
      if (/[a-zA-Z]\s+[a-zA-Z]/.test(phrase)) {
        failed = true
        errorLine(`${name}: review untranslated English in ${key}`)
      }
    }
  }
  if (missing.length > 0) {
    failed = true
    errorLine(`${name}: missing ${missing.length} key(s)`)
    for (const k of missing) {
      errorLine(`  ${k}  (used in ${[...new Set(used.get(k))].join(', ')})`)
    }
  }
}

function errorLine(message) {
  process.stderr.write(`${message}\n`)
}

if (failed) {
  errorLine('\nGPUI translation check failed.')
  process.exit(1)
}
process.stdout.write(
  `i18n check passed: ${used.size} GPUI keys present in all locales.\n`,
)
