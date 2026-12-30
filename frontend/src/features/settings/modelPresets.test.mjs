import test from 'node:test'
import assert from 'node:assert/strict'
import {
  MODEL_PRESETS,
  buildModelFingerprint,
  detectInitialPreset,
  detectPresetByUrl,
  normalizeBaseUrl,
  resolveDisplayedModels,
} from './modelPresets.ts'

test('unconfigured default selects zhipu glm-5.3-flash', () => {
  assert.deepEqual(detectInitialPreset(null), {
    presetId: 'zhipu',
    baseUrl: 'https://open.bigmodel.cn/api/paas/v4',
    model: 'glm-5.3-flash',
  })
  assert.deepEqual(
    detectInitialPreset({ready: false, base_url: 'https://api.openai.com/v1/', model: '', has_key: false}),
    {
      presetId: 'zhipu',
      baseUrl: 'https://open.bigmodel.cn/api/paas/v4',
      model: 'glm-5.3-flash',
    },
  )
})

test('saved provider config resolves to matching preset including ollama localhost alias', () => {
  assert.deepEqual(
    detectInitialPreset({ready: true, base_url: 'https://api.deepseek.com/v1/', model: 'deepseek-flash', has_key: true}),
    {
      presetId: 'deepseek',
      baseUrl: 'https://api.deepseek.com/v1',
      model: 'deepseek-flash',
    },
  )
  assert.equal(detectPresetByUrl('http://localhost:11434/v1/'), 'ollama')
  assert.equal(detectPresetByUrl('http://127.0.0.1:11434/v1'), 'ollama')
  assert.equal(detectPresetByUrl('https://relay.example.com/v1'), 'custom')
  assert.deepEqual(
    detectInitialPreset({ready: false, base_url: 'https://api.openai.com/v1', model: 'gpt-6-luna', has_key: false}),
    {
      presetId: 'openai',
      baseUrl: 'https://api.openai.com/v1',
      model: 'gpt-6-luna',
    },
  )
})

test('fingerprint changes when url, model, key, or saved-key reuse changes', () => {
  const base = buildModelFingerprint('https://api.deepseek.com/v1/', 'deepseek-flash', '', true)
  assert.equal(base, buildModelFingerprint('https://api.deepseek.com/v1', ' deepseek-flash ', '', true))
  assert.notEqual(base, buildModelFingerprint('https://api.openai.com/v1', 'deepseek-flash', '', true))
  assert.notEqual(base, buildModelFingerprint('https://api.deepseek.com/v1', 'deepseek-v4-pro', '', true))
  assert.notEqual(base, buildModelFingerprint('https://api.deepseek.com/v1', 'deepseek-flash', 'sk-new', true))
  assert.notEqual(base, buildModelFingerprint('https://api.deepseek.com/v1', 'deepseek-flash', '', false))
})

test('resolveDisplayedModels trusts live fetched list exclusively and bubbles matching recommended IDs first', () => {
  assert.equal(normalizeBaseUrl('  https://open.bigmodel.cn/api/paas/v4/// '), 'https://open.bigmodel.cn/api/paas/v4')
  assert.deepEqual(
    resolveDisplayedModels(['deepseek-v4-pro', 'deepseek-flash'], ['retired-model', 'deepseek-flash']),
    ['deepseek-flash', 'deepseek-v4-pro'],
  )
  assert.deepEqual(
    resolveDisplayedModels([], ['deepseek-flash', 'deepseek-v4-pro', 'deepseek-flash']),
    ['deepseek-flash', 'deepseek-v4-pro'],
  )
})

test('preset labels omit free-tier wording', () => {
  for (const preset of MODEL_PRESETS) {
    assert.ok(!preset.label.includes('免费'), `unexpected label: ${preset.label}`)
    assert.ok(!preset.keyLinkLabel?.includes('免费'))
  }
})
