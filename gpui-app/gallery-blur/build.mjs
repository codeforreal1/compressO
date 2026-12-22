// Development only. Keep the experimental renderer out of CompressO's dependency graph.
import { execFileSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const cwd = fileURLToPath(new URL('.', import.meta.url))
const rev = '198635ca8435c38dd4dfe796089145cdbefae36c'
const source = 'target/gpui'
function run(command, ...args) {
  execFileSync(command, args, { cwd, stdio: 'inherit' })
}
if (!existsSync(new URL('./target/gpui', import.meta.url))) {
  run('git', 'init', source)
  run(
    'git',
    '-C',
    source,
    'fetch',
    '--depth=1',
    'https://github.com/BumpyClock/gpui',
    rev,
  )
  run('git', '-C', source, 'checkout', '--detach', rev)
}
const head = execFileSync('git', ['-C', source, 'rev-parse', 'HEAD'], {
  cwd,
  encoding: 'utf8',
})
if (head.trim() !== rev)
  throw new Error('Unexpected GPUI revision in gallery-blur/target/gpui')
run('cargo', 'build', '--locked', '--target-dir', 'target')
