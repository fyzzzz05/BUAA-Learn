import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import test from 'node:test'
import {transformSync} from 'esbuild'

const source = readFileSync(new URL('./updateCheck.ts', import.meta.url), 'utf8')
const {code} = transformSync(source, {loader: 'ts', format: 'esm', target: 'es2022'})
const {
  UPDATE_CHECK_INTERVAL_MS,
  extractReleaseHighlights,
  extractReleaseSections,
  isUpdateDismissed,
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

test('extractReleaseHighlights parses concise markdown bullets and skips boilerplate', () => {
  const notes = [
    '## v0.5.0',
    '### 新增',
    '- **外部 AI 接入**（#126、#128）：新增 `buaa-learn-cli` 与 MCP 服务配置向导，支持一键复制提示词',
    '- 轻量自动同步近 14 天课堂数据，[查看说明](https://example.com)',
    '### 修复',
    '* 区分未开通录播与接口异常状态 (#127)',
    '- SHA256SUMS.txt 校验说明',
    '```bash',
    'shasum -a 256 BUAA-Learn.dmg',
    '```',
    '- 第 4 条核心改进',
    '- 第 5 条超出上限',
    'Full Changelog: https://github.com/fyzzzz05/BUAA-Learn/compare/v0.4.4...v0.5.0',
  ].join('\n')

  assert.deepEqual(extractReleaseHighlights(notes, 3), [
    '外部 AI 接入',
    '轻量自动同步近 14 天课堂数据，查看说明',
    '区分未开通录播与接口异常状态',
  ])
  assert.deepEqual(extractReleaseHighlights('修复了若干稳定性问题。', 3), ['修复了若干稳定性问题。'])
  assert.deepEqual(extractReleaseHighlights('', 3), [])

  // Plain-text notes (e.g. from Atom fallback) still group sections and strip PR details.
  const plainNotes = [
    '修复与优化',
    '保留学校接口真实报错与录播入口识别（#137）：修复 get-sub-info 非成功业务码等一堆详细说明。',
    '升级设置页「复制诊断信息」（#137）：新增内存脱敏异常记录。',
    '安装包',
    'macOS arm64 BUAA-Learn-0.5.1-mac-arm64.dmg',
  ].join('\n')
  assert.deepEqual(extractReleaseSections(plainNotes, 4), [
    {
      heading: '修复与优化',
      items: ['保留学校接口真实报错与录播入口识别', '升级设置页「复制诊断信息」'],
    },
  ])
})

test('isUpdateDismissed only matches the exact dismissed version', () => {
  assert.equal(isUpdateDismissed('0.5.0', '0.5.0'), true)
  assert.equal(isUpdateDismissed('0.5.0', '0.5.1'), false)
  assert.equal(isUpdateDismissed(null, '0.5.0'), false)
  assert.equal(isUpdateDismissed('0.5.0', null), false)
})
