import {build} from 'esbuild'
import {execFileSync} from 'node:child_process'
import {copyFile} from 'node:fs/promises'

// Unified React 19 + TypeScript SPA bundle for Web & Electron desktop
await build({
  entryPoints: ['src/app/main.tsx'],
  outfile: '../buaa_agent/static/app.js',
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
    '../buaa_agent/static/app.css',
    '--minify',
  ],
  {stdio: 'inherit'},
)

await copyFile('src/shared/ui/arc/LICENSE', '../buaa_agent/static/LICENSE-UIArc.txt')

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
