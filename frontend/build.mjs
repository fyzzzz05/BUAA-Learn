import {build} from 'esbuild'
import {execFileSync} from 'node:child_process'
import {copyFile} from 'node:fs/promises'

// React + TypeScript bundle for the native Tauri WebView
await build({
  entryPoints: ['src/app/main.tsx'],
  outfile: 'webview/app.js',
  bundle: true,
  format: 'esm',
  platform: 'browser',
  target: 'es2022',
  jsx: 'automatic',
  minify: true,
  legalComments: 'eof',
  define: {'process.env.NODE_ENV': '"production"'},
})

execFileSync(
  process.execPath,
  [
    'node_modules/@tailwindcss/cli/dist/index.mjs',
    '-i',
    'src/app/styles/theme.css',
    '-o',
    'webview/app.css',
    '--minify',
  ],
  {stdio: 'inherit'},
)

await copyFile('src/shared/ui/arc/LICENSE', 'webview/LICENSE-UIArc.txt')

if (!process.argv.includes('--desktop-only')) {
  await build({
    entryPoints: ['src/features/automations/mount.tsx'],
    outfile: '../native/macos-login/Resources/automation-bundle.js',
    bundle: true,
    format: 'iife',
    globalName: 'BuaaAutomation',
    platform: 'browser',
    target: 'es2022',
    jsx: 'automatic',
    minify: true,
    legalComments: 'eof',
    define: {'process.env.NODE_ENV': '"production"'},
  })
  await import('./build-timetable.mjs')
}
