import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import ts from 'typescript'

const source = readFileSync(
  new URL('../src/utils/mediaTab.ts', import.meta.url),
  'utf8',
)
const { outputText } = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.CommonJS },
})

const exports = {}
new Function('exports', 'require', outputText)(exports, (name) => {
  // The helper only imports a type, which the transpiled code drops
  throw new Error(`Unexpected import: ${name}`)
})

const { isMediaInTab, mediaTabOf, presentMediaTabs } = exports

const video = { type: 'video' }
const audio = { type: 'video', isAudioFile: true }
const image = { type: 'image' }
const document = { type: 'document' }

test('audio files are their own tab, not videos', () => {
  assert.equal(mediaTabOf(audio), 'audio')
  assert.equal(mediaTabOf(video), 'videos')
  assert.equal(mediaTabOf(image), 'images')
  assert.equal(mediaTabOf(document), 'documents')
})

test('a tab holds only its own kind of media', () => {
  assert.equal(isMediaInTab(audio, 'audio'), true)
  assert.equal(isMediaInTab(audio, 'videos'), false)
  assert.equal(isMediaInTab(video, 'audio'), false)
  assert.equal(isMediaInTab(document, 'documents'), true)
  assert.equal(isMediaInTab(document, 'all'), true)
})

test('only the kinds in the batch get a tab, in a fixed order', () => {
  assert.deepEqual(presentMediaTabs([document, document]), ['documents'])
  assert.deepEqual(presentMediaTabs([audio, video, image, document]), [
    'videos',
    'images',
    'audio',
    'documents',
  ])
  assert.deepEqual(presentMediaTabs([document, audio, image]), [
    'images',
    'audio',
    'documents',
  ])
  assert.deepEqual(presentMediaTabs([]), [])
})
