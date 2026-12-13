import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import ts from 'typescript'

const source = readFileSync(
  new URL('../src/utils/string.ts', import.meta.url),
  'utf8',
)
const { outputText } = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.CommonJS },
})

const exports = {}
new Function('exports', 'require', outputText)(exports, (name) => {
  throw new Error(`Unexpected import: ${name}`)
})

const { parseTimecode } = exports

const scrubSource = readFileSync(
  new URL('../src/utils/timeScrub.ts', import.meta.url),
  'utf8',
)
const scrubOutput = ts.transpileModule(scrubSource, {
  compilerOptions: { module: ts.ModuleKind.CommonJS },
}).outputText
const scrubExports = {}
new Function('exports', 'require', scrubOutput)(scrubExports, (name) => {
  throw new Error(`Unexpected import: ${name}`)
})
const { getScrubbedSeconds } = scrubExports

test('parses a time typed as seconds', () => {
  assert.equal(parseTimecode('75'), 75)
  assert.equal(parseTimecode('0'), 0)
  assert.equal(parseTimecode('12.5'), 12.5)
})

test('parses minutes and seconds', () => {
  assert.equal(parseTimecode('1:15'), 75)
  assert.equal(parseTimecode('01:02.5'), 62.5)
  assert.equal(parseTimecode(' 1 : 02 '), 62)
  assert.equal(parseTimecode('90:00'), 5400)
})

test('parses hours, minutes and seconds', () => {
  assert.equal(parseTimecode('01:02:03'), 3723)
  assert.equal(parseTimecode('1:02:03.5'), 3723.5)
  assert.equal(parseTimecode('10:00:00'), 36000)
})

test('rejects text that is not a time', () => {
  for (const text of [
    '',
    '   ',
    'abc',
    '-1',
    '1:-2',
    '1::2',
    '1:2:3:4',
    '1:2s',
    '.5',
  ]) {
    assert.equal(
      parseTimecode(text),
      null,
      `expected ${JSON.stringify(text)} to be rejected`,
    )
  }
})

test('scrubbing moves in the drag direction', () => {
  assert.equal(getScrubbedSeconds(0), 0)
  assert.equal(getScrubbedSeconds(100), 22)
  assert.equal(getScrubbedSeconds(-100), -22)
})

test('scrubbing accelerates the farther it is dragged', () => {
  const perPixelNear = getScrubbedSeconds(10) / 10
  const perPixelFar = getScrubbedSeconds(100) / 100
  assert.ok(perPixelFar > perPixelNear)
  assert.ok(getScrubbedSeconds(200) > getScrubbedSeconds(100) * 2)
})
