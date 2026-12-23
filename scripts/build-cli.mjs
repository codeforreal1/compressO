import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const run = (program, args, options = {}) =>
  execFileSync(program, args, { encoding: 'utf8', ...options })
const host = run('rustc', ['-vV']).match(/^host: (.+)$/m)?.[1]
const target = process.env.TARGET || host
const isDebug = process.argv.includes('--debug')
const extension = target.includes('windows') ? '.exe' : ''
const manifest = path.join(root, 'Cargo.toml')

run(
  'cargo',
  [
    'build',
    '--locked',
    '--manifest-path',
    manifest,
    '--package',
    'compresso-cli',
    '--target',
    target,
    ...(isDebug ? [] : ['--release']),
  ],
  { stdio: 'inherit' },
)

const built = path.join(
  root,
  'target',
  target,
  isDebug ? 'debug' : 'release',
  `compresso-cli${extension}`,
)
const destination = path.join(root, 'binaries')
fs.mkdirSync(destination, { recursive: true })
fs.copyFileSync(
  built,
  path.join(destination, `compresso-cli-${target}${extension}`),
)
process.stdout.write(`Command line tool built for ${target}\n`)
