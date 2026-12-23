import test from 'node:test'
import assert from 'node:assert/strict'
import {
  MODEL_PRESETS,
  buildModelFingerprint,
  detectInitialPreset,
  detectPresetByUrl,
  mergeModelOptions,
  normalizeBaseUrl,
} from './modelPresets.ts'

test('unconfigured default selects zhipu glm-4.7-flash', () => {
  assert.deepEqual(detectInitialPreset(null), {
    presetId: 'zhipu',
    baseUrl: 'https://open.bigmodel.cn/api/paas/v4',
    model: 'glm-4.7-flash',
  })
  assert.deepEqual(
    detectInitialPreset({ready: false, base_url: 'https://api.openai.com/v1/', model: '', has_key: false}),
    {
      presetId: 'zhipu',
      baseUrl: 'https://open.bigmodel.cn/api/paas/v4',
      model: 'glm-4.7-flash',
    },
  )
})

test('saved provider config resolves to matching preset including ollama localhost alias', () => {
  assert.deepEqual(
    detectInitialPreset({ready: true, base_url: 'https://api.deepseek.com/v1/', model: 'deepseek-chat', has_key: true}),
    {
      presetId: 'deepseek',
      baseUrl: 'https://api.deepseek.com/v1',
      model: 'deepseek-chat',
    },
  )
  assert.equal(detectPresetByUrl('http://localhost:11434/v1/'), 'ollama')
  assert.equal(detectPresetByUrl('http://127.0.0.1:11434/v1'), 'ollama')
  assert.equal(detectPresetByUrl('https://relay.example.com/v1'), 'custom')
  assert.deepEqual(
    detectInitialPreset({ready: false, base_url: 'https://api.openai.com/v1', model: 'gpt-4o-mini', has_key: false}),
    {
      presetId: 'openai',
      baseUrl: 'https://api.openai.com/v1',
      model: 'gpt-4o-mini',
    },
  )
})

test('fingerprint changes when url, model, key, or saved-key reuse changes', () => {
  const base = buildModelFingerprint('https://api.deepseek.com/v1/', 'deepseek-chat', '', true)
  assert.equal(base, buildModelFingerprint('https://api.deepseek.com/v1', ' deepseek-chat ', '', true))
  assert.notEqual(base, buildModelFingerprint('https://api.openai.com/v1', 'deepseek-chat', '', true))
  assert.notEqual(base, buildModelFingerprint('https://api.deepseek.com/v1', 'deepseek-reasoner', '', true))
  assert.notEqual(base, buildModelFingerprint('https://api.deepseek.com/v1', 'deepseek-chat', 'sk-new', true))
  assert.notEqual(base, buildModelFingerprint('https://api.deepseek.com/v1', 'deepseek-chat', '', false))
})

test('normalizeBaseUrl and mergeModelOptions preserve order without duplicates', () => {
  assert.equal(normalizeBaseUrl('  https://open.bigmodel.cn/api/paas/v4/// '), 'https://open.bigmodel.cn/api/paas/v4')
  assert.deepEqual(
    mergeModelOptions(['b', 'a', 'b', ''], ['c', 'a'], ' x '),
    ['x', 'c', 'a', 'b'],
  )
})

test('preset labels omit free-tier wording and avoid glm-5.3-flash', () => {
  for (const preset of MODEL_PRESETS) {
    assert.ok(!preset.label.includes('免费'), `unexpected label: ${preset.label}`)
    assert.ok(!preset.keyLinkLabel?.includes('免费'))
    assert.ok(preset.defaultModel !== 'glm-5.3-flash')
    assert.ok(!preset.recommendedModels.includes('glm-5.3-flash'))
  }
})
