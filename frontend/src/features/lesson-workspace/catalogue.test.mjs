import test from 'node:test'
import assert from 'node:assert/strict'
import {buildSync} from 'esbuild'

const {outputFiles: [bundle]} = buildSync({
  entryPoints: [new URL('./catalogue.ts', import.meta.url).pathname],
  bundle: true, write: false, format: 'esm', target: 'es2022',
})
const {lessonWeek, needsCatalogueRefresh} = await import(
  `data:text/javascript;base64,${Buffer.from(bundle.text).toString('base64')}`
)

test('academic weeks use the Shanghai Monday boundary, not the first recording', () => {
  const term = {start: '2026-09-07', weeks: 19}
  assert.equal(lessonWeek('2026-09-13T15:59:59Z', term), 1)
  assert.equal(lessonWeek('2026-09-13T16:00:00Z', term), 2)
  assert.equal(lessonWeek('2026-12-18', term), 15)
  assert.equal(lessonWeek('2027-01-18', term), null)
  assert.equal(lessonWeek('2026-09-06', term), null)
  assert.equal(lessonWeek('invalid', term), null)
  assert.equal(lessonWeek('2026-12-18', {}), null)
})

test('only a recent usable catalogue skips the background request', () => {
  const time = '2026-09-07T00:00:00Z'
  const now = Date.parse(time)
  assert.equal(needsCatalogueRefresh([], time, now), true)
  assert.equal(needsCatalogueRefresh([{}], time, now), false)
  assert.equal(needsCatalogueRefresh([{}], time, now + 300_000), true)
  assert.equal(needsCatalogueRefresh([{}], null, now), true)
})
