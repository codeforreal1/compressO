// Compatibility entry point until the standalone workspace moves to the root.
import { fileURLToPath } from 'node:url'

process.chdir(fileURLToPath(new URL('../gpui-app/', import.meta.url)))
await import('../gpui-app/scripts/package-gpui-windows.mjs')
