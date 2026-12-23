import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

const cargo = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8')
export const version = cargo.match(/^\[workspace\.package\]\s+version = "([^"]+)"/m)?.[1]
if (!version) throw new Error('Missing workspace version in Cargo.toml')
if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url)
  process.stdout.write(version + '\n')
