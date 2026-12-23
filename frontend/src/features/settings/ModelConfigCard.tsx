import {useEffect, useMemo, useState} from 'react'
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  CircleAlert,
  ExternalLink,
  Eye,
  EyeOff,
  Loader2,
  PlugZap,
  RefreshCw,
} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import type {ModelListResponse, ModelTestResponse} from '@/app/types'
import {SearchSelect, type SelectOption} from '@/shared/ui/search-select'
import {StatusBadge} from '@/shared/ui/workbench'
import {
  MODEL_PRESETS,
  type ModelPresetId,
  buildModelFingerprint,
  detectInitialPreset,
  detectPresetByUrl,
  getModelPreset,
  normalizeBaseUrl,
} from './modelPresets'

export function ModelConfigCard() {
  const {state, refresh, notify} = useApp()
  const [initialized, setInitialized] = useState(false)
  const [presetId, setPresetId] = useState<ModelPresetId>('zhipu')
  const [baseUrl, setBaseUrl] = useState('')
  const [editingBaseUrl, setEditingBaseUrl] = useState(false)
  const [modelName, setModelName] = useState('')
  const [apiKey, setApiKey] = useState('')
  const [showKey, setShowKey] = useState(false)
  const [extraModels, setExtraModels] = useState('')
  const [advancedOpen, setAdvancedOpen] = useState(false)
  const [saving, setSaving] = useState(false)
  const [testing, setTesting] = useState(false)
  const [testResult, setTestResult] = useState<ModelTestResponse | null>(null)
  const [testFingerprint, setTestFingerprint] = useState('')
  const [fetchingModels, setFetchingModels] = useState(false)
  const [fetchedModels, setFetchedModels] = useState<string[]>([])
  const [fetchStatus, setFetchStatus] = useState<{ok: boolean; message: string} | null>(null)

  useEffect(() => {
    if (state?.model && !initialized) {
      const initial = detectInitialPreset(state.model)
      const preset = getModelPreset(initial.presetId)
      setPresetId(initial.presetId)
      setBaseUrl(initial.baseUrl)
      setModelName(initial.model)
      setExtraModels((state.model.assistant_models || []).join('\n'))
      setAdvancedOpen(Boolean(state.model.assistant_models?.length))
      setEditingBaseUrl(Boolean(preset.expandBaseUrlByDefault))
      setInitialized(true)
    }
  }, [state?.model, initialized])

  const preset = getModelPreset(presetId)
  const normalizedUrl = normalizeBaseUrl(baseUrl)
  const savedUrl = normalizeBaseUrl(state?.model.base_url ?? '')
  const reusingSavedKey = Boolean(
    state?.model.has_key && normalizedUrl && normalizedUrl === savedUrl,
  )
  const currentFingerprint = useMemo(
    () => buildModelFingerprint(normalizedUrl, modelName, apiKey, reusingSavedKey),
    [normalizedUrl, modelName, apiKey, reusingSavedKey],
  )

  const presetOptions = useMemo<SelectOption[]>(
    () =>
      MODEL_PRESETS.map(item => ({
        value: item.id,
        label: item.label,
      })),
    [],
  )

  const fetchedModelOptions = useMemo<SelectOption[]>(
    () => fetchedModels.map(id => ({value: id, label: id})),
    [fetchedModels],
  )

  const matchesPresetDefault =
    Boolean(preset.baseUrl) &&
    (normalizedUrl.toLowerCase() === normalizeBaseUrl(preset.baseUrl).toLowerCase() ||
      Boolean(
        preset.aliases?.some(
          alias => normalizedUrl.toLowerCase() === normalizeBaseUrl(alias).toLowerCase(),
        ),
      ))

  const showBaseUrlInput = Boolean(preset.expandBaseUrlByDefault) || editingBaseUrl || !matchesPresetDefault

  function handlePresetChange(nextValue: string) {
    const nextId = (nextValue || 'custom') as ModelPresetId
    const nextPreset = getModelPreset(nextId)
    setPresetId(nextId)
    setFetchedModels([])
    setFetchStatus(null)
    if (nextPreset.isCustom) {
      setEditingBaseUrl(true)
      if (preset.baseUrl && normalizedUrl === normalizeBaseUrl(preset.baseUrl)) {
        setBaseUrl('')
      }
      return
    }
    setBaseUrl(nextPreset.baseUrl)
    setModelName(nextPreset.defaultModel)
    setEditingBaseUrl(Boolean(nextPreset.expandBaseUrlByDefault))
  }

  function handleBaseUrlChange(nextUrl: string) {
    setBaseUrl(nextUrl)
    setFetchedModels([])
    setFetchStatus(null)
    const matched = detectPresetByUrl(nextUrl)
    if (matched !== 'custom') {
      setPresetId(matched)
    } else if (presetId !== 'custom') {
      setPresetId('custom')
    }
  }

  async function handleFetchModels() {
    if (!normalizedUrl) {
      setFetchStatus({ok: false, message: '请先填写服务地址'})
      return
    }
    setFetchingModels(true)
    setFetchStatus(null)
    try {
      const res = await api<ModelListResponse>('/model/models', {
        method: 'POST',
        body: JSON.stringify({
          base_url: normalizedUrl,
          api_key: apiKey.trim() || null,
        }),
      })
      if (res.ok && res.models.length > 0) {
        setFetchedModels(res.models)
        setFetchStatus({ok: true, message: res.message})
        if (!modelName.trim()) {
          setModelName(res.models[0]!)
        }
      } else {
        setFetchedModels([])
        setFetchStatus({ok: res.ok, message: res.message})
      }
    } catch (err) {
      setFetchedModels([])
      setFetchStatus({
        ok: false,
        message: err instanceof Error ? err.message : '获取模型列表失败',
      })
    } finally {
      setFetchingModels(false)
    }
  }

  async function handleTestConnection() {
    setTesting(true)
    const fingerprint = currentFingerprint
    try {
      const res = await api<ModelTestResponse>('/model/test', {
        method: 'POST',
        body: JSON.stringify({
          base_url: normalizedUrl,
          model: modelName.trim(),
          api_key: apiKey.trim() || null,
        }),
      })
      setTestResult(res)
      setTestFingerprint(fingerprint)
    } catch (err) {
      setTestResult({
        ok: false,
        status: 'unreachable',
        message: err instanceof Error ? err.message : '测试连接失败',
        latency_ms: 0,
        http_status: null,
      })
      setTestFingerprint(fingerprint)
    } finally {
      setTesting(false)
    }
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault()
    if (!normalizedUrl) {
      notify('请填写服务地址', 'danger')
      return
    }
    if (!modelName.trim()) {
      notify('请填写模型名称', 'danger')
      return
    }
    setSaving(true)
    try {
      const assistantList = extraModels
        .split(/[\n,]+/)
        .map(s => s.trim())
        .filter(Boolean)

      await api('/model', {
        method: 'PUT',
        body: JSON.stringify({
          base_url: normalizedUrl,
          model: modelName.trim(),
          api_key: apiKey.trim() ? apiKey.trim() : null,
          assistant_models: assistantList.length ? assistantList : undefined,
        }),
      })
      setApiKey('')
      setShowKey(false)
      const next = await refresh()
      if (next && !next.model.ready) {
        notify('配置已保存，请填写该服务的 API Key', 'danger')
      } else if (next) {
        notify('模型配置已保存', 'success')
      }
    } catch (err) {
      notify(err instanceof Error ? err.message : '保存模型配置失败', 'danger')
    } finally {
      setSaving(false)
    }
  }

  const testIsCurrent = Boolean(testResult && testFingerprint === currentFingerprint)

  return (
    <section className="wb-settings-card" aria-labelledby="model-config-heading">
      <div className="wb-settings-card-head">
        <h2 id="model-config-heading">学习模型服务</h2>
        {reusingSavedKey && <StatusBadge tone="blue">已保存 API Key</StatusBadge>}
      </div>

      <form className="wb-settings-form" onSubmit={e => void handleSubmit(e)}>
        <div className="wb-field">
          <label htmlFor="cfg-provider">服务商</label>
          <SearchSelect
            id="cfg-provider"
            name="provider"
            label="服务商"
            placeholder="选择模型服务商"
            options={presetOptions}
            value={presetId}
            searchable={false}
            onChange={handlePresetChange}
          />
          {!showBaseUrlInput ? (
            <div className="wb-model-endpoint-row">
              <code className="wb-model-endpoint">{normalizedUrl}</code>
              <button
                type="button"
                className="wb-model-text-btn"
                onClick={() => setEditingBaseUrl(true)}
              >
                修改地址
              </button>
            </div>
          ) : (
            <div className="wb-model-url-editor">
              <div className="wb-field-head">
                <label htmlFor="cfg-base-url">服务地址（Base URL）</label>
                {!preset.expandBaseUrlByDefault && (
                  <button
                    type="button"
                    className="wb-model-text-btn"
                    onClick={() => {
                      setBaseUrl(preset.baseUrl)
                      setEditingBaseUrl(false)
                      setFetchedModels([])
                      setFetchStatus(null)
                    }}
                  >
                    恢复默认
                  </button>
                )}
              </div>
              <input
                id="cfg-base-url"
                type="url"
                value={baseUrl}
                onChange={e => handleBaseUrlChange(e.target.value)}
                placeholder="https://api.example.com/v1"
                required
              />
            </div>
          )}
        </div>

        <div className="wb-field">
          <div className="wb-field-head">
            <label htmlFor="cfg-api-key">API Key</label>
            {preset.keyUrl && (
              <a
                className="wb-model-ext-link"
                href={preset.keyUrl}
                target="_blank"
                rel="noopener noreferrer"
              >
                <span>{preset.keyLinkLabel || '获取 API Key'}</span>
                <ExternalLink size={12} aria-hidden="true" />
              </a>
            )}
          </div>
          <div className="wb-model-secret-wrap">
            <input
              id="cfg-api-key"
              type={showKey ? 'text' : 'password'}
              value={apiKey}
              onChange={e => setApiKey(e.target.value)}
              placeholder={
                reusingSavedKey
                  ? '已保存，留空沿用当前密钥'
                  : preset.requiresApiKey === false
                    ? '本地服务可留空'
                    : '粘贴 API Key'
              }
              autoComplete="off"
            />
            <button
              type="button"
              className="wb-login-eye-btn"
              aria-label={showKey ? '隐藏 API Key' : '显示 API Key'}
              aria-pressed={showKey}
              onClick={() => setShowKey(v => !v)}
            >
              {showKey ? <EyeOff size={15} /> : <Eye size={15} />}
            </button>
          </div>
        </div>

        <div className="wb-field">
          <div className="wb-field-head">
            <label htmlFor="cfg-model">默认模型</label>
            <button
              type="button"
              className="wb-model-text-btn"
              disabled={fetchingModels || !normalizedUrl}
              onClick={() => void handleFetchModels()}
            >
              <RefreshCw size={12} className={fetchingModels ? 'wb-spin' : undefined} aria-hidden="true" />
              <span>{fetchingModels ? '获取中…' : '获取模型列表'}</span>
            </button>
          </div>
          <input
            id="cfg-model"
            type="text"
            value={modelName}
            onChange={e => setModelName(e.target.value)}
            placeholder="填写或选择模型 ID"
            required
          />
          {fetchedModels.length > 0 ? (
            <div className="wb-model-picker-wrap">
              <SearchSelect
                id="cfg-model-picker"
                name="modelPicker"
                label="从服务商列表选择"
                placeholder="从服务商列表选择"
                options={fetchedModelOptions}
                value={fetchedModels.includes(modelName.trim()) ? modelName.trim() : ''}
                searchable={fetchedModels.length > 6}
                resetSearchOnClose
                onChange={val => {
                  if (val) setModelName(val)
                }}
              />
            </div>
          ) : (
            preset.recommendedModels.length > 1 && (
              <div className="wb-model-chips" role="group" aria-label="常用模型">
                {preset.recommendedModels.map(id => {
                  const active = modelName.trim() === id
                  return (
                    <button
                      key={id}
                      type="button"
                      className={`wb-model-chip ${active ? 'is-active' : ''}`}
                      aria-pressed={active}
                      onClick={() => setModelName(id)}
                    >
                      {id}
                    </button>
                  )
                })}
              </div>
            )
          )}
          {fetchStatus && (
            <p
              className={`wb-model-inline-status ${fetchStatus.ok ? 'is-ok' : 'is-warn'}`}
              role="status"
              aria-live="polite"
            >
              {fetchStatus.message}
            </p>
          )}
        </div>

        <details
          className="wb-model-advanced"
          open={advancedOpen}
          onToggle={e => setAdvancedOpen(e.currentTarget.open)}
        >
          <summary>高级选项</summary>
          <div className="wb-field wb-model-advanced-body">
            <label htmlFor="cfg-extra-models">课程问答可选模型（每行一个）</label>
            <textarea
              id="cfg-extra-models"
              rows={3}
              value={extraModels}
              onChange={e => setExtraModels(e.target.value)}
              placeholder="需要支持工具调用（Function Calling）的模型 ID"
            />
          </div>
        </details>

        {testResult && (
          <div
            className={`wb-model-test-status ${
              !testIsCurrent ? 'is-stale' : testResult.ok ? 'is-ok' : 'is-error'
            }`}
            role="status"
            aria-live="polite"
          >
            {!testIsCurrent ? (
              <>
                <AlertTriangle size={14} aria-hidden="true" />
                <span>配置已修改，可重新测试连接</span>
              </>
            ) : testResult.ok ? (
              <>
                <CheckCircle2 size={14} aria-hidden="true" />
                <span>
                  连接成功 · <span className="wb-mono-num">{testResult.latency_ms}ms</span>
                </span>
              </>
            ) : (
              <>
                <CircleAlert size={14} aria-hidden="true" />
                <span>
                  {testResult.message}
                  {testResult.http_status != null ? `（HTTP ${testResult.http_status}）` : ''}
                </span>
              </>
            )}
          </div>
        )}

        <div className="wb-alert wb-alert-amber">
          <AlertTriangle size={15} aria-hidden="true" />
          <span>使用作业提取或学习助手时，课堂文本会发送至所选服务并按服务商标准计费；API Key 仅保存在本机。</span>
        </div>

        <div className="wb-inline-actions">
          <button
            type="button"
            className="wb-btn wb-btn-secondary"
            disabled={testing || saving}
            onClick={() => void handleTestConnection()}
          >
            {testing ? (
              <Loader2 size={14} className="wb-spin" aria-hidden="true" />
            ) : (
              <PlugZap size={14} aria-hidden="true" />
            )}
            <span>{testing ? '测试中…' : '测试连接'}</span>
          </button>
          <button type="submit" className="wb-btn wb-btn-primary" disabled={saving || testing}>
            <Check size={14} aria-hidden="true" />
            <span>{saving ? '保存中…' : '保存配置'}</span>
          </button>
        </div>
      </form>
    </section>
  )
}
