import {build} from 'esbuild'
import {execFileSync} from 'node:child_process'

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
