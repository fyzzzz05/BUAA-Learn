import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import test from 'node:test'
import {transformSync} from 'esbuild'

const source = readFileSync(new URL('./updateCheck.ts', import.meta.url), 'utf8')
const {code} = transformSync(source, {loader: 'ts', format: 'esm', target: 'es2022'})
const {
  UPDATE_CHECK_INTERVAL_MS,
  readCachedUpdate,
  shouldRunSilentUpdateCheck,
} = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

const sampleUpdate = {
  current_version: '0.4.0',
  update_available: true,
  latest_version: '0.4.1',
  release_url: 'https://github.com/fyzzzz05/BUAA-Learn/releases/tag/desktop-v0.4.1',
  download_url: 'https://github.com/fyzzzz05/BUAA-Learn/releases/download/desktop-v0.4.1/BUAA-Learn-0.4.1-mac-arm64.dmg',
  asset_name: 'BUAA-Learn-0.4.1-mac-arm64.dmg',
  notes: '- 修复已知问题',
}

test('first launch without cache runs silent update check', () => {
  assert.equal(readCachedUpdate(null, '0.4.0'), null)
  assert.equal(shouldRunSilentUpdateCheck(null, '0.4.0', 1_000_000), true)
})

test('same version within 24h reuses cached result and skips network check', () => {
  const checkedAt = 1_700_000_000_000
  const cache = {checkedAt, currentVersion: '0.4.0', result: sampleUpdate}

  assert.deepEqual(readCachedUpdate(cache, '0.4.0'), sampleUpdate)
  assert.equal(
    shouldRunSilentUpdateCheck(cache, '0.4.0', checkedAt + UPDATE_CHECK_INTERVAL_MS - 1),
    false,
  )
})

test('re-checks once 24h interval elapses', () => {
  const checkedAt = 1_700_000_000_000
  const cache = {checkedAt, currentVersion: '0.4.0', result: sampleUpdate}

  assert.equal(
    shouldRunSilentUpdateCheck(cache, '0.4.0', checkedAt + UPDATE_CHECK_INTERVAL_MS),
    true,
  )
})

test('upgraded app version invalidates old badge cache immediately', () => {
  const checkedAt = 1_700_000_000_000
  const cache = {checkedAt, currentVersion: '0.4.0', result: sampleUpdate}

  assert.equal(readCachedUpdate(cache, '0.4.1'), null)
  assert.equal(shouldRunSilentUpdateCheck(cache, '0.4.1', checkedAt + 1000), true)
})

test('corrupted cache and empty current version fail safely', () => {
  assert.equal(readCachedUpdate({checkedAt: 'bad'}, '0.4.0'), null)
  assert.equal(shouldRunSilentUpdateCheck({checkedAt: 'bad'}, '0.4.0', 1_000_000), true)
  assert.equal(readCachedUpdate(null, ''), null)
  assert.equal(shouldRunSilentUpdateCheck(null, '', 1_000_000), false)
})
